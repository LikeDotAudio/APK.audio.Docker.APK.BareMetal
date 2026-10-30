# Architecture — NODE.BareMetal

How the terminal-node container works inside. How to run and watch it is the [terminal-node container manual](BareMetal-Terminal-Node-Container.md); the bus contracts are [CONTRACTS.md](../CONTRACTS.md).

## Entry points

| Entry | What starts it | What it is |
|---|---|---|
| `SRC/Manager.py serve` | the image's `ENTRYPOINT` (PID 1) | `agent_supervision.Supervisor`: reads `agents.json`, starts each enabled agent, reaps, restarts, serves `:8100`, publishes the node heartbeat |
| `SRC/Manager.py agents \| protocols \| instruments \| discover \| config \| interfaces \| where` | an operator | read-only reports (except `discover`, which launches instrument containers) |
| `apkaudio-orchestrator --no-build` | roster entry `orchestrator` | `SRC/Core/ORCHESTRATOR:hunter:VISA` — broker choice, config publishing, discovered-device panels, `/api/frames/*` on `APK_FRAMES_PORT` |
| `apkaudio-komand` | roster entry `komand` | `POD.THICK/AUDIO.komand` — GUI intent to vendor SCPI |
| `mqtt_agent.py`, `mqtt_db_manager.py --listen` | roster entries `mqtt-exchange`, `mqtt-store` | from `POD.databus/DATABUS.agent.MQTT`, staged as `/app/BareMetal/Storage:MQTT`; bus to SQLite at `APK_MQTT_DB` |
| `Manager.py interfaces --out /var/lib/apkaudio/interfaces` | roster entry `interfaces-report`, every 3600 s | `interfaces_report.py` — one frame per physical I/O kind |
| `SRC/test_rust.py`, `SRC/build_container.py`, `SRC/test/check-*.py` | an operator | the pre-build gate, the image preflight, standalone probes |

## The Python side (`SRC/Baremetal:Manager/`, a directory on `sys.path`)

| Module | Role |
|---|---|
| `agent_supervision.py` | the supervisor and the `:8100` routes (`StatusRoutes`): `/status`, `/agents/<id>/{start,stop,restart}`, `/protocols`, `/plugins…`, `/x-nmos/node/v1.3/…`, `/instruments…` |
| `node_paths.py` | every path the node resolves: node root (`APK_NODE_ROOT` in the image), the pod and its `PLUGINS/` and `LIBRARY/` stacks (`module_stacks()`), the three Rust workspaces, instruments, the MQTT agent, probes, roster, interface frames |
| `protocol_census.py`, `protocol_pages.py`, `census_ledger.py` | what each protocol module is doing — tree, config, bus and roster joined — rendered as pages and kept in the exchange |
| `bus_watch.py`, `mqtt_broker_discovery.py` | the standing bus subscription; the one broker candidate list |
| `nmos_node.py` | the roster as an IS-04 node |
| `instrument_launcher.py`, `instrument_worker.py`, `discovered.py` | one docker container per discovered instrument (via `/var/run/docker.sock`); a running one whose image the tag (`apk-plugins:local`) has moved off is remade on the next 5 s reconcile once its device is verified — up-stack recreates compose services only |
| `crate_tests.py`, `cargo_workspace.py`, `container_image.py` | standalone crate modes and `--verify`; the cargo wrapper; the image contract `build_container.py` checks |
| `interfaces_report.py` | the hourly hardware report |

## The Rust side (`SRC/Core/`, its own workspace and `Cargo.lock`)

| Member | Crate | Role |
|---|---|---|
| `ORCHESTRATOR:hunter:VISA` | `apkaudio-orchestrator` | `broker/` (select, choice, module walk), `mqtt.rs` (`publish_protocol_configs`), `discovered/`, `instruments/`, `services/` (bridges, discovered panels, data migration), `api.rs` + `served_trees.rs` (`/api/frames`) |
| `CORE:engine:RUST` (root package) | `oaRustCore` | the PyO3 cdylib/rlib mounting the protocol libraries for Python (`aes70_ocp1`, `midi_engine`, `osc_socket`, `ptp_clock`, …; only modules some Python imports) and the data-migration importers; the image builds it as a wheel with maturin and installs it for its `python3`, failing the build if the protocol doors do not import |
| `MANAGER:process:BAREMETAL` | `apkaudio-manager` | a Rust re-implementation of parts of `Manager.py`; not what the image runs |
| `DOCS:verifier:LINKS` | `apkaudio-doclinks` | a documentation link checker |
| `TEST:orchestrator:SUITE` | `test_orchestrator` | Spectrum/Waveform/Audio/Power test binaries |

`DATABASE:schema:SQL`, `DATABASE:storage:JSON` (`resistors.json`), `Database/` (`bench.json`, the one curated bench roster `roster_path` reads and the merge writes back, and runtime `state.json`, gitignored) and `TEST:runner:PYTHON` sit in `Core/` and are not members. The protocol libraries and plugins are path dependencies from `POD.THICK/LIBRARY/` and `POD.THICK/PLUGINS/`, whose own workspace is `POD.THICK/DISCOVERY.Engine/SRC`.

## Data flow

1. **Boot.** `Manager.py serve` → `Supervisor` loads `agents.json`, applies `APK_AGENT_<ID>` overrides, starts agents in their own sessions with the broker passed per entry (`environment` for Rust, flags for Python).
2. **Configs.** The image build staged every crate `config.ini` under `/app/APK:DOCKERS/APK:BareMetal/<stack>/`; the orchestrator walks them (`broker/modules/walk.rs`), picks the broker from `LIB.MQTT`'s (`broker/select.rs`), and publishes each retained at `APK.audio/System/Protocols/<module>/config`. The build fails if a DISCOVERY.Engine workspace member is missing from the image, if a member's `config.ini` was not staged, or if two crates flatten to one name — it names no expected count.
3. **Panels.** The orchestrator mirrors discovered devices and writes panels into `/app/FrontEnd/Gui_Frames` (volume `apkaudio-baremetal_gui-frames`) and serves them at `/api/frames/*`; the gateway reaches that through `frames.sock`.
4. **Exchange.** `mqtt_agent.py` / `mqtt_db_manager.py` record the bus into `/var/lib/apkaudio/mqtt_exchange.db` on the `baremetal-state` volume.
5. **Status.** The supervisor publishes `AgentHeartbeat` retained at `APK.audio/System/Agents/baremetal-<node>` (with a Last Will) and `AgentCounters` at `APK.audio/System/Counters/baremetal-<node>`; `GET /plugins` reads each plugin's retained `incoming/api`.

## Files

`Docker/` — `Dockerfile` (context: the monorepo root), `docker-compose.yml` (`Node-BareMetal`, `Node-FramesRelay`), overlays `docker-compose.broker.yml` and `docker-compose.hardware.yml`, `orchestrator.env`. `FIRMWARE/ESP32_Beskar2d2/` — one PlatformIO board, not on the bus. `contracts` → the monorepo's `contracts/`.
