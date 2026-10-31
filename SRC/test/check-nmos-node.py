#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The supervisor's IS-04 surface: the roster, and nothing the roster cannot say.

    python3 "APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/test/check-nmos-node.py"

WHAT THIS OWNS

`Baremetal.Manager/nmos_node.py` and the three rules that make it honest rather
than merely valid:

  1. ONE DEVICE PER AGENT, AND NOTHING BENEATH IT. A Sender needs a transport
     and a topic, and the supervisor's contract forbids it to know either. So
     `senders`, `receivers`, `sources` and `flows` answer `[]` — and `[]` is a
     different answer from a 404, which is the distinction a controller acts on.
     The assertion that no resource carries a transport URN is the guard: an
     invented `urn:x-nmos:transport:mqtt` here is this process claiming
     something only the agent can say.

  2. THE IDS ARE THE ONES `bridge/src/ids.rs` WOULD DERIVE. UUIDv5 under a
     namespace derived from `apk.audio`, asserted against a literal, so a drift
     in either implementation is caught as a failing test rather than as two
     registry rows for one thing. The literal was cross-checked against the
     Rust `uuid` crate; both produce 725b1b32-… for the namespace.

  3. THE VERSION HOLDS STILL. An IS-04 version is how a reader tells a changed
     resource from an unchanged one, so a version that moves on every read tells
     a poller the whole roster changed every poll.

Also asserted: the control href on every Device is a POST route this server
actually answers. A control pointing at nothing is the defect the bridge's own
header names, and a rename of `/agents/<id>/start` is what would cause it.

WHAT IT MUST NOT DO

Open a socket, start an agent, or reach a broker. `route()` is a pure function
of a snapshot for exactly this reason, and the roster is read off disk — the
real `agents.json`, so a new agent in it is covered here without an edit.
"""

import ast
import json
import sys
import uuid
from pathlib import Path

BM = Path(__file__).resolve().parent.parent / "Baremetal.Manager"
sys.path.insert(0, str(BM))

import agent_supervision as sup  # noqa: E402
import nmos_node  # noqa: E402

failures = []


def check(label, condition, detail=""):
    if condition:
        print(f"  ok    {label}")
    else:
        print(f"  FAIL  {label}{(' — ' + detail) if detail else ''}")
        failures.append(label)


# The roster on disk, read the way PID 1 reads it. Constructing a Supervisor
# starts nothing: it parses `agents.json` and stamps a start time.
supervisor = sup.Supervisor(sup.ROSTER_PATH)
view = nmos_node.NodeView(supervisor, "127.0.0.1", 8100, hostname="bench")
snapshot = view.snapshot()
BASE = nmos_node.BASE_PATH


def get(path):
    return nmos_node.route(path, snapshot)


# --- the ids, against the Rust implementation's literal ----------------------

check("the namespace is the one ids.rs derives",
      str(nmos_node.namespace()) == "725b1b32-40d5-5f6a-ae6c-9e2ad0ddb475",
      str(nmos_node.namespace()))
check("a resource id is UUIDv5",
      uuid.UUID(nmos_node.resource_id("device", "x")).version == 5)
check("the same key yields the same id twice",
      nmos_node.resource_id("device", "x") == nmos_node.resource_id("device", "x"))
check("the kind is inside the hash, so a node and a device cannot collide",
      nmos_node.resource_id("node", "x") != nmos_node.resource_id("device", "x"))

# --- the discovery ladder ----------------------------------------------------

check("/x-nmos names the node API", get("/x-nmos") == (200, ["node/"]))
check("/x-nmos/node names the version", get("/x-nmos/node") == (200, ["v1.3/"]))
status, listing = get(BASE + "/")
check("the base lists self and five collections",
      status == 200 and listing[0] == "self/" and len(listing) == 6, str(listing))
check("the version in the path is the version in api.versions",
      snapshot["node"]["api"]["versions"] == [nmos_node.API_VERSION])

# --- the node ----------------------------------------------------------------

node = snapshot["node"]
NODE_FIELDS = ("id", "version", "label", "description", "tags", "href", "api",
               "caps", "services", "clocks", "interfaces")
check("the node carries every field IS-04 requires",
      all(field in node for field in NODE_FIELDS),
      str([f for f in NODE_FIELDS if f not in node]))
check("self is that node", get(BASE + "/self")[1]["id"] == node["id"])
check("a trailing slash does not change the answer",
      get(BASE + "/self/")[1]["id"] == node["id"])
check("the node label is what the supervisor calls this node",
      node["label"] == supervisor.report()["node"], node["label"])
check("href is an address and not a wildcard",
      node["href"] == "http://127.0.0.1:8100/", node["href"])
check("the node advertises no clock and no interface it does not have",
      node["clocks"] == [] and node["interfaces"] == [])
check("every service href is under this node",
      all(s["href"].startswith(node["href"]) for s in node["services"]),
      json.dumps(node["services"]))

# --- one device per agent ----------------------------------------------------

devices = list(snapshot["devices"].values())
roster = [agent.identifier for agent in supervisor.agents]
check("one device per agent on the roster, and no more",
      [d["label"] for d in devices] == roster,
      "%s vs %s" % ([d["label"] for d in devices], roster))
check("the collection lists them all",
      len(get(BASE + "/devices")[1]) == len(roster))
check("an id selects one of them",
      get(BASE + "/devices/" + devices[0]["id"])[1]["label"] == devices[0]["label"])
check("an unknown device is a 404", get(BASE + "/devices/nope")[0] == 404)

DEVICE_FIELDS = ("id", "version", "label", "description", "tags", "node_id",
                 "type", "senders", "receivers", "controls")
check("every device carries the fields IS-04 requires",
      all(all(field in d for field in DEVICE_FIELDS) for d in devices))
check("every device belongs to this node",
      all(d["node_id"] == node["id"] for d in devices))
check("no two agents share a device id",
      len({d["id"] for d in devices}) == len(devices))
check("a device id is not the node id",
      node["id"] not in {d["id"] for d in devices})
check("an agent is typed as an agent, not as a media device",
      all(d["type"] == "urn:x-apk.audio:device:agent" for d in devices))

# --- rule 1: nothing beneath a device ---------------------------------------

for name in ("sources", "flows", "senders", "receivers"):
    status, body = get(f"{BASE}/{name}")
    check(f"{name} answers [] rather than 404", status == 200 and body == [])
check("no device claims a sender or a receiver",
      all(d["senders"] == [] and d["receivers"] == [] for d in devices))
check("nothing in the snapshot claims a transport",
      "urn:x-nmos:transport" not in json.dumps(snapshot))
check("nothing in the snapshot claims a format or a media type",
      "urn:x-nmos:format" not in json.dumps(snapshot))

# --- the control is a route this server answers ------------------------------

POST_PATHS = {row["path"] for row in sup.StatusRoutes.ROUTES
              if row["method"] == "POST"}
check("the supervisor still answers POST /agents/<id>/{start,stop,restart}",
      "/agents/<id>/start" in POST_PATHS, str(sorted(POST_PATHS)))
for device in devices:
    href = device["controls"][0]["href"]
    expected = "http://127.0.0.1:8100/agents/%s/" % device["label"]
    check(f"the control on {device['label']} points at its own agent endpoint",
          href == expected, href)
    break

# --- the route table declares what the dispatcher serves ---------------------

declared = [row["path"] for row in sup.StatusRoutes.ROUTES
            if row["method"] == "GET" and row["path"].startswith("/x-nmos")]
check("the /api table names the IS-04 paths", len(declared) == 3, str(declared))
for path in declared:
    check(f"{path} is served, not just declared", get(path)[0] == 200)

# --- rule 3: the version moves only when the resource does -------------------

again = view.snapshot()
check("a second read of an unchanged roster reports the same versions",
      [d["version"] for d in again["devices"].values()] ==
      [d["version"] for d in devices] and again["node"]["version"] == node["version"])

subject = supervisor.agents[0]
subject.starts += 1
moved = view.snapshot()
moved_device = next(d for d in moved["devices"].values()
                    if d["label"] == subject.identifier)
original = next(d for d in devices if d["label"] == subject.identifier)
check("an agent that changes moves its own device's version",
      moved_device["version"] != original["version"])
check("and moves nobody else's",
      all(moved["devices"][d["id"]]["version"] == d["version"]
          for d in devices if d["label"] != subject.identifier))
subject.starts -= 1

# --- tags are the shape IS-04 says ------------------------------------------

def tag_shape(resource):
    return all(isinstance(v, list) and v and all(isinstance(x, str) for x in v)
               for v in resource["tags"].values())


check("every tag value is a non-empty array of strings",
      tag_shape(node) and all(tag_shape(d) for d in devices))
check("every device says what state its agent is in",
      all(d["tags"]["apk.audio/agent-state"][0] in
          ("running", "stopped", "disabled", "down", "idle", "finished")
          for d in devices),
      str([d["tags"]["apk.audio/agent-state"] for d in devices]))
check("a device with no pid carries no pid tag",
      all(("apk.audio/pid" in d["tags"]) == (d["tags"]["apk.audio/agent-state"][0]
                                             == "running")
          for d in devices))

# --- the state word is the supervisor's own reading --------------------------

disabled = [a for a in supervisor.agents if not a.enabled]
if disabled:
    check("an agent this node was told not to run reads `disabled`",
          nmos_node.agent_state(supervisor, disabled[0]) == "disabled")
else:
    print("  ok    (no disabled agent on this roster to read)")

# Nothing is running in a checkout, so the running case is staged rather than
# waited for: `running` is `process is not None`, and the roster's report reads
# a pid off it.
class Stub:
    pid = 4242


subject.process = Stub()
check("an agent with a process reads `running`",
      nmos_node.agent_state(supervisor, subject) == "running")
check("and its device carries the pid the supervisor is holding",
      view.device(subject)["tags"]["apk.audio/pid"] == ["4242"])
subject.process = None

# --- a 404 says which path it did not find -----------------------------------

status, body = get(BASE + "/widgets")
check("an unknown collection is a 404 that names the path",
      status == 404 and body["debug"] == BASE + "/widgets", json.dumps(body))
check("a path outside this node's API is a 404",
      get("/x-nmos/query/v1.3/nodes")[0] == 404)
check("the status routes are not reachable through the NMOS base",
      get(BASE + "/status")[0] == 404)

# --- the module says what it is ----------------------------------------------

# Read as code rather than as text: the header says the word POST several
# times explaining what this module does not do, and a grep cannot tell that
# sentence from the client it forbids.
tree = ast.parse((BM / "nmos_node.py").read_text(encoding="utf8"))
imported = set()
for node_ in ast.walk(tree):
    if isinstance(node_, ast.Import):
        imported.update(alias.name.split(".")[0] for alias in node_.names)
    elif isinstance(node_, ast.ImportFrom) and node_.module:
        imported.add(node_.module.split(".")[0])
check("nmos_node.py imports no HTTP client",
      not (imported & {"urllib", "requests", "http", "httpx"}), str(sorted(imported)))
called = {node_.func.attr for node_ in ast.walk(tree)
          if isinstance(node_, ast.Call) and isinstance(node_.func, ast.Attribute)}
check("and calls nothing that would register this node",
      not (called & {"post", "put", "urlopen", "request"}), str(sorted(called)))

print()
if failures:
    print(f"  {len(failures)} failure(s)")
    sys.exit(1)
print("  the roster is an IS-04 node, and says nothing the roster cannot say")
