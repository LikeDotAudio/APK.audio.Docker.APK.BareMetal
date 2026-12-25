# Architecture — NODE.BareMetal

How the terminal-node container works inside. How to run and watch it is the [terminal-node container manual](BareMetal-Terminal-Node-Container.md); the bus contracts are [CONTRACTS.md](../CONTRACTS.md).

## Entry points

| Entry | What starts it | What it is |
|---|---|---|
| `SRC/Manager.py serve` | the image's `ENTRYPOINT` (PID 1) | `agent_supervision.Supervisor`: reads `agents.json`, starts each enabled agent, reaps, restarts, serves `:8100`, publishes the node heartbeat |
| `SRC/Manager.py agents \| protocols \| instruments \| discover \| config \| interfaces \| where` | an operator | read-only reports (except `discover`, which launches instrument containers) |
| `apkaudio-orchestrator --no-build` | roster entry `orchestrator` | `SRC/Core/ORCHESTRATOR.hunter.VISA` — broker choice, config publishing, discovered-device panels, `/api/frames/*` on `APK_FRAMES_PORT` |
| `apkaudio-scpi-shadow` | roster entry `scpi-shadow` | `SRC/Core/SHADOW.instrument.SCPI` — not built by the image today |
| `apkaudio-komand` | roster entry `komand` | `POD.THICK/AUDIO.komand` — GUI intent to vendor SCPI |
| `mqtt_agent.py`, `mqtt_db_manager.py --listen` | roster entries `mqtt-exchange`, `mqtt-store` | from `POD.databus/DATABUS.agent.MQTT`, staged as `/app/BareMetal/Storage:MQTT`; bus to SQLite at `APK_MQTT_DB` |
| `Manager.py interfaces --out /var/lib/apkaudio/interfaces` | roster entry `interfaces-report`, every 3600 s | `interfaces_report.py` — one frame per physical I/O kind |
| `SRC/test_rust.py`, `SRC/build_container.py`, `SRC/test/check-*.py` | an operator | the pre-build gate, the image preflight, standalone probes |

## The Python side (`SRC/Baremetal.Manager/`, a directory on `sys.path`)

| Module | Role |
|---|---|
| `agent_supervision.py` | the supervisor and the `:8100` routes (`StatusRoutes`): `/status`, `/agents/<id>/{start,stop,restart}`, `/protocols`, `/plugins…`, `/x-nmos/node/v1.3/…`, `/instruments…` |
| `node_paths.py` | every path the node resolves: node root (`APK_NODE_ROOT` in the image), the pod and its `PLUGINS/` and `LIBRARY/` stacks (`module_stacks()`), the three Rust workspaces, instruments, the MQTT agent, the Python contracts (`contracts_on_path()`), roster, interface frames |
| `protocol_census.py`, `protocol_pages.py`, `census_ledger.py` | what each protocol module is doing — tree, config, bus and roster joined — rendered as pages and kept in the exchange |
| `bus_client.py` | the one paho client constructor (callback API + `apkaudio_contracts.broker_auth` credentials) and the bus roots, built from `apkaudio_contracts.families` |
| `bus_watch.py`, `mqtt_broker_discovery.py` | the standing bus subscription; the one broker candidate list |
| `nmos_node.py` | the roster as an IS-04 node |
| `instrument_launcher.py`, `instrument_worker.py`, `discovered.py`, `docktor_client.py` | one docker container per discovered instrument, asked of DockTor on the bus (`docktor_client.DockTorBusClient`; this node holds no Docker socket — Dockers golden rule 9); a running one whose image the tag (`apk-plugins:local`) has moved off is remade on the next 5 s reconcile once its device is verified — up-stack recreates compose services only |
| `crate_tests.py`, `cargo_workspace.py`, `container_image.py` | standalone crate modes and `--verify`; the cargo wrapper; the image contract `build_container.py` checks |
| `interfaces_report.py` | the hourly hardware report |

## The Rust side (`SRC/Core/`, its own workspace and `Cargo.lock`)

| Member | Crate | Role |
|---|---|---|
| `ORCHESTRATOR.hunter.VISA` | `apkaudio-orchestrator` | `broker/` (select, choice, module walk), `bus_client.rs` (the one rumqttc option builder: id, keep-alive, credentials), `mqtt.rs` (`publish_protocol_configs`), `discovered/`, `instruments/`, `services/` (bridges, discovered panels), `api.rs` + `served_trees.rs` (`/api/frames`; read only) |
| `CORE.engine.RUST` (root package) | `oaRustCore` 2.0.0 | the PyO3 cdylib/rlib of the node's own modules (audio math, parsers, the data-migration CSV door); the image builds it as a wheel with maturin and installs it for its `python3`, failing the build if it does not import. It links no protocol plugin since 0.2.0 |
| `MANAGER.process.BAREMETAL` | `apkaudio-manager` | a Rust re-implementation of parts of `Manager.py`; not what the image runs |
| `DOCS.verifier.LINKS` | `apkaudio-doclinks` | a documentation link checker |
| `SHADOW.instrument.SCPI` | `apkaudio-scpi-shadow` | SCPI and HiSLIP parser with an in-memory instrument twin |
| `TEST.orchestrator.SUITE` | `test_orchestrator` | Spectrum/Waveform/Audio test stages (Power retired, ROAD-3722) |

`DATABASE.schema.SQL`, `DATABASE.storage.JSON` (`resistors.json`), `Database/` (`bench.json`, the one curated bench roster `roster_path` reads and the merge writes back, and runtime `state.json`, gitignored) and `TEST.runner.PYTHON` sit in `Core/` and are not members. ### Dependencies on other repositories

Core links five crates from other repositories, each named by repository and version and patched back to the checkout by `SRC/Core/Cargo.toml`'s `[patch]` tables — the shape every plugin uses for the SDK, kept by design so a monorepo build never fetches (`.apk.scripts/plugin_standalone.py`):

| Crate | Declared as | Patched to | Used by |
|---|---|---|---|
| `apkaudio-contracts` | APK.plugin.SDK `sdk-v2.5` | `SRC/contracts/rust` | every member |
| `apk-plugin-runner` | APK.plugin.SDK `sdk-v2.5` | `DISCOVERY.Engine/SRC/RUNNER` | orchestrator (presence) |
| `apkaudio-bench` | APK.lib.BENCH `bench-v2.0.0` | `LIBRARY/LIB.BENCH/SRC` | orchestrator (panel builder) |
| `apkaudio-mqtt` | APK.plugin.protocol.MQTT `mqtt-v2.5.0` | `LIBRARY/LIB.MQTT/SRC` | orchestrator (`[mqtt]` section via `BrokerConfig::from_ini`, `is_local_host`) |
| `apkaudio-data-migration` | APK.softapp.DataMigration `a8eb7c2` | `POD.THIN/Softapps/MANAGEMENT_AND_UTILITIES/MANAGEMENT.DataMigration` | `oaRustCore` (CSV door) |

`Cargo.lock` records the patched paths, so a build with an unchanged lock never touches the network (`cargo metadata --offline --locked` resolves). Changing a tag/rev, or anything that makes cargo re-resolve, needs the network once to read the named commit — the same as for every plugin. The dependency on DataMigration runs one way: its manifest depends on nothing of this node's, so the cross-pod cycle the audit found is gone. No plugin crate is linked (the five `python`-feature crates and the AES70 dev-dependency left on 2026-10-30): the node talks to the plugins over the bus.

The default `cargo test` reads no other repository's files. The parity tests that hold WEB.Frontend-Assets' hunters/controllable frames, POD.THIN/OS's `Protocols.json` snapshot and AUDIO.Sampler's `oaEq.js` to this crate compile only with `--features monorepo-parity` (`APK_PARITY=1 SRC/check.sh`). The tests that walk the stacks' `config.ini` files are the orchestrator's own job (it publishes them) and stay on.

## Data flow

1. **Boot.** `Manager.py serve` → `Supervisor` loads `agents.json`, applies `APK_AGENT_<ID>` overrides, starts agents in their own sessions with the broker passed per entry (`environment` for Rust, flags for Python).
2. **Configs.** The image build staged every crate `config.ini` under `/app/APK:DOCKERS/APK:BareMetal/<stack>/`; the orchestrator walks them (`broker/modules/walk.rs`), picks the broker from `LIB.MQTT`'s (`broker/select.rs`), and publishes each retained at `APK.audio/System/Protocols/<module>/config`. The build fails if a DISCOVERY.Engine workspace member is missing from the image, if a member's `config.ini` was not staged, or if two crates flatten to one name — it names no expected count.
3. **Panels.** The orchestrator mirrors discovered devices, writes its panels (the Discovered tabs, the device consoles) into `/app/FrontEnd/Gui_Frames` — a scratch working copy in the container, no volume — and presents every one retained at `APK.audio/System/Gui/Panels/<key>` (`instruments/present.rs`; the Discovered tabs as `Discovered-<tab>` keys, `discovered/presented.rs`). The shell draws them from the bus. `/api/frames/{tree,frame,grabbag,config}` stays as a read-only view of the working copy; the gateway reaches it through `frames.sock`. ESP32 boards are presented too: every board whose `…/BareMetal/ESP32/<node>/identity/heartbeat` says `online` gets `Gui/Panels/ESP32-<node>`, built from the DATA.ESP32 `live` manifests staged at `/app/Data/DATA.ESP32` (`instruments/esp32.rs`).
   **Every device's panel names the box and carries two more pages** (`instruments/admin_pages.rs`, 2026-11-04): a header block first on every page (name, make · model, address), an **Info** page (make, model, family, what it is, VISA resource, serial, device and write topics, a live `*IDN?`, command counts) and a **System Admin** page (every argument-free `do`/`get` command THAT model's `api.json` declares in a system subsystem — Common/IEEE 488.2, SYST, STAT, CAL, MEM, LAN, KLOC, DIAG — as buttons by subsystem, with a last-reply readout). Make, description and commands come from `INSTRUMENT.<F>/<model>/<model>.api.json`; the pages go through the same `prepare()` as the family's own, so they bind to the device's topics like every other widget. There is no single-panel layout any more: the family's page is the first tab of three or more. A device's panel is also its **default GUI**: DATABASE.server.BIM matches it to the bench instance (`/api/bim/instances` → `panel`) so any editor can open it.
4. **Exchange.** `mqtt_agent.py` bridges the bus. Nothing system-related is stored (owner 2026-11-27): `mqtt-store` is **off** and the census ledger is memory only, so `mqtt_exchange.db` is no longer written; the state volume keeps only `interfaces/` and the presented-panels ledger.
5. **Status.** The supervisor publishes `AgentHeartbeat` retained at `APK.audio/System/Agents/baremetal-<node>` (with a Last Will) and `AgentCounters` at `APK.audio/System/Counters/baremetal-<node>`; `GET /plugins` reads each plugin's retained `incoming/api`.

## What the image bakes in, and why

The build context is the monorepo root because the `[patch]` paths and the config staging resolve at checkout depth (Dockerfile header). Each cross-repo `COPY` is there for one reason:

| COPY | Why | Status |
|---|---|---|
| `contracts`, `DISCOVERY.Engine/SRC`, `LIBRARY/LIB.BENCH/SRC`, `MANAGEMENT.DataMigration` + its four `DATATYPE.wireless.*` importer folders | the `[patch]` targets cargo builds | needed by cargo; DataMigration narrowed from the whole `POD.THIN/Softapps` tree (2026-10-30) |
| every other DISCOVERY.Engine member (`LIB.*` but SMPTE2138, which left the engine, `DATA.*`, 28 `PLUGIN.*` `SRC/` (PLUGIN.SNMP joined the engine 2026-10-30)) | the config staging: the orchestrator publishes each module's `config.ini` retained and answers `/api/config` from the staged copies; `.apk.scripts/check_baremetal_copies.py` holds the list to the engine's members | **kept by design** — the plugin image does not carry the files at their source shape, and a `COPY --from=apk-plugins:local` would make this build fail whenever the engine's had not run first |
| `AUDIO.komand`, `POD.databus/DATABUS.agent.MQTT` | roster agents of this image (`komand`, `mqtt-exchange`, `mqtt-store`) | **kept by design** — one image per terminal node (PRINCIPLES 1) |
| `INSTRUMENTS` | the panel template library and komand tree | **kept by design** — house rule: INSTRUMENTS is baked into the images that read it |
| `contracts/python/apkaudio_contracts` | `bus_client.py`'s credentials and topic roots | new 2026-10-30; the build imports it |

Removed on 2026-10-30: the whole `POD.THIN/Softapps` tree and the `PLUGIN.DESKTOP_MONITOR` / `PLUGIN.SPACENAVIGATOR` probe sources (off the roster, run by nothing). Removed on 2026-10-31: the `WEB.Frontend-Assets/…/Gui_Frames` seed (PLAN-3427.01, below).

### The shared `gui-frames` volume, retired (PLAN-3427.01)

The orchestrator wrote discovered-device panels into `/app/FrontEnd/Gui_Frames`, a volume seeded from WEB.Frontend-Assets that the web stack also read and `POST …/save` wrote: shared mutable state across repositories. The house rule is that a panel is presented retained at `Gui/Panels/<key>`, and that is now the only way a panel this node generates reaches a browser:

1. **Published.** After every build `instruments::present` publishes, only when changed, each device console *and* each Discovered tab folder (`discovered::presented`: key `Discovered-<path folded by sanitize_segment>`, placement `Discovered/<group>`, frames = the folder's own `.json` files), and empties the key of a folder that went. Topics come from the contract builder `topics::gui_panels`. The presented-panels ledger lives in `APK_STATE_DIRECTORY` (the `baremetal-state` volume) so a recreate still knows which keys are its own to clear.
2. **Read from the bus.** The OS's Discovered display names `"panels": "Discovered"`; `OS/Apps/Frames/bus-panels` grafts each document into the display's static tree (walked by the OS API from WEB.Frontend-Assets' image), and a bus frame of the same path replaces the image's copy.
3. **Removed.** `POST /api/frames/save` and its `APK_FRAMES_WRITE_TOKEN`, the `gui-frames` volume and its compose entry, and the `Gui_Frames` COPY. The image makes an empty, world-writable `/app/FrontEnd/Gui_Frames` for the working copy. `/api/frames/*` is read-only and still routed through `frames.sock` (tree, frame, grabbag, config). The orphaned volume needs `docker volume rm apkaudio-baremetal_gui-frames` by hand.

### The firmware

`FIRMWARE/ESP32_Beskar2d2/` is its own repository, mounted here as a submodule. It shares no build with the node. It publishes telemetry on the bus and takes control only over HTTP.

## Files

`Docker/` — `Dockerfile` (context: the monorepo root), `docker-compose.yml` (`Node-BareMetal`, `Node-FramesRelay`), overlays `docker-compose.broker.yml` and `docker-compose.hardware.yml`, `orchestrator.env`. `FIRMWARE/ESP32_Beskar2d2/` — one PlatformIO board (submodule), telemetry on the bus. `contracts` → the monorepo's `contracts/`.
