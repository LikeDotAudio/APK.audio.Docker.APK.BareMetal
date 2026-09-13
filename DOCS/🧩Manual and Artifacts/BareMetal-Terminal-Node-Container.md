# The BareMetal terminal-node container

`APK:DOCKERS/APK:BareMetal/` packages every bare-metal agent and the supervisor that
runs them into **one image, deployed to every terminal machine**. A
reinstallation ships this and sets one variable — where the bus is. Nothing else
about a terminal node is per-box.

Before this existed, bringing a bench up meant a host launcher, `APK.audio
CORE.py` (a cargo build, a host mosquitto, komand and the orchestrator), plus
starting four Python agents by hand, on a machine that had to carry a Rust
toolchain, a checkout and the right Python packages. That is a build host, not a
terminal machine. The launcher has since been deleted along with the folder it
sat in; this image is the whole of the answer.

---

## What is in it

| Agent | What it is | On by default |
|---|---|---|
| `orchestrator` | The protocol hunters and the VISA path — the thing that finds the bench | yes |
| `komand` | GUI intent to vendor SCPI, the definition plane | yes |
| `mqtt-exchange` | The bus-to-SQLite exchange (`mqtt_agent.py`) | yes |
| `desktop-monitor` | Host telemetry — CPU, RAM, disks, network, temperatures | yes |
| `interfaces-report` | Every physical I/O path this box has, hourly | yes |
| `heartbeat` | The bench metronome | **no** |
| `spacenavigator` | The 3Dconnexion puck on the bus | **no** |

The two that are off have a reason, and the reason is the same shape both times:
they are wrong to run on *every* node. The metronome is ONE clock for the bench
— N nodes beating phase-locked onto the same topics is N publishers a subscriber
cannot tell apart — so it is turned on for exactly one machine, or left to the
central stack. The puck needs a puck.

The roster lives in `APK:DOCKERS/APK:BareMetal/SRC/agents.json` and is **data**: adding an
agent is an entry there, and `supervisor.py` learns nothing new to run it.

### Not in it, deliberately

- **The front end.** 1.5 GB of `APK:FrontEnd/` on every terminal machine buys a
  page nobody opens there. Only `Gui_Frames` is carried, because the
  orchestrator *writes* its discovered-device panels into that tree.
- **`RS232/SERIAL.py`.** It is a Tkinter bench tool with no argument parser and
  no headless mode — a GUI for a human at the bench, not an agent. A serial
  instrument is reached from a terminal node through the VISA path instead.
- **A broker, in the base stack.** See below.

---

## The one decision a new node makes

```sh
# A terminal machine reporting to the house broker.
MQTT_HOST=10.0.0.9 docker compose \
  -f 'APK:DOCKERS/APK:BareMetal/Docker/docker-compose.yml' up -d --build
```

```sh
# A standalone bench that runs its own broker.
docker compose -f 'APK:DOCKERS/APK:BareMetal/Docker/docker-compose.yml' \
               -f 'APK:DOCKERS/APK:BareMetal/Docker/docker-compose.broker.yml' up -d --build
```

That is the whole of "local or remote". There is no discovery and no fallback in
it: a supervisor that quietly chose a different broker than the operator named
would be reporting a fleet's state somewhere nobody is watching, which is the
same defect `mqtt_broker_discovery.py` was written to close for the probes.

**The `--broker` flag is what makes a remote bus work.** Both Python probes
resolve their broker through that discovery walk, and the walk starts at the
loopback — so a terminal machine that happens to have a mosquitto on it would
find the local one and the fleet would never hear from it. The supervisor passes
the flag explicitly, and the flag outranks the walk. The Rust agents take the
same instruction through `MQTT_HOST` / `MQTT_PORT` (the metronome through
`APK_MQTT_HOST` / `APK_MQTT_PORT`, which the compose file routes to the same
place).

### Hardware on the node

```sh
docker compose -f 'APK:DOCKERS/APK:BareMetal/Docker/docker-compose.yml' \
               -f 'APK:DOCKERS/APK:BareMetal/Docker/docker-compose.hardware.yml' up -d
```

Host networking gives the container the LAN. It does not give it `/dev` — device
nodes are handed over one at a time, and a device named in compose that is not
plugged in makes the container refuse to start. That is why the list is an
overlay you edit per bench, and why it uses `by-id` paths: `/dev/input/event25`
is assigned in plug order and moves between boots.

### Turning one agent off on one box

```sh
APK_AGENT_SPACENAVIGATOR=on APK_AGENT_DESKTOP_MONITOR=off docker compose ... up -d
```

`APK_AGENT_<ID>` — the roster id upper-cased with `-` as `_`. This is what keeps
the roster one file for the whole fleet: a node differs from its siblings by
environment, not by a second `agents.json`.

---

## Why host networking, and what it costs

The default bridge NATs the container onto its own subnet, and **multicast does
not cross a docker bridge**. mDNS/DNS-SD, SAP, PTP and AVDECC all go quiet — and
quietly: the DNS-SD agent still finds whatever the host advertises and resolves
every address to the bridge gateway, so devices look discovered, at the wrong
address, and no LAN instrument ever appears. A terminal machine's whole job is
to see the LAN, so `network_mode: host` is the requirement rather than a tuning
choice.

The cost is that `ports:` becomes meaningless and confinement moves to what each
process binds:

- the orchestrator binds `127.0.0.1` (its HTTP surface includes `POST /api/save`,
  which writes files with no authentication in front of it);
- the supervisor's status server binds `127.0.0.1` for the same reason — it can
  stop this node's agents;
- the broker overlay mounts the **bare-metal** `mosquitto.conf`, which binds
  `127.0.0.1`, and not the container variant, which binds `0.0.0.0` and is safe
  only behind a port mapping that host mode does not have.

Widening any of the three is a deliberate act with a prerequisite, and none of
them may be widened alone.

AVDECC also needs raw packet capture and PTP needs privileged UDP ports. Both
halves are required and either alone fails silently: `cap_add` in compose for
the bounding set, and `setcap …+eip` on the binary in the Dockerfile, because the
container runs as the host user and a non-root process cannot inherit the
capability from the bounding set alone.

---

## Watching a node

```sh
curl -s http://127.0.0.1:8100/status | python3 -m json.tool
curl -s -X POST http://127.0.0.1:8100/agents/orchestrator/restart
docker logs -f Node-BareMetal
```

On the bus, the supervisor publishes its own `AgentHeartbeat` — retained at
`APK.audio/System/Agents/baremetal-<node>`, with the Last Will the contract
requires — and a non-retained `AgentCounters` sample beside it carrying
`starts`, `restarts` and `failures`. This is the `supervisor` that
`contracts/src/topics/tree.ts` already listed as a consumer of that family and
that nothing implemented until now.

**`degraded` means an agent that should be up is not**, which is a different
claim from "this process is fine". A periodic job absent between runs, a `never`
agent that has done its work, and an `on-failure` agent that exited zero — the
puck probe deciding there is no puck — are all `online`. Calling those faults
would train an operator to ignore the word.

The supervisor is PID 1 on purpose. It reaps the orphans a restarting agent
leaves behind (the orchestrator shells out to `python3` for every VISA probe),
and it forwards `SIGTERM` to each agent's process *group*, which is what makes
`docker stop` a clean stop rather than a ten-second wait and a kill.

---

## The same roster, as an AMWA IS-04 node

`/status` is a shape only this project reads. The node answers the same facts in
the media industry's own vocabulary at `/x-nmos/node/v1.3/`, so a controller —
or the AMWA testing tool three containers away — can read a bench machine
without being taught a private JSON schema first:

```sh
curl -s http://127.0.0.1:8100/x-nmos/node/v1.3/self    | python3 -m json.tool
curl -s http://127.0.0.1:8100/x-nmos/node/v1.3/devices | python3 -m json.tool
```

The **Node** is the machine, labelled with the name the bench calls it; each
supervised agent is a **Device** under it, carrying its state, its restart
policy, its counters and its pid in `apk.audio/*` tags, and a `controls` entry
pointing at the `POST /agents/<id>/{start,stop,restart}` endpoint that actually
commands it. Every id is UUIDv5 derived from the node name and the agent id, by
the same derivation `Server:Discovery:NMOS/bridge/src/ids.rs` uses — so the id
for an agent is the same id tomorrow, on a rebuilt container, and in the other
implementation.

Three things it deliberately is not:

- **Nothing is registered.** The node is *served* at this address and never
  POSTs itself to a Registration API. The bridge's rule that an agent is not a
  device — asserted in `bridge/src/element.rs` so that a software agent cannot
  appear in a plant controller's device list beside a real oscilloscope — is
  intact, because these Devices exist only for a controller pointed at this
  node on purpose.
- **`sources`, `flows`, `senders` and `receivers` answer `[]`.** A Sender needs
  a transport and a topic, and the supervisor's contract forbids it to know
  either: every agent decides its own topics and this process decides only
  whether one is running. An empty collection is a different sentence from a
  missing one, so they answer rather than 404.
- **It is not advertised over mDNS.** The status server binds the loopback, and
  a `_nmos-node._tcp` record on the LAN pointing at `127.0.0.1` would be an
  invitation to an address that answers nobody. Publishing the record is the
  same deliberate act as widening the bind, and has the same prerequisite.

`./.apk.scripts/check.sh nmos-node` holds all of it, with no socket and no
registry: one Device per agent on the roster, nothing beneath it, ids that match
the Rust derivation, and a `version` that moves only when the agent it describes
actually changes.

---

## Known follow-ups

- **The build context is the repository root, and it is 1.7 GB.** Every COPY
  spans `APK:BareMetal/`, `APK:audio:WebPortal/APK:Libraries/`,
  `APK:audio:WebPortal/APK:FrontEnd/` and `APK:DOCKERS/requirements.txt`, so the
  context cannot be narrowed to one subtree; the trim would have to be
  `/.dockerignore`, which is shared with the portal image.
  `APK:Softapps/` is 635 MB of that and is copied by neither recipe.
- **The supervisor reports one heartbeat, not seven.** Per-agent supervision
  state on the bus wants a target under `System/BareMetal/`, and
  `BAREMETAL_TARGETS` in the topic grammar is a closed set whose own comment
  says what mints a new entry. Adding one is a contracts change — TypeScript,
  the Rust twin, the vectors and the retain-class census — not a topic string.
  Until then the per-agent detail is `/status` and `docker logs`.
- **`APK:DOCKERS/APK:audio:WebPortal/` carries three stale paths** found while writing
  this: its `Dockerfile` lands the contracts crate at `./contracts/rust` where
  cargo looks for `./APK_BareMetal/contracts/rust`, and its compose binds
  `../../APK:FrontEnd/Gui_Frames` and `../Server:Broker:MQTT/mosquitto.conf`,
  neither of which survived the `APK:` prefix rename. Not fixed here — that
  stack is a separate deliverable — but the same defect is corrected in this
  one, and the error message cargo gives names the destination it wanted.
