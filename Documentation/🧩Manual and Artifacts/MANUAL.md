# NODE.BareMetal manual

This manual uses ASD-STE100 Simplified Technical English. For more detail, read the [terminal-node container manual](BareMetal-Terminal-Node-Container.md).

## Purpose

NODE.BareMetal is one container image for each machine on the bench. A Python supervisor runs as process 1. It starts the node services: the orchestrator (protocol discovery and instruments), komand (commands to instruments), the bus exchange, and a hardware report. Plugins are not in this image; each plugin has its own container.

## Before you start

- You must have Docker and Docker Compose.
- You must have the APK.audio monorepo, because the build context is the repository root.
- You must know the address of the message broker, or you must start a local broker.

WARNING: The node uses the host network. It can send commands to real instruments.

CAUTION: The supervisor routes that start and stop agents have no authentication. Keep port 8100 on the loopback address.

## Start the node

1. Go to the repository root.
2. To use a local broker, run `docker compose -f PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml -f PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.broker.yml up -d --build`.
3. To use a remote broker, set `APK_BAREMETAL_MQTT_HOST` and use only the first compose file.
4. Run `curl -s http://127.0.0.1:8100/status`.
5. Read the result. Each agent shows its state.

## Operate the node

| To do this | Command or address |
|---|---|
| See the roster | `python3 SRC/Manager.py agents` |
| See each module | `python3 SRC/Manager.py protocols` |
| See the paths | `python3 SRC/Manager.py where` |
| Stop one agent | `POST http://127.0.0.1:8100/agents/<id>/stop` |
| Disable an agent on one machine | Set `APK_AGENT_<ID>=off` |
| Read a plugin description | `GET http://127.0.0.1:8100/plugins/<token>` |

CAUTION: `python3 SRC/Manager.py discover` starts instrument containers. It is not a read-only command.

## The roster

The image has no screen. This picture shows the roster command, without its first line (the file path).

![The agent roster: six agents, their state, and their restart rule](../%F0%9F%93%B8Shots/agent-roster.png)

*Output of `python3 SRC/Manager.py agents`, first line removed.*

## Check the source before a build

1. Run `SRC/check.sh` from this repository.
2. Read the last line. It says that all checks passed.

## Troubleshooting

| Problem | Cause | Action |
|---|---|---|
| The node shows `degraded`. | An agent that must run is stopped. | Read `/agents` and the container log. |
| `scpi-shadow` does not start. | The image does not build its program. | Set `APK_AGENT_SCPI_SHADOW=off`. |
| `/plugins` returns 503. | The supervisor cannot reach the broker. | Check the broker address. |
| `/api/frames` returns 502 through the gateway. | The orchestrator does not listen on the Docker bridge. | Check `APK_FRAMES_BIND`. |
| An agent reads `unknown`. | It has no telemetry port that the supervisor can reach. | This is normal for bridge containers. |
| Docker calls fail for instrument containers. | DockTor refuses a call. | Check MANAGER.Docktor. |

## Limits

- The node stores no system data: `mqtt-store` is off and the census ledger is in memory.
- The node has one heartbeat, not one for each agent.
- No continuous integration runs the checks. The operator runs `SRC/check.sh`.
