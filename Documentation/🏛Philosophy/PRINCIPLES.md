# Principles — NODE.BareMetal

The principles the terminal-node container keeps, each pointed at the code that keeps it. The ecosystem rules are the monorepo's [Bare Metal golden rules](../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Bare%20Metal/goldenrule.md) (numbered below as "rule N"), [Dockers golden rules](../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Dockers/goldenrule.md) and [Doctrine](../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md); this page cites them and does not copy them. The older hand-written essay is [Bare Metal/readme.Bare Metal.md](Bare%20Metal/readme.Bare%20Metal.md).

## Kept

1. **One image, one variable** (rule 3). Every terminal node runs the same image; it differs from its siblings only by environment — where the bus is (`APK_BAREMETAL_MQTT_HOST`) and per-agent switches (`APK_AGENT_<ID>`), never by a second roster. — `Docker/docker-compose.yml` header and `environment:`; `override_for` (`SRC/Baremetal.Manager/supervisor_config.py:237`).
2. **The roster is data.** Adding an agent is an entry in `SRC/agents.json`; the supervisor learns nothing new to run it. — `agents.json` `$comment`; `agent_supervision.py` reads `argv`, `broker`, `restart`, `every_seconds` per entry. One entry, `scpi-shadow`, has no binary in the image today (see below).
3. **Host network, loopback binds** (rule 4). Multicast does not cross a docker bridge, so the node is `network_mode: host` (`docker-compose.yml:70`); confinement moves to what each process binds. The supervisor binds `127.0.0.1` because `POST /agents/<id>/stop` has no authentication (`STATUS_BIND`, `supervisor_config.py:112`); the orchestrator binds loopback plus `docker0` (`APK_FRAMES_BIND`) and is read-only: its one write, the panel save into the shared `gui-frames` volume, was removed with that volume (PLAN-3427.01) — panels go over the bus.
4. **Cross a namespace without crossing the firewall.** The gateway reaches loopback services through unix sockets in a shared volume (`frames.sock`, `node.sock`, `aes67.sock`) relayed by `Node-FramesRelay`, instead of opening ports. — `frames-relay` (`docker-compose.yml:210`).
5. **PID 1 does PID 1's job.** `waitpid` is the only source of an exit status, orphans are reaped, and each agent gets its own session so a stop signals the whole process group. — `reap` (`supervisor.py:189`), `start_new_session=True` (`supervisor.py:166`), `os.killpg` (`supervisor.py:261`).
6. **`degraded` means what it says.** Only an agent that should be up and is not degrades the node; a periodic job between runs is not a fault. — the status computation in `supervisor.py`.
7. **"I cannot tell" is not "there are none".** `GET /plugins` without a broker answers 503, never an empty list. — `status_routes.py:227-233`.
8. **Measure, don't describe.** `Manager.py protocols` joins four sources (tree, config, bus, roster) and reports their disagreements instead of picking a winner. — `SRC/Baremetal.Manager/protocol_census.py` docstring.
9. **One resolver for every path.** Every layout question goes through `node_paths.py`; a rename breaks it there, loudly, instead of returning an empty list in eight places. — `SRC/Baremetal.Manager/node_paths.py` docstring; `describe()` is what `Manager.py where` prints. It caught up with the POD.task layout on 2026-10-30 (LOOSE-baremetal-manager-node-paths).
10. **Speak the industry's vocabulary without overclaiming.** The roster is also an IS-04 node with UUIDv5 ids, served but never registered, with empty sender/receiver collections because the supervisor does not know transports. — `SRC/Baremetal.Manager/nmos_node.py:88–97`, `:258`.
11. **State outlives a recreate** (rule 8). `mqtt_exchange.db` (`APK_MQTT_DB`) and the interface reports live on the `apkaudio-baremetal_baremetal-state` volume at `/var/lib/apkaudio`. — `docker-compose.yml:163`. Restored 2026-10-30 (LOOSE-node-baremetal-compose); a running node needs `up -d` to pick it up.
12. **The gate is the operator.** No CI runs the checks; `SRC/check.sh` runs every one of them in one command (structural gate, image preflight, manager probes, the oaRustCore name contract, `cargo test` offline), and `build_container.py preflight`'s exit status is the gate for the image. — `SRC/check.sh`, `SRC/test_rust.py`, `SRC/build_container.py`.
13. **Other repositories by version, not by HEAD.** Every crate from another repository is named by repository and tag/rev and patched back to the checkout (the plugins' SDK shape); the default `cargo test` reads no neighbour's file — the parity checks that do are opt-in (`monorepo-parity`). — `SRC/Core/Cargo.toml`, `ORCHESTRATOR.hunter.VISA/Cargo.toml` `[features]`.
14. **One client constructor per language.** Every rumqttc client is built by `bus_client::options` and every paho client by `bus_client.new_client()`, so credentials and keep-alive are never forgotten at one site. — `ORCHESTRATOR.hunter.VISA/src/bus_client.rs`, `SRC/Baremetal.Manager/bus_client.py`.

## Where the code falls short

- **`scpi-shadow` is enabled but not built.** `SRC/agents.json` starts `apkaudio-scpi-shadow`; `Docker/Dockerfile` builds only `apkaudio-orchestrator` and `apkaudio-komand`.
- **Developer paths in the launcher.** `instrument_launcher.py` has a developer home folder as a fallback path (lines 214-242).
- **Stale layout names remain in the orchestrator.** `broker/modules/rules.rs` still names `PLUGIN_POD = "POD:APK"`, and the image still stages crate configs under `/app/APK:DOCKERS/APK:BareMetal` (`Docker/Dockerfile`). They work because the walk descends through `POD_GROUPS`, not because the names are right.
- **One heartbeat for the node, not one per agent.** Per-agent state on the bus needs a contracts change; until then it is `/status` and `docker logs`.

## Every panel says whose it is

A panel can be lifted out on its own — a touch panel, a popped-out console — so every page of every device panel
opens with the device's name, make · model and address, and every device gets an Info and a System Admin page
built from **its own model's** command library (`instruments/admin_pages.rs`). Nothing is invented per device:
a model with no `api.json` still gets the header and Info, and its Admin page says it declares none rather than
sending SCPI a non-SCPI box would not understand.
