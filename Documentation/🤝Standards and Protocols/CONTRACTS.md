# NODE.BareMetal contracts

Paths are in this repository. The leaf rules of the bus mailbox are in [the bus binding page](../CONTRACTS.md) and `contracts/rust/src/baremetal_io.rs`.

## Ports (host network)

| Port | Service | Kept at |
|---|---|---|
| 8100 (loopback) | supervisor status, plugin gateway, IS-04 | `SRC/Baremetal.Manager/supervisor_config.py:112-113` |
| 8090 (loopback and `docker0`) | orchestrator `/api/frames` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/cli.rs:14`, `Docker/orchestrator.env` |
| 8240, 8235, 8238, 8236, 8237 | agent telemetry (`/status`, `/telemetry`) | `SRC/agents.json` |
| `frames.sock`, `node.sock`, `aes67.sock` | unix sockets of `Node-FramesRelay` | `Docker/docker-compose.yml`, `frames-relay` |

## HTTP routes on port 8100 (`SRC/Baremetal.Manager/status_routes.py`)

`GET /`, `/status`, `/agents`, `/api`; `POST /agents/<id>/{start,stop,restart}`; `GET /protocols[.json]`, `/protocols/<module>[.json]`; `GET /plugins`, `/plugins/<token>`, `/plugins/<token>/<section>`; `POST /plugins/<token>/refresh`; `GET /x-nmos/node/v1.3/…` (IS-04, served and not registered); `GET /instruments`, `/instruments/<id>`; `POST /instruments/<id>/{start,stop,restart}`, `/instruments/discover`. No route has authentication.

## HTTP routes on port 8090 (read only, `src/api.rs:39-47`)

`/api/frames/tree`, `/frame`, `/grabbag`, `/config`; `/api/health` (`src/main.rs:516`).

## Bus topics that the node publishes

| Topic | Retained | Content |
|---|---|---|
| `APK.audio/System/Agents/baremetal-<node>` | yes, with Last Will | `AgentHeartbeat` |
| `APK.audio/System/Counters/baremetal-<node>` | no | `AgentCounters` |
| `APK.audio/System/Protocols/<module>/config`, `/status`, `/host` | yes | each crate `config.ini` |
| `APK.audio/System/Gui/Panels/<key>` | yes | generated panels, `ESP32-<node>` panels |
| `APK.audio/System/ContainerManager/docker/request` | no | `{id, reply, method, path}` to DockTor |
| `APK.audio/System/Protocols/visa/Device/<family>/<model>/<id>/{Write,Read}` | - | instrument worker commands and replies |

It subscribes to `APK.audio/System/Protocols/#` for the census and plugin documents, and reads ESP32 heartbeats under `APK.audio/System/BareMetal/ESP32/+/identity/heartbeat`.

## Environment variables

| Variable | Use | Kept at (`SRC/Baremetal.Manager/`) |
|---|---|---|
| `APK_BAREMETAL_MQTT_HOST`, `APK_BAREMETAL_MQTT_PORT` | broker address in compose, passed as `MQTT_HOST`, `MQTT_PORT` | `Docker/docker-compose.yml:112-113` |
| `APK_AGENT_<ID>=on\|off` | agent switch | `supervisor_config.py:245` |
| `APK_NODE`, `APK_NODE_ROOT`, `APK_ROSTER`, `APK_STATE_DIRECTORY` | node name and paths | `supervisor_config.py:233`, `node_paths.py:51,265,283` |
| `APK_STATUS_BIND`, `APK_STATUS_PORT` | port 8100 | `supervisor_config.py:112-113` |
| `APK_FRAMES_BIND`, `APK_FRAMES_PORT` | port 8090 | `cli.rs` |
| `APK_PUBLIC_MQTT_HOST`, `APK_PUBLIC_MQTT_PORT` | public broker for one run | `cli.rs` |
| `APK_PANELS_INTO` | panel output folder | `cli.rs` |
| `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD`, `APK_LAUNCHER_MQTT_USERNAME`, `APK_LAUNCHER_MQTT_PASSWORD` | broker login | `instrument_worker.py:65-66`, compose |
| `APK_MQTT_DB`, `APK_CENSUS_OBSERVE`, `APK_COMPROTOCOLS` | census | `census_ledger.py:64`, `census_layout.py` |
| `APK_HOST_INSTRUMENTS_DIR`, `APK_HOST_PLUGINS_DIR` | host folders for instrument containers | `instrument_launcher.py:213,232` |
| `APK_INSTRUMENT_ID`, `APK_INSTRUMENT_WRITE_TOPIC`, `APK_INSTRUMENT_READ_TOPIC` | container id and data topics of one instrument container | `instrument_worker.py:83-112`; set in `pod_containers.py:196-216` |
| `APK_INSTRUMENT_DEVICE_ID` | contract device id of the instrument, default empty; the launcher derives it | `instrument_worker.py:101`; set in `pod_containers.py:203` |
| `APK_INSTRUMENT_FAMILY`, `APK_INSTRUMENT_MODEL`, `APK_INSTRUMENT_MAKE` | family (default `Instrument`), model (default `Generic`), make | `instrument_worker.py:102-104`; set in `pod_containers.py:211-213` |
| `APK_INSTRUMENT_RESOURCE` | VISA resource or address of the instrument | `instrument_worker.py:105`; set in `pod_containers.py:214` |
| `APK_IMAGE_REV`, `APK_IMAGE_BUILT`, `APK_IMAGE`, `APK_CONTAINER` | build stamp, image names | `supervisor_config.py:149-150`, `container_image.py:59-60` |

## Command line

`Manager.py serve | agents [--json] | protocols [--json] | instruments [--json] | discover [--rescan] | config [--show CRATE] | interfaces [--stdout] [--out DIR] | where` (`SRC/Manager.py:418-448`).

`apkaudio-orchestrator` options include `--port`, `--bind`, `--mqtt-host`, `--mqtt-port`, `--no-build`, `--no-mqtt`, `--local-only`, `--public-host`, `--public-telemetry`, `--write-api-snapshot [--check]`, `--rebuild-consoles[-into DIR]` (`cli.rs`).

## File formats

`SRC/agents.json`: `agents[]` with `id`, `title`, `argv`, `working_directory`, `broker {kind: environment|argv|none, host, port}`, `environment`, `enabled`, `restart: always|on-failure|never`, `every_seconds`, `telemetry {port}`, `why`.

## Volumes

`apkaudio-baremetal_baremetal-state` on `/var/lib/apkaudio`, `apkaudio_frames-socket`, `apk-audio-logs` (external).

## Versioned dependencies (`SRC/Core`)

`apkaudio-contracts` and `apk-plugin-runner` `sdk-v2.5`; `apkaudio-bench` `bench-v2.0.0`; `apkaudio-mqtt` `mqtt-v2.5.0`; `apkaudio-data-migration` commit `a8eb7c2`. The `[patch]` tables point each one at the checkout.

## External standards

MQTT, AMWA NMOS IS-04 v1.3 (read only), VISA / VXI-11, SCPI, IEEE 488.2, mDNS, AVDECC, SAP, PTP.

## Discovered mirror topics (orchestrator)

Paths in this section and the next are under `SRC/Core/ORCHESTRATOR.hunter.VISA/src/`, unless they begin with `SRC/`.

| Topic (under `APK.audio/`) | Direction | Retained | Content | Kept at |
|---|---|---|---|---|
| `System/Gui/Discovered/<category>` and `…/ConnectionMap` | publish on a change | yes | table rows | `discovered/publishing.rs:82`, `:92` |
| `System/Gui/Discovered/+/config` | subscribe and publish | yes | the table panels | `discovered/topics.rs:40` |
| `Gui/Hunters` | publish | yes | hunter rows; `[]` = nothing has reported | `discovered/publishing.rs:115` |
| `Gui/Controllable` | publish | yes | the devices that can be driven | `discovered/publishing.rs:130` |
| `System/Protocols/visa/Device/Rescan` | button topic; `POST /instruments/discover` publishes `1` | no | ask for a sweep | `discovered/panels.rs:44`, `SRC/Baremetal.Manager/status_routes.py:356` |
| `System/Protocols/visa/Device/Clear` | button topic; a retained or false value does not clear | no | clear the tables | `discovered/panels.rs:57` |
| `System/Protocols/visa/Scan/State` | subscribe | | a live message announces a rebuild | `discovered/topics.rs:31` |
| `System/Protocols/#`, `Discovery/+/+`, `System/BareMetal/ESP32/+/identity/heartbeat` | subscribe, QoS 0 | | the sources of the tables | `discovered/topics.rs:38` |
| `Gui/Link/<type>/<device>/exclude` | topic of the "do not link" toggle | | this device is out of the link page | `instruments/repeat.rs:67` |

## Other topics of the orchestrator and the Python node

| Topic | Direction | Retained | Content | Kept at |
|---|---|---|---|---|
| `System/Gui/Panels/<key>` (cleared) | publish empty | yes | remove the panel of a device that is gone | `instruments/orphans.rs:131` |
| `System/Agents/orchestrator` | publish each beat, with Last Will | yes | `AgentHeartbeat` | `beat.rs:100-127` |
| `SPOG/#` | subscribe (SPOG mixer writes to `…/params/<slug>`) | | the winner of each 140 ms window | `services/spog_bridge.rs:426`, `services/spog_bridge.json` |
| `Gui/DrumKit/{pad}/…` | publish | yes | the translated sampler value; map and scales in `spog_bridge.json` | `services/spog_bridge.rs:501` |
| `System/Census/<node>/summary`, `/module/<token>`, `/disagreements` | publish | yes | the protocol census | `SRC/Baremetal.Manager/protocol_plane.py:450-475` |
| `System/Census/<node>/flip` | publish | no | a verdict that changed: `module`, `from`, `to`, `because` | `SRC/Baremetal.Manager/protocol_plane.py:431` |
| `System/Protocols/<token>/outgoing/api_get` | publish (`POST /plugins/<token>/refresh`) | no | ask a plugin to describe itself | `SRC/Baremetal.Manager/status_routes.py:350` |
| `System/RustBackend` (`TOPIC_ROOT` + `/RustBackend`) | publish | no | launcher events `{servername, root, topic, event, details}` | `SRC/Baremetal.Manager/cargo_workspace.py:537-581` |

A device record is trusted for 300 s after it was last verified. A plugin is alive only while its `incoming/telemetry` arrives live (`SRC/Baremetal.Manager/trust_decay.py:94`, `:268`).

## Test stages (library, no broker)

`SRC/Core/TEST.orchestrator.SUITE` answers a `GuiCommand {topic, payload}` by the end of the topic and returns `{status, data}`. It opens no broker connection.

| Stage prefix (under `APK.audio/System/Protocols/test-bench/Stage/`) | Command endings |
|---|---|
| `Spectrum` | `/TargetFrequency`, `/SpanMHz`, `/RBWkHz`, `/JumpCommand`, `/RunSequence` |
| `Waveform`, `Audio` | see `2_Waveform/mod.rs:50`, `3_Audio/mod.rs:50` |

## More environment variables

| Variable | Use | Kept at (`SRC/`) |
|---|---|---|
| `APK_RUST_TARGET` | the cargo target of the launcher, default `auto` | `Baremetal.Manager/cargo_workspace.py:118` |
| `SERVER_NAME`, `TOPIC_ROOT` | launcher name (default host name) and topic root (default `APK.audio/System`) | `Baremetal.Manager/cargo_workspace.py:536-537` |
| `DOCKER_SOCKET` | Docker socket, default `/var/run/docker.sock` | `Baremetal.Manager/docker_engine.py:24` |
| `APKAUDIO_REPO` | default output folder of the log aligner | `Core/CORE.engine.RUST/DIAGNOSTICS/log_aligner/main.rs:60` |
| `APK_TELEMETRY_PORT` | telemetry port of the SCPI shadow | `Core/SHADOW.instrument.SCPI/src/main.rs:46` |
| `XDG_CURRENT_DESKTOP`, `XDG_SESSION_TYPE` | read for the interfaces report | `Baremetal.Manager/interfaces_sections/here.py:120-121` |

## Other command lines

| Program | Arguments | Kept at (`SRC/Core/`) |
|---|---|---|
| `apkaudio-manager` | `where`, `agents [--json]`, `config [--show CRATE] [--json]`, `protocols [--json]`, `serve`, `preflight`, `telemetry [--interval 5]` | `MANAGER.process.BAREMETAL/src/main.rs:23` |
| `apkaudio-scpi-shadow` | `--raw-port` (5025), `--hislip-port` (4880), `--telemetry-port` | `SHADOW.instrument.SCPI/src/main.rs:25` |
| `apkaudio-doclinks [root]` | report dead Markdown links; exit 1 on a dead link, exit 2 when the root is missing | `DOCS.verifier.LINKS/src/main.rs:264` |

## Names in the source that are not contracts

The source holds these names. Each one is not a contract, for the reason given.

| Name | File and line | Why |
|---|---|---|
| `APK.audio/Gui/Display/Interfaces` | `SRC/Baremetal.Manager/interfaces_report.py:16` | comment only: the module docstring says that nothing publishes or subscribes this topic |
| `APK.audio/System/Protocols/visa/Device/DMM/Dev4` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/controllable_tests.rs:76` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/ember/Device/N1` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/controllable_tests.rs:81` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/avb/Device/00_0A_92_FF_FE_01_56_A3` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/documents_tests.rs:15` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/sap/Device/44_44_44_173` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/documents_tests.rs:30` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/documents_tests.rs:52` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/serial` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/ingest_tests.rs:12` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/playstation/Device/B41F4D477C99/power` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/ingest_tests.rs:46` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/playstation/Device/B41F4D477C99/remote_play` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/ingest_tests.rs:47` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/playstation/Device/B41F4D477C99` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/ingest/ingest_tests.rs:59` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/Spectrum/N9340B/Dev0` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/panels_tests.rs:72` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/ptp/Agent/udp_blocked` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/panels_tests.rs:117` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/ptp/Agent/udp_blocked` |
| `APK.audio/System/Protocols/dante/Device/Metro16` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/presence_status_tests.rs:10` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/Discovery/dante/dante` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/presence_status_tests.rs:12` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/dante/dante:Metro16` |
| `APK.audio/System/Protocols/ravenna/Device/node1/presence_topic` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/presence_status_tests.rs:79` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/Discovery/ravenna/ravenna` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/presence_status_tests.rs:80` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/ravenna/ravenna:node1` |
| `APK.audio/System/Protocols/appletv/Device/Living_Room` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/rows/collapse_tests.rs:63` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/appletv/Device/Living-Room_local` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/rows/collapse_tests.rs:73` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Scan/Log` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/discovered/topics_tests.rs:38` | test value: a topic that the unit test expects not to announce a rebuild |
| `APK.audio/System/Protocols/visa/Device/Generator/33210A/DevMY48000299` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/admin_pages_tests.rs:69` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/collected_tests.rs:25` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/Load/6060B/Dev722` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/collected_tests.rs:67` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/BareMetal/ESP32/A0B1C2D3E4F5` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/esp32_tests.rs:52` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/ESP32/{node}` |
| `APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Mute` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/panel_template/bind_control_tests.rs:36` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/friendly_name` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/panel_template/bind_control_tests.rs:42` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/panel_template/bind_state_tests.rs:23` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/Power` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/instruments/repeat_tests.rs:18` | test value: a `Write` topic template with `{model}` and `{devn}` placeholders |
| `APK.audio/System/Protocols/aes70` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/mqtt.rs:396` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<token> (a plugin root)` |
| `APK.audio/System/Protocols/ptp` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/mqtt.rs:403` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<token> (a plugin root)` |
| `APK.audio/System/Protocols/lib_snmp` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/mqtt.rs:470` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<token> (a plugin root)` |
| `APK.audio/Gui/DrumKit/0/eq/hiGain` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/services/spog_bridge_tests.rs:123` | test value in unit test code: instance of pattern `APK.audio/Gui/DrumKit/{pad}/…` |
| `APK.audio/Gui/DrumKit/2/eq/loGain` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/services/spog_bridge_tests.rs:124` | test value in unit test code: instance of pattern `APK.audio/Gui/DrumKit/{pad}/…` |
| `APK.audio/Gui/DrumKit/15/eq/midGain` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/services/spog_bridge_tests.rs:125` | test value in unit test code: instance of pattern `APK.audio/Gui/DrumKit/{pad}/…` |
| `APK.audio/Gui/DrumKit/24/eq/hiGain` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/services/spog_bridge_tests.rs:160` | test value in unit test code: instance of pattern `APK.audio/Gui/DrumKit/{pad}/…` |
| `APK.audio/System/Protocols/test-bench/Stage/Nowhere/Thing` | `SRC/Core/TEST.orchestrator.SUITE/src/lib.rs:175` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/test-bench/Stage/…` |
