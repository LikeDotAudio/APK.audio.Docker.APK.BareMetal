# The BareMetal terminal-node container

`PODS/POD.THICK/NODE.BareMetal/` packages the node's own services and the supervisor that runs them into **one image, deployed to every terminal machine**. A reinstallation ships this and sets one variable — where the bus is. Nothing else about a terminal node is per-box.

Plugins are not in it. Since PLAN-3316.01 every plugin (PTP, MILAN, DANTE, the vendor hunters, DESKTOP_MONITOR, SPACENAVIGATOR, …) is its own container from `POD.THICK/DISCOVERY.Engine`, chosen by `COMPOSE_PROFILES`; listing one here as well would run two publishers on one tree.

---

## What is in it

The roster is `SRC/agents.json`, and it is **data**: adding an agent is an entry there, and `Baremetal:Manager/agent_supervision.py` learns nothing new to run it.

| Agent | What it is | On by default |
|---|---|---|
| `orchestrator` | `apkaudio-orchestrator --no-build` — the protocol hunters and the VISA path, the thing that finds the bench | yes |
| `komand` | `apkaudio-komand` — GUI intent to vendor SCPI, the definition plane | yes |
| `mqtt-exchange` | `mqtt_agent.py` — the bus-to-SQLite exchange | yes |
| `mqtt-store` | `mqtt_db_manager.py --listen` — the standing record | yes |
| `interfaces-report` | `Manager.py interfaces` — every physical I/O path this box has, every 3600 s | yes |
| `heartbeat` | `apkaudio-heartbeat` — the bench metronome | **no** (`APK_AGENT_HEARTBEAT=off` in compose; the binary is not in this image — it is `POD.THICK/CLOCK.Heartbeat`) |

The metronome is ONE clock for the bench — N nodes beating onto the same topics is N publishers a subscriber cannot tell apart — so it runs elsewhere.

`mqtt_agent.py` and `mqtt_db_manager.py` are copied in from `PODS/POD.databus/DATABUS.agent.MQTT` to `/app/BareMetal/Storage:MQTT`.

### Not in it, deliberately

- **The front end.** Only `Gui_Frames` is carried (from `POD.THIN/WEB.Frontend-Assets`), because the orchestrator *writes* its discovered-device panels into that tree; it is the `apkaudio-baremetal_gui-frames` volume.
- **A broker, in the base stack.** See below.

---

## The one decision a new node makes

```sh
# A terminal machine reporting to the house broker.
APK_BAREMETAL_MQTT_HOST=10.0.0.9 docker compose \
  -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' up -d --build
```

```sh
# A standalone bench that runs its own broker.
docker compose -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' \
               -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.broker.yml' up -d --build
```

The variable is the node's own (`APK_BAREMETAL_MQTT_HOST` / `_PORT`); compose routes it to `MQTT_HOST` / `MQTT_PORT` for the Rust agents and `APK_MQTT_HOST` / `APK_MQTT_PORT` beside them. It read a bare `MQTT_HOST` until 2026-09-05, which the bridge-networked NMOS stack also reads.

There is no discovery and no fallback in it. **The `--broker` flag is what makes a remote bus work**: the Python agents take a flag, and the flag outranks `mqtt_broker_discovery.py`'s candidate walk, which starts at the loopback and would find a local mosquitto first.

### Hardware on the node

```sh
docker compose -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' \
               -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.hardware.yml' up -d
```

Host networking gives the container the LAN. It does not give it `/dev` — device nodes are handed over one at a time, and a device named in compose that is not plugged in makes the container refuse to start. That is why the list is an overlay you edit per bench.

### Turning one agent off on one box

```sh
APK_AGENT_KOMAND=off docker compose ... up -d
```

`APK_AGENT_<ID>` — the roster id upper-cased with `-` as `_`. A node differs from its siblings by environment, not by a second `agents.json`.

---

## Why host networking, and what it costs

**Multicast does not cross a docker bridge.** mDNS/DNS-SD, SAP, PTP and AVDECC all go quiet — and quietly. A terminal machine's whole job is to see the LAN, so `network_mode: host` is the requirement rather than a tuning choice.

The cost is that `ports:` becomes meaningless and confinement moves to what each process binds:

- the orchestrator binds `APK_FRAMES_BIND` (loopback plus the `docker0` gateway) on `APK_FRAMES_PORT` 8090 — its HTTP surface includes `POST /api/frames/save`, which writes files with no authentication of its own;
- the supervisor's status server binds `127.0.0.1:8100` — it can stop this node's agents;
- the broker overlay mounts `POD.databus/DATABUS.Broker.MQTT/SRC/mosquitto.conf`, read-only.

**The gateway reaches the host's loopback services through sockets, not ports.** `Portal-Gateway` runs on a bridge, and a host firewall drops bridge-to-host connections. `Node-FramesRelay` (`node:22-alpine`, host network) keeps one socket per service in the shared `apkaudio_frames-socket` volume: `frames.sock` dials `127.0.0.1:8090` (the orchestrator), `node.sock` dials `127.0.0.1:8100` (the gateway routes only `/plugins*` to it), and `aes67.sock` dials `127.0.0.1:8130` (PLUGIN.AES67's page, at `/plugins/aes67/ui/`). The gateway's Caddyfile dials the sockets.

**The node holds no raw capability.** It used to grant `NET_RAW`, `NET_ADMIN` and `NET_BIND_SERVICE` because the orchestrator ran the AVB/Milan and PTP agents as threads; those are `PLUGIN.MILAN` and `PLUGIN.PTP` now, the only containers in the pod that add a capability back.

---

## Watching a node

```sh
curl -s http://127.0.0.1:8100/status | python3 -m json.tool
curl -s -X POST http://127.0.0.1:8100/agents/orchestrator/restart
docker logs -f Node-BareMetal
```

On the bus, the supervisor publishes its own `AgentHeartbeat` — retained at `APK.audio/System/Agents/baremetal-<node>`, with the Last Will the contract requires — and a non-retained `AgentCounters` sample at `APK.audio/System/Counters/baremetal-<node>` carrying `starts`, `restarts` and `failures`.

**`degraded` means an agent that should be up is not**, which is a different claim from "this process is fine". A periodic job absent between runs, a `never` agent that has done its work, and an `on-failure` agent that exited zero are all `online`.

The supervisor is PID 1 on purpose. It reaps the orphans a restarting agent leaves behind, takes every exit status from `waitpid`, and forwards `SIGTERM` to each agent's process *group*, which is what makes `docker stop` a clean stop.

---

## The same roster, as an AMWA IS-04 node

The node answers the same facts in the media industry's own vocabulary at `/x-nmos/node/v1.3/` (`Baremetal:Manager/nmos_node.py`):

```sh
curl -s http://127.0.0.1:8100/x-nmos/node/v1.3/self    | python3 -m json.tool
curl -s http://127.0.0.1:8100/x-nmos/node/v1.3/devices | python3 -m json.tool
```

The **Node** is the machine; each supervised agent is a **Device** under it, carrying its state, restart policy, counters and pid in `apk.audio/*` tags, and a `controls` entry pointing at `POST /agents/<id>/{start,stop,restart}`. Every id is UUIDv5 derived from the node name and the agent id, by the same derivation `PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/bridge/src/ids.rs` uses.

Three things it deliberately is not:

- **Nothing is registered.** The node is *served* at this address and never POSTs itself to a Registration API.
- **`sources`, `flows`, `senders` and `receivers` answer `[]`.** The supervisor's contract forbids it to know an agent's transports or topics. An empty collection is a different sentence from a missing one.
- **It is not advertised over mDNS.** The status server binds the loopback; a `_nmos-node._tcp` record pointing at `127.0.0.1` would invite nobody.

`SRC/test/check-nmos-node.py` holds all of it, with no socket and no registry.

---

## Known gaps

- **The exchange database is not on a volume.** `APK_MQTT_DB=/var/lib/apkaudio/mqtt_exchange.db` (Dockerfile) and the compose file's comment say it must outlive `--force-recreate`, and `apkaudio-baremetal_baremetal-state` is still declared, but no service mounts it since commit `43f6631`; a recreate starts the exchange empty.
- **The supervisor reports one heartbeat, not one per agent.** Per-agent state on the bus wants a target under `System/BareMetal/`, which is a contracts change. Until then the per-agent detail is `/status` and `docker logs`.
- **The build context is the repository root.** Every COPY spans several pods (`POD.THICK`, `POD.THIN/Softapps`, `POD.databus`, `contracts`), so it cannot be narrowed to one subtree; `python3 SRC/build_container.py preflight` lists each source.
