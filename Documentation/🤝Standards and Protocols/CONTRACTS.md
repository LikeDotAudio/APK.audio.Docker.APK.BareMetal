# NODE.BareMetal contracts

Paths are in this repository. The leaf rules of the bus mailbox are in [the bus binding page](../CONTRACTS.md) and `contracts/rust/src/baremetal_io.rs`.

## Ports (host network)

| Port | Service | Kept at |
|---|---|---|
| 8100 (loopback) | supervisor status, plugin gateway, IS-04 | `SRC/Baremetal.Manager/supervisor_config.py:112-113` |
| 8090 (loopback and `docker0`) | orchestrator `/api/frames` | `SRC/Core/ORCHESTRATOR.hunter.VISA/src/cli.rs:14`, `Docker/orchestrator.env` |
| 8240, 8235, 8238, 8236, 8237 | agent telemetry (`/status`, `/telemetry`) | `SRC/agents.json`. 8237 belongs to `mqtt-store`, which is disabled. The image does not build the 8238 program (`scpi-shadow`) |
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
| `APK.audio/System/Protocols/<module>/config`, `/status`, `/host` | yes | each crate `config.ini`. The orchestrator skips the 24 container modules, and sends `/host` only for a local broker or with `--public-telemetry` (`mqtt.rs:21-26,179,194`) |
| `APK.audio/System/Gui/Panels/<key>` | yes | generated panels, `ESP32-<node>` panels |
| `APK.audio/System/ContainerManager/docker/request` | no | `{id, reply, method, path[, body]}` to DockTor; the reply comes on `…/docker/reply/<client>` |
| `APK.audio/System/Protocols/visa/Device/<family>/<model>/<id>/{Write,Read}` | - | instrument worker commands and replies |

The Python node subscribes to `APK.audio/System/Protocols/#`, `Census/#`, `Discovery/#` and `Gui/Discovered/#` (`SRC/Baremetal.Manager/bus_watch.py:175,291-292`). The Rust orchestrator reads the ESP32 heartbeats under `APK.audio/System/BareMetal/ESP32/+/identity/heartbeat`.

## Environment variables

| Variable | Use | Kept at (`SRC/Baremetal.Manager/`) |
|---|---|---|
| `APK_BAREMETAL_MQTT_HOST`, `APK_BAREMETAL_MQTT_PORT` | broker address in compose, passed as `MQTT_HOST`, `MQTT_PORT` | `Docker/docker-compose.yml:112-113` |
| `APK_AGENT_<ID>`: `1`, `true`, `yes`, `on`, `enabled` are on; other values are off | agent switch | `supervisor_config.py:245` |
| `APK_NODE`, `APK_NODE_ROOT`, `APK_ROSTER`, `APK_STATE_DIRECTORY` | node name and paths | `supervisor_config.py:233`, `node_paths.py:51,265,283` |
| `APK_STATUS_BIND`, `APK_STATUS_PORT` | port 8100 | `supervisor_config.py:112-113` |
| `APK_FRAMES_BIND`, `APK_FRAMES_PORT` | port 8090 | `cli.rs` |
| `APK_PUBLIC_MQTT_HOST`, `APK_PUBLIC_MQTT_PORT` | public broker for one run | `cli.rs` |
| `APK_PANELS_INTO` | panel output folder | `cli.rs` |
| `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD`, `APK_LAUNCHER_MQTT_USERNAME`, `APK_LAUNCHER_MQTT_PASSWORD` | broker login | `instrument_worker.py:65-66`, compose |
| `APK_CENSUS_OBSERVE`, `APK_COMPROTOCOLS` | census. The census ledger is memory only, so `APK_MQTT_DB` does not move it | `census_ledger.py:112-116`, `census_layout.py` |
| `APK_HOST_INSTRUMENTS_DIR`, `APK_HOST_PLUGINS_DIR` | host folders for instrument containers | `instrument_launcher.py:213,232` |
| `APK_INSTRUMENT_ID`, `APK_INSTRUMENT_WRITE_TOPIC`, `APK_INSTRUMENT_READ_TOPIC` | container id and data topics of one instrument container | `instrument_worker.py:83-112`; set in `pod_containers.py:196-216` |
| `APK_INSTRUMENT_DEVICE_ID` | contract device id of the instrument, default empty; the launcher derives it | `instrument_worker.py:101`; set in `pod_containers.py:203` |
| `APK_INSTRUMENT_FAMILY`, `APK_INSTRUMENT_MODEL`, `APK_INSTRUMENT_MAKE` | family (default `Instrument`), model (default `Generic`), make | `instrument_worker.py:102-104`; set in `pod_containers.py:211-213` |
| `APK_INSTRUMENT_RESOURCE` | VISA resource or address of the instrument | `instrument_worker.py:105`; set in `pod_containers.py:214` |
| `APK_IMAGE_REV`, `APK_IMAGE_BUILT`, `APK_IMAGE`, `APK_CONTAINER` | build stamp, image names | `supervisor_config.py:149-150`, `container_image.py:59-60` |

## Command line

`Manager.py serve | agents [--json] | protocols [--json] | instruments [--json] | discover [--rescan] | config [--show CRATE] | interfaces [--stdout] [--out DIR] | where` (`SRC/Manager.py:411-458`).

`apkaudio-orchestrator` options include `--port`, `--bind`, `--mqtt-host`, `--mqtt-port`, `--no-build`, `--no-mqtt`, `--local-only`, `--public-host`, `--public-telemetry`, `--write-api-snapshot [--check]`, `--rebuild-consoles[-into DIR]` (`cli.rs`).

## File formats

`SRC/agents.json`: `agents[]` with `id`, `title`, `argv`, `working_directory`, `broker {kind: environment|argv|none, host, port}` (`host` and `port` are variable names or flag names, not values), `$comment`, `environment`, `enabled`, `restart: always|on-failure|never`, `every_seconds`, `telemetry {port}`, `why`.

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
| `System/Gui/Discovered/<category>` and `…/ConnectionMap` | publish on a change | yes | table rows | `discovered/publishing.rs:80`, `:95` |
| `System/Gui/Discovered/+/config` | subscribe and publish | yes | the table panels | `discovered/topics.rs:72` |
| `Gui/Hunters` | publish | yes | hunter rows; `[]` = nothing has reported | `discovered/publishing.rs:115` |
| `Gui/Controllable` | publish | yes | the devices that can be driven | `discovered/publishing.rs:133` |
| `System/Protocols/visa/Device/Rescan` | button topic; `POST /instruments/discover` publishes `1` | no | ask for a sweep | `discovered/panels.rs:44`, `SRC/Baremetal.Manager/status_routes.py:357` |
| `System/Protocols/visa/Device/Clear` | button topic; a retained or false value does not clear | no | clear the tables | `discovered/panels.rs:53` |
| `System/Protocols/visa/Scan/State` | subscribe | | a live message announces a rebuild | `discovered/topics.rs:31` |
| `System/Protocols/#`, `Discovery/+/+`, `System/BareMetal/ESP32/+/identity/heartbeat` | subscribe, QoS 0 | | the sources of the tables | `discovered/topics.rs:64-76` |
| `Gui/Link/<type>/<device>/exclude` | topic of the "do not link" toggle | | this device is out of the link page | `instruments/repeat.rs:67` |

## Other topics of the orchestrator and the Python node

| Topic | Direction | Retained | Content | Kept at |
|---|---|---|---|---|
| `System/Gui/Panels/<key>` (cleared) | publish empty | yes | remove the panel of a device that is gone | `instruments/orphans.rs:131` |
| `System/Agents/orchestrator` | publish each beat, with Last Will | yes | `AgentHeartbeat` | `beat.rs:100-127` |
| `SPOG/#` | subscribe (SPOG mixer writes to `…/params/<slug>`) | | the winner of each 140 ms window | `services/spog_bridge.rs:432`, `services/spog_bridge.json` |
| `Gui/DrumKit/{pad}/…` | publish | yes | the translated sampler value; map and scales in `spog_bridge.json` | `services/spog_bridge.rs:501` |
| `System/Census/<node>/summary`, `/module/<token>`, `/disagreements` | publish | yes | the protocol census | `SRC/Baremetal.Manager/protocol_plane.py:450-475` |
| `System/Census/<node>/flip` | publish | no | a verdict that changed: `module`, `from`, `to`, `because` | `SRC/Baremetal.Manager/protocol_plane.py:431` |
| `System/Protocols/<token>/outgoing/api_get` | publish (`POST /plugins/<token>/refresh`) | no | ask a plugin to describe itself | `SRC/Baremetal.Manager/status_routes.py:350` |
| `System/RustBackend` (`TOPIC_ROOT` + `/RustBackend`) | publish | no | launcher events `{servername, root, topic, event, details}` | `SRC/Baremetal.Manager/cargo_workspace.py:537-581` |

A device record is trusted for 300 s after it was last verified (`SRC/Baremetal.Manager/trust_decay.py:94`). A discovery hunter is fresh for 60 s (`:116`). A plugin shows `live` when its last `incoming/telemetry` tick is younger than 3 × `liveness.tick_s`, 45 s by default (`SRC/Baremetal.Manager/protocol_plane.py:61-164`).

## Test stages (library, no broker)

`SRC/Core/TEST.orchestrator.SUITE` takes a `GuiCommand {topic, payload}` by the end of the topic. `handle_gui_command` returns an optional JSON value (`1_Spectrum/mod.rs:74-97`). `execute_step` returns `{status, data}`. The library opens no broker connection.

| Stage prefix (under `APK.audio/System/Protocols/test-bench/Stage/`) | Command endings |
|---|---|
| `Spectrum` | `/TargetFrequency`, `/SpanMHz`, `/RBWkHz`, `/JumpCommand`, `/RunSequence` |
| `Waveform` | `/Scan/StartFreqMHz`, `/Scan/StopFreqMHz`, `/Scan/MasterEnable`, `/Oscillators/LinkAll` (`2_Waveform/mod.rs:64-85`) |
| `Audio` | `/Oscillator/StartFreq`, `/Oscillator/StopFreq`, `/Oscillator/TriggerSweep` (`3_Audio/mod.rs:62-78`) |

## More environment variables

| Variable | Use | Kept at (`SRC/`) |
|---|---|---|
| `APK_RUST_TARGET` | the cargo target of the launcher, default `auto` | `Baremetal.Manager/cargo_workspace.py:118` |
| `SERVER_NAME`, `TOPIC_ROOT` | launcher name (default host name) and topic root (default `APK.audio/System`) | `Baremetal.Manager/cargo_workspace.py:536-537` |
| `DOCKER_SOCKET` | Docker socket, default `/var/run/docker.sock` | `Baremetal.Manager/docker_engine.py:24` |
| `APK_TELEMETRY_PORT` | telemetry port of the SCPI shadow | `Core/SHADOW.instrument.SCPI/src/main.rs:46` |
| `XDG_CURRENT_DESKTOP`, `XDG_SESSION_TYPE` | read for the interfaces report | `Baremetal.Manager/interfaces_sections/here.py:120-121` |

## Other command lines

| Program | Arguments | Kept at (`SRC/Core/`) |
|---|---|---|
| `apkaudio-manager` | `where`, `agents [--json]`, `config [--show CRATE] [--json]`, `protocols [--json]`, `serve`, `preflight`, `telemetry [--interval 5]` | `MANAGER.process.BAREMETAL/src/main.rs:25`. `config` and `protocols` ignore `--json`; `serve` ignores `broker`, `telemetry`, `restart`, `every_seconds` (`main.rs:425-474`) |
| `apkaudio-scpi-shadow` | `--raw-port` (5025), `--hislip-port` (4880), `--telemetry-port`. The first two are accepted and not used: only the telemetry port opens | `SHADOW.instrument.SCPI/src/main.rs:25` |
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
| `APKAUDIO_REPO` | `SRC/Core/CORE.engine.RUST/DIAGNOSTICS/log_aligner/main.rs:60` | the program is not built (no `[[bin]]`) |

## Node Python, Docker and top-level programs

Paths in this part are relative to this repository. `BM/` is `SRC/Baremetal.Manager/`. "Bus root" is `APK.audio/System`.

### MQTT topics and payloads

| Topic / payload | Dir | Retain / QoS | Content | Kept at |
|---|---|---|---|---|
| `…/ContainerManager/docker/reply/baremetal-launcher-<node>-<pid>` | sub | QoS 1 | `{id,status,body}` | `BM/docktor_client.py:130-131,155-156` |
| `…/docker/request` field `body` | pub | no, QoS 1 | `{id,reply,method,path[,body]}` | `BM/docktor_client.py:86-91,193-194` |
| `Census/#`, `Discovery/#`, `Gui/Discovered/#` | sub | QoS 0 | census watch roots | `BM/bus_watch.py:175,291-292` |
| `Discovery/#`, `Protocols/+/Device/#` for `discover` | sub | | one-shot identity walk | `SRC/Manager.py:247-248` |
| `Protocols/visa/Device/Rescan` from `discover --rescan` | pub | QoS 1 | `1` | `SRC/Manager.py:253` |
| `Census/<node>/summary` as Last Will | will | yes, QoS 1 | `{schemaVersion,node,stale:true,note}` | `BM/protocol_plane.py:213-217`, `BM/bus_watch.py:251-255` |
| Census summary payload | pub | yes | `schemaVersion,at,node,stale,counts,kinds,disagreements,modules,broker,tree,dough` | `BM/protocol_plane.py:450-475` |
| Census module payload | pub | yes | `schemaVersion,at,node,module,kind,verdict,because,evidence,disagreements` | same |
| Census disagreements payload | pub | yes | `schemaVersion,at,node,count,entries` | same |
| Heartbeat fields; name `baremetal-<sanitised node>`; 10 s beat | pub | yes + will | `schemaVersion,agent,status,startedAt,lastBeat,host,pid,version` | `BM/supervisor_config.py:203-234` |
| Counters fields | pub | no, QoS 0 | `schemaVersion,agent,at,startedAt,intervalMs,counters{starts,restarts,failures}` | `BM/agent_supervision.py:255` |
| Presence document under `Discovery/{protocol}/{id}` and its link leaf `presence_topic` | sub | | `{lastOnline,lastOffline,lastDiscovered}`; online is decided by time | `BM/discovered.py:48,89-100` |
| Identity leaves | sub | | `make/manufacturer/vendor, model, deviceClass/device_class/device_type/host_type, name/device/service, serial, address/addresses/resource/hostname/host, notes` | `BM/discovered.py:51-59` |
| Device leaves | sub | | `connected` (`1`), `uuid, mac, ip, Write, Read` | `BM/protocol_plane.py:320-342` |
| VISA device object (one JSON per device, 8 segments; empty payload = offline) | sub | retained | `manufacturer,model,serial,asset_tag,uuid,hostname,mac,resource,raw_idn,connected,reachable,status,device_type,last_seen,last_online,online_since,presence_topic`. Only `resource` or `raw_idn` may create a record | `BM/visa_object.py:24-80`, `BM/trust_decay.py:42-56` |
| `Protocols/<token>/incoming/api` | sub | retained | plugin self-description; `loopback{bind,port}`, `liveness.tick_s` (default 15) | `BM/protocol_plane.py:61-164` |
| `Protocols/<token>/incoming/telemetry`, `/incoming/state` | sub | not retained / retained | `uptime_s,counters,state,reason`; a retained tick is ignored for liveness | `BM/protocol_plane.py:61-164`, `BM/trust_decay.py:268-275` |
| `outgoing/api_get` payload | pub | no | `1` | `BM/status_routes.py:350` |
| Instrument `Write` to SCPI, reply on `Read` | sub / pub | Write QoS 1; Read QoS 1, not retained | raw command string; `OK` or a stand-in `*IDN?` reply when no instrument is attached | `BM/instrument_worker.py:176-215` |

### HTTP routes and responses

| Contract | Detail | Kept at |
|---|---|---|
| `.json` suffix is stripped before every GET except `/x-nmos` | so `/plugins.json` also works | `BM/status_routes.py:302-309` |
| `GET /x-nmos`, `/x-nmos/node`, `…/v1.3/{self,devices,devices/<id>,sources,flows,senders,receivers}` | `sources`/`flows`/`senders`/`receivers` answer `[]`; 404 body `{code,error,debug}` | `BM/nmos_node.py:278-314` |
| CORS `*` on `/x-nmos` only | | `BM/status_routes.py:297-300` |
| Status codes | 200, 202, 400, 404, 501 (no census), 503 (no bus, refresh) | `BM/status_routes.py:150-156,326-396` |
| `/status` document | `node,status(online\|degraded\|starting\|stopping),build{image_rev,image_built},startedAt,broker{host,port,resolves,fault},roster,agents[],instruments` | `BM/supervisor.py:330-344` |
| `instruments` report | `count,running,dockerConnected,defaultImage,instrumentsDirectory,pluginsDirectory,instruments[]` | `BM/instrument_launcher.py:303-311` |
| Instrument record | status `discovered\|online\|offline\|unresponsive`; container_status `unlaunched\|running\|stopped\|error` | `BM/instrument_record.py:20-45` |
| Agent `serving` states | `unknown,running,serving,failed,stub`; periodic agent: exit 0 within `every_seconds`+300 s is serving | `BM/agent_serving.py`, `SRC/test/test_agent_supervision.py:86-298` |
| Plugin document added fields | `live`, `liveEvidence{reason,telemetryLastSeen,telemetryAgeS,telemetryCounters,telemetryState,telemetryReason,windowS,state,stateLastSeen,apiDeparted}`, `serving{state,port,checkedAt,reason,counters}` | `BM/protocol_plane.py:61-164`, `BM/agent_serving.py` |
| Agent loopback read by the supervisor | `GET 127.0.0.1:<port>/telemetry`, 0.5 s timeout; `counters.packets_received>0` means serving | `BM/agent_serving.py`, `SRC/test/test_agent_supervision.py:41-47` |
| IS-04 identifiers | UUIDv5 namespace from `apk.audio` (same as the NMOS bridge `ids.rs`); URNs `urn:x-apk.audio:device:agent`, `…:control:agent-supervisor/v1.0`, `…:service:supervisor/v1.0`; `apk.audio/*` tags; agent states `running,disabled,stopped,down,idle,finished` | `BM/nmos_node.py:67-97,106-124,188-247` |

### Ports

| Port | Use | Kept at |
|---|---|---|
| 1883 | broker (overlay and host) | `Docker/docker-compose.broker.yml` |
| 8130 | AES67 door through the relay | `Docker/docker-compose.yml:225,240` |
| 5025, 4880 | SCPI shadow raw socket and HiSLIP | `SRC/agents.json` (scpi-shadow) |
| 111, 80 | outbound liveness knock; never 5025 | `BM/trust_decay.py:68-73` |
| 319, 320, 4440, 4444, 4455, 5004, 5005, 5353, 8700-8708, 8751, 8752, 9875; 22-65000 table | read-only port-to-protocol tables of the report | `BM/interfaces_sections/audio.py:40-61`, `exchangers.py:31-52` |

### Environment variables

| Variable | Default / use | Kept at |
|---|---|---|
| `MQTT_HOST`, `MQTT_PORT` (read by the Python node) | `127.0.0.1`, 1883 | `BM/supervisor_config.py:59-60`, `SRC/Manager.py:418-420`, `BM/instrument_worker.py:114-115`, `BM/docktor_client.py:127-128`, `BM/protocol_census.py:185-186` |
| `APK_TELEMETRY_PORT` set by the supervisor for each agent | from `telemetry.port`, removed if none | `BM/supervisor.py:102-105` |
| `APK_STATE_DIRECTORY` passed to children | | `BM/supervisor.py:97` |
| `APK_ALLOW_PUBLIC_BROKERS` | off; second opt-in for public brokers | `BM/mqtt_broker_discovery.py:56-63` |
| `KOMAND_REPO_PATH` | `/app/Instruments` | `SRC/agents.json:79` |
| `APK_INSTRUMENT_IMAGE` | `apk-plugins:local` | `BM/pod_containers.py:34-36` |
| `APK_POD=POD:APK_THICK`, `APK_ROLE=instrument`, `APK_INSTRUMENT_SERIAL`, `APK_INSTRUMENTS_DIR=/instruments`, `APK_PLUGINS_DIR=/plugins`, `APK_INSTRUMENT_DIR/GUI_DIR/CAD_DIR/KOMAND_DIR` | set in instrument containers | `BM/pod_containers.py:193-229` |
| `APKAUDIO_UID`, `APKAUDIO_GID` | 1000 | `Docker/docker-compose.yml:82` |
| `APKAUDIO_LOG_DIR` | `/logs/Node-BareMetal` | `Docker/docker-compose.yml:162` |
| `APK_AES67_HTTP_PORT` | 8130 | `Docker/docker-compose.yml:225,240` |
| `APK_IMAGE_REV`, `APK_IMAGE_BUILT` as build args | `unstamped`, `unknown` | `Docker/docker-compose.yml:55-56`, `Docker/Dockerfile:432-435` |
| Image `ENV`: `APK_NODE_ROOT=/app/BareMetal`, `APK_ROSTER`, `APK_STATE_DIRECTORY=/var/lib/apkaudio`, `APK_MQTT_DB` | | `Docker/Dockerfile:412-417` |
| `CARGO_TARGET_DIR`, `SUDO_USER` | build and capability grant | `Docker/Dockerfile:31`, `BM/grant-net-caps.sh:57,121` |
| `APK_PARITY` | `check.sh` adds monorepo parity tests | `SRC/check.sh:12,23` |

### Config keys and file formats

| Contract | Detail | Kept at |
|---|---|---|
| Crate `config.ini` | keys `enabled`, `topic`; section named for the folder token, else the one section that declares `topic` | `BM/census_sources.py:66-141`, `SRC/test/check-census-publisher-topic.py` |
| Rust constants read from source | `MAX_MODULE_DEPTH`, `KIND_PREFIXES`, `STACK_PLANES` of `rules.rs` | `BM/census_layout.py:144-180` |
| Tree layout | stack planes `plugin`, `lib`; groups `PLUGINS, plugin, LIBRARY`; a crate = `config.ini` + `Cargo.toml` | `BM/node_paths.py:74-113,286-348` |
| `families.json` `{families:{name:folder}}`, else `INSTRUMENT.<Family>` | | `BM/node_paths.py:225-258` |
| `agents.json` extras | `$comment`; for `argv`/`environment` kinds, `broker.host/port` are flag names / env names; defaults `working_directory=/app`, `restart=always`, `enabled=true` | `BM/supervisor.py:41-57,86-96` |
| Census document (`protocols --json`, `/protocols.json`) | `schemaVersion 1` | `BM/protocol_census.py:156-173` |
| Census verdicts | `live, announced-only, absent, disabled, unknown` | `BM/census_verdicts.py:21-27` |
| Disagreement kinds | `section-names-another-module, folder-named-by-no-section, token-split, status-claims-more-than-it-can-show, status-claims-less-than-it-can-show, disabled-but-talking, tree-unreadable, on-the-bus-not-in-the-tree` | `BM/census_verdicts.py` |
| Interface frame files `<out>/<N_Tab>/<stem>.json` (10 tabs, `0_Here`…`9_Exchangers`) | `{<Name>:{type:"OcaBin",description,behavior,blocks:{…:{type:"OcaTable",topic,headers,data,snapshot_at,_row_state}}}}`; default out is `PODS/POD.THIN/OS/Interfaces/<hostname>/` | `BM/interfaces_report.py:178-263`, `BM/interfaces_sections/common.py:190-241`, `BM/node_paths.py:276-282` |
| Docker labels | `apk.audio.{pod,role,family,model,protocol,resource,ip,device_id,managed_by,instruments_mounted,plugins_mounted,api_url,api_spec,socket_ws}`; `com.docker.compose.*` blanked | `BM/pod_containers.py:231-250` |
| Container name | `apk-<type>-<model>-<id>`, at most 63 chars | `BM/pod_identity.py:83-115`, `BM/instrument_identity.py:384-394` |
| Container mounts and settings | `/instruments`, `/plugins`, `/instrument`, two `/APK:PODS/…` paths (all read-write); host network, `unless-stopped`, 6 MiB reservation | `BM/pod_containers.py:96-142` |
| Compose names | project `apk-audio`; image `node-baremetal:local`; containers `Node-BareMetal`, `Node-FramesRelay`, `Node-BareMetal-Broker`; volume `apkaudio-baremetal_broker-data`; healthcheck `GET 127.0.0.1:8100/status` | `Docker/docker-compose.yml`, `Docker/docker-compose.broker.yml:67-68` |

### DockTor calls (`BM/docktor_client.py`)

`GET /apk/health` (:210), `GET /containers/json?all=&filters=` (:218), `GET /containers/<n>/json` (:224), `GET /images/<img>/json` (:229), `POST /apk/instrument/<n>` (:255), `POST /containers/<n>/start` (:263), `POST /containers/<n>/stop?t=` (:267), `DELETE /containers/<n>?force=` (:271). Reply wait 8 s, back-off 20 s. The create body is limited to `CREATE_KEYS`. Label prefixes `com.docker.compose.` and `apk.audio.protected` are never sent (`SRC/test/check-docktor-client.py:98-127`).

### CLI arguments and exit codes

| Program | Arguments | Kept at |
|---|---|---|
| more `Manager.py` flags | `--host --port --observe`; `instruments --json`, `discover --json` | `SRC/Manager.py:417-438` |
| `interfaces_report.py` | `--out --node --stdout --ptp-seconds` | `BM/interfaces_report.py:212-223` |
| `build_container.py` | `preflight \| drift [--container] \| build [--no-cache] \| up [--broker --hardware] \| down`, `--dry-run`, `--force` | `SRC/build_container.py:96-150` |
| `test_rust.py` | `--verify --cargo --cargo-test --list --protocol --instrument --all` | `SRC/test_rust.py:116-123` |
| `crate_tests.py` | `--all --protocol --instrument --list --verify` | `BM/crate_tests.py:367-383` |
| `cargo_workspace.py` | `--build --run --test --mqtt --target --release --force-launch --servername --root --topic --broker --port` | `BM/cargo_workspace.py:847-865` |
| `protocol_census.py` | `--host --port --observe --summary` | `BM/protocol_census.py:184-188` |
| `grant-net-caps.sh` | `[--install]` | `BM/grant-net-caps.sh:129` |
| External binary used | `ptp-monitor --json --seconds N`; reads `clocks[],listening,counts,conflicts,elections` | `BM/interfaces_sections/clock.py:63-233` |

Exit codes: `Manager.py` agents 2 (no roster), config 1 (no config) / 2 (unknown crate), where 1, serve 2, interfaces 1 (`SRC/Manager.py:81,299,304,383,408`, `BM/agent_supervision.py:278`). `build_container.py` preflight 0/1; drift 0 agree / 1 drift / 2 unreachable (:55-76). `test_rust.py` 0/1. `cargo_workspace.py --mqtt` 1 if missing (:888). `grant-net-caps.sh` 1. Every `test/check-*.py` 0/1.

Timing contracts: restart back-off 1→60 s, stable after 60 s, stop grace 10 s, poll 5 s, census beat 10 s, record trust 300 s, 3 strikes, patrol 5 s, hunter fresh 60 s (`BM/trust_decay.py:72-117`).

### Exports that other code uses

| Export | User |
|---|---|
| `interfaces_report.py`, loaded **by path** (re-exports every section name) | `PODS/POD.THIN/WEB.OsApi/SRC/network_candidates.py:75,98-102` |
| `discovered.Discovered`, `presence_online` | `Manager.py discover`, serve path; documented twin of Rust `discovered.rs` |
| `mqtt_broker_discovery.{candidates,describe_posture,public_brokers_allowed,PUBLIC_MQTT_BROKERS,LOOPBACK_BROKER,ALLOW_PUBLIC_ENVIRONMENT}` | re-export of `apkaudio_contracts.broker_candidates` |
| `instrument_launcher` re-exports (`InstrumentPodManager, InstrumentRecord, device_id_for, usable_serial, document_is_fresh, VERIFIED_TTL_SECS, LIVENESS_*, HUNTER_*, …`), `agent_supervision` re-exports, `node_paths.{describe,crate_named,crate_directories}`, `cargo_workspace.clear_stale` | Manager and tests |
| Shared vectors | `contracts/vectors/identity.json` (`deviceId`), `LIB.BENCH/SRC/vectors/usable_serial.json` |

More standards: HiSLIP, HTTP, ALSA/procfs/sysfs (report), SAP RFC 2974 (SAP is listed).

## Orchestrator, more contracts

Paths in this part are relative to `SRC/Core/ORCHESTRATOR.hunter.VISA/`, unless they begin with `SRC/` or a repository name.

### Environment variables

| Name | Default / effect | File:line |
|---|---|---|
| `MQTT_HOST`, `MQTT_PORT` | broker (loopback, 1883) | `src/cli.rs:79,85` |
| `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD` | broker login of every orchestrator client | `src/bus_client.rs:32` |
| `APK_TELEMETRY_PORT` | moves port 8240; 0 turns it off | `agent.toml:24-25` |
| `APK_ESP32_MANIFESTS` | ESP32 panel manifests, default `/app/Data/DATA.ESP32`, checkout fallback | `src/instruments/esp32.rs:37,38,98,107` |
| `APK_STATE_DIRECTORY` | holds `presented-panels.json` | `src/instruments/present.rs:277,285` |
| `APK_VISA_NO_SCAN` | named for Plugin-VISA; not read here (`--no-scan` is ignored) | `src/cli.rs:151`, `src/main.rs:501` |

### CLI options and exit codes

| Item | Meaning | File:line |
|---|---|---|
| `--core-port` | default 8001 | `src/cli.rs:18` |
| `--public-port` | default 1883 (env `APK_PUBLIC_MQTT_PORT`) | `src/cli.rs:106` |
| `--release`, `--no-orchestrator`, `--no-rust`, `--no-scan`, `--open-browser` | accepted flags | `src/cli.rs:139,142,145,148,155` |
| `--panels-into DIR` |  | `src/cli.rs:189` |
| `--bind` | comma list of IPs and interface names (`docker0`); default 127.0.0.1 | `src/cli.rs:44-53` |
| exit 1 | stale API snapshot (`--write-api-snapshot --check`) or failed console rebuild | `src/main.rs:359,392` |
| exit 98 | API port held | `src/main.rs:576,632` |

### HTTP

| Contract | Detail | File:line |
|---|---|---|
| `GET /` | temporary redirect to `/index.html`; fallback serves `FrontEnd/` | `src/main.rs:514,524-526` |
| Static trees `/OS`, `/Softapps`, `/BareMetal` | `/BareMetal` serves the whole node source tree (`NODE.BareMetal/SRC` on a checkout) | `src/served_trees.rs:54-58,184` |
| Path alias | `/APK:OS…`, `/APK%3AOS…` (also Softapps, BareMetal) rewritten to the mounts | `src/served_trees.rs:75-89`, `src/main.rs:553-555` |
| Headers | `Cache-Control: no-cache` if unset; CORS any origin, GET and POST | `src/main.rs:507-509,540-543` |
| `/api/frames/tree?content=0\|false\|no` | node `{name,type,children,path,content}` | `src/api.rs:62,118` |
| `/api/frames/frame?path=` | `{path,content}`; 403 `{ok:false,error}`, 404, 500 | `src/api.rs:147-180` |
| `/api/frames/config?proto=` | alphanumeric only; `{ok,proto,path,config{section{key:value}}}`; 400, 404 | `src/api.rs:188-223` |
| `/api/frames/grabbag` | `{components:[{name,category,type,schema,path}],legends}` from `sample.json` | `src/api.rs:322-327,389-397,429-432` |
| Static fallbacks `FrontEnd/api/tree.json`, `grabbag` | generated files consumed by WEB.Frontend-Assets | `src/api.rs:445-468` |

### MQTT topics, payloads, clients

| Contract | Detail | File:line |
|---|---|---|
| `Protocols/<token>/config` payload | `{value:{section:{key:value}},path,source:"backend"}`, retained, QoS 1 | `src/mqtt.rs:185-192` |
| `/status` words | `online`, `stub`, `disabled` | `src/mqtt.rs:183-196,234-247` |
| `/host` | only when broker is local or `--public-telemetry` | `src/mqtt.rs:194`, `src/main.rs:481` |
| Modules skipped | 24 `CONTAINER_MODULES` publish their own config and status | `src/mqtt.rs:21-26,179` |
| Client ids, keep-alive | `apkaudio-orchestrator`, `-orchestrator-beat`, `-discovered-gui`, `-spog-bridge`; 30 s | `src/mqtt.rs:95`, `src/beat.rs:99`, `src/discovered/mirror/connect.rs:23`, `src/services/spog_bridge.rs:429`, `src/bus_client.rs:23` |
| Mirror limits | max packet 4 MiB; publishes QoS 1 retained | `src/discovered/mirror/connect.rs:29`, `src/discovered/send.rs:29-33` |
| `Protocols/<p>/Agent/<key>` (consumed) | `state` (listening/unavailable/partial/under_test), `detail`, `interface` | `src/discovered/ingest/mod.rs:72`, `src/discovered/pivots.rs:106-119` |
| Consumed leaf shapes: visa | `Device/{type}/{model}/Dev{n}` document, `.../{key}` leaves (Write, Read excluded) | `src/discovered/ingest/mod.rs:91,113-131` |
| midi, chromecast | `{Input\|Output}/Dev{n}/{key}`; `{category}/{friendly}/{key}` | `src/discovered/ingest/mod.rs:132-171` |
| appletv, nmos, printers, playstation | `{id}/{key}` | `src/discovered/ingest/mod.rs:172-200` |
| dante, ravenna, ptp, dnssd | `{name}/{key}`, `{dev}/Channel/{ch}/{key}`; `{host}/{stream}/{key}`; `{clock}-{port}-d{domain}/{key}`; `{type}/{instance}/{key}` | `src/discovered/ingest/mod.rs:201-296` |
| avb, sap, ping | one JSON document at `Device/{id}` | `src/discovered/ingest/documents.rs:87-139` |
| `Discovery/{protocol}/{deviceId}` payload | `{lastOnline,lastOffline,lastDiscovered}`, linked by a `presence_topic` leaf | `src/discovered/presence_status.rs:33,42,53-76` |
| ESP32 heartbeat payload | rows `[{node,key:"status",value}]`; empty = offline | `src/instruments/esp32.rs:61-77` |
| Live table rows | string maps with `_row_state` (online/offline/unknown), `_topic_prefix`; online window 15 min | `src/discovered/rows/mod.rs:25-38`, `src/discovered/rows/status.rs:25` |
| `Gui/Hunters` row | `{agent,state,interface,finding,_row_state}` | `src/discovered/pivots.rs:120-132` |
| `Gui/Controllable` row | `{device,console,family,address,status,last_seen,_row_state,_topic_prefix}` | `src/discovered/pivots.rs:191-209` |
| `ConnectionMap` row | `{subnet,family,device,address,port,status,last_seen,_row_state,_topic_prefix?}` | `src/discovered/pivots.rs:59-78` |
| `Gui/Panels/<key>` payload | `{key,folder,device{type,model,resource,write_topic,serial,part},placements[{at,frames[{path,content}]}],presenter}` | `src/instruments/present.rs:17-21,102-133` |
| Variants | `Discovered-…` keys with `source:"orchestrator"`; `ESP32-<node>` with `device{type,model,node,topic}` | `src/discovered/presented.rs:69-78`, `src/instruments/esp32.rs:133-153` |
| `Gui/Panels/+` subscribe | orphan census (quiet 3 s, at most 60 s) | `src/discovered/mirror/mod.rs:253-282`, `src/instruments/orphans.rs:122` |
| Device reply/control topics built into panels | `<base>/Reading/<name>`, `<base>/Control/<verb>`, `<base>/<field>` | `src/instruments/panel_template/bind_readout.rs:57-74`, `bind_control.rs:11-40`, `bind_state.rs:17-45` |
| `SPOG/.../params/ch<n>-<key>` payload | protobuf wrapper or JSON `{value,ts,full_id,seat,label}`; subscribed QoS 0 | `src/services/spog_bridge.rs:164-170,343,432` |
| DrumKit payload | `{"value": …}`, retained, QoS 1; keys `eq-hi/mid/lo`, channels 1-16 to pads 0-15, 0..1 to -18..+18 | `src/services/spog_bridge.rs:202,501`, `src/services/spog_bridge.json:19-32` |

### Config keys and file formats

| Contract | Detail | File:line |
|---|---|---|
| `config.ini [mqtt]` | `host`, `tcp_port`, `public_host`, `public_tcp_port`; public probe 2500 ms | `src/broker/select.rs:37-54`, `src/broker/choice.rs:15` |
| `config.ini [<token>]` | `topic`, `enabled` | `src/mqtt.rs:236-239,281-304` |
| Module discovery rules | prefixes, stack planes, max depth 5, pod groups. `rules.rs` is also parsed at run time by `Baremetal.Manager/protocol_census.py` | `src/broker/modules/rules.rs:7-11,22,28,44,48-53,63,75` |
| `agent.toml` | `[agent]` name/kind/title/status/summary, `[telemetry] port=8240` (127.0.0.1 `/status`, `/telemetry`) | `agent.toml:23-25`, `src/main.rs:401-402` |
| `Core/Database/bench.json` | `{schemaVersion,_comment,panels,devices[{resource,type,model,dev,host,network,serial,addressable}]}`; rewritten by the merge | `src/instruments/roster.rs:40,543-546,622,774-809` |
| `Core/Database/state.json` | `{_comment,devices[{resource,status:identified\|declared\|unknown,checked,resource_is_current,serial?,detail?}]}` | `src/instruments/roster.rs:59,267-306` |
| Placeholder serials | `""`, `0`, `00`, `000000`, `0000000000`, `none`, `n/a`, `unknown`, `null` | `src/instruments/roster.rs:328-330` |
| Probe script interface | `.apk.scripts/probe_bench_addresses.py --json` to `{instruments:[{resource,verdict}]}` | `src/instruments/roster.rs:100,114-155` |
| `/proc/net/route`, `/proc/sys/kernel/hostname` | read for `network` and `/host` | `src/instruments/roster.rs:403`, `src/mqtt.rs:264` |
| Generated-folder stamp `.generated-by-apkaudio` | `{type,model,resource,write_topic,serial}`; group `{group,members}`; decides pruning and offline rebuild | `src/instruments/stamps.rs:22,63-79`, `src/instruments/build.rs:115-121`, `src/instruments/groups.rs:125` |
| Frame tree names | `1_Instruments/left_100`, `7_Device_Consoles` | `src/instruments/trees.rs:26,41` |
| Discovered panel files | `FrontEnd/Gui_Frames/0_discovered/...`; none written on a checkout without `--panels-into` | `src/discovered/panels.rs:20,168-178,259`, `src/services/discovered_panels.rs:45-51` |
| `OcaTable` block | `{type,description,topic,headers,data,snapshot_at,Sort}` | `src/discovered/panel_docs.rs:119-145` |
| `.presented-panels.json` | JSON array of keys | `src/instruments/present.rs:50,296` |
| `discovered-families.json` (library override) | `default_family,default_group,prefixes[],families{}` | `src/discovered/families.rs:33-59,74` |
| Library `manifest.json`, `families.json` | tab/tree/groups/bim/device_doc; `{"families":{type:folder}}` | `src/instruments/library.rs:99-104,122`, `src/discovered/tabs.rs:25` |
| `<model>.api.json` | `{manufacturer,notes,endpoints{verb:{cmd:{command,subsystem,description,scpi,args}}}}` | `src/instruments/admin_pages.rs:79-117` |
| `<Model>.komand` | `set, do, rig, nab` | `src/instruments/panel_template/komand_names.rs:33-46` |
| Panel template markers | `komand_handler`, `komand_readout`, `komand_hydrate`, `komand_listen[_all]`, `komand_awaits`, `komand_domain`, `device_control`, `device_state`, `device_doc`, `link_veto`, `bank_names` | `src/instruments/panel_template/{prune.rs:81,bind_readout.rs:24-74,domains.rs:20,bind_control.rs:33,bind_state.rs:33-45,group_stamps.rs:18-39}` |
| `spog-bridge.json` (library override) | `{root,window_ms,strips,params{topic with {pad},scale{in,out}}}` | `src/services/spog_bridge.rs:62-91,116` |
| Instrument library root | first of `INSTRUMENTS` … `Instruments` | `src/main.rs:296-314` |
| Feature `monorepo-parity` | tests read another repository's `oaEq.js` | `Cargo.toml:66`, `src/services/spog_bridge_tests.rs:184-200` |

### Types and functions consumed across files or repositories

| Item | File:line |
|---|---|
| `devices_from_stamps(root) -> Vec<Device>` (`Device{dtype,model,resource,write_topic,serial}`) | `src/instruments/stamps.rs:47` |
| `is_truthy_trigger` delegates to `apkaudio_bench::trigger::is_truthy` | `src/main.rs:694-696` |
| `apkaudio_bench::dev_id::dev_id` defines `Dev<id>` in write topics | `src/instruments/roster.rs:669,708,767` |
| `apkaudio_contracts::spog_envelope::decode_value` | `src/services/spog_bridge.rs:343` |
| `agents.json` telemetry port must equal the manifest port | `src/main_tests.rs:148-155` |

### More external standards

VISA resource strings , RFC 3339 timestamps (`src/instruments/roster.rs:280`), SPOG protobuf envelope (`src/services/spog_bridge.rs:343`), IPv4 CIDR (`src/instruments/roster.rs:487-502`).

## The rest of `SRC/Core`

Paths in this part are relative to `SRC/Core/`. `RUST/` = `CORE.engine.RUST/`, `SQL/` = `DATABASE.schema.SQL/`, `SCPI/` = `SHADOW.instrument.SCPI/`, `MGR` = `MANAGER.process.BAREMETAL/src/main.rs`.

### wasm / FFI (pyo3 extension `oaRustCore`)

There is no wasm in this part. Live Python readers found: `csv_parser`, `html_scraper`, `pdf_parser`, `showfile_unpacker` (DATATYPE importers). 

| Contract | Detail | Kept at |
|---|---|---|
| module `oaRustCore` 2.0.0 (cdylib + rlib, maturin >=1,<2, dependency `numpy`) | built into the node image | `Cargo.toml:14-22`, `pyproject.toml:1-16`, `PODS/POD.THICK/NODE.BareMetal/Docker/Dockerfile:181,302` |
| six `sys.modules` aliases per submodule | `oaRustCore.<name>`, `oaRustCore.<Legacy>`, `oaRustCore.<legacy lower>`, and the same three bare | `RUST/lib.rs:166-179` |
| 41 submodule names (python / legacy) | the table | `RUST/lib.rs:183-223` |
| re-export `data_migration` (Rust) | = `apkaudio_data_migration` | `RUST/lib.rs:146` |
| `csv_parser.convert_csv_unknown(path) -> (headers, rows)` | headers `ZONE,GROUP,DEVICE,NAME,FREQ_MHZ,BAND`; OSError if no record | `RUST/PARSER/csv_parser.rs:26,46` |
| `csv_writer.dump_async(list[dict], path)` | headers from the first dict | `RUST/PARSER/csv_writer.rs:16` |
| `html_scraper.scrape_tables(html) -> list[list[dict]]` | first row = headers, else `col_N` | `RUST/PARSER/html_scraper.rs:17` |
| `pdf_parser.PDFEngine.extract_text(path)` | | `RUST/PARSER/pdf_parser.rs:25` |
| `showfile_unpacker.unpack_showfile(path) -> {member: text}` | ZIP input, `.json` members only | `RUST/PARSER/showfile_unpacker.rs:18` |
| `blueprint_parser.BlueprintParser` | empty class, `__all__` | `RUST/PARSER/blueprint_parser.rs:13-28` |
| `audio_mixer.AudioMixer` | get/set_master_volume, set_device_volume, set_app_volume, get_connected_software `{name,pid,driver,volume,is_active}`, get_available_devices/sources `{name,description,sample_rate,channels,volume,is_default}` | `RUST/AUDIO/audio_mixer/mod.rs:34-92` |
| `cmdp_math.CMDPMath` | calculate_rotated_point/position/angle/projection, calculate_fader_geometry(dict of 20 keys) | `RUST/AUDIO/cmdp_math.rs:25-131` |
| `geometry_math` | normalize_value, value_to_pixel, rotate_point, get_position, get_angle | `RUST/AUDIO/geometry_math.rs:13-60` |
| `metering_engine.BallisticsEngine(config)` | reads 13 attributes; `update(dt_ms) -> (value, peak, overload_fade, running, reached_min)` | `RUST/AUDIO/metering_engine.rs:53-198` |
| `needle_engine.NeedleEngine.calculate_geometry` | config keys; styles taper, knife-edge, baton, teardrop/spade, hollow-diamond, line | `RUST/AUDIO/needle_engine.rs:25-198` |
| `needle_geometry.NeedleGeometry` | get_bezel_points (17 shape names), calculate_shadow_geometry | `RUST/AUDIO/needle_geometry.rs:100-285` |
| `procedural_art.ProceduralArtEngine` | generate_screw (config `type,angle,damage,rust,finish,color`), calculate_circular_ticks | `RUST/AUDIO/procedural_art.rs:31-176` |
| `pattern_engine.PatternEngine` | generate_streaks, _hammered, _vignette, _scratches, _metal_fold, _screw; raw RGBA | `RUST/GRAPHICS/pattern_engine.rs:34-343` |
| `rotary_core.RotaryCore` | calculate_angle (styles panner, dial, standard), get_poly_points, get_gear_points | `RUST/AUDIO/rotary_core.rs:30-89` |
| `editor_state.EditorState` | initialize, get_state, update_state(path, json), reset | `RUST/GRAPHICS/editor_state.rs:30-87` |
| `translator_core` | SplinkerLock, SettleLock, WidgetRegistry (info needs `topic`), JSONDiffer (diff keys joined by `/`) | `RUST/DATA/translator_core.rs:19-216` |
| `trie.TopicTrie` | insert, exists, clear; `/`-split topics | `RUST/DATA/trie.rs:24-58` |
| `disk_flusher.DiskFlusher.flush_async(dict, path)` | atomic JSON write (temp file + rename) | `RUST/DATA/disk_flusher.rs:81-114` |
| `fast_scanner.FastScanner.scan_directory(root, suffix)` | | `RUST/DATA/fast_scanner.rs:24` |
| `async_sink.AsyncSink.write(path, content)` | append | `RUST/SYSTEM/async_sink.rs:50` |
| `clock_sync.SystemClock` | get_micros, get_nanos (Unix epoch) | `RUST/SYSTEM/clock_sync.rs:25-38` |
| `config_engine.ConfigValidator.validate_config` | keys `partition_id` (non-empty), `mqtt_port` 1024-65535 (default `MQTT_DEFAULT_PORT`), `mqtt_broker` (non-empty) | `RUST/SYSTEM/config_engine.rs:21-61` |
| `core_router.CoreRouter` | push/pop inbound/outbound, *_len | `RUST/SYSTEM/core_router.rs:42-68` |
| `fast_api.RestServer` | add_route, start(host, port); HTTP `GET /api/*path`, always a JSON error placeholder | `RUST/SYSTEM/fast_api.rs:39-80` |
| `logging_gate` | set_master_toggle, set_gate_state, is_debug_allowed; key `system:element` | `RUST/SYSTEM/logging_gate.rs:26-78` |
| `safety_core.validate_json(dict)` | | `RUST/SYSTEM/safety_core.rs:16` |
| `task_pool.TaskPool(n)` | spawn, par_map | `RUST/SYSTEM/task_pool.rs:23-54` |
| `debug_toggler.toggle_debug_flags_rs(root, bool)` | rewrites `*DEBUG = True/False` in `.py` | `RUST/DIAGNOSTICS/debug_toggler.rs:19-74` |
| `log_aligner.LogAligner.realign(dir, out)` | | `RUST/DIAGNOSTICS/log_aligner/mod.rs:29` |
| `log_processor.process_log_file(path, max_lines) -> html` | | `RUST/DIAGNOSTICS/log_processor.rs:17` |
| `manifest_gen.create_manifest(...)` | keys `origin_source,message_guid,timestamp,target_parameter,value,is_locked,is_settled,source,GUID,partition,full_id` + metadata (`LOCKED`, `SETTLED`) | `RUST/DIAGNOSTICS/manifest_gen.rs:16-81` |
| stub constant `STATUS="stub"` (9 modules) | hitbox_math:19, fast_directory:20, state_differ:19, time_series_database:19, image_scaler:19, layout_engine:19, css_parser:19, markdown_compiler:20, heartbeat_core:23 | `RUST/{AUDIO,DATA,GRAPHICS,PARSER,SYSTEM}/…` |
| importer logging shim | `matrix_log(surface, subsystem, function, message, level)`, `LOGGING_BACKEND` = `oaLogging`/`none` | `importer_logging.py:25-37` |
| importer status contract | `STATUS` in `live/stub/unavailable`, `status()`, equal `MARKER_HEADERS` | `TEST.runner.PYTHON/test_handler_status.py:68-94` |

### Database schema

| Contract | Detail | Kept at |
|---|---|---|
| table `bus_type` | type_guid, parent_guid, slug, name, depth, materialised_path (unique) | `SQL/schema/delta-capture.mariadb.sql:48` |
| table `bus_identity` | guid, type_guid, created_at | same `:65` |
| table `bus_session` | session_guid, listener, vendor, broker_host, broker_port, bus, started_at, heartbeat_at, ended_at, end_reason, schema_version (default 1) | same `:79` |
| table `bus_topic` | topic_guid, parent_guid, segment, path, path_hash (32 bytes, unique), depth, is_leaf, value_type_guid, first_seen_at, last_seen_at, delta_count | same `:120` |
| table `bus_delta` | delta_guid, session_guid, topic_guid, observed_at, prev_value, value, value_num, value_json, value_type_guid, value_hash, held_us, qos, retained, bus | same `:151` |
| views `bus_now`, `bus_coverage` | | same `:194`, `:207` |
| identity format | UUIDv7 minted by the listener, stored as 16 raw bytes (never UNIQUEIDENTIFIER) | same `:15-32`; `delta-capture.mssql.sql:19-30` |
| three mirrors | MariaDB, PostgreSQL, SQL Server: same tables, columns, views, index names | `SQL/test/check-mirror-parity.py:42-68,137-205` |
| applied file | MariaDB mirror ships as `/opt/apk/schema/10-delta-capture.mariadb.sql` | `PODS/POD.database/DATABASE.server.SQL/Docker/Dockerfile.node:37` |
| fixture type slugs | bus, session, topic, delta, value, number, text, json, boolean | `SQL/test/build-fixture.py:18-37` |

### Environment variables

| Variable | Use | Kept at |
|---|---|---|
| `APK_SQL_VENDOR` (default `mariadb`), `APK_SQL_HOST`, `APK_SQL_PORT`, `APK_SQL_DATABASE`, `APK_SQL_USER`, `APK_SQL_PASSWORD` | schema apply and connection test | `SQL/apply-schema.sh:25-34`, `SQL/test-connection.sh:30,35` |
| `SCAN_DB_*`, `APK_SQL_*` (in compose files) | marks a service as a database client | `SQL/test/check-schema-union.py:146` |
| `KEEP=1` | keep the verify containers | `SQL/test/verify-mirrors.sh:23` |
| `APK_WIRELESS_IMPORT_DIR` | override the importer package folder | `TEST.runner.PYTHON/test_handler_status.py:46` |
| `APK_NODE_ROOT`, `APK_ROSTER`, `APK_AGENT_<ID>` (Rust manager) | The Rust manager accepts `on`, `true`, `1`; any other value is off | `MGR:59,179,280,427-428` |

### Ports

| Port | Use | Kept at |
|---|---|---|
| 3306 / 5432 / 1433 | SQL default per vendor | `SQL/apply-schema.sh:32-34` |
| 33061 / 54321 / 14331 (loopback) | throwaway verify containers `apk-sqlverify-{maria,pg,mssql}` | `SQL/test/verify-mirrors.sh:28-30` |
| 5025, 4880 | SCPI shadow defaults. **No listener is opened** | `SCPI/src/main.rs:26,30` |

### CLI

| Program | Arguments | Kept at |
|---|---|---|
| `apply-schema.sh`, `test-connection.sh`, `verify-mirrors.sh` | none (environment only) | `SQL/` |
| `check-mirror-parity.py` | `[--list]`, exit 1 on drift | `SQL/test/check-mirror-parity.py:146` |
| `check-schema-union.py` | `[--list] [--self-test]`, exit 1 on a gap | `SQL/test/check-schema-union.py:750,777` |
| `build-fixture.py` | none; writes `fixture.{mariadb,postgres,mssql}.sql` | `SQL/test/build-fixture.py:98-101` |
| `test_orchestrator_daemon` | none; 11 pulses at 2 Hz, exit 0 | `TEST.orchestrator.SUITE/src/main.rs:19-39` |
| manager exit codes | 2 = no roster; 1 = unknown crate, preflight miss, no Dockerfile | `MGR:265,385,489,576` |
| `pcm_visualizer [target]`, `log_aligner --dir [--output]` | **not built** (no `[[bin]]`) | `RUST/AUDIO/audio_mixer/bin/pcm_visualizer.rs:11-18`, `RUST/DIAGNOSTICS/log_aligner/main.rs:32-42` |

### Bus topic suffixes / payloads (test stages)

| Contract | Detail | Kept at |
|---|---|---|
| Waveform endings | `/Scan/StartFreqMHz`, `/Scan/StopFreqMHz`, `/Scan/MasterEnable`, `/Oscillators/LinkAll` | `TEST.orchestrator.SUITE/2_Waveform/mod.rs:65,70,75,80` |
| Audio endings | `/Oscillator/StartFreq`, `/Oscillator/StopFreq`, `/Oscillator/TriggerSweep` | `…/3_Audio/mod.rs:63,68,73` |
| stage names | `Spectrum_Test`, `Waveform_Test`, `Audio_Test` | `…/src/lib.rs:72-74` |
| step statuses | `IDLE`, `CONSOLIDATED_SWEEPING`, `SWEEPING`, `LOG_SWEEPING` | `1_Spectrum:103,113`, `2_Waveform:92,109`, `3_Audio:85,99` |

### File formats

| Format | Detail | Kept at |
|---|---|---|
| `Database/bench.json` | `schemaVersion` 1, `devices[]` (45; `resource,type,model,dev,host,network,manufacturer,gpib`, optional `serial,addressable,listen_only,on_connect,slots,…`), `panels[]` (2; `id,name,location,type,ports[]{id,label,direction,type,wired_to}`) | `Database/bench.json:4,662`; read at `ORCHESTRATOR.hunter.VISA/src/instruments/roster.rs:40` |
| `DATABASE.storage.JSON/resistors.json` | `schemaVersion` 1, `resistors[]` (4). No reader found in Rust or Python under `SRC/` | `DATABASE.storage.JSON/resistors.json:1-66` |
| log line (processor) | `timestamp \| level \| system \| element \| module \| message…`; HTML classes `log-line`, `log-col`, `log-level-*`, `log-system-*` | `RUST/DIAGNOSTICS/log_processor.rs:31-66` |
| log line (aligner) | must start `<float> \|`; input `*.log`; other lines are dropped | `RUST/DIAGNOSTICS/log_aligner/mod.rs:37,40` |
| crate `config.ini` + `Cargo.toml` pairing, `[section] topic` | read by the Rust manager | `MGR:306-394` |
| `agent.toml` of `scpi-shadow` | `[agent]`, `[telemetry] port=8238`, `[config] reads=enabled,raw_scpi_port,hislip_port,mqtt_topic,cache_ttl_s` (no code reads these keys) | `SCPI/agent.toml:9-23` |
| Dockerfile `COPY` grammar | preflight reads `<node>/../Docker/Dockerfile` | `MGR:479-578` |
| HiSLIP header | 16 bytes: `HS`, type, control, u32 BE parameter, u64 BE length | `SCPI/src/hislip.rs:10-11,101-140` |
| `InstrumentTwin`, `ShadowDelta` (serde) | library types; not published | `SCPI/src/twin.rs:12-25,168-174` |
| Markdown link gate | skip, vendored and mirrored lists; absolute targets are dead | `DOCS.verifier.LINKS/src/main.rs:31-78` |

### Versioned dependencies and external standards / programs

| Item | Kept at |
|---|---|
| `[patch]` entries for the four `APK.softapp.DATATYPE.wireless.{IAS,SOUNDbase,SHUREwirelessWorkbench,CSV}` repositories (crates `apkaudio-wireless-{ias,soundbase,wwb,csv,kernel}`) | `Cargo.toml:103-111` |
| `pyo3` 0.21.2, `numpy` 0.21.0 | `Cargo.toml:42-43` |
| IVI-6.1 (HiSLIP), SCPI-1999 | `SCPI/src/hislip.rs:6`, `scpi.rs:6` |
| UUIDv7 (RFC 9562), ALSA/PipeWire via `wpctl`, `pw-record` | `SQL/schema/…`, `RUST/AUDIO/audio_mixer/linux_backend.rs:20,26` |
| `https://api.ipify.org` (outbound request) | `SQL/test-connection.sh:64` |

## Access limits

- No HTTP route on port 8100 or 8090 asks for authentication. Port 8100 has POST routes that start and stop agents and instruments.
- The bus is trusted input, and the clients here use no TLS.
- Keep these ports and the relay sockets away from untrusted users and networks.

## Audit coverage

Three helper agents read the files, one for each part; the author of this page merged their results and checked a sample of the line numbers against the source. A line number can be wrong by a line or two.

Read completely: `README.md`, `.gitignore`, `SRC/.gitignore`, `.gitmodules`, all of `Docker/`, `SRC/Manager.py`, `agents.json`, `build_container.py`, `check.sh`, `requirements.txt`, `test_rust.py`, all Python and shell files in `SRC/Baremetal.Manager/`, all files in `SRC/test/`, all tracked files of `ORCHESTRATOR.hunter.VISA` except `tree.json`, and the source, configuration, scripts and SQL of the rest of `SRC/Core`.

Not read completely: `tree.json`, `Database/bench.json` and `resistors.json` (shape only). Not read: `Cargo.lock`, the `contracts` link target, caches, and the other pages in `Documentation/`. `FIRMWARE/ESP32_Beskar2d2` has its own page. Nothing was built or run.
