# 🔌 APK:BareMetal

**Written & Maintained by Anthony P. Kuzub** (`i @ Like . audio`)

Hardware-facing layer of the `APK.audio` ecosystem: MCU/SBC module specifications,
device firmware, instrument control definitions, protocol services, and the wire
contracts that tie them to the [APK.audio](../README.md) kernel.

> **Orientation lives here. Layer boundaries and data flow live in [MANUAL PROCESSED - ARCHITECTURE.md](../../APK:Documentation/003_📖🔧🧩%20Manual%20and%20Artifacts/APK:BareMetal/MANUAL%20PROCESSED%20-%20ARCHITECTURE.md).**
> Current structural issues are catalogued in [MANUAL PROCESSED - AUDIT.md](../../APK:Documentation/003_📖🔧🧩%20Manual%20and%20Artifacts/APK:BareMetal/MANUAL%20PROCESSED%20-%20AUDIT.md).

---

## 📁 What's Actually Here

```
APK:BareMetal/              — the node root, at APK:PODS/POD:APK_THICK/APK:BareMetal

  entry points
    Manager.py              Node entry point & service manager (supercedes rust.py)
    test_rust.py            Pre-build gate & test harness (supercedes test.py / standalone_test.py)
    build_container.py      Node image build; Dockerfile and docker-compose*.yml sit beside it
    Core/Cargo.toml         The crate roster — `members` is the record of what is built
    agents.json             Agent declarations for the node

  rust crate families — Cargo.toml's `members` says which of these compile
    Core/                   Core workspace services (FUNCTION:TOOL:PROTOCOL taxonomy):
      ORCHESTRATOR:hunter:VISA   Protocol hunters & VISA instrument discovery
      CORE:engine:RUST           oaRustCore library (AUDIO, SYSTEM, PARSER, GRAPHICS, DIAGNOSTICS, DATA)
      MANAGER:process:BAREMETAL  PID 1 supervisor & process manager
      DOCS:verifier:LINKS        Documentation link validator binary
      TEST:orchestrator:SUITE    Spectrum/Waveform/Audio/Power test suite
      TEST:runner:PYTHON         Python unit test suite (test_registry_names, test_handler_status)
      DATABASE:storage:JSON      Local benchmark & resistor database storage
      DATABASE:schema:SQL        SQL schemas (MariaDB/PostgreSQL/MSSQL) & test fixtures

  NOT HERE ANY MORE — each is its own repository at APK:PODS/POD:APK/<Stack>/SRC/
    APK:clock:Heartbeat/    the bench metronome (was Core/CLOCK:metronome:HEARTBEAT)
    APK:discovery/      the plugin workspace, Cargo.lock and RUNNER/ (was PLUGINS/)
    APK:plugin:<NAME>/      one crate per plugin: AES70, DANTE, MILAN, SOUNDCARD_IN/_OUT,
                            DNSSD, PRINTERS, RAVENNA, SAP, MIDI, OSC, NMOS, NMOS_CONTROL, PTP,
                            SQL, VISA, RS232, APPLETV, CHROMECAST, PLAYSTATION, NETBOX,
                            NETGEAR, TRENDNET, NDI, DESKTOP_MONITOR, SPACENAVIGATOR
    APK:lib:<NAME>/         MAC_LOOKUP, EMBER, MQTT, NCP, SMPTE2138, SNMP
    APK:audio:komand/       Komand command tooling — its own workspace

  specification, not code — also their own repositories now
    APK:data:ESP32/         Module taxonomy for ESP32 targets — 13 domains, 124 manifests
    APK:data:NETWORK/       Switch / router / WiFi-port taxonomy — 3 domains, 4 manifests
    APK:data:INSTRUMENTS/   Per-instrument command definitions (13 classes)
    APK:data:PI/ · APK:data:NTP/ · APK:data:KICAD/
    contracts/              JSON schemas + TS/Rust bindings + test vectors (-> <repo>/contracts)

  everything else at the root
    firmware/               Buildable MCU projects (PlatformIO)
    Storage:MQTT/           MQTT ingest agent + SQLite exchange
    Simulation:SPICE/       Netlist / DXF conversion and ngspice runs
    Baremetal:Manager/      The Python modules Manager.py drives
    test/                   Node-level Python probes
```

**The count of what is in the vendor stacks is deliberately not written here.**
(`Vendors/` was split into `APK:plugin:APPLETV` … `APK:data:KICAD`, one repo each; neither
`Vendors/README.md` nor a `check.sh vendors-exit` lane exists in this checkout now.) A
hand-counted inventory is stale the moment somebody runs `mkdir`. The same
applies to the crate families above: read `Cargo.toml`, not this block.

---

## 🧭 Where To Start

| I want to… | Go to |
|---|---|
| Flash a physical board | `firmware/ESP32_Beskar2d2/` — PlatformIO, `platformio.ini` |
| See what a module *should* do before writing it | `APK:data:ESP32/SRC/<DOMAIN>/<MODULE>/<MODULE>.json` or `APK:data:PI/SRC/…` |
| Read the same taxonomy in a browser | APK:OS → **🧩 Bare Metal Modules** (06b · Interfaces) |
| Add or debug a network protocol | `APK:PODS/POD:APK_THICK/APK:plugin:<NAME>/SRC/` (or `APK:lib:<NAME>/SRC/`) |
| Change the message shape between layers | `contracts/schemas/` — then regenerate bindings |
| Teach the system a new instrument | `APK:data:INSTRUMENTS/SRC/<CLASS>/` + `APK:data:INSTRUMENTS/SRC/manifest.json` |
| Build & supervise the Rust services | `./Manager.py` (or `./test_rust.py --cargo` for build check) |
| Run the tests | `./test_rust.py` (or `./.apk.scripts/check.sh baremetal-targets comprotocols apkaudio-core`) |

---

## 📦 The Directories In Detail

### `APK:data:ESP32/SRC/` · `APK:data:PI/SRC/` — module taxonomies *(specification, not code)*

Every directory — domain and leaf alike — holds one `<Name>.json` describing itself: an
`OcaBin` with an `Identity` block naming its interface and MQTT topic, a `Telemetry` table,
and on 27 of them a `Control` surface. No implementation lives here; these define **what gets
built and where it belongs**. The prose that used to be a `README.md` per leaf is filed in
`APK:Documentation/003_📖🔧🧩 Manual and Artifacts/` as of `21110b75`.

They are not write-only. APK:OS renders them through the widget engine at the
**🧩 Bare Metal Modules** display (`APK:OS/Bare Metal Modules/`, `kind: "frames"`), which
symlinks both trees and is snapshotted to `APK:OS/system/trees/` so the published site draws
them with no Python behind it.

- **`APK:data:ESP32/SRC/`** (13 domains, 105 leaf modules, 124 manifests) — `AUDIO`, `BUSES`,
  `DIAGNOSTICS`, `DISPLAY`, `GPIO`, `IDENTITY`, `NETWORK`, `OTA`, `POWER`, `PROTOCOLS`,
  `SECURITY`, `STORAGE`, `TIME`
- **`APK:data:PI/SRC/`** (18 domains, 120 leaf modules, 139 manifests) — `API`, `AUDIO`, `BROKER`,
  `DATABASE`, `DIAGNOSTICS`, `DISCOVERY`, `FLEET`, `GATEWAY`, `GPIO`, `HOST`, `IDENTITY`,
  `NETWORK`, `ORCHESTRATOR LINK`, `SECURITY`, `STORAGE`, `TIME`, `VIDEO`, `WEB`

The topics they declare are `APK.audio/System/BareMetal/…`, a family the contract's topic
table does not yet carry — PLAN-133.01.

### `firmware/` — buildable MCU projects

**One project today, and the folder is expected to hold more.** `APK:data:ESP32/`
above is a taxonomy of 105 leaf modules for ESP32 nodes and `APK:data:PI/` another
120 for hosts; a tree that specifies that many modules and builds one board is a tree
whose second target is a matter of time. So this stays a folder rather than
collapsing into a redirect — but until a second one exists, read every plural
here as a plan and not as a fact. PLAN-136.01.

`ESP32_Beskar2d2/` is the reference target: PlatformIO project with `src/`
(`main.cpp`, `drivers/`, `sensors/`, `TCA9548A.cpp`, `webpage.cpp`), `lib/`,
`include/`, `test/`, and `partitions.csv`. Its own `include/` is the project's,
and is not the retired top-level `include/` (PLAN-143.01).

`./.apk.scripts/check.sh firmware` compiles it with no board attached. The lane
is **advisory**: it needs PlatformIO's Xtensa toolchain, which not every bench
has, and it says so rather than reporting a silent pass.

**No port is declared in `platformio.ini`.** It used to hardcode `COM5`; the
port is auto-detected, and `PLATFORMIO_UPLOAD_PORT=/dev/ttyUSB0` overrides it
for one run without editing a tracked file (PLAN-136.02).

**This node is not on the MQTT bus.** It serves an HTTP status page and speaks
no MQTT, while the `APK:data:ESP32/` tree above declares MQTT topics for ESP32 nodes.
Neither half is wrong on its own; the gap is now recorded rather than implied —
every leaf manifest carries an `implements` key, and the ten that name a file
under `firmware/ESP32_Beskar2d2` are the only ten this node actually implements.
Whether it joins the bus is open. PLAN-136.02.

### Rust Services & Crates *(host-side, not MCU)*

**A single `backend/` held all of this until 2026-09-04.** It dissolved: its
children rose to the node root, and the protocol crates were split into family
folders by what they speak. There is no `backend/` and no crate below one.

| Family folder | What is in it |
|---|---|
| `Core/` | Its own workspace — `orchestrator/` (binary `apkaudio-orchestrator`), `doclinks/`, `TestOrchestrator/` (`heartbeat/` is now `APK:clock:Heartbeat`), plus `Database/`, `SQL/`, `Tests/` and the `oaFileImport*` readers, which are in the folder and not on its `members` list |
| `APK:plugin:*` · `APK:lib:*` *(was `Protocol/`)* | One stack per wire protocol, at `APK:PODS/POD:APK/` — `ember`, `MacLookup`, `midi`, `mqtt`, `ncp`, `nmos`, `nmos-control`, `osc`, `rest`, `RS232`, `smpte2138`, `snmp`, `sql`, `visa`, `websocket` |
| `APK:plugin:AES70` · `DANTE` · `MILAN` · `SOUNDCARD_IN` · `SOUNDCARD_OUT` *(was `AUDIO/`)* | `Audio:AES70`, `Audio:AVB`, `Audio:Dante`, `Audio:MILAN`, and the `Soundcard_to_webrtc` / `Webrtc_to_Soundcard` bridges |
| `APK:plugin:PTP` · `APK:data:NTP` *(was `CLOCK/`)* | `CLOCK:PTP`, and `CLOCK:NTP` — which is a manifest, not yet a crate |
| `APK:plugin:DNSSD` · `PRINTERS` · `RAVENNA` · `SAP` *(was `Discovery:<name>/`)* | Five siblings, once directly at the node root: `dnssd`, `mdns`, `printers`, `ravenna`, `sap` |
| `APK:plugin:APPLETV` · `CHROMECAST` · `PLAYSTATION` · `NETGEAR` · `TRENDNET` · `NETBOX` *(was `Vendors/<Vendor>/`)* | Six crates that became workspace members without leaving the research shelf — `Apple`, `Google`, `Sony`, `Netgear`, `TRENDnet`, `Netbox` |
| `APK:audio:komand/` | Komand command tooling, its own workspace — `verbs/`, `tools/`, `converters.rs`, `repository.rs`, `mqtt.rs` |

> **`Cargo.toml`'s `members` list is the record of what is built — not this table
> and not the folders.** 29 directories are members and the families above hold
> more than that, so a crate directory is not proof of a compiled crate. Read
> the list before assuming one builds.

### `contracts/` — the interface boundary

`schemas/` (JSON Schema), `vectors/` (conformance fixtures: `topics.json`,
`identity.json`, `payloads/`), `src/` + `cli/` (TypeScript), `rust/` (Rust bindings),
`scripts/`, and `validate.baseline.json`. Change a schema here and both sides update.

### `APK:data:INSTRUMENTS/SRC/` — instrument command definitions

13 classes — `Counter`, `DAQ`, `Distortion`, `DMM`, `Generator`, `LCR`, `Load`,
`Oscilloscope`, `Power`, `Router`, `SMU`, `Spectrum`, `VNA` — plus `manifest.json`,
`_datasets/` and `_komand/`. **Real files, all of them, since 2026-09-05.** They
were symlinks into `APK:audio:WebPortal/APK:Libraries/Instruments/` — a folder on
the front-end side of the checkout that no front-end file ever read. `check.sh
binding` fails when the tree and `manifest.json` disagree about what exists.

**The bench, and only the bench.** Twelve protocol families used to sit beside
these thirteen: `dante`, `nmos`, `ptp`, `avb`, `sap`, `ravenna`, `dnssd`,
`printers`, `midi`, `chromecast`, `appletv`, `dante_channels`. Each is now in
the crate that speaks its protocol, under `<crate>/gui/<family>/<family>.json`
beside a `gui/manifest.json` declaring its tab and tree. The orchestrator's
`template_roots` merges every one of them with this manifest into one table, so
a family is declared exactly once, by the code that talks to it.

**Two more families are declared by `Protocol-visa/gui/`, and belong there.**
`Serial_Port` and `Unknown_Instrument` are not instrument classes — they are what
that crate's own sweep publishes when a port is mute (`src/serial_publish/`) or
an `*IDN?` reply is not in the knowledge base (`src/known_devices.rs`). Declaring
them here would fail `check_instrument_manifest.py`, which asserts this file and
these folders name the same thirteen. Both had been swept, retained and tabled
under `0_discovered/` with no console authored anywhere, so every serial port on
the bench was found and drawn nowhere.

**A class needs a panel, not just an entry.** `manifest.json` named `Counter`,
`DAQ`, `SMU` and `VNA` and no `<Type>/<Type>.json` sat beside their 36 models, so
`instruments/mod.rs` printed `no template for type 'VNA'` and a discovered
analyser produced an empty tab. `check_instrument_manifest.py` compares the
manifest to the FOLDERS and passed throughout; `check.sh deviceguis` is the lane
that compares it to the PANELS, and to what the discovery snapshot actually
holds. All four are read-only on purpose: every model in them declares
`"vocabulary": "none"` and carries no `.komand` table, so there is no command a
control could name.

The talker/listener model moved into the hub on 2026-08-29 and is
[MANUAL PROCESSED - TALKER_LISTENER.md](../../APK:Documentation/003_📖🔧🧩%20Manual%20and%20Artifacts/APK%3ALibraries/Instruments/MANUAL%20PROCESSED%20-%20TALKER_LISTENER.md).

### `Storage:MQTT/`

`mqtt_agent.py` (ingest), `mqtt_db_manager.py` (schema/lifecycle), `clear-retained-status.py`,
`config.ini`, `test/`, and the `mqtt_exchange.db` SQLite store. Also holds the last copy of
`rust.py` in the node, which the root entry point no longer is — see AUDIT F6.

### `APK:plugin:DESKTOP_MONITOR` · `APK:plugin:SPACENAVIGATOR` · `APK:data:KICAD`

`APK:plugin:DESKTOP_MONITOR/SRC/` (was `Monitor Probes/Linux Desktop Monitor/`) reports host telemetry into the same MQTT
fabric, and `APK:plugin:SPACENAVIGATOR/SRC/` (was `Monitor Probes/SpaceNavigator/`) is the HID puck declaration beside it.
`APK:data:KICAD/SRC/Research/` (was `Vendors/kiCad/Research/`) holds SPICE netlists and matrix-rendering experiments;
`Simulation:SPICE/` at the node root is where that conversion work became code.

---

## 🧪 Every Module Can Be Taken Off The Bench

**All 29 workspace members have a self test, and it is reached the same way for
every one of them** — including the eleven that link no MQTT client and the
three that are 34-line placeholders. PLAN-459.01.

It is two inputs, in that order, on the landing spots PLAN-336 already gave
every module:

```
APK.audio/System/Protocols/<module>/outgoing/selftest       engaged | off      retained
APK.audio/System/Protocols/<module>/outgoing/selftest_run   self|bus|device|all  never retained
APK.audio/System/Protocols/<module>/incoming/selftest        what the agent believes
APK.audio/System/Protocols/<module>/incoming/selftest_result idle|running|pass|fail|refused
APK.audio/System/Protocols/<module>/incoming/selftest_report the per-check table, JSON
```

The same module also owns `incoming/api` and `outgoing/api_get` — see
"Every plugin describes itself" below.

**Engaging takes the module out of service before anything runs.** `Agent/state`
goes to `under_test` — the fourth word in the `AgentState` vocabulary, and the
only one that is not about health — and every device the module was asserting is
moved off the `-1` presence sentinel onto a real stamp. **A run against a module
still in service is refused**, and the refusal says which input fixes it.

```bash
mosquitto_pub -t 'APK.audio/System/Protocols/ptp/outgoing/selftest'     -r -m engaged
mosquitto_pub -t 'APK.audio/System/Protocols/ptp/outgoing/selftest_run'    -m all
mosquitto_sub -t 'APK.audio/System/Protocols/ptp/incoming/selftest_report' -C 1
mosquitto_pub -t 'APK.audio/System/Protocols/ptp/outgoing/selftest'     -r -m off
```

## Every plugin describes itself — `GET /plugins`

Each of the twenty-six plugin containers publishes ONE retained document saying
everything it knows about itself, and this node serves all of them through one
HTTP door. Nothing is polled: the descriptions are already standing on the bus.

```
APK.audio/System/Protocols/<module>/incoming/api      the whole description   retained
APK.audio/System/Protocols/<module>/outgoing/api_get  take it again, now      never retained
```

```bash
curl -s 127.0.0.1:8100/plugins            | jq '.tokens'        # who is out there
curl -s 127.0.0.1:8100/plugins/dante      | jq                  # one, in full
curl -s 127.0.0.1:8100/plugins/dante/config                     # just that block
curl -s 127.0.0.1:8100/plugins/ptp/liveness
curl -X POST 127.0.0.1:8100/plugins/dante/refresh                # press api_get
```

The document is the same twelve keys in either language — `token`, `kind`,
`pod`, `siblings`, `build`, `process`, `liveness`, `broker`, `config`,
`presence`, `selftest`, `topics` — because one gateway reads both and a reader
should not have to ask what a plugin was written in before it can find `config`.
Twenty-three plugins get it from `apk-plugin-runner` (`RUNNER/src/api.rs`) by
being rebuilt, with no edit of their own; the Python probes get it from
`RUNNER/python/apk_plugin_api.py`. `RUNNER/python/check-api-shape.py` fails if
the two ever stop agreeing.

**`config` is the config as LOADED**, not the file on disk — the compiled-in
`config.ini`, or whatever `APK_PLUGIN_CONFIG` pointed at, with `source` saying
which. That is the field that answers "why is it behaving like that".

**It is READ-ONLY.** There is no `PUT`. The configs are compiled in with
`include_str!` and the plugin containers run `read_only: true`, so a write path
needs a writable config store that does not exist yet — a separate piece of
work, not a missing endpoint.

**A retained description outlives its plugin**, deliberately: what a container
last said about itself is the question an operator asks about one that has gone
quiet. `GET /plugins` when the node cannot reach the broker is a **503**, never
an empty list — "I cannot tell" and "there are none" are different news.

**No credential is ever in it.** `broker.authenticated` is a boolean and there
is no field for a username; the document is retained, so it outlives the process
and `topics.sh` prints it.

Releasing does **not** put the device back online and does not claim the agent
is listening again. The hunter that owns the device says so on its own next
announcement; this layer never asserts a sighting it did not make.

| Depth | What it touches | Passable with nothing plugged in |
|---|---|---|
| `self` | the crate's own machinery — config, topics, codecs | ✅ |
| `bus` | the broker session the press arrived over | needs a broker |
| `device` | the real hardware | needs the hardware |
| `all` | every depth the crate implements; the rest read `skipped` | partly |

A check that did not run reads `skipped` and **never** `pass`. An all-skipped
report is `idle`.

- **The contract** — vocabulary, retain classes, the ordering, the withdrawal:
  `contracts/rust/src/self_test.rs`
- **Each crate's checks** — `<crate>/src/self_test.rs`, a plain function with no
  broker in it, so `cargo test` runs it too
- **The bus side** — `Core/orchestrator/src/self_test.rs`, which holds the
  roster of all 29 and the one session
- **The gate** — `./.apk.scripts/check.sh comprotocols`, which runs
  `check_selftest_census.py`. No baseline: the correct count is every member.

---

## 🚀 Common Commands

```bash
./Manager.py                    # node entry point & service manager (supercedes rust.py)
./test_rust.py                  # pre-build gate (supercedes test.py & standalone_test.py)
./test_rust.py --cargo          # cargo check on every workspace
./test_rust.py --list           # list all standalone component test targets
./test_rust.py --protocol ptp   # run one protocol crate's standalone test
cargo test --workspace self_test        # every module's self test, no broker
python3 ../../.apk.scripts/check_selftest_census.py   # ...and that they all have one

cd firmware/ESP32_Beskar2d2 && pio run -t upload    # flash a board
cd contracts && npm install && npm run validate     # verify contracts
```

Raw AVB capture and PTP port binding need elevated capabilities; `Manager.py` applies
`setcap` to the orchestrator binary so day-to-day runs don't require `sudo`.

---

## 🧹 Housekeeping

Rust build caches in `target/` and member build directories reach **tens of gigabytes**. Reclaim with:

```bash
cargo clean
```

`.gitignore` here excludes `__pycache__/`, `*.so`, `*.db`, `.crawler/`, and `.pio/`.

---

*© 2026 APK.audio — Written by Anthony P. Kuzub. MIT Licence.*
