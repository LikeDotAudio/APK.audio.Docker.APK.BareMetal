# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""IS IT SERVING — asked of each agent's and plugin's own loopback /telemetry,
read by contracts' rule (ROAD-3472, ROAD-3478); never answered here.

Split out of agent_supervision.py (ROAD-3756), which re-exports every name
here, so `agent_supervision.<name>` answers as before.
"""
from __future__ import annotations

import json
import threading
import time
import http.client

import bus_client  # noqa: F401 — puts contracts/python on the path for the next line
from apkaudio_contracts import baremetal_telemetry
from supervisor_config import (
    TELEMETRY_HOST,
    TELEMETRY_POLL_SECONDS,
    TELEMETRY_TIMEOUT_SECONDS,
    now_iso,
)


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
