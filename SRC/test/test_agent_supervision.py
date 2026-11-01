#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Alive is not serving: the supervisor reads each agent's loopback telemetry (ROAD-3472).

Owns `agent_supervision.serving_report`, `periodic_report`, `refresh_agent_serving` and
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


def tick_document(token, port, counters, age=4.0, window=45, live=True):
    """A plugin document as `plugin_documents_from` leaves it: the api doc plus
    `liveEvidence` carrying the latest `incoming/telemetry` tick's counters."""
    return {"token": token, "live": live,
            "loopback": {"bind": "127.0.0.1", "port": port, "routes": ["/status", "/telemetry"]},
            "liveEvidence": {"telemetryAgeS": age, "windowS": window,
                             "telemetryCounters": counters}}


def counters_of(packets):
    return {"packets_received": packets, "messages_published": 7,
            "publish_failures": 0, "unread_config_keys": 0}


def test_an_unreachable_loopback_is_read_from_the_bus_tick():
    """Bridge-networked plugins serve their loopback in their own netns:
    ConnectionRefused from the host, so the tick's counters decide."""
    port = free_port()
    documents = {
        "netbox": tick_document("netbox", port, counters_of(4)),
        "osc": tick_document("osc", port, counters_of(0)),
        "stale": tick_document("stale", port, counters_of(9), age=60, window=45),
        "bare": tick_document("bare", port, None),
        "dead": tick_document("dead", port, counters_of(9), live=False),
        "undeclared": dict(tick_document("undeclared", None, counters_of(2)), loopback=None),
    }
    A.join_plugin_serving(documents, cache=A._ServingCache(ttl=0))
    netbox = documents["netbox"]["serving"]
    assert netbox["state"] == "serving", netbox
    assert netbox["reason"].startswith("from the bus tick, loopback unreachable from the host"), netbox
    assert netbox["counters"]["packets_received"] == 4 and netbox["port"] == port
    assert documents["osc"]["serving"]["state"] == "running"
    # Past the 3-missed-ticks window, or with no counters, the tick is no evidence.
    assert documents["stale"]["serving"]["state"] == "unknown"
    assert "no answer" in documents["stale"]["serving"]["reason"]
    assert documents["bare"]["serving"]["state"] == "unknown"
    assert documents["dead"]["serving"]["reason"] == "not running"
    undeclared = documents["undeclared"]["serving"]
    assert undeclared["state"] == "serving"
    assert undeclared["reason"].startswith("from the bus tick, no loopback declared"), undeclared


def test_a_tick_that_says_disabled_reads_stub():
    """`enabled = false`: the runner's tick says stub / "disabled in config"."""
    document = tick_document("dante", free_port(), counters_of(0))
    document["liveEvidence"].update(telemetryState="stub", telemetryReason="disabled in config")
    documents = {"dante": document}
    A.join_plugin_serving(documents, cache=A._ServingCache(ttl=0))
    serving = documents["dante"]["serving"]
    assert serving["state"] == "stub", serving
    assert serving["reason"].endswith("disabled in config"), serving


def test_the_loopback_is_preferred_over_the_bus_tick():
    """When the loopback answers, its counters win, even against a tick that disagrees."""
    fake = FakeAgent()
    try:
        documents = {"sap": tick_document("sap", fake.port, counters_of(50))}
        A.join_plugin_serving(documents, cache=A._ServingCache(ttl=0))
        serving = documents["sap"]["serving"]
        assert serving["state"] == "running", serving
        assert "bus tick" not in (serving["reason"] or "")
        assert serving["counters"]["packets_received"] == 0
    finally:
        fake.stop()


def test_the_tick_counters_reach_live_evidence():
    """`plugin_documents_from` carries the tick's counters for the fallback to read."""
    root, suffix = "APK.audio/System/Protocols/", "/incoming/api"
    seen = "2026-11-01T12:00:00Z"
    now = A._iso_seconds(seen) + 5
    grains = {
        root + "netbox" + suffix: {"payload": json.dumps({"token": "netbox"}), "lastSeen": seen},
        root + "netbox/incoming/telemetry": {
            "payload": json.dumps({"uptime_s": 9, "counters": counters_of(3)}), "lastSeen": seen},
        root + "yo" + suffix: {"payload": json.dumps({"token": "yo"}), "lastSeen": seen},
        root + "yo/incoming/telemetry": {"payload": "{\"uptime_s\": 1}", "lastSeen": seen},
    }
    documents = A.plugin_documents_from(grains, root, suffix, now=now)
    assert documents["netbox"]["live"] is True
    assert documents["netbox"]["liveEvidence"]["telemetryCounters"]["packets_received"] == 3
    assert documents["yo"]["liveEvidence"]["telemetryCounters"] is None
    assert documents["netbox"]["liveEvidence"]["telemetryState"] is None


def periodic_agent(port=None):
    declaration = {"id": "interfaces-report", "argv": ["true"], "restart": "never",
                   "every_seconds": 3600}
    if port is not None:
        declaration["telemetry"] = {"port": port}
    return A.SupervisedAgent(declaration)


def test_a_periodic_one_shot_is_read_from_its_last_run_not_a_loopback():
    """interfaces-report (restart never, every_seconds 3600) has no loopback
    between runs; its word is its last exit within every_seconds + slack."""
    agent = periodic_agent()
    assert agent.serving["state"] == "unknown"           # constructed: never run
    assert "has not run yet" in agent.serving["reason"]

    agent.process = Alive()
    agent.started_at = "2026-11-01T12:00:00.000Z"
    A.refresh_agent_serving([agent])
    assert agent.serving["state"] == "running", agent.serving
    assert agent.serving["port"] is None and agent.serving["counters"] is None

    agent.process = None
    agent.last_exit_code, agent.last_exit_at = 0, "2026-11-01T12:00:04.000Z"
    agent.last_exit_monotonic = A.time.monotonic()
    A.refresh_agent_serving([agent])
    assert agent.serving["state"] == "serving", agent.serving
    assert "exited 0" in agent.serving["reason"]

    # Trust decays: a good run older than the window is not evidence any more.
    now = agent.last_exit_monotonic + 3600 + A.PERIODIC_SLACK_SECONDS + 1
    stale = A.periodic_report(agent, now=now)
    assert stale["state"] == "unknown" and "overdue" in stale["reason"], stale
    assert A.periodic_report(agent, now=now - 2)["state"] == "serving"

    agent.last_exit_code = 2
    A.refresh_agent_serving([agent])
    assert agent.serving["state"] == "failed" and "exited 2" in agent.serving["reason"]


def test_a_periodic_agent_that_declares_a_port_is_asked_like_everyone():
    fake = FakeAgent()
    try:
        fake.packets = 1
        agent = periodic_agent(fake.port)
        agent.process = Alive()
        A.refresh_agent_serving([agent])
        assert agent.serving["state"] == "serving" and agent.serving["port"] == fake.port
    finally:
        fake.stop()


def test_the_child_is_told_the_port_it_will_be_asked_on(monkeypatch):
    """agents.json telemetry.port reaches the child as APK_TELEMETRY_PORT, and
    an agent with no port does not inherit one from the supervisor's env."""
    monkeypatch.setenv("APK_TELEMETRY_PORT", "9999")
    assert roster_agent(8236).child_environment()["APK_TELEMETRY_PORT"] == "8236"
    assert "APK_TELEMETRY_PORT" not in roster_agent(None).child_environment()


def test_the_roster_declares_the_mqtt_agents_ports_and_no_port_for_the_one_shot():
    roster = json.loads((Path(__file__).resolve().parent.parent / "agents.json").read_text("utf-8"))
    by_id = {entry["id"]: entry for entry in roster["agents"]}
    assert by_id["mqtt-exchange"]["telemetry"]["port"] == 8236
    assert by_id["mqtt-store"]["telemetry"]["port"] == 8237
    report = by_id["interfaces-report"]
    assert "telemetry" not in report and report["restart"] == "never" and report["every_seconds"]


if __name__ == "__main__":
    import pytest
    sys.exit(pytest.main([__file__, "-q"]))
