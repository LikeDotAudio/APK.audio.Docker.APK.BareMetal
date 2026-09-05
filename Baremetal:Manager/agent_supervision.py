#!/usr/bin/env python3
"""The bare-metal agent supervisor — PID 1 of the terminal-node container.

Owns: reading `agents.json`, telling every agent where the bus is, starting it,
restarting it with backoff, running the periodic ones on their clock, and
answering for this node at four addresses:

    GET  /status              this process and its seven agents
    GET  /agents              the roster alone
    GET  /protocols           every protocol and discovery module, and the
                              disagreements between the sources describing them
    GET  /protocols/<module>  one module, all four sources, unreconciled
    POST /agents/<id>/{start,stop,restart}

Add `.json` to either protocol path for the document the HTML is rendered from.
It is the `supervisor` that `contracts/src/topics/tree.ts` already names as a
consumer of `APK.audio/System/Agents/{agent}`.

Must not: interpret an agent. Every agent finds its own devices, publishes its
own heartbeat and decides its own topics; this process only decides whether one
is running. Anything here that knows what an agent MEANS belongs in the agent.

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
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

try:
    import paho.mqtt.client as mqtt
    MQTT_AVAILABLE = True
except ImportError:  # The supervisor still supervises; it just says nothing.
    MQTT_AVAILABLE = False

# The protocol plane. Optional on purpose: supervising the seven agents is this
# process's job and must not stop because the census cannot be imported. When
# it is missing, `/protocols` says so at the address rather than 404ing, because
# "this node does not report protocols" and "this node has no protocols" are
# different sentences and only one of them is ever true here.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import node_paths

try:
    import protocol_census
    import protocol_pages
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

        override = override_for(self.identifier)
        self.enabled = declaration.get("enabled", True) if override is None else override

        self.process = None
        self.started_at = None
        self.started_monotonic = None
        self.last_exit_code = None
        self.last_exit_at = None
        self.starts = 0
        self.restarts = 0
        self.failures = 0
        self.backoff_seconds = BACKOFF_FIRST_SECONDS
        self.next_start_at = 0.0
        self.stop_requested = False
        self.termed_at = None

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
            "startedAt": self.started_at,
            "broker": {"host": BROKER_HOST, "port": BROKER_PORT},
            "roster": ROSTER_PATH,
            "agents": [agent.report() for agent in self.agents],
        }

    # -- the loop ---------------------------------------------------------

    def run(self) -> int:
        for number in (signal.SIGTERM, signal.SIGINT):
            signal.signal(number, self.on_stop_signal)

        self.log("supervisor", f"broker {BROKER_HOST}:{BROKER_PORT}")
        for agent in self.agents:
            self.log("supervisor",
                     f"{agent.identifier}: {'enabled' if agent.enabled else 'disabled'} — {agent.title}")

        while True:
            self.reap()
            # Every iteration, not only while shutting down: a stop asked for
            # over `/agents/<id>/stop` has the same ten seconds and the same
            # SIGKILL as one asked for by `docker stop`. Running this only in
            # the shutdown branch left an agent that ignores SIGTERM sitting
            # there indefinitely, with the roster reporting it as stopping.
            self.enforce_stop_grace()
            if self.shutting_down:
                if not any(agent.running for agent in self.agents):
                    self.log("supervisor", "all agents stopped")
                    return 0
            else:
                for agent in self.agents:
                    if self.wants_to_run(agent):
                        self.spawn(agent)
            time.sleep(0.5)

    def on_stop_signal(self, number, frame) -> None:
        if self.shutting_down:
            return
        self.shutting_down = True
        self.log("supervisor", f"signal {number}; stopping every agent")
        for agent in self.agents:
            self.stop(agent)


class ProtocolPlane:
    """The census, taken on demand and held briefly.

    CACHED BECAUSE THE MEASUREMENT COSTS SECONDS. `protocol_census.read_bus`
    holds a subscription open for a settle time, and a page that paid that on
    every request would make a browser refresh look like a hung node — and a
    dashboard polling it would keep a connection to the broker permanently
    open for no new information.

    NOT CACHED LONGER THAN THE HEARTBEAT INTERVAL, so what this serves can
    never be more than one beat behind what the bus would say. `at` in the
    document is the moment of MEASUREMENT, never the moment of the request,
    so a reader can always see the age of what it is being shown.
    """

    def __init__(self, supervisor, ttl_seconds: float = float(BEAT_INTERVAL_SECONDS)):
        self.supervisor = supervisor
        self.ttl_seconds = ttl_seconds
        self.document = None
        self.taken_at = 0.0
        self.lock = threading.Lock()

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
            self.document = protocol_census.census(
                BROKER_HOST, BROKER_PORT, host_process=self.host_process())
            self.taken_at = time.monotonic()
            return self.document


class StatusRoutes(BaseHTTPRequestHandler):
    """`/status`, `/agents`, `/protocols[/<token>][.json]`, and
    `POST /agents/<id>/{start,stop,restart}`."""

    supervisor = None
    plane = None

    def log_message(self, pattern, *arguments):
        return  # The supervisor's own log is the record; this one is noise.

    def reply(self, code: int, document: dict) -> None:
        body = json.dumps(document, indent=2).encode("utf8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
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

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path in ("/", "/status"):
            return self.reply(200, self.supervisor.report())
        if path == "/agents":
            return self.reply(200, {"agents": [a.report() for a in self.supervisor.agents]})

        as_json = path.endswith(".json")
        if as_json:
            path = path[: -len(".json")]
        if path == "/protocols":
            return self.protocols("", as_json)
        if path.startswith("/protocols/"):
            return self.protocols(path[len("/protocols/"):].strip("/"), as_json)
        return self.reply(404, {"error": "no such path", "path": self.path,
                                "paths": ["/status", "/agents", "/protocols",
                                          "/protocols/<module>"]})

    def do_POST(self):
        parts = [segment for segment in self.path.split("/") if segment]
        if len(parts) != 3 or parts[0] != "agents":
            return self.reply(404, {"error": "no such path", "path": self.path})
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
    try:
        server = ThreadingHTTPServer((STATUS_BIND, STATUS_PORT), StatusRoutes)
    except OSError as failure:
        supervisor.log("supervisor", f"status server not listening: {failure}")
        return
    supervisor.log("supervisor", f"status on http://{STATUS_BIND}:{STATUS_PORT}/status")
    if CENSUS_AVAILABLE:
        supervisor.log("supervisor",
                       f"protocols on http://{STATUS_BIND}:{STATUS_PORT}/protocols")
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
    presence_topic = f"APK.audio/System/Agents/{agent_name}"
    counters_topic = f"APK.audio/System/Counters/{agent_name}"
    connected_at = supervisor.started_at

    def beat():
        client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2) \
            if hasattr(mqtt, "CallbackAPIVersion") else mqtt.Client()
        client.will_set(presence_topic, json.dumps({
            "schemaVersion": 1, "agent": agent_name, "status": "offline",
            "startedAt": connected_at, "lastBeat": connected_at,
        }), qos=1, retain=True)
        while True:
            try:
                client.connect(BROKER_HOST, BROKER_PORT, keepalive=30)
                client.loop_start()
                break
            except OSError:
                time.sleep(5)
        while True:
            beat_at = now_iso()
            client.publish(presence_topic, json.dumps({
                "schemaVersion": 1, "agent": agent_name,
                "status": supervisor.health(),
                "startedAt": connected_at, "lastBeat": beat_at,
                "host": socket.gethostname(), "pid": os.getpid(),
            }), qos=1, retain=True)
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


def main() -> int:
    if not os.path.exists(ROSTER_PATH):
        print(f"supervisor: no roster at {ROSTER_PATH}", file=sys.stderr)
        return 2
    os.makedirs(os.path.join(STATE_DIRECTORY, "interfaces"), exist_ok=True)
    supervisor = Supervisor(ROSTER_PATH)
    serve_status(supervisor)
    publish_presence(supervisor)
    return supervisor.run()


if __name__ == "__main__":
    sys.exit(main())
