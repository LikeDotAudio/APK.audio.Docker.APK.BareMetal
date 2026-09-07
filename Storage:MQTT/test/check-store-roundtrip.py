#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The MQTT store's schema round trips, and the forwarding shim resolves.

WHAT THIS OWNS

Everything in `MQTT Data base/` that can be proven without a broker: the two
modules import, `MqttDatabaseManager` builds its schema in a scratch database,
and a logged message lands in the right table. `rig` already proves a broker is
listening; nothing proved the store that hangs off it, so a schema edit could
break ingest and no lane would say so.

WHAT IT MUST NOT DO

Connect to a broker, or touch `mqtt_exchange.db`. That file is the runtime
store, deliberately untracked, and a check that writes to it is a check that
corrupts the thing it is checking. Every assertion here runs against a
temporary database that is deleted on the way out.

WHY THE SHIM IS ASSERTED HERE

`rust.py` forwards to a manager whose filename has changed once. It spent that
change printing a deprecation notice and then dying on Errno 2, because the
target was a hard-coded string nothing checked (PLAN-138.01). Resolving it is
one line and it is the only guard that keeps the shim honest.
"""
from __future__ import annotations

import importlib.util
import os
import sqlite3
import sys
import tempfile

MODULE_DIRECTORY = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

failures: list[str] = []


def check(label: str, condition: bool, detail: str = "") -> None:
    if condition:
        print(f"  ok    {label}")
    else:
        print(f"  FAIL  {label}{(' -- ' + detail) if detail else ''}")
        failures.append(label)


def load(name: str):
    """Import a module out of a directory whose name has a space in it."""
    path = os.path.join(MODULE_DIRECTORY, f"{name}.py")
    specification = importlib.util.spec_from_file_location(name, path)
    if specification is None or specification.loader is None:
        raise ImportError(f"no loader for {path}")
    module = importlib.util.module_from_spec(specification)
    sys.modules[name] = module
    specification.loader.exec_module(module)
    return module


print("MQTT store: schema round trip, no broker")

# --- the modules import at all ------------------------------------------------
sys.path.insert(0, MODULE_DIRECTORY)
try:
    database_module = load("mqtt_db_manager")
    check("mqtt_db_manager imports", True)
except Exception as error:  # noqa: BLE001 - the failure IS the finding
    check("mqtt_db_manager imports", False, f"{type(error).__name__}: {error}")
    print("\nFAILED: the store cannot be imported; nothing below could run.")
    sys.exit(1)

try:
    load("mqtt_agent")
    check("mqtt_agent imports", True)
except Exception as error:  # noqa: BLE001
    check("mqtt_agent imports", False, f"{type(error).__name__}: {error}")

# --- the doubled-directory defect stays fixed ---------------------------------
# It resolved to "MQTT Data base/MQTT Data base/mqtt_exchange.db" and created a
# second, empty database one level down, silently, on first run.
check(
    "the default store path is not doubled",
    "MQTT Data base" + os.sep + "MQTT Data base" not in database_module.DATABASE_FILE,
    database_module.DATABASE_FILE,
)

# --- the schema round trips in a scratch database -----------------------------
with tempfile.TemporaryDirectory() as scratch:
    scratch_database = os.path.join(scratch, "roundtrip.db")
    store = database_module.MqttDatabaseManager(database_path=scratch_database)

    check("the runtime store was not touched",
          os.path.abspath(store.database_path) != os.path.abspath(database_module.DATABASE_FILE))

    with sqlite3.connect(scratch_database) as connection:
        tables = {row[0] for row in connection.execute(
            "SELECT name FROM sqlite_master WHERE type='table'")}
        indexes = {row[0] for row in connection.execute(
            "SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%'")}

    for table in ("mqtt_logs", "manager_configs", "telemetry_history"):
        check(f"table {table} exists", table in tables, f"found {sorted(tables)}")
    for index in ("idx_topic", "idx_telemetry_sensor"):
        check(f"index {index} exists", index in indexes, f"found {sorted(indexes)}")

    # A raw message lands in the log.
    store.log_message("System/BareMetal/Probe/state", '{"status":"ONLINE"}', qos=1, retain=1)
    recent = store.query_recent_logs(limit=5)
    check("a logged message comes back out", len(recent) == 1 and recent[0][0] == "System/BareMetal/Probe/state",
          repr(recent))

    # A /config payload is promoted into manager_configs.
    store.log_message("System/BareMetal/AVB/config", '{"manager":"AVB","info":{"port":1}}')
    with sqlite3.connect(scratch_database) as connection:
        configs = connection.execute(
            "SELECT manager_id, topic FROM manager_configs").fetchall()
    check("a /config payload is promoted to manager_configs",
          configs == [("AVB", "System/BareMetal/AVB/config")], repr(configs))

    # A /telemetry payload yields one row per NUMERIC field, and no others.
    store.log_message("System/BareMetal/PTP/telemetry",
                      '{"device_id":"bench-1","offset_ns":42,"drift":1.5,"label":"not a number"}')
    with sqlite3.connect(scratch_database) as connection:
        sensors = sorted(row[0] for row in connection.execute(
            "SELECT sensor_name FROM telemetry_history WHERE device_id='bench-1'"))
    check("only numeric telemetry fields become rows",
          sensors == ["drift", "offset_ns"], repr(sensors))

    # Malformed JSON is logged raw and does not raise.
    before = len(store.query_recent_logs(limit=99))
    store.log_message("System/BareMetal/Junk/state", "this is not json")
    check("a non-JSON payload is logged and does not raise",
          len(store.query_recent_logs(limit=99)) == before + 1)

# --- the shim can actually forward -------------------------------------------
shim = load("rust")
target = shim.canonical()
check("rust.py resolves the Rust manager",
      target is not None and os.path.exists(target),
      "tried: " + ", ".join(shim.CANDIDATES))

print()
if failures:
    print(f"FAILED: {len(failures)} check(s) -- " + "; ".join(failures))
    sys.exit(1)
print("PASS: the store round trips and the shim resolves.")
