#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The roster as an AMWA IS-04 node — the same agents, said in NMOS.

Owns: turning `Supervisor.report()` into IS-04 v1.3 resources, and the routing
table that serves them beside `/status`:

    GET /x-nmos/node/v1.3/self          this machine, as a Node
    GET /x-nmos/node/v1.3/devices       one Device per agent on the roster
    GET /x-nmos/node/v1.3/devices/<id>  one of them
    GET /x-nmos/node/v1.3/sources       and flows, senders, receivers: `[]`

Must not: supervise anything, and must not register anything. `route()` is a
pure function of a snapshot so the whole surface is testable without a socket —
`test/check-nmos-node.py` is that test.

SERVED, NEVER REGISTERED. `Server:Discovery:NMOS/bridge/src/element.rs` holds
the rule that an agent is not a device: its test asserts that
`APK.audio/System/Agents/nmos` yields no element, so that a software agent
cannot turn up in a plant controller's device list beside a real oscilloscope.
Nothing here breaks that rule, because nothing here POSTs to a Registration
API. These Devices exist at this node's own address only — the loopback — and a
controller sees them by being pointed at this node deliberately. A later
session that adds registration is answering to that rule, not to this file.

WHY EVERY COLLECTION UNDER `devices` IS EMPTY. A Sender needs a transport and a
topic, and this process is forbidden to know either: `agent_supervision.py`'s
contract says every agent decides its own topics and this one decides only
whether it is running. A sender per agent would be this file asserting
something only the agent can say. So: Devices, and nothing beneath them. The
collections still answer `[]` rather than 404, because "this node has no
senders" and "this node does not implement senders" are different sentences and
only the first one is true.

WHY THE LADDER STARTS AT `/x-nmos`. nmos-cpp answers `/` with `["x-nmos/"]`.
Here `/` is the supervisor's status document — the compose healthcheck reads it
and the container manager prints it — and that predates this surface, so the
ladder starts one rung down. `api.endpoints` is what a v1.3 client actually
builds its URLs from and it names this host and port; the missing rung is the
one only a person typing the address by hand would walk, and `/api` lists these
paths for that person.

THE IDS ARE THE ONES THE RUST BRIDGE WOULD DERIVE. `bridge/src/ids.rs` hashes
`<kind>:<key>` into UUIDv5 under a namespace itself derived as v5 of the DNS
namespace over `apk.audio`, so that a restart updates a registration instead of
duplicating it. Same namespace, same kind prefix, same algorithm here — a node
and a bridge naming the same thing agree on its id rather than producing two
rows for it. The test asserts the namespace against a literal, so a drift in
either implementation is caught where it happens.

THE VERSION MOVES ONLY WHEN THE AGENT DOES. An IS-04 `version` is how a reader
tells a changed resource from an unchanged one. Stamping the clock on every
request would make a poller see the whole roster change every poll, which is
the same defect as a heartbeat that never says anything new. So each resource
is fingerprinted and keeps its version until its own fields change.
"""
from __future__ import annotations

import json
import socket
import time
import uuid

# The IS-04 version this node speaks. One constant, because the path, the
# `api.versions` list and the ladder's last rung must be the same string.
API_VERSION = "v1.3"
BASE_PATH = f"/x-nmos/node/{API_VERSION}"

# Order matters: this is what `<base>/` lists, and a controller walks it.
COLLECTIONS = ("devices", "sources", "flows", "senders", "receivers")

# An agent is not a media device and this URN says so out loud. IS-04 registers
# `generic` and `pipeline` and permits vendor URNs; calling a supervised process
# `urn:x-nmos:device:generic` would be the shortest lie available here.
DEVICE_TYPE = "urn:x-apk.audio:device:agent"

# The Device's control href is the supervisor's own agent endpoint, which takes
# POST start/stop/restart. It is a real address — the bridge's rule is that a
# fabricated control href 404s on first use — and it is unauthenticated, which
# is why the status server binds the loopback. See APK_STATUS_BIND.
CONTROL_TYPE = "urn:x-apk.audio:control:agent-supervisor/v1.0"
SERVICE_TYPE = "urn:x-apk.audio:service:supervisor/v1.0"


def namespace() -> uuid.UUID:
    """The project's UUID namespace, derived rather than pasted. See ids.rs."""
    return uuid.uuid5(uuid.NAMESPACE_DNS, "apk.audio")


def resource_id(kind: str, key: str) -> str:
    """The id for one IS-04 resource of `kind` naming `key`.

    `kind` is the singular resource type — `node`, `device`. It is inside the
    hash so that one thing's Node id and Device id cannot collide.
    """
    return str(uuid.uuid5(namespace(), f"{kind}:{key}"))


def version_now() -> str:
    """`<seconds>:<nanoseconds>`, the IS-04 version string."""
    now = time.time_ns()
    return f"{now // 1_000_000_000}:{now % 1_000_000_000}"


def agent_state(supervisor, agent) -> str:
    """One word for what this agent is doing, from the supervisor's own model.

    Not a second opinion: `expected_up()` is the function that decides whether
    an absence is a fault, and it is the only thing here that decides `down`.
    A periodic job between runs and a crash-looping orchestrator both read as
    "not running" in the roster and they are not the same fact.
    """
    if agent.running:
        return "running"
    if not agent.enabled:
        return "disabled"
    if agent.stop_requested:
        return "stopped"
    if supervisor.expected_up(agent):
        return "down"
    if agent.periodic:
        return "idle"
    return "finished" if agent.starts else "stopped"


def _tag(value) -> list:
    """An IS-04 tag value is an array of strings, always."""
    return [value if isinstance(value, str) else json.dumps(value)]


class NodeView:
    """The supervisor, rendered as IS-04, with versions that hold still.

    Holds the version cache and nothing else — every resource is built fresh
    from `supervisor` on each read, so this view cannot drift from `/status`.
    """

    def __init__(self, supervisor, host: str, port: int, hostname: str = ""):
        self.supervisor = supervisor
        self.host = host
        self.port = port
        self.hostname = hostname or socket.gethostname()
        self._versions: dict = {}

    # -- identity ---------------------------------------------------------

    @property
    def node_key(self) -> str:
        """What the node id is derived from.

        The address is in it for the reason `nmos.rs` gives: two supervisors on
        one host, or one moved to another port, are two nodes and must not
        share an id. The node NAME is in it too, because that is what the bench
        calls this machine and it survives a port change.
        """
        return f"baremetal:{self.supervisor.report()['node']}@{self.host}:{self.port}"

    @property
    def href(self) -> str:
        return f"http://{self.host}:{self.port}/"

    def _versioned(self, kind: str, resource: dict) -> dict:
        """Insert `version`, moving it only if the rest of the resource moved."""
        fingerprint = json.dumps(resource, sort_keys=True)
        held = self._versions.get((kind, resource["id"]))
        if held is None or held[0] != fingerprint:
            held = (fingerprint, version_now())
            self._versions[(kind, resource["id"])] = held
        ordered = {"id": resource["id"], "version": held[1]}
        ordered.update({k: v for k, v in resource.items() if k != "id"})
        return ordered

    # -- resources --------------------------------------------------------

    def services(self) -> list:
        """The addresses this node answers that are not part of IS-04.

        A controller cannot do anything with them, and that is fine: `services`
        exists so a node can say what else it offers, and the alternative is an
        operator finding `/protocols` in a source file.
        """
        return [{"href": f"{self.href}{path}", "type": SERVICE_TYPE}
                for path in ("status", "agents", "protocols", "api")]

    def node(self) -> dict:
        report = self.supervisor.report()
        resource = {
            "id": resource_id("node", self.node_key),
            "label": report["node"],
            "description": "APK.audio bare-metal terminal node — its supervised "
                           "agent roster, as IS-04 Devices.",
            "tags": {
                "apk.audio/node-status": _tag(report["status"]),
                "apk.audio/started-at": _tag(report["startedAt"] or ""),
                "apk.audio/broker": _tag("%s:%d" % (report["broker"]["host"],
                                                    report["broker"]["port"])),
                "apk.audio/roster": _tag(report["roster"]),
            },
            # Deprecated in v1.3 and still required by the schema; it is the
            # same address `api.endpoints` names, which is what a v1.3 client
            # reads.
            "href": self.href,
            "hostname": self.hostname,
            "api": {
                "versions": [API_VERSION],
                "endpoints": [{"host": self.host, "port": self.port,
                               "protocol": "http"}],
            },
            "caps": {},
            "services": self.services(),
            # Both empty, and both honest. This node advertises no PTP clock of
            # its own, and its NICs are reported by `Manager.py interfaces`
            # rather than claimed here — a fabricated `eth0` would be read as a
            # routable network attachment for media that does not exist.
            "clocks": [],
            "interfaces": [],
        }
        return self._versioned("node", resource)

    def device(self, agent) -> dict:
        report = agent.report()
        state = agent_state(self.supervisor, agent)
        tags = {
            "apk.audio/agent-id": _tag(report["id"]),
            "apk.audio/agent-state": _tag(state),
            "apk.audio/enabled": _tag("true" if report["enabled"] else "false"),
            "apk.audio/restart-policy": _tag(report["restartPolicy"]),
            "apk.audio/starts": _tag(str(report["starts"])),
            "apk.audio/restarts": _tag(str(report["restarts"])),
            "apk.audio/failures": _tag(str(report["failures"])),
            # IS-04's own grouping tag, so a controller that knows nothing
            # about `apk.audio/*` still draws this node's agents together.
            "urn:x-nmos:tag:grouphint/v1.0": _tag(
                "%s:%s" % (self.supervisor.report()["node"], report["id"])),
        }
        # Absent rather than empty: a pid of `null` and no pid at all are the
        # same fact, and a tag reading "None" is worse than no tag.
        if report["pid"] is not None:
            tags["apk.audio/pid"] = _tag(str(report["pid"]))
        if report["startedAt"]:
            tags["apk.audio/started-at"] = _tag(report["startedAt"])
        if report["lastExitCode"] is not None:
            tags["apk.audio/last-exit-code"] = _tag(str(report["lastExitCode"]))
            tags["apk.audio/last-exit-at"] = _tag(report["lastExitAt"] or "")
        if report["everySeconds"] is not None:
            tags["apk.audio/every-seconds"] = _tag(str(report["everySeconds"]))

        resource = {
            "id": resource_id("device", f"{self.node_key}/{report['id']}"),
            "label": report["id"],
            "description": report["title"],
            "tags": tags,
            "node_id": resource_id("node", self.node_key),
            "type": DEVICE_TYPE,
            # Deprecated in v1.3, and empty because there is nothing to name;
            # see the header for why this node registers no endpoints.
            "senders": [],
            "receivers": [],
            "controls": [{"href": f"{self.href}agents/{report['id']}/",
                          "type": CONTROL_TYPE}],
        }
        return self._versioned("device", resource)

    def snapshot(self) -> dict:
        """Everything this node currently says about itself."""
        devices = [self.device(agent) for agent in self.supervisor.agents]
        return {
            "node": self.node(),
            "devices": {device["id"]: device for device in devices},
            "sources": {},
            "flows": {},
            "senders": {},
            "receivers": {},
        }


def not_found(path: str) -> tuple:
    """A body, not a bare status: an operator staring at a 404 from a node they
    just pointed a controller at needs to see which path was asked for."""
    return 404, {"code": 404, "error": "not found", "debug": path}


def route(path: str, snapshot: dict) -> tuple:
    """The whole routing table, as `(status, body)` and without a socket.

    Query strings are the caller's problem to strip. Trailing slashes are not:
    `?paging.limit=` is a Query API parameter a client may send here out of
    habit, and both spellings of a collection are the same collection.
    """
    trimmed = path.rstrip("/")
    if trimmed == "/x-nmos":
        return 200, ["node/"]
    if trimmed == "/x-nmos/node":
        return 200, [f"{API_VERSION}/"]
    if not trimmed.startswith(BASE_PATH):
        return not_found(path)

    rest = trimmed[len(BASE_PATH):].lstrip("/")
    if not rest:
        return 200, ["self/"] + [f"{name}/" for name in COLLECTIONS]
    if rest == "self":
        return 200, snapshot["node"]

    name, _, identifier = rest.partition("/")
    collection = snapshot.get(name) if name in COLLECTIONS else None
    if collection is None:
        return not_found(path)
    if not identifier:
        return 200, list(collection.values())
    resource = collection.get(identifier)
    if resource is None:
        return not_found(path)
    return 200, resource
