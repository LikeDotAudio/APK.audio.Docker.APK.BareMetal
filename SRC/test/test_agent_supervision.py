#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Alive is not serving: the supervisor reads each agent's loopback telemetry (ROAD-3472).

Owns `agent_supervision.serving_report`, `refresh_agent_serving` and
`join_plugin_serving`. A real HTTP server on 127.0.0.1 stands in for an agent's
`GET /telemetry` (apk-plugin-runner's loopback.rs); no broker, no network.

Run:
    python3 -m pytest PODS/POD.THICK/NODE.BareMetal/SRC/test/test_agent_supervision.py
"""

import json
import socket
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "Baremetal.Manager"))

import agent_supervision as A  # noqa: E402


class FakeAgent:
    """An agent's loopback: `GET /telemetry` answers the counters it is given."""

    def __init__(self):
        self.packets = 0
        self.published = 0
        self.claim = "running"
        agent = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path != "/telemetry":
                    self.send_response(404)
                    self.end_headers()
                    return
                body = json.dumps({
                    "schemaVersion": 1, "agent": "probe", "kind": "protocol",
                    "status": "discovery-only", "title": "Probe", "version": "0.0.1",
                    "state": agent.claim, "reason": None, "uptime_s": 1,
                    "counters": {"packets_received": agent.packets,
                                 "messages_published": agent.published,
                                 "publish_failures": 0, "unread_config_keys": 0},
                }).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def stop(self):
        self.server.shutdown()
        self.server.server_close()


def free_port() -> int:
    """A loopback port nothing is listening on (bound, then released)."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def roster_agent(port):
    declaration = {"id": "probe", "argv": ["true"]}
    if port is not None:
        declaration["telemetry"] = {"port": port}
    return A.SupervisedAgent(declaration)


class Alive:
    """Stands in for a Popen: `running` is `process is not None`."""
    pid = 4242


def test_serving_vs_running_distinction():
    """0 processed packets is `running`; only a packet makes it `serving`."""
    fake = FakeAgent()
    try:
        agent = roster_agent(fake.port)
        agent.process = Alive()

        A.refresh_agent_serving([agent])
        assert agent.serving["state"] == "running", agent.serving
        assert agent.serving["counters"]["packets_received"] == 0

        # Publishing is not traffic, and a claim is not evidence.
        fake.published = 40
        fake.claim = "serving"
        A.refresh_agent_serving([agent])
        assert agent.serving["state"] == "running", agent.serving

        fake.packets = 1
        A.refresh_agent_serving([agent])
        assert agent.serving["state"] == "serving", agent.serving
        assert agent.report()["serving"]["state"] == "serving"
    finally:
        fake.stop()


def test_an_alive_pid_with_no_telemetry_is_unknown_not_serving():
    silent = roster_agent(free_port())
    silent.process = Alive()
    undeclared = roster_agent(None)
    undeclared.process = Alive()
    A.refresh_agent_serving([silent, undeclared])
    assert silent.serving["state"] == "unknown"
    assert "no answer" in silent.serving["reason"]
    assert undeclared.serving["state"] == "unknown"
    assert "declares no loopback" in undeclared.serving["reason"]


def test_a_stopped_agent_is_not_asked_and_never_keeps_its_last_word():
    fake = FakeAgent()
    try:
        fake.packets = 9
        agent = roster_agent(fake.port)
        agent.process = Alive()
        A.refresh_agent_serving([agent])
        assert agent.serving["state"] == "serving"
        agent.process = None
        A.refresh_agent_serving([agent])
        assert (agent.serving["state"], agent.serving["reason"]) == ("unknown", "not running")
        assert agent.serving["counters"] is None
    finally:
        fake.stop()
    # The agent's loopback is gone while its PID would still be alive.
    agent.process = Alive()
    A.refresh_agent_serving([agent])
    assert agent.serving["state"] == "unknown"


def test_failed_is_taken_from_the_document():
    fake = FakeAgent()
    try:
        fake.packets, fake.claim = 3, "failed"
        assert A.serving_report(fake.port, True)["state"] == "failed"
    finally:
        fake.stop()


def test_plugins_are_joined_from_the_port_their_api_names():
    fake = FakeAgent()
    try:
        documents = {
            "sap": {"token": "sap", "live": True,
                    "loopback": {"bind": "127.0.0.1", "port": fake.port, "routes": ["/status", "/telemetry"]}},
            "dante": {"token": "dante", "live": True, "loopback": None},
            "aes70": {"token": "aes70", "live": False,
                      "loopback": {"bind": "127.0.0.1", "port": fake.port}},
            "netgear": {"token": "netgear", "live": True,
                        "loopback": {"bind": "0.0.0.0", "port": fake.port}},
        }
        A.join_plugin_serving(documents, cache=A._ServingCache(ttl=0))
        assert documents["sap"]["serving"]["state"] == "running"
        assert documents["dante"]["serving"]["state"] == "unknown"
        assert documents["aes70"]["serving"]["reason"] == "not running"
        assert documents["netgear"]["serving"]["state"] == "unknown", "only a loopback bind is believed"
        fake.packets = 2
        A.join_plugin_serving(documents, cache=A._ServingCache(ttl=0))
        assert documents["sap"]["serving"]["state"] == "serving"
    finally:
        fake.stop()


if __name__ == "__main__":
    import pytest
    sys.exit(pytest.main([__file__, "-q"]))
