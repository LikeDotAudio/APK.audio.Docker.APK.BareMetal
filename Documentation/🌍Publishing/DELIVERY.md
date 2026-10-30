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

1. **build** (`rust:1.94-bookworm`, with `protobuf-compiler` for LIB.SMPTE2138): copies `NODE.BareMetal/SRC`, every `LIBRARY/LIB.*/SRC`, the `PLUGINS/PLUGIN.*/SRC` the Core workspace links, `DISCOVERY.Engine/SRC`, `INSTRUMENTS`, `contracts`, `POD.THIN/Softapps` and `AUDIO.komand`; builds `apkaudio-orchestrator` (Core workspace) and `apkaudio-komand`, and the `oaRustCore` Python wheel with maturin (`python3-dev` + `maturin` installed for it); stages every crate `config.ini` under `/staged/APK:DOCKERS/APK:BareMetal/` and fails if a DISCOVERY.Engine workspace member is missing, a member's `config.ini` was not staged, or two crates flatten to one name.
2. **runtime** (`debian:bookworm-slim`): Python requirements, the `oaRustCore` wheel installed system-wide (the build fails if `import oaRustCore` and its `aes70_ocp1`, `midi_engine`, `midi_mapper`, `osc_socket`, `ptp_clock`, `ptp_parser` doors do not import), the two binaries, the staged configs, `Manager.py` and `Baremetal:Manager/`, `DATABUS.agent.MQTT` as `/app/BareMetal/Storage:MQTT`, the DESKTOP_MONITOR and SPACENAVIGATOR probe sources, `INSTRUMENTS` as `/app/Instruments`. `ENTRYPOINT ["python3", "/app/BareMetal/Manager.py", "serve"]`.

## Test (operator-run)

```sh
cd PODS/POD.THICK/NODE.BareMetal/SRC
python3 test_rust.py --verify                 # structural gate: 33 protocol crates, 13 instrument types
python3 test_rust.py --cargo                  # cargo check on the Core, protocol and komand workspaces
for t in test/check-*.py; do python3 "$t"; done
python3 Manager.py where                      # every resolved path, OK or MISS
cd Core && cargo test -p apkaudio-orchestrator
```

Checked 2026-10-30: `--verify` exit 0, six `check-*.py` pass, `Manager.py where` all OK, `cargo check -p oaRustCore` finishes.

## Where it lands

| Where | What |
|---|---|
| every terminal machine on the bench | containers `Node-BareMetal` (host network; `:8100` supervisor on loopback, `APK_FRAMES_PORT` orchestrator on loopback + `docker0`) and `Node-FramesRelay` (`node:22-alpine`) in compose project `apk-audio` |
| volumes | `apkaudio-baremetal_baremetal-state` → `/var/lib/apkaudio`, `apkaudio-baremetal_gui-frames` → `/app/FrontEnd/Gui_Frames`, `apkaudio_frames-socket` (relay sockets), `apk-audio-logs` (external) |
| the web | not directly: `Portal-Gateway` (`POD.THIN/WEB.Traffic-Router`) routes `/api/frames/*` and `/plugins*` to the relay sockets |
| GitHub | `https://github.com/LikeDotAudio/APK.audio.Docker.APK.BareMetal.git`, a monorepo submodule; pushed by `.apk.scripts/deploy_all.py` |

Other images copy parts of this repository: `POD.manager/MANAGER.Docktor` takes `mqtt_broker_discovery.py`; `POD.protocols/PROTOCOL.discovery.NMOS` (`Dockerfile.facade`) copies `SRC/` to build against; `POD.databus/DATABUS.Broker.MQTT` copies the contracts into this repo's `SRC/contracts` path.

## Not automated

- No CI builds the image or runs any test; the monorepo's `.github/workflows/ci.yml` only deploys the static site.
- No registry: every machine builds `node-baremetal:local` itself.
- A compose change (such as the `baremetal-state` mount) reaches a running node only with `up -d` (a recreate); an image change needs `--build`.
