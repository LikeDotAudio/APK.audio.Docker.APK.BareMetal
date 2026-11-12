#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The bare-metal agent supervisor — PID 1 of the terminal-node container.

Owns: reading `agents.json`, telling every agent where the bus is, starting it,
restarting it with backoff, running the periodic ones on their clock, and
answering for this node at five addresses:

    GET  /status              this process and its agents, each with `serving`
    GET  /agents              the roster alone (both also through the gateway,
                              GET only: WEB.Traffic-Router, ROAD-3478)
    GET  /plugins[...]        every plugin's retained incoming/api + `serving`
    GET  /protocols           every protocol and discovery module, and where
    GET  /protocols/<module>  their sources disagree — one module, or all
    GET  /x-nmos/node/v1.3/   the roster as an IS-04 node: a Device per agent
    POST /agents/<id>/{start,stop,restart}

Add `.json` to either protocol path for the document the HTML is rendered from.
It is the `supervisor` that `contracts/src/topics/tree.ts` already names as a
consumer of `APK.audio/System/Agents/{agent}`.

Must not: interpret an agent. Every agent finds its own devices, publishes its
own heartbeat and decides its own topics; this process decides whether one is
running (its PID, from `waitpid`) and ASKS whether it is serving — and does not
answer that second question itself (ROAD-3472, ROAD-3478). Each agent and
each plugin serves its own `GET /telemetry` on 127.0.0.1 (apk-plugin-runner's
loopback.rs, or the Python runner's twin), at the port its compiled-in
`agent.toml` declares; this process polls that port — a roster agent's from
agents.json `telemetry.port` (refresh_agent_serving), a plugin's from the
`loopback` block of its retained incoming/api (join_plugin_serving), every
TELEMETRY_POLL_SECONDS — and reads the answer by contracts' rule
(`baremetal_telemetry.observed_state`): the agent's packet COUNTER decides
`running` (none yet) or `serving`, the document only `failed` / `stub`, and no
answer is `unknown`, never green. The one exception is a periodic one-shot
with no port (interfaces-report): it has no loopback between runs, so its word
is its last run's exit code within its window (`periodic_report`). An alive PID alone is not evidence of
traffic. Anything here that knows what an agent MEANS belongs in the agent.

The protocol plane does not breach that. A MODULE is not an agent: sixteen of
the protocol crates are threads inside one agent and have no process to
supervise, so "is the orchestrator running" and "is AES70 doing anything" are
different questions with different answers -- which is why the second one could
not be answered here until now, and why the measuring lives in
`protocol_census.py` rather than in this file. This process serves it.

Non-obvious constraints:
  · `waitpid` is the ONLY source of an exit status. As PID 1 this process
    inherits orphans, and a bare reap loop would consume a `Popen` child's
    status behind its back — after which `Popen.poll()` reports a clean 0 for a
    process that segfaulted. So exits are recorded from `waitpid` directly and
    `poll()` is never called.
  · Every agent gets its own session (`start_new_session`), so a stop signals
    the GROUP. An agent that spawns helpers — the orchestrator shells out to
    python3 for every VISA probe — otherwise leaves them behind on every restart.
  · The status server binds the loopback. It can restart agents; see
    APK_STATUS_BIND below for why widening that is a deliberate act.

ONE MODULE, SEVERAL FILES (ROAD-3756). This file keeps publish_presence,
poll_agent_serving and main(), and re-exports every name it ever had, so
`import agent_supervision` and `agent_supervision.<name>` read as before:
  - supervisor_config.py  settings, broker checks, build stamp, presence doc;
                          the one optional census import (CENSUS_AVAILABLE)
  - agent_serving.py      "is it serving", asked of each loopback
  - supervisor.py         SupervisedAgent, Supervisor
  - protocol_plane.py     ProtocolPlane, plugin_documents_from
  - status_routes.py      StatusRoutes, serve_status
"""
from __future__ import annotations

import atexit
import errno
import json
import os
import re
import signal
import socket
import subprocess
import sys
import threading
import time
import http.client
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# paho and the broker credentials come through bus_client, the node's one
# client adapter (it says MQTT_AVAILABLE False when paho is absent — the
# supervisor still supervises; it just says nothing).
import bus_client
from bus_client import MQTT_AVAILABLE
# The five-state rule (ROAD-3472). Importable because bus_client put
# contracts/python on the path; the image stages the whole package.
from apkaudio_contracts import baremetal_telemetry

# The protocol plane. Optional on purpose: supervising the seven agents is this
# process's job and must not stop because the census cannot be imported. When
# it is missing, `/protocols` says so at the address rather than 404ing, because
# "this node does not report protocols" and "this node has no protocols" are
# different sentences and only one of them is ever true here.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import node_paths
# Stdlib only and no census behind it, so this one is not optional: the IS-04
# surface is a rendering of `Supervisor.report()` and nothing else.
import nmos_node
import instrument_launcher

from supervisor_config import (  # noqa: F401 — re-exported: agent_supervision.<name>
    AGENT_NAME_RE,
    BACKOFF_CEILING_SECONDS,
    BACKOFF_FIRST_SECONDS,
    BEAT_INTERVAL_SECONDS,
    BROKER_HOST,
    BROKER_NAME_FAULT,
    BROKER_PORT,
    CENSUS_AVAILABLE,
    CENSUS_IMPORT_ERROR,
    IMAGE_BUILT,
    IMAGE_REV,
    ROSTER_PATH,
    STABLE_AFTER_SECONDS,
    STATE_DIRECTORY,
    STATUS_BIND,
    STATUS_PORT,
    STOP_GRACE_SECONDS,
    TELEMETRY_HOST,
    TELEMETRY_POLL_SECONDS,
    TELEMETRY_TIMEOUT_SECONDS,
    broker_name_fault,
    broker_report,
    build_stamp,
    heartbeat_version_field,
    now_iso,
    override_for,
    presence_document,
    supervisor_agent_name,
)
from agent_serving import (  # noqa: F401 — re-exported: agent_supervision.<name>
    PERIODIC_SLACK_SECONDS,
    PLUGIN_SERVING,
    _ServingCache,
    fetch_loopback_telemetry,
    join_plugin_serving,
    loopback_port_of,
    periodic_report,
    refresh_agent_serving,
    serving_from_tick,
    serving_report,
)
from supervisor import (  # noqa: F401 — re-exported: agent_supervision.<name>
    SupervisedAgent,
    Supervisor,
)
from protocol_plane import (  # noqa: F401 — re-exported: agent_supervision.<name>
    CENSUS_ROOT,
    PLUGIN_STATE_LEAF,
    PLUGIN_TELEMETRY_LEAF,
    PLUGIN_TICKS_MISSED,
    PLUGIN_TICK_DEFAULT_S,
    ProtocolPlane,
    _iso_seconds,
    _tick_fields,
    plugin_documents_from,
)
from status_routes import (  # noqa: F401 — re-exported: agent_supervision.<name>
    StatusRoutes,
    serve_status,
)

# The census modules stay attributes of this module, as before the split.
if CENSUS_AVAILABLE:
    import protocol_census  # noqa: F401
    import protocol_pages  # noqa: F401
    import bus_watch  # noqa: F401
    import census_ledger  # noqa: F401


def publish_presence(supervisor: Supervisor) -> None:
    """Beat this node's AgentHeartbeat, with the Last Will the contract requires.

    A heartbeat without a registered will is how an `online` ghost happens: the
    retained document outlives the process and answers every new subscriber with
    a status that stopped being true. The will is the other half, and
    contracts/src/heartbeat.ts says so.

    Counters are published beside it, non-retained: `starts` and `restarts` are
    monotonic since this process began, which is exactly what AgentCounters is
    for, and a retained counter would keep answering after the node is gone.
    """
    if not MQTT_AVAILABLE:
        supervisor.log("supervisor", "paho-mqtt absent; not reporting to the bus")
        return

    agent_name = supervisor_agent_name()
    presence_topic = bus_client.agent_topic(agent_name)
    counters_topic = bus_client.counters_topic(agent_name)
    connected_at = supervisor.started_at

    def beat():
        client = bus_client.new_client()
        # `lastBeat` HERE IS THE CONNECT TIME, AND THAT IS THE CONTRACT, NOT A
        # BUG IN THIS FILE. PLAN-1012.01 arrived to delete it -- a Will is
        # composed once at CONNECT and fired arbitrarily later, so an agent
        # beating for six hours dies reporting its last beat as its first --
        # and deleting it is the one thing that may not happen here:
        # `contracts/src/heartbeat.ts` declares `lastBeat` a REQUIRED
        # `z.iso.datetime()` on AgentHeartbeatSchema, and its own `heartbeatLwt`
        # helper sets `lastBeat: connectedAtIso` exactly as this line does.
        # `contracts/rust/src/heartbeat.rs` carries the identical twin. Three
        # implementations agree; changing only the Python one would put this
        # node off-contract and off-parity to fix a stamp nobody reads alone.
        #
        # WHAT SAVES THE READER is not this document -- it is H3. A consumer
        # applying `beatIsFresh` against STALE_AFTER_MS (65s, versus this
        # file's 10s beat) calls a Will's frozen `lastBeat` stale within a
        # minute and stops believing `status` regardless of what it says. The
        # contract's own docstring nevertheless promises more than this line
        # can deliver -- "died no later than keepalive after lastBeat" is false
        # for any agent that ran longer than its keepalive -- and correcting
        # that spans TypeScript, Rust and the browser. Carved as PLAN-1096.01,
        # deliberately NOT folded in here. PLAN-1012.01 is the ruling.
        #
        # `host`, `pid` AND `version` ARE IN THE WILL AND `lastBeat` IS NOT
        # LIVE, and those facts do not contradict each other. The rev is the image this process
        # was STARTED from: it cannot change while the connection that
        # registered this will is open, so it is frozen in the same way
        # `startedAt` is, and it is still true at the moment the broker fires
        # the will. A measured field here would be the mistake; a provenance
        # one is the whole point, because the will OVERWRITES the retained
        # live beat that carried the rev, and "what was it running?" is asked
        # after the node is gone and never before. `contracts/src/heartbeat.ts`
        # and its Rust twin now take the same argument (PLAN-856.03).
        client.will_set(presence_topic, json.dumps(
            presence_document(agent_name, "offline", connected_at, connected_at),
        ), qos=1, retain=True)
        while True:
            try:
                client.connect(BROKER_HOST, BROKER_PORT, keepalive=30)
                client.loop_start()
                break
            except OSError:
                time.sleep(5)
        while True:
            beat_at = now_iso()
            client.publish(presence_topic, json.dumps(
                presence_document(agent_name, supervisor.health(), connected_at, beat_at),
            ), qos=1, retain=True)
            client.publish(counters_topic, json.dumps({
                "schemaVersion": 1, "agent": agent_name,
                "at": beat_at, "startedAt": connected_at,
                "intervalMs": BEAT_INTERVAL_SECONDS * 1000,
                "counters": {
                    "starts": sum(a.starts for a in supervisor.agents),
                    "restarts": sum(a.restarts for a in supervisor.agents),
                    "failures": sum(a.failures for a in supervisor.agents),
                },
            }), qos=0, retain=False)
            time.sleep(BEAT_INTERVAL_SECONDS)

    threading.Thread(target=beat, daemon=True).start()


def poll_agent_serving(supervisor: Supervisor) -> None:
    """Retake every roster agent's loopback reading on a clock, off the HTTP path."""
    def loop():
        while not supervisor.shutting_down:
            try:
                refresh_agent_serving(supervisor.agents)
            except Exception as failure:  # a poll must never take the supervisor down
                supervisor.log("supervisor", f"serving poll failed: {failure}")
            time.sleep(TELEMETRY_POLL_SECONDS)

    threading.Thread(target=loop, daemon=True, name="serving").start()


def main() -> int:
    if not os.path.exists(ROSTER_PATH):
        print(f"supervisor: no roster at {ROSTER_PATH}", file=sys.stderr)
        return 2
    os.makedirs(os.path.join(STATE_DIRECTORY, "interfaces"), exist_ok=True)
    supervisor = Supervisor(ROSTER_PATH)
    serve_status(supervisor)
    poll_agent_serving(supervisor)
    publish_presence(supervisor)
    return supervisor.run()


if __name__ == "__main__":
    sys.exit(main())
