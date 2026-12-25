# 🔌 NODE.BareMetal

**Written & Maintained by Anthony P. Kuzub** (`i @ Like . audio`)

The terminal-node container: **one image, deployed to every machine that sits on the bench**, running a Python supervisor as PID 1 and the node's own services under it — the Rust orchestrator (protocol hunters + VISA), komand, the bus-to-SQLite exchange and the hourly interface report. Plugins are not in it; each runs as its own container from `PODS/POD.THICK/DISCOVERY.Engine`.

| | |
|---|---|
| **Recipe** | `Docker/Dockerfile` (build context: the repository root), `Docker/docker-compose.yml`, overlays `docker-compose.broker.yml` (a local mosquitto) and `docker-compose.hardware.yml` (device nodes) |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.audio.Docker.APK.BareMetal.git) |
| **Family / Category** | NODE — Ring 1/2 bare metal; `network_mode: host` |
| **Containers** | `Node-BareMetal` (image `node-baremetal:local`, entry `python3 /app/BareMetal/Manager.py serve`) and `Node-FramesRelay` (`node:22-alpine`) |
| **Ports** (host network, loopback) | `8100` supervisor status / plugin gateway / IS-04 (`APK_STATUS_BIND`, `APK_STATUS_PORT`); `8090` the orchestrator's `/api/frames` (`APK_FRAMES_PORT`, bound to `APK_FRAMES_BIND` = loopback + `docker0`); `8240` the orchestrator's loopback telemetry (`agent.toml`, `APK_TELEMETRY_PORT`) |
| **Volumes** | `apkaudio-baremetal_baremetal-state` on `/var/lib/apkaudio` (the exchange database and interface reports), `apkaudio_frames-socket` (the relay's unix socket), `apk-audio-logs` (external); no Docker socket — instrument containers are asked of DockTor on the bus 
| **Web Portal Entry** | none of its own; the gateway reaches `/api/frames` through `frames.sock`, `/plugins*` (this node's `:8100`) through `node.sock`, and PLUGIN.AES67's page (`:8130`) through `aes67.sock` — all kept by `Node-FramesRelay` |


**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery, the terminal-node container manual and the contracts page.

## Run it

```sh
# a bench running its own broker
docker compose -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' \
               -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.broker.yml' up -d --build
# a terminal machine reporting to the house broker
APK_BAREMETAL_MQTT_HOST=10.0.0.9 docker compose -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' up -d --build
curl -s http://127.0.0.1:8100/status | python3 -m json.tool
```

The broker is the only thing a node is told. Each roster entry can be switched per box with `APK_AGENT_<ID>=on|off` (id upper-cased, `-` as `_`).

## What is here

```
NODE.BareMetal/
  Docker/                      Dockerfile, docker-compose{,.broker,.hardware}.yml, orchestrator.env
  SRC/
    Manager.py                 the operator surface and PID 1 (`serve`)
    Baremetal.Manager/         the Python modules Manager.py drives — a directory on sys.path, not a package
    agents.json                the roster `serve` starts — data, not code
    test_rust.py               the pre-build gate (operator-run; nothing runs it automatically)
    build_container.py         preflight / drift / build / up / down for the image
    test/                      check-*.py — standalone probes of the manager modules
    Core/                      the Rust `Core` workspace (Cargo.toml + Cargo.lock)
    contracts -> ../../../../contracts   the repo-root contracts (schemas, TS/Rust/Python bindings)
  FIRMWARE/ESP32_Beskar2d2/    the one PlatformIO board (HTTP control page; telemetry on the bus)
  Documentation/               the wiki — CONTRACTS.md, the terminal-node container doc, a manual corpus
  contracts -> SRC/contracts
```

### The roster (`SRC/agents.json`)

| id | argv | default |
|---|---|---|
| `orchestrator` | `apkaudio-orchestrator --no-build` | on, `always` |
| `komand` | `apkaudio-komand` | on, `always` |
| `scpi-shadow` | `apkaudio-scpi-shadow` | on, `always` (the image does not build this program yet) |
| `mqtt-exchange` | `mqtt_agent.py` (from `POD.databus/DATABUS.agent.MQTT`) | on, `always` |
| `mqtt-store` | `mqtt_db_manager.py --listen` | **off** (2026-11-27: a `#` logger filled the state volume to 26 GB; the bus is not a tape) |
| `interfaces-report` | `Manager.py interfaces --out /var/lib/apkaudio/interfaces` | on, every 3600 s |

### `Manager.py`

`serve` (PID 1) · `agents` · `protocols [--json]` · `instruments` · `discover [--rescan]` · `config [--show NAME]` · `interfaces` · `where`. Only `serve` starts anything.

### The supervisor on `:8100` (`Baremetal.Manager/agent_supervision.py`)

| Route | |
|---|---|
| `GET /`, `/status`, `/agents`, `/api` | the roster, what is running and whether each is serving, the route list. `/status` and `/agents` are also reachable through the gateway, GET only |
| `POST /agents/<id>/{start,stop,restart}` | **no authentication** — which is why it binds the loopback |
| `GET /protocols[.json]`, `/protocols/<module>[.json]` | `protocol_census.py` rendered by `protocol_pages.py` |
| `GET /plugins`, `/plugins/<token>`, `/plugins/<token>/<section>`; `POST /plugins/<token>/refresh` | every plugin's retained `incoming/api` document; refresh presses `outgoing/api_get`. **503** when the broker cannot be reached, never an empty list |
| `GET /x-nmos/node/v1.3/`, `/self`, `/devices` | the roster as an IS-04 node (`nmos_node.py`); served, never registered |
| `GET /instruments`, `/instruments/<id>`; `POST /instruments/<id>/{start,stop,restart}`, `/instruments/discover` | `instrument_launcher.py` — one docker container per discovered instrument |

**Running is not serving (ROAD-3472, ROAD-3478).** The supervisor knows an agent is *running* from its PID (`waitpid`), and asks whether it is *serving*: every agent on `apk-plugin-runner` (the Rust `loopback.rs` or the Python twin) answers `GET /telemetry` on `127.0.0.1` at the port its compiled-in `agent.toml` declares. The supervisor polls that port every 5 s — a roster agent's from `agents.json` `"telemetry": {"port": N}` (the orchestrator: 8240), a plugin's from the `loopback` block of its retained `incoming/api` — and reads the answer by contracts' rule: zero packets counted is `running`, any is `serving`, a declared fault `failed`, a stub manifest `stub`, and **no answer `unknown`** (never green). `/status`, `/agents` and `/plugins` carry the result as each entry's `serving` block. Ports come from one range, `DISCOVERY.Engine/SRC/RUNNER/loopback-ports.ini` (8190–8259); `check-loopback-ports.py` there refuses a clash. A bridge-networked container (MIDI, NETBOX, NETGEAR, OSC, SNMP, SPACENAVIGATOR, TRENDNET, the workers) has its own loopback the supervisor cannot reach, and reads `unknown` here.

On the bus the supervisor publishes its own retained `AgentHeartbeat` at `APK.audio/System/Agents/baremetal-<node>` with a matching Last Will, and a non-retained `AgentCounters` sample at `APK.audio/System/Counters/baremetal-<node>`.

### The `Core` workspace (`SRC/Core/Cargo.toml`)

| Member | Crate | What it is |
|---|---|---|
| `ORCHESTRATOR.hunter.VISA` | `apkaudio-orchestrator` | protocol hunters, VISA, the instrument roster, device panels, `/api/frames/{tree,frame,grabbag,config}` on `:8090` (read-only); every generated panel presented retained at `Gui/Panels/<key>`; the broker choice (`broker/select.rs`, `--local-only`, `--public-host`) |
| `CORE.engine.RUST` (root package) | `oaRustCore` 0.2.0 | the cdylib of the node's own Python modules (audio math, parsers, the data-migration CSV door); no protocol plugin is linked since 0.2.0. The image builds it with maturin and installs it, so `python3 -c "import oaRustCore"` works in `Node-BareMetal` |
| `MANAGER.process.BAREMETAL` | `apkaudio-manager` | a Rust re-implementation of parts of `Manager.py`; not what the image runs |
| `DOCS.verifier.LINKS` | `apkaudio-doclinks` | a documentation link checker |
| `SHADOW.instrument.SCPI` | `apkaudio-scpi-shadow` | SCPI/HiSLIP shadow twin (telemetry only today) |
| `TEST.orchestrator.SUITE` | `test_orchestrator` | Spectrum/Waveform/Audio test stages (Power retired, ROAD-3722) |

`DATABASE.schema.SQL`, `DATABASE.storage.JSON`, `Database/` and `TEST.runner.PYTHON` sit in `Core/` and are not members. The bench roster is `Core/Database/bench.json` and nowhere else.

The image builds `apkaudio-orchestrator` from this workspace and `apkaudio-komand` from `POD.THICK/AUDIO.komand`; the protocol libraries and plugins are path dependencies from `POD.THICK/LIBRARY/` and `POD.THICK/PLUGINS/`, whose workspace is `POD.THICK/DISCOVERY.Engine/SRC`.

## Build and test

```sh
PODS/POD.THICK/NODE.BareMetal/SRC/check.sh   # all of the below in one command (APK_PARITY=1 adds the monorepo parity tests)
cd PODS/POD.THICK/NODE.BareMetal/SRC
python3 build_container.py preflight      # every COPY source resolves — no daemon
python3 test_rust.py --verify             # structural gate
python3 test_rust.py --cargo              # cargo check on every workspace
for t in test/check-*.py; do python3 "$t"; done
cd Core && cargo test -p apkaudio-orchestrator
```

Checked 2026-10-30 on a checkout: `build_container.py preflight` passes; the seven `test/check-*.py` pass (`SRC/check.sh` runs them all); `test_rust.py --verify` exits 0 (33 protocol crates, 13 instrument types); `Manager.py where` reports every path `OK`; `cargo check -p oaRustCore` in `SRC/Core` finishes. `node_paths.py` reads the POD.task layout since LOOSE-baremetal-manager-node-paths.

`./.apk.scripts/check.sh` and its lanes, which earlier versions of this file pointed at, do not exist in this checkout.

## Self test and plugin descriptions

Every module crate carries `src/self_test.rs` under `apkaudio_contracts::self_test` (`contracts/rust/src/self_test.rs`), reached on the bus at

```
APK.audio/System/Protocols/<module>/outgoing/selftest        engaged | off        retained
APK.audio/System/Protocols/<module>/outgoing/selftest_run    self|bus|device|all  not retained
APK.audio/System/Protocols/<module>/incoming/selftest_result idle|running|pass|fail|refused
APK.audio/System/Protocols/<module>/incoming/selftest_report the per-check table
```

and each plugin publishes one retained `incoming/api` document from `apk-plugin-runner`, which `GET /plugins` serves read-only. A check that did not run reads `skipped`, never `pass`.

## Philosophy

- **One image, one variable.** Everything about a terminal node is the same everywhere except where the bus is; a node differs from its siblings by environment (`APK_BAREMETAL_MQTT_HOST`, `APK_AGENT_<ID>`), never by a second roster (`Docker/docker-compose.yml` header, `SRC/agents.json`).
- **The roster is data.** Adding an agent is an entry in `agents.json`; the supervisor learns nothing new to run it (`SRC/agents.json` `$comment`, `agent_supervision.py`).
- **Host network, loopback binds.** Multicast does not cross a docker bridge, so the node is `network_mode: host`; confinement moves to what each process binds — the supervisor and the orchestrator bind the loopback, because both expose unauthenticated writes (`Docker/docker-compose.yml`, `agent_supervision.py` `STATUS_BIND`, `agents.json` orchestrator `why`).
- **Cross a namespace without crossing the firewall.** The gateway reaches the host's loopback services — the orchestrator, this supervisor's `/plugins`, AES67's page — through one unix socket each in a shared volume, relayed by a few lines of `net`, instead of opening a port (`Docker/docker-compose.yml`, `frames-relay`). The gateway routes `/plugins*` and the two reads `/agents` and `/status` (GET only, ROAD-3478) to `node.sock`; the supervisor's writes (`/agents/<id>/…`) stay loopback-only.
- **Measure, don't describe.** `Manager.py` and `protocol_census.py` contain no literal that becomes a module's status; the census joins four sources and reports their disagreements instead of picking a winner (`SRC/Manager.py` docstring, `Baremetal.Manager/protocol_census.py`).
- **PID 1 does PID 1's job.** The supervisor reaps orphans with `waitpid`, takes exit status only from there, and forwards signals to each agent's process group so `docker stop` is clean (`agent_supervision.py`).
- **`degraded` means what it says.** Only an agent that should be up and is not degrades the node; a periodic job between runs is not a fault (`agent_supervision.py`, status).
- **"I cannot tell" is not "there are none".** `/plugins` without a broker is a 503 (`agent_supervision.py`).
- **Speak the industry's vocabulary, without overclaiming.** The roster is also an IS-04 node with stable UUIDv5 ids, served but never registered, and with empty sender/receiver collections because the supervisor does not know transports (`Baremetal.Manager/nmos_node.py`).
- **The gate is the operator.** No CI runs `test_rust.py`; its header says so, and `build_container.py preflight`'s exit status is the gate for the image (`SRC/test_rust.py`, `SRC/build_container.py`).

Where the code departs from the Bare Metal golden rules is kept on the wiki's [Principles](Documentation/%F0%9F%8F%9BPhilosophy/PRINCIPLES.md) page. The two listed here before — no volume on `/var/lib/apkaudio` (rule 8) and a `heartbeat` roster entry with no binary — were fixed on 2026-10-30.

---

*© 2026 APK.audio — Written by Anthony P. Kuzub. MIT Licence.*

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 3/3 since 2026-10-30 12:51 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->

## Documentation

- [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) (Simplified Technical English, with screenshot)
- [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md)
- [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md)
- [Development ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)
