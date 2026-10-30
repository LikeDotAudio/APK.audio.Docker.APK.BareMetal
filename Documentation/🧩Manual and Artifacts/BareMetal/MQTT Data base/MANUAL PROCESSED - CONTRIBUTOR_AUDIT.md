# 🔍 Data bus contributor audit

**Audited:** 2026-08-28 · **Scope:** everything in the monorepo that writes to a
database, and everything that claims to be a contributor to the MQTT data bus.

**The rule being audited:** *anything that contributes to a database does it
through the MQTT data bus, and is mirrored correctly as a contributor to that
bus.*

---

## The shape the rule implies

```
  generator ──publish──▶  MQTT data bus  ──▶ mqtt_db_manager.py ──▶ database
  (a connection point)     (the only road)     (the only writer)
```

One road, one writer. A generator that opens its own database connection is a
second truth about the same events, and the two will disagree the first
afternoon nobody is watching.

---

## Finding 1 — the mirror has never recorded anything · **BLOCKING**

`mqtt_exchange.db` exists, has its four tables, and is **empty**:

| Table | Rows |
|---|---|
| `mqtt_logs` | 0 |
| `manager_configs` | 0 |
| `telemetry_history` | 0 |
| `sqlite_sequence` | 0 |

The bridge is written. It has never been run against a live bus. Every claim
that the bus is mirrored into a database is, today, a claim about code rather
than about data.

## Finding 2 — the mirror pointed at a database that does not exist · **FIXED**

`mqtt_db_manager.py` computed its own location and then joined its own directory
name onto it again:

```python
DB_DIRECTORY = os.path.join(os.path.dirname(os.path.abspath(__file__)), "MQTT Data base")
```

The file already *lives* in `MQTT Data base/`, so this resolved to
`MQTT Data base/MQTT Data base/mqtt_exchange.db` — one directory below the
database that actually exists. `init_db` calls `os.makedirs(..., exist_ok=True)`
first, so the first run would not have failed. It would have silently created a
**second, empty database in a nested directory nobody reads**, and every query
run against the real file would have kept returning nothing, correctly, forever.

This is very likely why Finding 1 looks the way it does.

Fixed: `DB_DIRECTORY` is now the script's own directory, verified to resolve to
the real `mqtt_exchange.db`.

## Finding 3 — the default broker is a public internet broker · **OPEN, urgent**

`config.ini`:

```ini
[mqtt]
host = test.mosquitto.org
```

and the discovery order in every probe tries the *configured* broker **first**,
before `127.0.0.1`.

This machine is running a local broker right now — `127.0.0.1:1883` and
`127.0.0.1:8080` (websockets) are both listening. It was skipped. A probe run
during this audit connected straight past it to `test.mosquitto.org`.

`test.mosquitto.org` is an open public test broker: no authentication, no
access control, world-readable and world-writable. Everything published under
`APK.audio/System/#` — bench telemetry, host names, hardware inventory, disk and
network stats from `linux_desktop_monitor`, and now six-axis input from a puck
on a desk in the shop — goes to the open internet by default, and anyone may
publish *into* those same topics.

The fix is one line (`host = 127.0.0.1`), and the public brokers belong in
`public_brokers` as the fallback they are already described as.

## Finding 4 — 13 registered contributors, 2 that exist

`mqtt_agent.py` publishes a retained `config` and `status` for thirteen
managers. Implementations found on disk:

| Registered contributor | Implementation |
|---|---|
| `linux_desktop_monitor` | ✅ `Monitor Probes/Linux Desktop Monitor/` |
| `spacenavigator` | ✅ `Monitor Probes/SpaceNavigator/` *(added today)* |
| `esp32_beskar2d2` | ❌ none |
| `hal_fader_manager` | ❌ none |
| `aes70_manager` | ❌ none |
| `osc_manager` | ❌ none |
| `midi_manager` | ❌ none |
| `visa_manager` | ❌ none |
| `ptp_manager` | ❌ none |
| `avb_manager` | ❌ none |
| `sap_manager` | ❌ none |
| `dante_manager` | ❌ none |
| `nmos_manager` | ❌ none |
| `mqtt_manager` | ❌ none |

Those eleven are published **retained**, which is the part that matters. A
retained `status` on a broker outlives the process that sent it, so a shell
joining the bus tomorrow is told that eleven managers exist by a broker that has
no way of knowing otherwise. This is the same failure `bus-check-in.js` argues
against at length for displays — *"a pipeline that says something is running
when nothing is is worse than no lamp at all"* — and the registry does not yet
hold itself to it.

A declared-but-unimplemented manager should publish `state: "declared"`, not
`"online"`, or should not be published at all until it can answer.

## Finding 5 — database writers that bypass the bus entirely

| Writer | Contributes to | On the bus? |
|---|---|---|
| `APK_BareMetal/MQTT Data base/mqtt_db_manager.py` | SQLite `mqtt_exchange.db` | ✅ **this is the bridge** — subscribes, then writes |
| `APK:Softapps/oneScope/database/**` (MySQL) | the oneScope relational database | ❌ no MQTT anywhere in the layer |
| oneScope `database/src/sidecar/sidecarWriter.ts` *(removed with oneScope)* | sidecar JSON on disk | ❌ `fs.writeFile`, direct |
| oneScope `frontend/src/shared/projectShape/derivedTables.ts` *(removed with oneScope)* | derived project tables | ❌ direct |
| `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/server.py` | `programs.json` and other manifests | ⚠️ publishes for `poke` verdicts only; manifest writes are direct |
| `APK:Softapps/SCAN/describe_db.py` | — | ✅ read-only, out of scope |

The two `mqtt` matches inside `oneScope/database/` are prose in
`check-dependency-truth.js` about the npm package having been removed from the
frontend — not usage. The oneScope database layer has no bus connection at all.

**This is the largest gap, and it is a decision rather than a defect.** oneScope
is a relational design tool with its own schema, its own migration ladder and
its own parity lock; routing its writes through an MQTT broker is a substantial
architectural change, not a fix. What the rule can reasonably ask of it today is
that it *announce* its writes on the bus — a contributor that says what it
changed, even while it writes through its own connection — so the bus remains
the place where the whole shop's activity is visible.

---

## What changed in this audit

- **Fixed** the mirror's database path (Finding 2).
- **Registered** `spacenavigator` in `mqtt_agent.py` so the new connection point
  is mirrored as a contributor rather than appearing on the bus unannounced.
- **Added** `Monitor Probes/SpaceNavigator/spacenavigator_probe.py` — a
  generator that publishes and never touches a database, which is the shape the
  rule asks for.

## What is still open

1. Point `config.ini` at the local broker (Finding 3). One line, and it should
   be done before the next probe runs.
2. Run the mirror against the live bus and confirm rows land (Finding 1).
3. Decide what an unimplemented manager publishes, and stop retaining `online`
   for eleven things that are not (Finding 4).
4. Decide whether oneScope announces its writes on the bus (Finding 5).
