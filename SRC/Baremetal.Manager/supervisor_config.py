# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The supervisor's settings and the small rules that read them: the roster,
the broker, the status bind, backoff, the build stamp, the presence document.

Split out of agent_supervision.py (ROAD-3756), which re-exports every name
here, so `agent_supervision.<name>` answers as before.
"""
from __future__ import annotations

import os
import re
import socket
from datetime import datetime, timezone

# paho and the broker credentials come through bus_client, the node's one
# client adapter (it says MQTT_AVAILABLE False when paho is absent — the
# supervisor still supervises; it just says nothing).
import bus_client  # noqa: F401 — puts contracts/python on the path for the next line
# The five-state rule (ROAD-3472). Importable because bus_client put
# contracts/python on the path; the image stages the whole package.
from apkaudio_contracts import baremetal_telemetry
# agent_supervision put this directory on sys.path before importing this.
import node_paths

# The protocol plane. Optional on purpose: supervising the seven agents is this
# process's job and must not stop because the census cannot be imported. When
# it is missing, `/protocols` says so at the address rather than 404ing, because
# "this node does not report protocols" and "this node has no protocols" are
# different sentences and only one of them is ever true here.
# agent_supervision, protocol_plane and status_routes read CENSUS_AVAILABLE
# from here.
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
