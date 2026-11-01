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

try:
    import protocol_census
    import protocol_pages
    import bus_watch
    import census_ledger
    CENSUS_AVAILABLE = True
    CENSUS_IMPORT_ERROR = None
except ImportError as failure:
    CENSUS_AVAILABLE = False
    CENSUS_IMPORT_ERROR = str(failure)

# The roster and the state directory come from `node_paths`, which honours
# APK_ROSTER / APK_STATE_DIRECTORY and otherwise resolves against the node root.
# Spelled `/app/agents.json` here until 2026-09-04, which was correct in the
# image and wrong in every checkout — so running this outside the container
# needed an environment variable nobody knew to set.
ROSTER_PATH = node_paths.ROSTER_PATH
STATE_DIRECTORY = node_paths.STATE_DIRECTORY

# Where the bus is. THE DEFAULT IS THE LOOPBACK, and that is the whole
# local-or-remote switch: a bench with its own mosquitto needs nothing set, and
# a terminal machine reporting to the house broker sets MQTT_HOST to it. There
# is deliberately no discovery and no fallback here — a supervisor that quietly
# chose a different broker than the operator named would be reporting a fleet's
# state to a place nobody is watching. See mqtt_broker_discovery.py, which
# carries the same argument for the probes.
BROKER_HOST = os.environ.get("MQTT_HOST", "127.0.0.1")
BROKER_PORT = int(os.environ.get("MQTT_PORT", "1883"))


def broker_name_fault(host: str) -> str:
    """Why this broker host cannot be reached, or "" if the name is usable.

    A NAME IS CHECKABLE AND AN ADDRESS IS NOT, so this asks the only question a
    process can answer about its own configuration without a broker running:
    does the name resolve here? A broker that is merely down is not a fault this
    node can report at boot — it may come up — but a name with no address in
    this namespace can never work, and every second spent not saying so is a
    second of agents restarting against it.

    The case measured on 2026-09-05 (PLAN-351.01): `MQTT_HOST=host.docker.internal`
    was exported into a shell for the NMOS stack, whose containers are
    bridge-networked and earn that name with `extra_hosts`. `Node-BareMetal` is
    `network_mode: host` and has no such entry — correctly, because a container
    on the host does not need a name for the host. The node came up `degraded`
    with `mqtt-store` at 22 restarts and `protocols` reporting `unknown`, and
    the reason was reachable only by reading an exit code.
    """
    try:
        socket.getaddrinfo(host, None)
    except socket.gaierror as problem:
        return f"{host!r} does not resolve here ({problem.strerror or problem})"
    return ""


# Measured once, at import, because the answer cannot change under a running
# process: a container's resolver is fixed for its life. Reported in `/status`
# beside the host it is about, so the reason travels with the claim.
BROKER_NAME_FAULT = broker_name_fault(BROKER_HOST)


def broker_report() -> dict:
    """The broker as `/status` states it — and why, when the name cannot work.

    `resolves` is present either way rather than only on failure: a key that
    appears when something is wrong is a key every reader forgets to check.
    """
    report = {"host": BROKER_HOST, "port": BROKER_PORT,
              "resolves": not BROKER_NAME_FAULT}
    if BROKER_NAME_FAULT:
        report["fault"] = BROKER_NAME_FAULT
    return report

# SECURITY: the status server can start and stop agents, and there is no
# authentication in front of it. Loopback by default, exactly like the
# orchestrator's `--bind` — an operator on the box, or a compose port mapping
# that publishes it to 127.0.0.1 on the host. Widening it hands every host on
# the network the ability to stop this node's telemetry; put authentication in
# front of it first.
STATUS_BIND = os.environ.get("APK_STATUS_BIND", "127.0.0.1")
STATUS_PORT = int(os.environ.get("APK_STATUS_PORT", "8100"))

# H3, from contracts/src/heartbeat.ts: a live agent republishes every 10 s and a
# reader stops believing `online` after 65 s. Stated there once; read here
# rather than spelled a second time would be better, but this process has no
# TypeScript — so the number is quoted with its source, and the invariant
# BEAT_INTERVAL_SECONDS < stale window is what must survive an edit.
BEAT_INTERVAL_SECONDS = 10

# Restart backoff. An agent that dies instantly must not be respawned in a tight
# loop — that is how a missing device turns into a full core and a log nobody
# can read. Doubling from 1 s, capped, and RESET once the agent has stayed up
# longer than the cap, so a genuine crash after an hour restarts promptly.
BACKOFF_FIRST_SECONDS = 1.0
BACKOFF_CEILING_SECONDS = 60.0
STABLE_AFTER_SECONDS = 60.0

# How long an agent gets to honour SIGTERM before the group is killed.
STOP_GRACE_SECONDS = 10.0

AGENT_NAME_RE = re.compile(r"[^A-Za-z0-9_-]+")

# WHICH CODE THIS NODE IS RUNNING. Nothing under `/app/BareMetal` is mounted --
# every file arrives by `COPY`, so the container is a photograph of the tree at
# build time and goes stale the moment anybody edits the tree. `container_image.py`
# stamps these two into the image and `build_container.py drift` diffs the two
# sides on demand; this is the half that answers the same question from the BUS,
# which is the only place this project audits anything. PLAN-856.01.
#
# ABSENT IN A CHECKOUT, ON PURPOSE. `APK_IMAGE_REV` is set by the Dockerfile and
# unset when this file is run straight out of a clone, and that absence is itself
# the answer to "is this the container or is this somebody's terminal" -- the same
# reading `spacenavigator_probe.build_stamp()` takes. `unstamped` is NOT that
# case: it is the Dockerfile's own default, so an image that says `unstamped` is
# a container admitting it was built by a bare `docker compose up` instead of
# through `build_container.py up`, which is a different fault and worth seeing.
IMAGE_REV = os.environ.get("APK_IMAGE_REV", "")
IMAGE_BUILT = os.environ.get("APK_IMAGE_BUILT", "")


def build_stamp() -> dict:
    """The provenance block for this node: `{}` in a checkout, populated in an image."""
    stamp = {}
    if IMAGE_REV:
        stamp["image_rev"] = IMAGE_REV
    if IMAGE_BUILT:
        stamp["image_built"] = IMAGE_BUILT
    return stamp


def heartbeat_version_field() -> dict:
    """`{"version": …}` for the retained AgentHeartbeat, or `{}` when unknown.

    `version` is not a new key -- `contracts/src/heartbeat.ts` has declared it
    `z.string().optional()` since the contract was written, and its Rust twin
    carries `version: None`. NOTHING in this repository has ever populated it.
    The supervisor is the one process that knows the image rev, so this is the
    field finding its author rather than a schema being widened; a reader that
    validates against AgentHeartbeat accepts it unchanged.

    Omitted rather than sent empty, because the schema says optional and an
    absent `version` reads as "a checkout, not an image" exactly like the
    absent build stamp above.
    """
    return {"version": IMAGE_REV} if IMAGE_REV else {}


def presence_document(agent_name: str, status: str, started_at: str, last_beat: str) -> dict:
    """The ONE AgentHeartbeat this file publishes — live beat and Last Will alike.

    THERE USED TO BE TWO HAND-WRITTEN DICTS ON ONE RETAINED TOPIC, and they
    drifted exactly as far as that shape invites: `host`, `pid` and `version`
    were on the beat and not on the will, so the instant the node died the
    retained document forgot which machine it had been, which process, and which
    image — the three facts a subscriber arriving at a dead node cannot
    re-derive from silence, and the only time anybody goes looking. One builder,
    two callers, and a third writer inherits the whole document instead of a
    subset somebody remembered. PLAN-1097.01.

    EVERYTHING HERE IS SAFE TO FREEZE AT CONNECT, which is what makes this the
    cheap half. A will is composed once and fired arbitrarily later, so a
    measured field in it would be a lie by the time it lands — but `host` and
    `pid` cannot change under a running process, and neither can the image it
    was started from, so all three are as true when the broker fires the will as
    they were when it was registered. `startedAt` was already frozen this way.
    `lastBeat` is the one field that is NOT safe and is sent anyway, because the
    contract requires it and all three implementations agree; the caller passes
    what it has, and `PLAN-1096.01` owns that question. See the long note at the
    `will_set` call for the whole argument.
    """
    return {
        "schemaVersion": 1,
        "agent": agent_name,
        "status": status,
        "startedAt": started_at,
        "lastBeat": last_beat,
        "host": socket.gethostname(),
        "pid": os.getpid(),
        # The image this node is running, on the ONE document that is retained,
        # always on, and published by every bench whether or not it has a puck.
        # `spacenavigator_probe.py` already signs its own status, but that agent
        # ships `off` and a stock bench has no puck -- so until PLAN-856.01 the
        # drift was invisible on the wire for every node in the fleet.
        **heartbeat_version_field(),
    }


def now_iso() -> str:
    """The moment, in the shape every payload in contracts/ spells it."""
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def supervisor_agent_name() -> str:
    """This supervisor's name on the bus: `baremetal-<node>`.

    The AgentHeartbeat contract constrains `agent` to `[A-Za-z0-9_-]+`, and a
    hostname routinely carries a dot. Sanitising here rather than trusting the
    host is why a box called `bench.local` reports at all instead of being
    rejected by a schema it never sees.
    """
    node = os.environ.get("APK_NODE") or socket.gethostname() or "node"
    return "baremetal-" + (AGENT_NAME_RE.sub("-", node).strip("-") or "node")


def override_for(agent_id: str):
    """`APK_AGENT_<ID>` — the per-box on/off switch, or None if unset.

    The id upper-cased with `-` as `_`, so `spacenavigator` is
    APK_AGENT_SPACENAVIGATOR and `mqtt-exchange` is APK_AGENT_MQTT_EXCHANGE.
    This is what keeps the roster one file for the whole fleet: a node differs
    from its siblings by environment, not by a second agents.json.
    """
    raw = os.environ.get("APK_AGENT_" + agent_id.upper().replace("-", "_"))
    if raw is None:
        return None
    return raw.strip().lower() in ("1", "true", "yes", "on", "enabled")


# ── IS THE AGENT DOING ITS JOB, OR ONLY ALIVE? (ROAD-3472) ───────────────────
#
# A PID that exists says the process was scheduled. It does not say the
# protocol has seen a packet: a SAP listener on a segment nobody announces on
# and a bridge on a silent broker are alive, healthy and doing nothing. So the
# agent is ASKED, on its own loopback (`GET /telemetry`, served by
# apk-plugin-runner's loopback.rs from the port its compiled-in agent.toml
# declares), and the answer is read by the contract's rule
# (`baremetal_telemetry.observed_state`) -- the COUNTER, not the claim:
#
#   no answer, or no port declared   unknown   (an alive PID is NOT serving),
#                                    unless a PLUGIN's own fresh bus tick
#                                    carries counters (`serving_from_tick`)
#   0 packets_received               running   (drawn as idle)
#   > 0 packets_received             serving
#   state failed / stub              failed / stub
#
# Unreachable is unknown and never inherits the last good word: the report
# carries `checkedAt`, and a reading is retaken every TELEMETRY_POLL_SECONDS.
TELEMETRY_HOST = baremetal_telemetry.LOOPBACK_BIND
TELEMETRY_TIMEOUT_SECONDS = 0.5
TELEMETRY_POLL_SECONDS = 5.0


def fetch_loopback_telemetry(port, host: str = TELEMETRY_HOST,
                             timeout: float = TELEMETRY_TIMEOUT_SECONDS):
    """`GET /telemetry` on the loopback: (document, None) or (None, why not)."""
    connection = http.client.HTTPConnection(host, int(port), timeout=timeout)
    try:
        connection.request("GET", baremetal_telemetry.ROUTE_TELEMETRY)
        response = connection.getresponse()
        body = response.read(65536)
        if response.status != 200:
            return None, "%s:%s answered HTTP %d" % (host, port, response.status)
        document = json.loads(body.decode("utf-8"))
        if not isinstance(document, dict):
            return None, "%s:%s answered something that is not a JSON object" % (host, port)
        return document, None
    except (OSError, ValueError, http.client.HTTPException) as failure:
        return None, "no answer on %s:%s (%s)" % (host, port, failure.__class__.__name__)
    finally:
        connection.close()


def serving_report(port, alive: bool = True, fetch=fetch_loopback_telemetry) -> dict:
    """The `serving` block for one agent: its observed word and the evidence.

    Shaped as contracts' `AgentServingReportSchema`: `{state, port, checkedAt,
    reason, counters}`. `alive` False skips the question -- a process that is
    not running has no loopback to ask, and saying so is cheaper than a timeout.
    """
    report = {"state": "unknown", "port": port, "checkedAt": now_iso(),
              "reason": None, "counters": None}
    if not port:
        report["reason"] = "declares no loopback telemetry port"
        return report
    if not alive:
        report["reason"] = "not running"
        return report
    document, why = fetch(port)
    report["state"] = baremetal_telemetry.observed_state(document)
    if document is None:
        report["reason"] = why
        return report
    counters = document.get("counters")
    report["counters"] = counters if isinstance(counters, dict) else None
    if report["state"] == "unknown":
        report["reason"] = "telemetry carries no counters.packets_received"
    elif report["state"] == "running":
        report["reason"] = "alive, no packets processed yet"
    elif document.get("reason"):
        report["reason"] = str(document.get("reason"))
    return report


# A PERIODIC ONE-SHOT HAS NO LOOPBACK TO ASK (ROAD-3452). `restart: never`
# plus `every_seconds` (interfaces-report) runs for seconds an hour; a port
# would answer only while it runs and read `unknown` the rest of the time,
# which is a lie in the other direction. Its evidence is its own last run,
# which only this process holds (waitpid), so the word is taken from that:
#
#   running now                                   running  (a run in progress)
#   never run yet                                 unknown
#   last exit != 0 (or could not start)           failed   (the code and when)
#   last exit 0, within every_seconds + slack     serving  (it did its job)
#   last exit 0, older than that                  unknown  (trust decays: the
#                                                 next run is overdue)
#
# Applied only to a periodic agent that declares NO telemetry port; one that
# declares a port is asked like everyone else.
PERIODIC_SLACK_SECONDS = 300


def periodic_report(agent, now: float = None) -> dict:
    """The `serving` block for a periodic one-shot, from its last run's result."""
    now = time.monotonic() if now is None else now
    report = {"state": "unknown", "port": None, "checkedAt": now_iso(),
              "reason": None, "counters": None}
    every = agent.every_seconds
    if agent.running:
        report["state"] = "running"
        report["reason"] = "periodic (every %ss): a run is in progress since %s" % (every, agent.started_at)
        return report
    if agent.last_exit_code is None or agent.last_exit_monotonic is None:
        report["reason"] = "periodic (every %ss): has not run yet" % every
        return report
    age = int(now - agent.last_exit_monotonic)
    window = int(every) + PERIODIC_SLACK_SECONDS
    said = "last run exited %d at %s (%ss ago)" % (agent.last_exit_code, agent.last_exit_at, age)
    if agent.last_exit_code != 0:
        report["state"] = "failed"
        report["reason"] = "periodic (every %ss): %s" % (every, said)
    elif age <= window:
        report["state"] = "serving"
        report["reason"] = "periodic (every %ss): %s" % (every, said)
    else:
        report["reason"] = "periodic (every %ss): %s, past the %ss window — the next run is overdue" % (
            every, said, window)
    return report


def refresh_agent_serving(agents, fetch=fetch_loopback_telemetry) -> None:
    """Retake every roster agent's `serving` reading. One pass; the caller loops."""
    for agent in agents:
        if agent.periodic and not agent.telemetry_port:
            agent.serving = periodic_report(agent)
        else:
            agent.serving = serving_report(agent.telemetry_port, agent.running, fetch)


def loopback_port_of(document: dict):
    """The port a plugin's `incoming/api` says its loopback answers on, or None.

    Only a LOOPBACK bind is believed: plugins on host networking share this
    node's 127.0.0.1, and a bridge-networked one advertising its own loopback
    is unreachable from here -- ConnectionRefused, after which the counters in
    its bus tick are read instead (`serving_from_tick`).
    """
    loopback = document.get("loopback")
    if not isinstance(loopback, dict) or loopback.get("bind") != TELEMETRY_HOST:
        return None
    port = loopback.get("port")
    return port if isinstance(port, int) and not isinstance(port, bool) and 0 < port < 65536 else None


class _ServingCache:
    """`serving_report` per port, kept TELEMETRY_POLL_SECONDS, so a page that
    asks `/plugins` every second asks each plugin's loopback at most every five."""

    def __init__(self, ttl: float = TELEMETRY_POLL_SECONDS):
        self.ttl = ttl
        self.lock = threading.Lock()
        self.kept = {}

    def report(self, port, alive: bool, fetch=fetch_loopback_telemetry) -> dict:
        key = (port, alive)
        with self.lock:
            hit = self.kept.get(key)
            if hit and time.monotonic() - hit[0] < self.ttl:
                return hit[1]
        report = serving_report(port, alive, fetch)
        with self.lock:
            self.kept[key] = (time.monotonic(), report)
        return report


PLUGIN_SERVING = _ServingCache()


def serving_from_tick(document: dict, loopback: dict):
    """The `serving` block read off the plugin's latest bus tick, or None.

    THE LOOPBACK IS PREFERRED; THIS IS ITS FALLBACK. A bridge-networked plugin
    (midi, netbox, netgear, osc, snmp, spacenavigator, trendnet) serves its
    loopback inside its own network namespace, so from this host it is
    ConnectionRefused -- and a plugin that declares no loopback cannot be asked
    at all. Both runners put the same `counters` block into every
    `incoming/telemetry` tick (RUNNER/src/lib.rs `tick_sample`), so the same
    contract rule (`observed_state`) is applied to the tick instead.

    Only a tick inside the 3-missed-ticks window is believed (the same window
    that decides `live`); an older one, or one without counters, is no evidence
    and the loopback's `unknown` stands.
    """
    evidence = document.get("liveEvidence") if isinstance(document.get("liveEvidence"), dict) else {}
    counters = evidence.get("telemetryCounters")
    age, window = evidence.get("telemetryAgeS"), evidence.get("windowS")
    if not document.get("live") or not isinstance(counters, dict):
        return None
    if not isinstance(age, (int, float)) or not isinstance(window, (int, float)) or age > window:
        return None
    state = baremetal_telemetry.observed_state({"counters": counters,
                                                "state": evidence.get("telemetryState")})
    if state == "unknown":
        return None
    why = ("loopback unreachable from the host" if loopback.get("port")
           else "no loopback declared")
    said = evidence.get("telemetryReason")
    return {"state": state, "port": loopback.get("port"), "checkedAt": now_iso(),
            "reason": "from the bus tick, %s (tick %ss old; %s)%s" % (
                why, age, loopback.get("reason"), (": " + said) if said else ""),
            "counters": counters}


def join_plugin_serving(documents: dict, fetch=fetch_loopback_telemetry, cache=None) -> dict:
    """Add `serving` to every plugin document from `plugin_documents_from`.

    A plugin that is not `live` is not asked (dead is dead, and its port may be
    reused); one that is live and whose loopback cannot answer is read from the
    counters in its own fresh `incoming/telemetry` tick (`serving_from_tick`),
    and only with neither is it `unknown` -- NOT green, which is the whole point.
    """
    cache = cache or PLUGIN_SERVING
    for document in documents.values():
        alive = bool(document.get("live"))
        report = cache.report(loopback_port_of(document), alive, fetch)
        if report["state"] == "unknown" and alive:
            report = serving_from_tick(document, report) or report
        document["serving"] = report
    return documents


class SupervisedAgent:
    """One entry of the roster, and everything known about how it is going."""

    def __init__(self, declaration: dict):
        self.identifier = declaration["id"]
        self.title = declaration.get("title", self.identifier)
        self.working_directory = declaration.get("working_directory", "/app")
        self.restart_policy = declaration.get("restart", "always")
        self.every_seconds = declaration.get("every_seconds")
        self.declared_environment = declaration.get("environment", {})
        self.broker = declaration.get("broker", {"kind": "none"})
        self.argv = self._argv_with_broker(list(declaration["argv"]))
        # `"telemetry": {"port": N}` in agents.json: where this agent's own
        # loopback telemetry answers (ROAD-3472). Absent reads `unknown`.
        telemetry = declaration.get("telemetry") or {}
        port = telemetry.get("port") if isinstance(telemetry, dict) else None
        self.telemetry_port = port if isinstance(port, int) and not isinstance(port, bool) and port > 0 else None

        override = override_for(self.identifier)
        self.enabled = declaration.get("enabled", True) if override is None else override

        self.process = None
        self.started_at = None
        self.started_monotonic = None
        self.last_exit_code = None
        self.last_exit_at = None
        self.last_exit_monotonic = None     # periodic_report's clock; never the wall
        self.starts = 0
        self.restarts = 0
        self.failures = 0
        self.backoff_seconds = BACKOFF_FIRST_SECONDS
        self.next_start_at = 0.0
        self.stop_requested = False
        self.termed_at = None
        # Last, because a periodic agent's word is read from the fields above.
        self.serving = (periodic_report(self) if self.periodic and not self.telemetry_port
                        else serving_report(self.telemetry_port, False))

    def _argv_with_broker(self, argv: list) -> list:
        """Append the broker flags, for the agents that take them.

        Passing `--broker` explicitly is not decoration: it is what makes a
        REMOTE bus work. Both Python probes resolve their broker through
        mqtt_broker_discovery, whose list starts at the loopback — so on a
        terminal machine that happens to run a mosquitto, an agent left to
        discover would find the local one and the fleet would never hear from
        it. The flag outranks the walk.
        """
        if self.broker.get("kind") != "argv":
            return argv
        return argv + [self.broker["host"], BROKER_HOST, self.broker["port"], str(BROKER_PORT)]

    def child_environment(self) -> dict:
        """The environment this agent is launched with."""
        environment = dict(os.environ)
        environment.update(self.declared_environment)
        if self.broker.get("kind") == "environment":
            environment[self.broker["host"]] = BROKER_HOST
            environment[self.broker["port"]] = str(BROKER_PORT)
        environment["APK_STATE_DIRECTORY"] = STATE_DIRECTORY
        # The port this process will ASK on is the port the agent binds: the
        # roster's `telemetry.port`, not a second copy in the agent. The Rust
        # runner (loopback.rs PORT_ENV) and DATABUS.agent.MQTT's
        # loopback_telemetry both read it; none declared, none passed.
        if self.telemetry_port:
            environment["APK_TELEMETRY_PORT"] = str(self.telemetry_port)
        else:
            environment.pop("APK_TELEMETRY_PORT", None)
        return environment

    @property
    def running(self) -> bool:
        return self.process is not None

    @property
    def periodic(self) -> bool:
        return self.every_seconds is not None

    def report(self) -> dict:
        """What `/agents` says about this one."""
        return {
            "id": self.identifier,
            "title": self.title,
            "enabled": self.enabled,
            "running": self.running,
            "pid": self.process.pid if self.process else None,
            "startedAt": self.started_at,
            "starts": self.starts,
            "restarts": self.restarts,
            "failures": self.failures,
            "lastExitCode": self.last_exit_code,
            "lastExitAt": self.last_exit_at,
            "restartPolicy": self.restart_policy,
            "everySeconds": self.every_seconds,
            "argv": self.argv,
            # Alive is not serving (ROAD-3472): the agent's own loopback
            # telemetry, read by the counter. `running` with zero packets.
            "serving": self.serving,
        }


class Supervisor:
    """The roster, the loop that keeps it true, and the reaping PID 1 owes."""

    def __init__(self, roster_path: str):
        with open(roster_path, encoding="utf8") as roster_file:
            document = json.load(roster_file)
        self.agents = [SupervisedAgent(entry) for entry in document["agents"]]
        self.by_identifier = {agent.identifier: agent for agent in self.agents}
        self.owned_pids = {}
        self.shutting_down = False
        self.started_at = now_iso()
        self.lock = threading.Lock()
        self.instrument_manager = instrument_launcher.get_pod_manager(
            broker_host=BROKER_HOST, broker_port=BROKER_PORT
        )

    # -- process lifecycle ------------------------------------------------

    def spawn(self, agent: SupervisedAgent) -> None:
        try:
            process = subprocess.Popen(
                agent.argv,
                cwd=agent.working_directory,
                env=agent.child_environment(),
                stdout=None,
                stderr=None,
                # Its own session, so a stop reaches the helpers it spawned.
                start_new_session=True,
            )
        except OSError as failure:
            agent.failures += 1
            agent.last_exit_code = -1
            agent.last_exit_at = now_iso()
            agent.last_exit_monotonic = time.monotonic()
            agent.backoff_seconds = min(agent.backoff_seconds * 2, BACKOFF_CEILING_SECONDS)
            agent.next_start_at = time.monotonic() + agent.backoff_seconds
            self.log(agent.identifier, f"could not start: {failure}")
            return

        agent.process = process
        agent.started_at = now_iso()
        # The monotonic twin of `started_at`. The ISO stamp is what a reader
        # wants; a wall clock that steps (ntp, a suspend) is not what "has this
        # run long enough to forgive its backoff" may be measured against.
        agent.started_monotonic = time.monotonic()
        agent.starts += 1
        agent.termed_at = None
        self.owned_pids[process.pid] = agent
        self.log(agent.identifier, f"started pid {process.pid}: {' '.join(agent.argv)}")

    def reap(self) -> None:
        """Collect every child that has exited — ours and the orphans alike.

        This is the whole of PID 1's second job. An agent that spawns a helper
        and dies leaves that helper parented here; nothing else in this
        container would ever call wait() on it, and the process table fills with
        zombies over a long uptime.
        """
        while True:
            try:
                pid, status = os.waitpid(-1, os.WNOHANG)
            except ChildProcessError:
                return
            except OSError as failure:
                if failure.errno == errno.EINTR:
                    continue
                return
            if pid == 0:
                return
            agent = self.owned_pids.pop(pid, None)
            if agent is None:
                continue  # An orphan we inherited. Reaped, and that is all.
            self.record_exit(agent, os.waitstatus_to_exitcode(status))

    def record_exit(self, agent: SupervisedAgent, code: int) -> None:
        uptime = time.monotonic() - (agent.started_monotonic or time.monotonic())
        agent.process = None
        agent.last_exit_code = code
        agent.last_exit_at = now_iso()
        agent.last_exit_monotonic = time.monotonic()
        if code != 0:
            agent.failures += 1

        # A run that lasted is not evidence of a broken agent, so the backoff it
        # earned earlier is forgiven. Without this an agent that crashed twice at
        # boot would still be waiting a minute between restarts a week later.
        if uptime >= STABLE_AFTER_SECONDS:
            agent.backoff_seconds = BACKOFF_FIRST_SECONDS
        else:
            agent.backoff_seconds = min(agent.backoff_seconds * 2, BACKOFF_CEILING_SECONDS)

        self.log(agent.identifier, f"exited {code} after {uptime:.0f}s")

        if agent.periodic:
            agent.next_start_at = time.monotonic() + agent.every_seconds
        else:
            agent.next_start_at = time.monotonic() + agent.backoff_seconds
            if agent.starts > 0 and not agent.stop_requested:
                agent.restarts += 1

    def wants_to_run(self, agent: SupervisedAgent) -> bool:
        """Should this agent be running right now?"""
        if self.shutting_down or not agent.enabled or agent.stop_requested:
            return False
        if agent.running:
            return False
        if time.monotonic() < agent.next_start_at:
            return False
        if agent.starts == 0:
            return True
        if agent.periodic:
            return True
        if agent.restart_policy == "always":
            return True
        if agent.restart_policy == "on-failure":
            return agent.last_exit_code not in (0, None)
        return False

    def signal_group(self, agent: SupervisedAgent, number: int) -> None:
        if agent.process is None:
            return
        try:
            os.killpg(os.getpgid(agent.process.pid), number)
        except (ProcessLookupError, PermissionError):
            pass

    def stop(self, agent: SupervisedAgent) -> None:
        agent.stop_requested = True
        if agent.running and agent.termed_at is None:
            agent.termed_at = time.monotonic()
            self.signal_group(agent, signal.SIGTERM)
            self.log(agent.identifier, "SIGTERM")

    def start(self, agent: SupervisedAgent) -> None:
        agent.stop_requested = False
        agent.enabled = True
        agent.backoff_seconds = BACKOFF_FIRST_SECONDS
        agent.next_start_at = 0.0

    def enforce_stop_grace(self) -> None:
        """SIGKILL anything that ignored its SIGTERM."""
        for agent in self.agents:
            if agent.running and agent.termed_at is not None:
                if time.monotonic() - agent.termed_at > STOP_GRACE_SECONDS:
                    self.log(agent.identifier, "did not stop; SIGKILL")
                    self.signal_group(agent, signal.SIGKILL)
                    agent.termed_at = time.monotonic()

    # -- reporting --------------------------------------------------------

    def log(self, source: str, line: str) -> None:
        print(f"[{now_iso()}] [{source}] {line}", flush=True)

    def health(self) -> str:
        """`online`, `degraded` or `starting` — the AgentStatus vocabulary.

        `degraded` is claimed when an agent that should be up is not. That is
        the reading a fleet actually needs: a node whose orchestrator has been
        crash-looping for an hour is not offline, and reporting it as `online`
        because this process is fine would be the ghost the heartbeat contract
        exists to prevent.
        """
        if self.shutting_down:
            return "stopping"
        down = [a for a in self.agents if self.expected_up(a) and not a.running]
        if not down:
            return "online"
        if all(a.starts == 0 for a in down):
            return "starting"
        return "degraded"

    def expected_up(self, agent: SupervisedAgent) -> bool:
        """Is this agent one whose absence is a fault?

        Not the same question as `enabled`, and getting it wrong is how a node
        reports `degraded` forever. A periodic job is absent between runs by
        design; a `never` agent has done its work; and an `on-failure` agent
        that exited zero DECIDED to stop — spacenavigator finding no puck is the
        real case, and calling that a fault would train an operator to ignore
        the word.
        """
        if not agent.enabled or agent.stop_requested or agent.periodic:
            return False
        if agent.starts == 0:
            return agent.restart_policy != "never"
        if agent.restart_policy == "always":
            return True
        if agent.restart_policy == "on-failure":
            return agent.last_exit_code not in (0, None)
        return False

    def report(self) -> dict:
        return {
            "node": supervisor_agent_name(),
            "status": self.health(),
            # WHICH CODE IS ANSWERING. `/status` is this node's spokesman and the
            # healthcheck's target, so it is the surface an operator already has
            # open when the question "does the bench carry that fix" comes up.
            # Empty dict in a checkout -- see `build_stamp`. PLAN-856.01.
            "build": build_stamp(),
            "startedAt": self.started_at,
            "broker": broker_report(),
            "roster": ROSTER_PATH,
            "agents": [agent.report() for agent in self.agents],
            "instruments": self.instrument_manager.report(),
        }

    # -- the loop ---------------------------------------------------------

    def run(self) -> int:
        for number in (signal.SIGTERM, signal.SIGINT):
            signal.signal(number, self.on_stop_signal)

        self.log("supervisor", f"broker {BROKER_HOST}:{BROKER_PORT}")
        if BROKER_NAME_FAULT:
            # Loud, and BEFORE the agents start, because what follows otherwise
            # is a restart loop whose cause is one `getaddrinfo` away.
            self.log("supervisor", f"⚠️  BROKER HOST UNUSABLE — {BROKER_NAME_FAULT}")
            self.log("supervisor",
                     "    a host-networked node reaches its own broker at 127.0.0.1; "
                     "`host.docker.internal` is the bridge-networked stacks' name for it "
                     "and needs an `extra_hosts` entry this node correctly does not have. "
                     "Set APK_BAREMETAL_MQTT_HOST, not MQTT_HOST. (PLAN-351.01)")
        for agent in self.agents:
            self.log("supervisor",
                     f"{agent.identifier}: {'enabled' if agent.enabled else 'disabled'} — {agent.title}")

        last_reconcile = 0.0
        while True:
            self.reap()
            self.enforce_stop_grace()
            if self.shutting_down:
                if not any(agent.running for agent in self.agents):
                    self.log("supervisor", "all agents stopped")
                    return 0
            else:
                now = time.monotonic()
                if now - last_reconcile > 5.0:
                    last_reconcile = now
                    try:
                        self.instrument_manager.reconcile()
                    except Exception:
                        pass
                for agent in self.agents:
                    if self.wants_to_run(agent):
                        self.spawn(agent)
            time.sleep(0.5)

    def on_stop_signal(self, number, frame) -> None:
        if self.shutting_down:
            return
        self.shutting_down = True
        self.log("supervisor", f"signal {number}; stopping every agent and instrument container")
        for agent in self.agents:
            self.stop(agent)
        try:
            self.instrument_manager.stop_all()
        except Exception:
            pass


# Where this node SAYS what it found. Not under the protocol root: publishing a
# verdict of `live` beneath the topics the verdict is drawn from would make the
# census evidence for itself. `bus_watch.CENSUS_ROOT` holds the one copy.
CENSUS_ROOT = bus_client.CENSUS_ROOT


# ── IS A DESCRIBED PLUGIN STILL THERE? (PLAN-3431.01) ─────────────────────────
#
# `incoming/api` is RETAINED, so it outlives the process that wrote it: on
# 2026-10-31 the gateway listed Plugin-AES70 and Plugin-PLAYSTATION, both
# exited 143, as if they ran. The document cannot say whether its author is
# alive; the bus around it can.
#
# THE PULSE IS `incoming/telemetry`. Both runners (RUNNER/src/lib.rs,
# apk_plugin_runner.py) publish it UN-retained every `liveness.tick_s` while the
# process lives, so a delivery is proof of life at that moment and nothing on
# the broker can replay it after a death. Missing three ticks is dead
# (unreachable is dead). A plugin never seen ticking since this node started
# watching is not live either: nothing unverified is trusted.
#
# `incoming/state` IS JOINED, NOT TRUSTED. Its retained value is often the
# Last Will of an EARLIER death (`unavailable`) left standing under a process
# that restarted and only republishes state un-retained, and a running plugin
# that sees nothing says `unavailable` too (lib.rs's own word for it). So the
# state is reported beside the verdict, and an api grain cleared off the broker
# (departed) is dead outright.
PLUGIN_TICK_DEFAULT_S = 15      # both runners' TICK, when a document omits liveness.tick_s
PLUGIN_TICKS_MISSED = 3         # ticks a live plugin may miss before it reads dead
PLUGIN_TELEMETRY_LEAF = "telemetry"
PLUGIN_STATE_LEAF = "state"


def _iso_seconds(stamp):
    """Seconds since the epoch for a BusWatch `lastSeen`, or None."""
    if not stamp:
        return None
    try:
        return datetime.fromisoformat(str(stamp).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def _tick_fields(payload):
    """(`counters`, `state`, `reason`) of an `incoming/telemetry` payload.

    `state`/`reason` are present only when the runner says something the
    counters cannot -- today `stub` / "disabled in config" (`enabled = false`).
    """
    try:
        tick = json.loads(payload or "")
    except (ValueError, TypeError):
        tick = None
    if not isinstance(tick, dict):
        return None, None, None
    counters = tick.get("counters")
    state, reason = tick.get("state"), tick.get("reason")
    return (counters if isinstance(counters, dict) else None,
            state if isinstance(state, str) else None,
            reason if isinstance(reason, str) else None)


def plugin_documents_from(grains: dict, root: str, api_suffix: str, now: float = None) -> dict:
    """{token: document + `live` + `liveEvidence`} from BusWatch.protocol_grains().

    `root` is `APK.audio/System/Protocols/` and `api_suffix` `/incoming/api`.
    Every document carries `live` (bool); `liveEvidence` says what it was read
    from, so "dead" is never a bare word. Departed api grains are kept and
    marked dead rather than dropped: a stale document is shown and said to be
    stale, never hidden.
    """
    now = time.time() if now is None else now
    incoming = api_suffix.rsplit("/", 1)[0]          # `/incoming`
    found = {}
    for topic, grain in grains.items():
        if not topic.startswith(root) or not topic.endswith(api_suffix):
            continue
        token = topic[len(root):-len(api_suffix)]
        payload = grain.get("payload") or ""
        try:
            document = json.loads(payload)
            if not isinstance(document, dict):
                raise TypeError("not an object")
        except (ValueError, TypeError):
            # A payload that is not a JSON object is a plugin that published
            # something else to this leaf. Said, not swallowed -- silence here
            # would read as "that plugin has no API".
            document = {"token": token, "error": "payload is not a JSON object",
                        "raw": payload[:400]}

        liveness = document.get("liveness") if isinstance(document.get("liveness"), dict) else {}
        tick = liveness.get("tick_s")
        if not isinstance(tick, (int, float)) or isinstance(tick, bool) or tick <= 0:
            tick = PLUGIN_TICK_DEFAULT_S
        window = tick * PLUGIN_TICKS_MISSED

        base = root + token + incoming + "/"
        telemetry = grains.get(base + PLUGIN_TELEMETRY_LEAF) or {}
        state = grains.get(base + PLUGIN_STATE_LEAF) or {}
        seen = _iso_seconds(telemetry.get("lastSeen")) if telemetry else None
        age = None if seen is None else round(max(0.0, now - seen), 1)

        tick_counters, tick_state, tick_reason = _tick_fields(telemetry.get("payload"))

        if grain.get("departed"):
            live, reason = False, "incoming/api was cleared from the broker"
        elif seen is None:
            live, reason = False, "no incoming/telemetry since this node began watching"
        elif age > window:
            live, reason = False, "last incoming/telemetry %ss ago, past %d missed ticks (%ss)" % (
                age, PLUGIN_TICKS_MISSED, window)
        else:
            live, reason = True, "incoming/telemetry %ss ago" % age

        document["live"] = live
        document["liveEvidence"] = {
            "reason": reason,
            "telemetryLastSeen": telemetry.get("lastSeen"),
            "telemetryAgeS": age,
            # The tick's `counters` (ROAD-3478): what `serving_from_tick` reads
            # when the plugin's loopback cannot be reached from this host.
            "telemetryCounters": tick_counters,
            "telemetryState": tick_state,
            "telemetryReason": tick_reason,
            "windowS": window,
            "state": state.get("payload") if state and not state.get("departed") else None,
            "stateLastSeen": state.get("lastSeen") if state else None,
            "apiDeparted": bool(grain.get("departed")),
        }
        found[token] = document
    return found


class ProtocolPlane:
    """The census — standing, accumulating, and published back onto the bus.

    THE SUBSCRIPTION IS NEVER CLOSED. `bus_watch.BusWatch` connects once at boot
    and holds it for the life of the node, so the bus half of a census costs a
    dictionary copy rather than a three-second settle. That is what makes this
    plane continuous instead of a snapshot: the page can be read as fast as
    anyone cares to read it and every read is current.

    THE CACHE THAT REMAINS IS FOR THE TREE, NOT THE BUS. Twenty directories,
    twenty `config.ini` parses and a disagreement pass per request is real disk
    work that changes only when somebody edits a file, so it is held for a
    couple of seconds. `at` is still the moment of MEASUREMENT rather than of
    the request, so the age of what is on screen is always on screen.

    IT IS A PUBLISHER AS WELL AS A READER, and that is the point rather than a
    side effect: every census is published under `CENSUS_ROOT`, the watch is
    subscribed to `CENSUS_ROOT`, and the bus-to-SQLite agent is subscribed to
    everything. So a verdict taken here goes out, comes back, and lands in
    `mqtt_exchange.db` — the node reads its own voice and the record thickens
    every time it speaks. `bus_watch` keeps those deliveries in a separate
    table so the thickness rises and the VERDICTS do not.
    """

    def __init__(self, supervisor, ttl_seconds: float = 2.0):
        self.supervisor = supervisor
        self.ttl_seconds = ttl_seconds
        self.document = None
        self.taken_at = 0.0
        self.lock = threading.Lock()

        # The memory. Both are optional: a node whose state volume is read-only
        # still supervises, still censuses and still serves — it just forgets
        # when it restarts, and `sources.ledger` says so rather than pretending.
        # The same name the heartbeat reports under, so a subscriber joining
        # `System/Agents/baremetal-bench` and `System/Census/baremetal-bench`
        # is joining one node rather than correlating two spellings by hand.
        self.node = supervisor_agent_name()
        self.ledger = census_ledger.CensusLedger()
        self.verdicts = self.ledger.last_verdicts()

        # The will names this node's summary and says the census stopped. It
        # has to be built before the watch connects, which is why the node name
        # is resolved above rather than at the first publish.
        self.watch = bus_watch.BusWatch(
            BROKER_HOST, BROKER_PORT, ledger=self.ledger,
            will=("%s/%s/summary" % (CENSUS_ROOT, self.node),
                  {"schemaVersion": 1, "node": self.node, "stale": True,
                   "note": "the census that published the module topics under this"
                           " node is no longer connected; every verdict beside this"
                           " one is whatever it last said, not what is true now"}))
        # Resume the dough where the last run left it, BEFORE starting: a
        # thickness that resets to zero on every restart measures uptime, not
        # accumulation, and the whole point of the number is that it only rises.
        self.watch.thickness = self.ledger.resume_thickness()
        self.standing = self.watch.start()
        self.watch.add_listener(self.on_bus_message)

        # THE LAST THING WRITTEN, so the dough survives the gap between the
        # final rate sample and the stop. `atexit` rather than a signal handler
        # because the supervisor already owns SIGTERM and answers it by letting
        # `run()` return — which reaches here, and also covers the paths a
        # signal handler would not: an unhandled exception out of main, and a
        # `docker stop` that the shutdown loop completes normally.
        atexit.register(self.flush)

    def flush(self) -> None:
        """Persist the accumulator on the way out. Never raises: this runs
        during interpreter shutdown, where an exception is printed to a log
        nobody is reading and the exit code is already decided."""
        try:
            dough = self.watch.dough()
            self.ledger.flush_rate(dough["ratePerMinute"], dough["thickness"])
        except Exception:                             # noqa: BLE001
            pass

    def on_bus_message(self, topic: str, payload: str, retained: bool) -> None:
        """Observe discovery events and notify the instrument pod manager.

        A RETAINED MESSAGE IS HISTORY. It replays on subscribe at any age, so
        it may still create a record (a hint to try) but never verifies one;
        see instrument_launcher.VERIFIED_TTL_SECS.

        A PRESENCE DOCUMENT CARRIES NO IDENTITY (PLAN-3318.01): it is only
        lastOnline / lastOffline / lastDiscovered. Read as a device, it
        launched containers with no make, no model, no class
        (`apk-chromecast-44.44.44.156`, `APK_INSTRUMENT_MODEL=` empty). So
        every Discovery and Protocols message is folded into the manager's
        one join (discovered.py) and a device registers only once the join
        knows what it is — on whichever half arrives last. The join runs in
        `finally`, after the protocol-leaf path below, so a VISA object has
        already named its presence alias when its sighting registers.
        """
        if not hasattr(self.supervisor, "instrument_manager"):
            return
        mgr = self.supervisor.instrument_manager
        try:
            # 0. A hunter's LIVE telemetry tick is its proof of life, which is
            #    what lets the join's "online" re-verify a record that has no
            #    address to probe (instrument_launcher.HUNTER_FRESH_SECS).
            mgr.on_hunter_message(topic, bool(retained))
            # 1. Presence: APK.audio/Discovery/{proto}/{deviceId} — the join only.
            if topic.startswith(bus_client.DISCOVERY_ROOT + "/"):
                return

            # 2. Protocol device topics:
            if topic.startswith(bus_client.PROTOCOL_ROOT + "/") and "/Device/" in topic:
                parts = topic.split("/")
                # VISA device object: one retained JSON per device; empty = gone.
                visa = instrument_launcher.visa_device_object(parts, payload, retained=bool(retained))
                if visa is not None:
                    info, allow_create = visa
                    mgr.on_device_discovered(info, allow_create=allow_create)
                    return
                # Determine shape based on length:
                # 9 parts (legacy VISA leaves): .../Device/{family}/{model}/{dev_id}/{leaf}
                # 8 parts (Chromecast): .../Device/{type}/{dev_id}/{leaf}
                # 7 parts (Printers, Dante, AppleTV, etc.): .../Device/{dev_id}/{leaf}
                if len(parts) >= 9:
                    proto = parts[3]
                    family = parts[5]
                    model = parts[6]
                    dev_id = parts[7]
                    leaf = parts[8]
                elif len(parts) == 8:
                    proto = parts[3]
                    family = proto
                    model = ""
                    dev_id = parts[6]
                    leaf = parts[7]
                elif len(parts) == 7:
                    proto = parts[3]
                    family = proto
                    model = ""
                    dev_id = parts[5]
                    leaf = parts[6]
                else:
                    return

                if family.lower() in ("all_discovered", "alldiscovered", "all-discovered", "connectionmap"):
                    return
                if dev_id.lower() in {"event", "status", "lifecycle", "channels", "n-a", "state", "device", ""}:
                    return
                if dev_id.isdigit():
                    return
                if instrument_launcher.is_ignored_device(dev_id, proto):
                    return

                lookup_id = f"{model.lower()}-{dev_id.lower()}" if (dev_id.lower().startswith("dev") and model) else dev_id
                device_entry = mgr.instruments.get(lookup_id) or mgr.instruments.get(dev_id)
                info = device_entry.as_dict() if device_entry else {
                    "id": lookup_id, "family": family, "model": model, "protocol": proto, "raw_dev": dev_id
                }
                if leaf in ("resource", "addresses", "address", "ip"):
                    info["resource"] = payload.strip()
                    info["ip"] = payload.strip()
                elif leaf == "manufacturer":
                    info["make"] = payload.strip()
                elif leaf == "model":
                    info["model"] = payload.strip()
                elif leaf == "serial":
                    info["serial"] = payload.strip()
                elif leaf == "uuid":
                    info["uuid"] = payload.strip()
                elif leaf == "hostname":
                    info["hostname"] = payload.strip()
                elif leaf == "mac":
                    info["mac"] = payload.strip()
                elif leaf == "connected":
                    info["status"] = "online" if payload.strip() == "1" else "offline"
                elif leaf == "presence_topic":
                    info["presence_topic"] = payload.strip()
                elif leaf == "Write":
                    info["write_topic"] = topic
                elif leaf == "Read":
                    info["read_topic"] = topic

                info["_verified"] = not retained
                # ONLY AN ANNOUNCING LEAF MAY CREATE. Under Device/ the
                # depth is not fixed (the grammar's tail is a wildcard), so
                # parts[7] is a device id in the VISA shape and a LEAF in
                # every other — which is how one Chromecast became seven
                # containers. See DEVICE_ANNOUNCING_LEAVES.
                mgr.on_device_discovered(
                    info,
                    allow_create=instrument_launcher.leaf_may_create(leaf, model),
                )
                return
        except Exception:
            pass
        finally:
            # 3. The join: identity through the link, liveness from presence.
            if topic.startswith((bus_client.DISCOVERY_ROOT + "/", bus_client.PROTOCOL_ROOT + "/")):
                try:
                    mgr.on_join_message(topic, payload, verified=not retained)
                except Exception:
                    pass

    def host_process(self):
        """The agent whose process hosts every protocol thread.

        Every protocol crate is linked INTO the orchestrator and spawned as a
        thread by `workers/discovery.rs`; none is a process of its own. So the
        one row of the supervisor's roster that bears on protocol liveness is
        that agent's, and it is carried into the census rather than left for a
        reader to join by hand — the join is where a stopped orchestrator and a
        bus full of its retained topics get read as a healthy node.
        """
        agent = self.supervisor.by_identifier.get("orchestrator")
        if agent is None:
            return None
        report = agent.report()
        return {"id": report["id"], "running": report["running"], "pid": report["pid"],
                "startedAt": report["startedAt"], "restarts": report["restarts"],
                "note": "every protocol crate is a thread in this process, not a"
                        " process of its own"}

    def read(self, force: bool = False):
        with self.lock:
            fresh = self.document is not None and \
                (time.monotonic() - self.taken_at) < self.ttl_seconds
            if fresh and not force:
                return self.document
            document = protocol_census.census(
                BROKER_HOST, BROKER_PORT, host_process=self.host_process(),
                watch=self.watch if self.standing else None, ledger=self.ledger)
            self.document = document
            self.taken_at = time.monotonic()
        # OUTSIDE the lock. Recording writes SQLite and publishing writes the
        # socket; either one held here would make a slow disk or a slow broker
        # into a stalled `/protocols` for every other reader.
        self.record_flips(document)
        return document

    def record_flips(self, document) -> None:
        """Log every module that changed its mind, and say so on the bus.

        THE FIRST SIGHTING OF A MODULE IS A FLIP FROM `None`, and it is logged,
        because "AES70 was first seen announced-only at 07:14" is the row that
        makes the second one readable. What is NOT logged is a module whose
        verdict matches what the ledger already had — which is why the last
        verdicts are read back at boot: without that, every restart would write
        a flip for all twenty modules and the history would be a list of
        restarts wearing the costume of a list of changes.
        """
        # NOTHING IS LOGGED FROM AN UNSETTLED BUS. The retained set arrives
        # over the first seconds of a connection, so a census taken inside that
        # window sees `absent` for every module whose topics have not landed
        # yet — and the next one sees them appear. Logged, that is 38 rows
        # saying the bench changed its mind, written on every single restart.
        if not (self.standing and self.watch.settled()):
            return
        for module in document["modules"]:
            token = module["token"]
            verdict = module["verdict"]
            if self.verdicts.get(token) == verdict:
                continue
            was = self.verdicts.get(token)
            self.verdicts[token] = verdict
            self.ledger.record_flip(document["at"], token, was, verdict,
                                    module.get("because", ""))
            # An EVENT, so not retained: a retained flip would keep announcing
            # a change that happened once, long after the state it moved to has
            # been published as standing truth under `module/<token>`.
            self.watch.publish("%s/%s/flip" % (CENSUS_ROOT, self.node),
                               {"schemaVersion": 1, "at": document["at"],
                                "node": self.node, "module": token,
                                "from": was, "to": verdict,
                                "because": module.get("because", "")},
                               retain=False)

    def publish(self, document) -> None:
        """Put the census on the bus — the destination half of the plane.

        Retained, because these are standing facts about this node and a reader
        that connects after the census should get them at once rather than
        waiting for the next one. One topic per module rather than a single
        blob, so a subscriber can watch `…/module/AVB` alone; the summary
        carries the counts and the dough.
        """
        if not self.standing:
            return
        root = "%s/%s" % (CENSUS_ROOT, self.node)
        self.watch.publish("%s/summary" % root, {
            "schemaVersion": 1, "at": document["at"], "node": self.node,
            # Written every census so the key is always present: a reader that
            # had to treat "no `stale` key" as "not stale" would read a summary
            # from a version that never wrote one as live.
            "stale": False,
            "counts": document["counts"], "kinds": document["kinds"],
            "disagreements": len(document["disagreements"]),
            "modules": len(document["modules"]),
            "broker": document["sources"]["bus"].get("broker"),
            "tree": document["sources"]["tree"].get("path"),
            "dough": document.get("dough"),
        })
        for module in document["modules"]:
            self.watch.publish("%s/module/%s" % (root, module["token"]), {
                "schemaVersion": 1, "at": document["at"], "node": self.node,
                "module": module["token"], "kind": module["kind"],
                "verdict": module["verdict"], "because": module.get("because", ""),
                "evidence": module.get("evidence"),
                "disagreements": len(module.get("disagreements", [])),
            })
        self.watch.publish("%s/disagreements" % root, {
            "schemaVersion": 1, "at": document["at"], "node": self.node,
            "count": len(document["disagreements"]),
            "entries": document["disagreements"],
        })

    def run_forever(self) -> None:
        """The census loop — the thing that makes this never end.

        Taken on a beat whether or not anybody is looking, because the history
        and the dough are the reasons: a flip that happened while no browser
        was open is still a flip, and a plane that only measures when asked has
        a memory full of the times somebody happened to ask.
        """
        # Wait for the retained set before the FIRST census. Bounded, because a
        # broker that never comes up must not stop the loop from running: after
        # the grace the census is taken anyway and reports `settled: false`,
        # which is the honest answer and is visible on the page.
        deadline = time.monotonic() + 30.0
        while self.standing and not self.watch.settled() and time.monotonic() < deadline:
            time.sleep(0.5)

        while True:
            try:
                self.publish(self.read(force=True))
            except Exception as failure:              # noqa: BLE001
                self.supervisor.log("census", "census failed: %s" % failure)
            time.sleep(BEAT_INTERVAL_SECONDS)


class StatusRoutes(BaseHTTPRequestHandler):
    """`/api`, `/status`, `/agents`, `/protocols[/<token>][.json]`,
    `/x-nmos/node/v1.3/…`, and `POST /agents/<id>/{start,stop,restart}`."""

    supervisor = None
    plane = None
    nmos = None

    # ── THE ROUTE TABLE, AS DATA ──────────────────────────────────────────────
    #
    # Read by `GET /api` and by the two 404s, so what the node offers is said
    # ONCE. It was said twice before this existed — the GET refusal listed four
    # paths and the POST refusal listed none — and neither of them mentioned
    # that three of the four also answer a `.json` suffix.
    #
    # WHY THE NODE SERVES ITS OWN ROUTE TABLE AT ALL. The container manager
    # draws a pane per container listing the handles it answers on, and the
    # alternative to asking was a copy of this list inside the manager. That
    # copy is the defect `endpoints.sh`'s header spends four paragraphs on: the
    # port table was written out twice in one class and the two copies had
    # already drifted. A route table is longer and moves faster than a port
    # table, so the node answers for itself and the manager prints what it said.
    #
    # KEEP IT BESIDE `do_GET`/`do_POST`. It is a declaration, and a declaration
    # that stops matching the dispatcher below it is worse than none — it is
    # believed. The pairing is why the two are in one class rather than in a
    # module of their own.
    ROUTES = (
        {"method": "GET", "path": "/status",
         "what": "the supervisor's own report — node, uptime, broker, every agent"},
        {"method": "GET", "path": "/agents",
         "what": "the roster alone: pid, restarts, last exit, enabled"},
        {"method": "GET", "path": "/protocols",
         "what": "every protocol module and what it is ACTUALLY doing, as a page"},
        {"method": "GET", "path": "/protocols.json",
         "what": "the same census as the document the page is rendered from"},
        {"method": "GET", "path": "/protocols/<module>",
         "what": "one module in full — its sources, verdict and disagreements"},
        {"method": "GET", "path": "/protocols/<module>.json",
         "what": "that module as JSON"},
        {"method": "GET", "path": "/x-nmos/node/v1.3/",
         "what": "the AMWA IS-04 collections. sources, flows, senders and "
                 "receivers are empty and nmos_node.py says why"},
        {"method": "GET", "path": "/x-nmos/node/v1.3/self",
         "what": "this node as an IS-04 v1.3 Node resource"},
        {"method": "GET", "path": "/x-nmos/node/v1.3/devices",
         "what": "one IS-04 Device per agent, served here and registered "
                 "nowhere; add /<id> for one of them"},
        {"method": "GET", "path": "/api",
         "what": "this table"},
        {"method": "GET", "path": "/plugins",
         "what": "every plugin container's own description of itself — config, "
                 "broker, agents, liveness, topics. Read off the bus, not polled"},
        {"method": "GET", "path": "/plugins/<token>",
         "what": "one plugin in full, exactly as it described itself"},
        {"method": "GET", "path": "/plugins/<token>/<section>",
         "what": "one block of that description: config, broker, process, "
                 "liveness, build, topics, presence, selftest"},
        {"method": "POST", "path": "/plugins/<token>/refresh",
         "what": "ask that plugin to describe itself again now. The description "
                 "is retained, so this is only for a plugin whose state moved"},
        {"method": "GET", "path": "/instruments",
         "what": "discovered instruments and their dedicated docker containers in POD:APK_THICK"},
        {"method": "GET", "path": "/instruments/<id>",
         "what": "one instrument in full — identity, topics, container state"},
        {"method": "POST", "path": "/instruments/<id>/start",
         "what": "start container for one instrument"},
        {"method": "POST", "path": "/instruments/<id>/stop",
         "what": "stop container for one instrument"},
        {"method": "POST", "path": "/instruments/<id>/restart",
         "what": "restart container for one instrument"},
        {"method": "POST", "path": "/instruments/discover",
         "what": "trigger active discovery scan and launch containers for found instruments"},
        {"method": "POST", "path": "/agents/<id>/start",
         "what": "start one agent. NO AUTHENTICATION — the status server binds "
                 "the loopback for exactly this reason"},
        {"method": "POST", "path": "/agents/<id>/stop",
         "what": "stop one agent, and it stays stopped until asked otherwise"},
        {"method": "POST", "path": "/agents/<id>/restart",
         "what": "stop it and clear the backoff so the supervisor starts it again"},
    )

    def log_message(self, pattern, *arguments):
        return  # The supervisor's own log is the record; this one is noise.

    def reply(self, code: int, document, headers: tuple = ()) -> None:
        """A JSON document. `headers` is for the IS-04 surface — see do_GET."""
        body = json.dumps(document, indent=2).encode("utf8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(body)

    def reply_html(self, code: int, markup: str) -> None:
        body = markup.encode("utf8")
        self.send_response(code)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def protocols(self, token: str, as_json: bool):
        """`/protocols` and `/protocols/<token>`, in either representation.

        The two representations are one document. The HTML is rendered from
        exactly the object the `.json` suffix returns, so a page and a scrape
        of the same address cannot report different things — which is the
        failure this whole plane exists to make visible elsewhere.
        """
        if not CENSUS_AVAILABLE:
            # 501, not 404: the address is right and the node cannot answer it.
            # A 404 here would read as "this node has no protocols".
            message = "protocol census not available: %s" % CENSUS_IMPORT_ERROR
            if as_json:
                return self.reply(501, {"error": message})
            return self.reply_html(501, "<h1>%s</h1>" % message)

        document = self.plane.read()
        if not token:
            if as_json:
                return self.reply(200, document)
            return self.reply_html(200, protocol_pages.index(document))

        # Case-insensitive because the token in a URL is typed by a person and
        # four of these modules differ from their bus spelling only in case.
        wanted = token.lower()
        module = next((m for m in document["modules"] if m["token"].lower() == wanted), None)
        if module is None:
            module = next((m for m in document["modules"]
                           if (m.get("sectionToken") or "").lower() == wanted), None)
        if module is None:
            if as_json:
                return self.reply(404, {"error": "no such module", "token": token,
                                        "known": [m["token"] for m in document["modules"]]})
            return self.reply_html(404, protocol_pages.not_found(token, document))
        if as_json:
            return self.reply(200, module)
        return self.reply_html(200, protocol_pages.detail(document, module))

    # ── THE PLUGIN API GATEWAY ────────────────────────────────────────────────
    #
    # ONE HTTP DOOR ONTO TWENTY-SIX PLUGINS, and it polls none of them. Each
    # plugin publishes its whole self-description RETAINED at
    # `APK.audio/System/Protocols/<token>/incoming/api` (apk-plugin-runner's
    # api.rs); BusWatch is already subscribed to `APK.audio/System/Protocols/#`
    # and keeps every payload, so this reads a dict it already has.
    #
    # WHY NOT A PORT PER PLUGIN. The plugin containers are `network_mode: host`,
    # `read_only: true`, `cap_drop: [ALL]`. Twenty-six listeners on the host
    # would be twenty-six port assignments to keep in step with endpoints.sh,
    # and a plugin that could not bind would be a plugin with no API at all —
    # whereas a plugin that cannot reach the broker has no API and no anything
    # else either, so the bus adds no new way to fail.
    #
    # A STALE DOCUMENT IS SHOWN AND SAID TO BE STALE, never hidden: retained
    # means the description of a plugin that died is still on the bus, and
    # "what it last said about itself" is exactly what an operator asks about a
    # container that has gone quiet. `live` says which: it is joined in from
    # the plugin's own un-retained `incoming/telemetry` pulse, the api grain's
    # `departed` flag and its `incoming/state` (`plugin_documents_from`).
    # THE CONTRACT IS contracts/{rust,python}, REACHED THROUGH bus_client SINCE
    # THE 2026-10-30 AUDIT. `apkaudio_contracts` was not in the runtime image,
    # so these parts were spelled here; the image now stages it beside the node
    # and fails its build if bus_client cannot import it. The leaves come from
    # the contract's own constants.
    PLUGIN_ROOT = bus_client.PROTOCOL_ROOT + "/"
    PLUGIN_API_SUFFIX = "/" + bus_client.topics.DIR_INCOMING + "/" + bus_client.topics.LEAF_API          # retained
    PLUGIN_API_GET_SUFFIX = "/" + bus_client.topics.DIR_OUTGOING + "/" + bus_client.topics.LEAF_API_GET  # NOT retained

    def plugin_documents(self) -> dict:
        """{token: document} for every plugin that has described itself, each
        with `live` joined in (`plugin_documents_from`).

        Raises nothing. The caller checks `plugin_bus()` FIRST for the
        unreachable case — see the 503 in `plugins()`.
        """
        watch = self.plugin_bus()
        if watch is None:
            return {}
        return join_plugin_serving(plugin_documents_from(
            watch.protocol_grains(), self.PLUGIN_ROOT, self.PLUGIN_API_SUFFIX))

    def plugin_bus(self):
        """The BusWatch these documents are read out of, or None."""
        return self.plane.watch if self.plane else None

    def plugins(self, rest: str):
        """`/plugins`, `/plugins/<token>` and `/plugins/<token>/<section>`."""
        # 503 AND NOT AN EMPTY LIST. "I cannot reach the bus" and "the bus has
        # no plugins on it" are different news and must not render the same: an
        # empty 200 here would draw a bench with no plugins on a node whose
        # broker had simply gone, and the operator would go looking for the
        # plugins instead of for the broker.
        if self.plugin_bus() is None:
            return self.reply(503, {
                "error": "no bus connection",
                "message": "plugin descriptions are read from retained MQTT topics; "
                           "this node cannot reach its broker, so it cannot say "
                           "whether any plugin is there",
                "source": self.PLUGIN_ROOT + "+" + self.PLUGIN_API_SUFFIX,
            })
        documents = self.plugin_documents()
        parts = [segment for segment in rest.split("/") if segment]

        if not parts:
            return self.reply(200, {
                "count": len(documents),
                "liveCount": sum(1 for d in documents.values() if d.get("live")),
                # Live is not serving (ROAD-3472): how many have processed traffic.
                "servingCount": sum(1 for d in documents.values()
                                    if (d.get("serving") or {}).get("state") == "serving"),
                "source": "APK.audio/System/Protocols/+/incoming/api (retained)",
                "tokens": sorted(documents),
                "plugins": [documents[token] for token in sorted(documents)],
            })

        # Case-insensitive for the same reason `protocols` is: the token in a
        # URL is typed by a person.
        wanted = parts[0].lower()
        token = next((k for k in documents if k.lower() == wanted), None)
        if token is None:
            return self.reply(404, {"error": "no such plugin", "token": parts[0],
                                    "known": sorted(documents),
                                    "hint": "a plugin appears here once it has published "
                                            "incoming/api; a container that never started "
                                            "never did"})
        document = documents[token]
        if len(parts) == 1:
            return self.reply(200, document)

        section = parts[1]
        if section not in document:
            return self.reply(404, {"error": "no such section", "token": token,
                                    "section": section, "known": sorted(document)})
        value = document[section]
        # A section that is not itself an object would not be legal JSON at the
        # top level in older readers, so it is wrapped rather than returned bare.
        return self.reply(200, value if isinstance(value, dict) else {section: value})

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path in ("/", "/status"):
            return self.reply(200, self.supervisor.report())
        if path == "/agents":
            return self.reply(200, {"agents": [a.report() for a in self.supervisor.agents]})
        if path == "/api":
            # `supervisor.node` does not exist — the attribute of that name is
            # ProtocolPlane's — so this route raised on every call and answered
            # nothing at all, which is how a route table nobody could read
            # stayed wrong. The node's name comes from the report, once.
            return self.reply(200, {"component": "APK.audio BareMetal node supervisor",
                                    "node": self.supervisor.report()["node"],
                                    "routes": [dict(row) for row in self.ROUTES]})

        # The IS-04 node. Read-only, and CORS-open where the rest of this
        # server is not: a browser controller is the ordinary reader of a Node
        # API and it is served from another origin. Nothing that MUTATES this
        # node gains that header — the POSTs below stay same-origin.
        if path == "/x-nmos" or path.startswith("/x-nmos/"):
            status, document = nmos_node.route(path, self.nmos.snapshot())
            return self.reply(status, document,
                              (("Access-Control-Allow-Origin", "*"),))

        as_json = path.endswith(".json")
        if as_json:
            path = path[: -len(".json")]
        if path == "/protocols":
            return self.protocols("", as_json)
        if path == "/plugins":
            return self.plugins("")
        if path.startswith("/plugins/"):
            return self.plugins(path[len("/plugins/"):])
        if path == "/instruments":
            return self.reply(200, self.supervisor.instrument_manager.report())
        if path.startswith("/instruments/"):
            device_id = path[len("/instruments/"):].strip("/")
            inst = self.supervisor.instrument_manager.instruments.get(device_id)
            if inst is None:
                return self.reply(404, {"error": "no such instrument", "id": device_id})
            return self.reply(200, inst.as_dict())
        if path.startswith("/protocols/"):
            return self.protocols(path[len("/protocols/"):].strip("/"), as_json)
        return self.reply(404, {"error": "no such path", "path": self.path,
                                "paths": [row["path"] for row in self.ROUTES
                                          if row["method"] == "GET"],
                                "routes": [dict(row) for row in self.ROUTES]})

    def do_POST(self):
        parts = [segment for segment in self.path.split("/") if segment]
        if not parts:
            return self.reply(404, {"error": "no such path", "path": self.path})

        # ASK ONE PLUGIN TO DESCRIBE ITSELF AGAIN. `api_get` is a GESTURE in the
        # contract — published NOT retained — for the reason selftest_run is:
        # a retained press replays on every broker reconnect, and twenty-six
        # plugins re-describing themselves at once is a publish storm.
        # 202, not 200: the plugin answers on the bus in its own time, and the
        # answer is read back through GET /plugins/<token>.
        if parts[0] == "plugins" and len(parts) == 3 and parts[2] == "refresh":
            watch = StatusRoutes.plane.watch if StatusRoutes.plane else None
            if watch is None:
                return self.reply(503, {"error": "no bus connection",
                                        "message": "the node cannot reach the broker, "
                                                   "so it cannot ask the plugin anything"})
            documents = self.plugin_documents()
            wanted = parts[1].lower()
            token = next((k for k in documents if k.lower() == wanted), None)
            if token is None:
                return self.reply(404, {"error": "no such plugin", "token": parts[1],
                                        "known": sorted(documents)})
            topic = self.PLUGIN_ROOT + token + self.PLUGIN_API_GET_SUFFIX
            watch.publish(topic, "1", retain=False)
            return self.reply(202, {"accepted": "refresh", "token": token, "topic": topic})

        if parts[0] == "instruments":
            if len(parts) == 2 and parts[1] == "discover":
                if StatusRoutes.plane and StatusRoutes.plane.watch:
                    StatusRoutes.plane.watch.publish(
                        bus_client.PROTOCOL_ROOT + "/visa/Device/Rescan", "1", retain=False
                    )
                return self.reply(202, {"accepted": "discover", "message": "discovery sweep requested"})
            if len(parts) == 3:
                device_id = parts[1]
                action = parts[2]
                inst = self.supervisor.instrument_manager.instruments.get(device_id)
                if inst is None:
                    return self.reply(404, {"error": "no such instrument", "id": device_id})
                if action == "stop":
                    self.supervisor.instrument_manager.stop_instrument(device_id)
                elif action == "start":
                    self.supervisor.instrument_manager.start_instrument(device_id)
                elif action == "restart":
                    self.supervisor.instrument_manager.stop_instrument(device_id)
                    time.sleep(0.5)
                    self.supervisor.instrument_manager.start_instrument(device_id)
                else:
                    return self.reply(400, {"error": "start, stop or restart", "action": action})
                return self.reply(202, {"accepted": action, "instrument": inst.as_dict()})

        if len(parts) != 3 or parts[0] != "agents":
            return self.reply(404, {"error": "no such path", "path": self.path,
                                    "paths": [row["path"] for row in self.ROUTES
                                              if row["method"] == "POST"]})
        agent = self.supervisor.by_identifier.get(parts[1])
        if agent is None:
            return self.reply(404, {"error": "no such agent", "id": parts[1]})
        action = parts[2]
        if action == "stop":
            self.supervisor.stop(agent)
        elif action == "start":
            self.supervisor.start(agent)
        elif action == "restart":
            self.supervisor.stop(agent)
            agent.stop_requested = False
            agent.next_start_at = 0.0
        else:
            return self.reply(400, {"error": "start, stop or restart", "action": action})
        return self.reply(202, {"accepted": action, "agent": agent.report()})


def serve_status(supervisor: Supervisor) -> None:
    """Run the status server in a thread, or say why it is not running."""
    StatusRoutes.supervisor = supervisor
    StatusRoutes.plane = ProtocolPlane(supervisor) if CENSUS_AVAILABLE else None
    # The address an IS-04 client is told to come back to. A wildcard bind is
    # not an address — a node that advertised `href: http://0.0.0.0:8100/`
    # would be handing every controller a URL that resolves nowhere — so the
    # host name stands in for it, and the ordinary loopback bind names itself.
    advertised = socket.gethostname() if STATUS_BIND in ("0.0.0.0", "::", "") \
        else STATUS_BIND
    StatusRoutes.nmos = nmos_node.NodeView(supervisor, advertised, STATUS_PORT)
    try:
        server = ThreadingHTTPServer((STATUS_BIND, STATUS_PORT), StatusRoutes)
    except OSError as failure:
        supervisor.log("supervisor", f"status server not listening: {failure}")
        return
    supervisor.log("supervisor", f"status on http://{STATUS_BIND}:{STATUS_PORT}/status")
    supervisor.log("supervisor",
                   f"IS-04 node on http://{STATUS_BIND}:{STATUS_PORT}"
                   f"{nmos_node.BASE_PATH}/self — served, not registered")
    if CENSUS_AVAILABLE:
        supervisor.log("supervisor",
                       f"protocols on http://{STATUS_BIND}:{STATUS_PORT}/protocols")
        plane = StatusRoutes.plane
        supervisor.log("census", "bus watch %s · ledger %s" % (
            "standing on %s:%d" % (BROKER_HOST, BROKER_PORT) if plane.standing
            else "UNAVAILABLE (%s)" % (plane.watch.last_error or "no client"),
            plane.ledger.path if plane.ledger.ready
            else "UNWRITABLE (%s)" % plane.ledger.last_error))
        # The loop runs whether or not anyone opens the page — see run_forever.
        threading.Thread(target=plane.run_forever, daemon=True,
                         name="census").start()
    else:
        # Said out loud at boot rather than discovered at the address. A plane
        # that is quietly absent looks exactly like a node with no protocols.
        supervisor.log("supervisor", f"protocol census unavailable: {CENSUS_IMPORT_ERROR}")
    threading.Thread(target=server.serve_forever, daemon=True).start()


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
