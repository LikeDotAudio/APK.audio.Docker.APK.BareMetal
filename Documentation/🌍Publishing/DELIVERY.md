# Delivery — NODE.BareMetal

## Build

The image `node-baremetal:local` is built locally from the monorepo root as context, by compose:

```sh
python3 PODS/POD.THICK/NODE.BareMetal/SRC/build_container.py preflight   # every COPY source resolves — no daemon
docker compose -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' up -d --build
# or, through DockTor's baked scripts:
PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh NODE.BareMetal
```

`Docker/Dockerfile` has two stages:

1. **build** (`rust:1.94-bookworm`, with `protobuf-compiler` for LIB.SMPTE2138): copies `NODE.BareMetal/SRC`, every DISCOVERY.Engine member's `SRC/` (for the config staging — kept by design, see ARCHITECTURE.md "What the image bakes in"), `DISCOVERY.Engine/SRC`, `INSTRUMENTS`, `contracts`, `MANAGEMENT.DataMigration` with its four `DATATYPE.wireless.*` importer folders, and `AUDIO.komand`; builds `apkaudio-orchestrator` (Core workspace) and `apkaudio-komand`, and the `oaRustCore` Python wheel with maturin (`python3-dev` + `maturin` installed for it); stages every crate `config.ini` under `/staged/APK:DOCKERS/APK:BareMetal/` and fails if a DISCOVERY.Engine workspace member is missing, a member's `config.ini` was not staged, or two crates flatten to one name.
2. **runtime** (`debian:bookworm-slim`): Python requirements, the `oaRustCore` 0.2.0 wheel installed system-wide (the build fails if `import oaRustCore` and its `csv_parser`, `config_engine`, `metering_engine` do not import), the two binaries, the staged configs, `Manager.py` and `Baremetal:Manager/`, `DATABUS.agent.MQTT` as `/app/BareMetal/Storage:MQTT`, `apkaudio_contracts` at `/app/BareMetal/contracts/python` (the build fails if `bus_client` cannot import it), `INSTRUMENTS` as `/app/Instruments`. `ENTRYPOINT ["python3", "/app/BareMetal/Manager.py", "serve"]`.

## Test (operator-run)

```sh
PODS/POD.THICK/NODE.BareMetal/SRC/check.sh            # every check below, in one command
APK_PARITY=1 PODS/POD.THICK/NODE.BareMetal/SRC/check.sh   # + the monorepo parity tests

cd PODS/POD.THICK/NODE.BareMetal/SRC
python3 test_rust.py --verify                 # structural gate: 33 protocol crates, 13 instrument types
python3 test_rust.py --cargo                  # cargo check on the Core, protocol and komand workspaces
for t in test/check-*.py; do python3 "$t"; done
python3 Manager.py where                      # every resolved path, OK or MISS
cd Core && cargo test -p apkaudio-orchestrator
```

Checked 2026-10-30 (after the audit work): `SRC/check.sh` — `--verify` exit 0, preflight OK, seven `check-*.py` pass, the oaRustCore name contract passes, `cargo test --workspace --offline` passes; `Manager.py where` all OK.

## Where it lands

| Where | What |
|---|---|
| every terminal machine on the bench | containers `Node-BareMetal` (host network; `:8100` supervisor on loopback, `APK_FRAMES_PORT` orchestrator on loopback + `docker0`) and `Node-FramesRelay` (`node:22-alpine`) in compose project `apk-audio` |
| volumes | `apkaudio-baremetal_baremetal-state` → `/var/lib/apkaudio`, `apkaudio-baremetal_gui-frames` → `/app/FrontEnd/Gui_Frames`, `apkaudio_frames-socket` (relay sockets), `apk-audio-logs` (external) |
| the web | not directly: `Portal-Gateway` (`POD.THIN/WEB.Traffic-Router`) routes `/api/frames/*` and `/plugins*` to the relay sockets |
| GitHub | `https://github.com/LikeDotAudio/APK.audio.Docker.APK.BareMetal.git`, a monorepo submodule; pushed by `.apk.scripts/deploy_all.py` |

Other images copy parts of this repository: `POD.manager/MANAGER.Docktor` takes `mqtt_broker_discovery.py`; `POD.protocols/PROTOCOL.discovery.NMOS` (`Dockerfile.facade`) copies `SRC/` to build against; `POD.databus/DATABUS.Broker.MQTT` copies the contracts into this repo's `SRC/contracts` path.

## Not automated

- No CI builds the image or runs any test (the gate is the operator — PRINCIPLES 12); `SRC/check.sh` is the one command. The monorepo's `.github/workflows/ci.yml` only deploys the static site.
- No registry: every machine builds `node-baremetal:local` itself.
- A compose change (such as the `baremetal-state` mount) reaches a running node only with `up -d` (a recreate); an image change needs `--build`.

## Delivered from the 2026-10-30 audit

- **No plugin compiled into the node; dependencies by version** — `oaRustCore` no longer links PLUGIN.AES70/MIDI/OSC/PTP/VISA with their `python` features (the six doors `aes70_ocp1`, `midi_engine`, `midi_mapper`, `osc_socket`, `ptp_clock`, `ptp_parser` are gone; no Python in the image imported them), the orchestrator dropped its unused `oaRustCore` and its PLUGIN.AES70 dev-dependency, and `apkaudio-contracts`, `apk-plugin-runner`, `apkaudio-bench` and `apkaudio-data-migration` are git deps by tag/rev `[patch]`ed to the checkout (`SRC/Core/Cargo.toml`, `ORCHESTRATOR:hunter:VISA/Cargo.toml`, `MANAGER:process:BAREMETAL/Cargo.toml`); `Cargo.lock` lost ~360 lines. `oaRustCore` bumped to 0.2.0. Verified: `cargo test --workspace --offline`, `docker build` (import gate `oaRustCore ok`). PLUGIN.MIDI's `Test/midi_tester.py` imported `midi_engine` — handoff filed.
- **Smaller build context** — the whole `POD.THIN/Softapps` COPY became `MANAGEMENT.DataMigration` plus the four `DATATYPE.wireless.*` folders its manifest names; the DESKTOP_MONITOR/SPACENAVIGATOR probe sources (off the roster) are no longer copied (and left `node_paths`/`container_image`). Kept by design, written in ARCHITECTURE.md "What the image bakes in": the monorepo-root context (the `[patch]` paths and the config staging resolve at checkout depth), every engine member's `SRC/` (the orchestrator publishes each `config.ini`; `.apk.scripts/check_baremetal_copies.py` holds the list; the plugin image does not carry the files at their source shape), AUDIO.komand and DATABUS.agent.MQTT (roster agents of this one image), INSTRUMENTS (house rule), Gui_Frames (until the volume is retired). Verified: `check_baremetal_copies.py` ok (47 sources, 38 members), `build_container.py preflight`, `docker build` (`staged 33 of 33`, `all 38 workspace members present`).
- **Cross-pod cycle with MANAGEMENT.DataMigration broken** — DataMigration's manifest depends on nothing of this node's; Core names it by repository and rev (`APK.softapp.DataMigration` `6d430db`) and the Dockerfile's stale two-leg comment was rewritten. Verified: `cargo check --workspace --offline`.
- **The default test build reads no neighbour's files** — the hunters/controllable frame, `Protocols.json` snapshot and `oaEq.js` parity tests compile only with `--features monorepo-parity`; the AES70 test that read `PLUGIN.AES70/SRC/src/bin/apk-aes70.rs` left (its node half is `every_published_topic_is_spelled_by_a_section_of_its_own_file`; the plugin half is handed to PLUGIN.AES70). Verified: `cargo test -p apkaudio-orchestrator` (default) and `--features monorepo-parity` (206 pass).
- **Python topic roots from `apkaudio_contracts`** — new `SRC/Baremetal:Manager/bus_client.py` builds `PROTOCOL_ROOT`, `DISCOVERY_ROOT`, `AGENTS_ROOT`, `COUNTERS_ROOT` from `apkaudio_contracts.families`, the plugin API leaves from `topics`; `bus_watch.py`, `agent_supervision.py`, `protocol_census.py` and `Manager.py` use it. The census and discovered-GUI roots are not grammar families yet and are spelled once from the contract's `ROOT` (handoff to contracts filed). The image now carries `apkaudio_contracts` (it did not, which is why the supervisor spelled topics itself). Verified: the `check-*.py` probes, `Manager.py where`, image gate `bus_client ok`.
- **One local check command** — `SRC/check.sh` runs `test_rust.py --verify`, `build_container.py preflight`, the `check-*.py` probes, the oaRustCore name contract and `cargo test --workspace --offline` (`APK_PARITY=1` adds the parity tests). No workflow added (the gate is the operator, PRINCIPLES 12).
- **One MQTT client adapter per language** — Rust `ORCHESTRATOR:hunter:VISA/src/bus_client.rs` (`options(id, host, port)`: keep-alive + `broker_auth` credentials) used by `mqtt.rs`, `beat.rs`, `services/spog_bridge.rs`, `discovered/mirror/connect.rs`; Python `bus_client.new_client()` (callback API + `broker_auth.apply`) used by `bus_watch.py`, `agent_supervision.py`, `protocol_census.py`, `Manager.py`. The Python clients authenticated nowhere before. `instrument_worker.py` (started by no container this image launches) was left as is. Verified: `cargo test`, `check-*.py`.
- **`POST /api/frames/save` needs a credential** — `api::write_refusal` requires `Authorization: Bearer $APK_FRAMES_WRITE_TOKEN`, compared in constant time; unset or empty is a lock (401), the gateway's own posture (WEB.Traffic-Router locks writes until its hash is set). Compose passes `APK_FRAMES_WRITE_TOKEN` through and writes no value. No in-tree page calls `/save`. The retirement of the shared `gui-frames` volume in favour of `Gui/Panels/<device>` is planned in ARCHITECTURE.md (roadmap card handed to the root). Verified: `api_write_auth_tests.rs` (3 tests).
- **Protocol testers out of `Documentation/`** — the five `Protocols/*/…_tester.py` were removed: each imported a `_proto_util` that no longer exists, so none ran; PLUGIN.MIDI's `SRC/Test/midi_tester.py` is the one live copy, and each protocol's tests are its plugin's.
- **Versions and deprecations written down** — `CONTRACTS.md` "Versions and deprecations": dependencies by tag, `oaRustCore` bumped per Python-surface change (0.2.0 now, recorded), a deprecation table. Publishing the first tag stays with the owner (IMPROVEMENTS #1).
- **Handoffs from the other batches** — (W03, LIB.MQTT #3) `broker/select.rs` reads `[mqtt]` with `apkaudio_mqtt::BrokerConfig::from_ini` and `mqtt.rs` `broker_is_local` calls `apkaudio_mqtt::is_local_host`; `apkaudio-mqtt` is a git dep on rev `307c19f` patched to `LIBRARY/LIB.MQTT/SRC` (that rev is not on GitHub until LIB.MQTT is pushed). (W03, LIB.SNMP #4 / LIB.SMPTE2138 #3) `publish_protocol_configs` publishes `/status disabled` for a module whose own section says `enabled = false` (`mqtt::module_status`, tested). (W03, LIB.BENCH #1) `instrument_launcher.usable_serial` uses `apkaudio_contracts.identity.is_placeholder_serial` (it had its own list that called `null`/`-` placeholders and missed `00`), held to LIB.BENCH's `vectors/usable_serial.json` by `test/check-usable-serial.py`. Verified: `cargo test -p apkaudio-orchestrator --offline --locked` (205 pass), the seven `check-*.py`.
- **BM-02 Every paho session authenticates** (from the SDK/contracts audit) — all six Python sites now build their client through `bus_client.new_client()` (`Manager.py`, `bus_watch.py`, `protocol_census.py`, `agent_supervision.py`, `cargo_workspace.py`), and `instrument_worker.py` uses it when it runs beside the node, else the same construction with `APK_MQTT_USERNAME`/`APK_MQTT_PASSWORD` by hand. `Docker/docker-compose.yml` passes both variables through to `Node-BareMetal` (and so to the Rust clients' `broker_auth::credentials()`); `Node-FramesRelay` deliberately gets none — it opens no MQTT session. Verified: `docker compose config -q`, `check.sh`.
- **BM-06 Topics from the contract builders** (from the SDK/contracts audit) — `contracts/python` is in the image and on the path (`node_paths.contracts_on_path`, build gate); the supervisor's "IT IS NOT IMPORTED HERE" constants now come from `topics`/`families`; `discovered.py`, `instrument_launcher.py` (VISA Write/Read) and `instrument_worker.py` (presence, Write/Read) build from `bus_client` (`visa_device_topic`, `discovery_topic`, roots from `families`); Rust `mqtt.rs::module_topic` and `discovered/panels.rs` use `apkaudio_contracts::topics::protocols`. Agents/Counters come from `families` (`agents`, `agentCounters`), so no new contracts builder was needed. Verified: `check.sh` (cargo 205 pass, seven probes).

