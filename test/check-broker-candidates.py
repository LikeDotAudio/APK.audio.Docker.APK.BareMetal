#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The broker candidate list puts the loopback first, and public brokers last.

WHAT THIS OWNS

`APK:BareMetal/mqtt_broker_discovery.py` and the one behaviour that is the whole
reason it exists: ordering. `find_working_broker()` returns the FIRST socket that
answers, so the order of this list decides where a probe publishes. Three copies
of the constant had already drifted when it was centralised, and one of them --
rust.py's -- listed the loopback FOURTH of four, behind three public brokers. On
any bench with an internet route that copy published this machine's host name,
hardware inventory, disk and network telemetry to test.mosquitto.org while a
mosquitto was listening on the same machine.

That defect is one reordered list literal away from returning, and nothing was
watching for it. This is the guard.

WHAT IT MUST NOT DO

Open a socket. Nothing here connects to anything -- the module is pure list
construction and the assertions are about the list. A check that needs a broker
is a check that gets skipped on the bench where it matters.

WHY THE ENVIRONMENT IS SET HERE

`public_brokers_allowed()` reads APK_ALLOW_PUBLIC_BROKERS from the real
environment. Both states have to be asserted, so both are set explicitly rather
than inherited -- a lane that passes only because the developer happens not to
have the variable set is a lane that proves nothing.
"""

import os
import sys
from pathlib import Path

# `Baremetal:Manager/` holds the shared list. It sat at the node root until
# 2026-09-04, when the eight loose scripts here were consolidated into three
# tools and the modules behind them moved into that folder.
BM = Path(__file__).resolve().parent.parent / "Baremetal:Manager"
sys.path.insert(0, str(BM))

import mqtt_broker_discovery as disco  # noqa: E402

failures = []


def check(label, condition, detail=""):
    if condition:
        print(f"  ok    {label}")
    else:
        print(f"  FAIL  {label}{(' — ' + detail) if detail else ''}")
        failures.append(label)


def hosts(rows):
    return [r[0] for r in rows]


PUBLIC = {h for h, _, _ in disco.PUBLIC_MQTT_BROKERS}

# --- default posture: no caller opt-in, no operator opt-in --------------------
os.environ.pop(disco.ALLOW_PUBLIC_ENVIRONMENT, None)

rows = disco.candidates()
check("bare candidates() starts at the loopback", hosts(rows)[:1] == ["127.0.0.1"], str(hosts(rows)))
check("bare candidates() reaches no public broker", not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

rows = disco.candidates(configured=("10.0.0.9", 1883))
check("a configured broker goes ahead of the loopback",
      hosts(rows)[:2] == ["10.0.0.9", "127.0.0.1"], str(hosts(rows)))
check("a configured broker adds no public entry", not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

rows = disco.candidates(configured=("127.0.0.1", 1883))
check("a configured broker that IS the loopback is not listed twice",
      hosts(rows) == ["127.0.0.1"], str(hosts(rows)))

# --- caller opts in, operator does not ---------------------------------------
rows = disco.candidates(allow_public=True)
check("allow_public alone reaches no public broker (operator did not opt in)",
      not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

# --- both opt in: public brokers appear, and they appear LAST -----------------
os.environ[disco.ALLOW_PUBLIC_ENVIRONMENT] = "1"

rows = disco.candidates(allow_public=True)
h = hosts(rows)
check("with both opt-ins the loopback is still first", h[:1] == ["127.0.0.1"], str(h))
check("with both opt-ins every public broker is present", PUBLIC.issubset(set(h)), str(h))
check("with both opt-ins the public brokers are the TAIL",
      set(h[-len(PUBLIC):]) == PUBLIC, str(h))

rows = disco.candidates(configured=("10.0.0.9", 1883), allow_public=True)
h = hosts(rows)
check("configured, then loopback, then public — in that order",
      h[0] == "10.0.0.9" and h[1] == "127.0.0.1" and set(h[-len(PUBLIC):]) == PUBLIC, str(h))

# --- public_first: the third opt-in, and it can only REORDER ------------------
# The ordering this whole file exists to prevent, offered back to one caller --
# the Container Manager, whose audience is a page that cannot reach this bench
# (report.py states the case). So the assertions here are not "public is last"
# but "public cannot APPEAR": a flag that reorders a list it cannot add to is
# safe in a way a flag that does both would not be, and that is the property
# worth pinning.

rows = disco.candidates(allow_public=True, public_first=True)
h = hosts(rows)
check("public_first puts the public brokers at the HEAD",
      set(h[:len(PUBLIC)]) == PUBLIC, str(h))
check("public_first still keeps the loopback in the list", "127.0.0.1" in h, str(h))

rows = disco.candidates(configured=("10.0.0.9", 1883), allow_public=True, public_first=True)
h = hosts(rows)
check("public_first: public, then configured, then loopback",
      set(h[:len(PUBLIC)]) == PUBLIC and h[len(PUBLIC):] == ["10.0.0.9", "127.0.0.1"], str(h))

check("public_first says so in the posture line",
      "PUBLIC FIRST" in disco.describe_posture(allow_public=True, public_first=True),
      disco.describe_posture(allow_public=True, public_first=True))

os.environ.pop(disco.ALLOW_PUBLIC_ENVIRONMENT, None)

rows = disco.candidates(allow_public=True, public_first=True)
check("public_first adds no public broker when the operator did not opt in",
      not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

rows = disco.candidates(public_first=True)
check("public_first is unreachable by a caller that never passes allow_public",
      not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

os.environ[disco.ALLOW_PUBLIC_ENVIRONMENT] = "1"

rows = disco.candidates(allow_public=True, public_first=False)
check("public_first=False is the old order, unchanged",
      hosts(rows)[:1] == ["127.0.0.1"] and set(hosts(rows)[-len(PUBLIC):]) == PUBLIC,
      str(hosts(rows)))

# --- include_loopback: only a caller with somewhere else to go may drop it ----
# A container's 127.0.0.1 is the container. The flag exists so the containerised
# manager stops spending an ECONNREFUSED per report on a socket that cannot
# answer -- and it is ignored without a configured broker, so the list is never
# empty and a container nobody configured still fails where a reader can see it.
os.environ.pop(disco.ALLOW_PUBLIC_ENVIRONMENT, None)

rows = disco.candidates(configured=("10.0.0.9", 1883), include_loopback=False)
check("include_loopback=False drops the loopback when a configured broker replaces it",
      hosts(rows) == ["10.0.0.9"], str(hosts(rows)))

rows = disco.candidates(include_loopback=False)
check("include_loopback=False alone never empties the list",
      hosts(rows) == ["127.0.0.1"], str(hosts(rows)))

rows = disco.candidates(configured=("127.0.0.1", 1883), include_loopback=False)
check("a configured broker that IS the loopback survives include_loopback=False",
      hosts(rows) == ["127.0.0.1"], str(hosts(rows)))

rows = disco.candidates(configured=("10.0.0.9", 1883), include_loopback=False, allow_public=True)
check("include_loopback=False opens no public broker on its own",
      not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

os.environ[disco.ALLOW_PUBLIC_ENVIRONMENT] = "1"

# --- the operator opt-in cannot override a caller that never asked -----------
rows = disco.candidates()
check("a caller that never passes allow_public is unreachable by the environment",
      not (set(hosts(rows)) & PUBLIC), str(hosts(rows)))

print()
if failures:
    print(f"broker candidates: {len(failures)} assertion(s) failed")
    sys.exit(1)
print("broker candidates: local first, public last, and only on two opt-ins")
