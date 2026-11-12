# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""StatusRoutes: the HTTP addresses this node answers at, and serve_status().

Split out of agent_supervision.py (ROAD-3756), which re-exports every name
here, so `agent_supervision.<name>` answers as before.
"""
from __future__ import annotations

import json
import socket
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import bus_client
import nmos_node
from agent_serving import join_plugin_serving
from protocol_plane import ProtocolPlane, plugin_documents_from
from supervisor import Supervisor
from supervisor_config import (
    BROKER_HOST,
    BROKER_PORT,
    CENSUS_AVAILABLE,
    CENSUS_IMPORT_ERROR,
    STATUS_BIND,
    STATUS_PORT,
)

# The census modules, when supervisor_config could import them (its try is
# the one optional import; this reads its flag rather than trying again).
if CENSUS_AVAILABLE:
    import protocol_pages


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
