# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""SupervisedAgent and Supervisor: PID 1's roster, its processes and their exits.

Split out of agent_supervision.py (ROAD-3756), which re-exports every name
here, so `agent_supervision.<name>` answers as before.
"""
from __future__ import annotations

import errno
import json
import os
import signal
import subprocess
import threading
import time

import instrument_launcher
from agent_serving import periodic_report, serving_report
from supervisor_config import (
    BACKOFF_CEILING_SECONDS,
    BACKOFF_FIRST_SECONDS,
    BROKER_HOST,
    BROKER_NAME_FAULT,
    BROKER_PORT,
    ROSTER_PATH,
    STABLE_AFTER_SECONDS,
    STATE_DIRECTORY,
    STOP_GRACE_SECONDS,
    broker_report,
    build_stamp,
    now_iso,
    override_for,
    supervisor_agent_name,
)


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
