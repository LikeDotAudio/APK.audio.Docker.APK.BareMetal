#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The /plugins gateway says which described plugins are still there (PLAN-3431.01).

Owns `agent_supervision.plugin_documents_from()`: every retained
`incoming/api` document comes back with `live`, joined from the plugin's
un-retained `incoming/telemetry` pulse, the api grain's `departed` flag and its
`incoming/state`. On 2026-10-31 Plugin-AES70 and Plugin-PLAYSTATION had exited
143 and the gateway still listed them with no mark; the AES70 rows below are
that bus: a retained api, a retained Last Will `unavailable`, no telemetry.

Run directly:
    python3 "PODS/POD.THICK/NODE.BareMetal/SRC/test/check-plugin-live.py"
"""

import json
import sys
import unittest
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "Baremetal.Manager"))

import agent_supervision as A  # noqa: E402
from bus_watch import Grain  # noqa: E402

ROOT = "APK.audio/System/Protocols/"
API = "/incoming/api"
NOW = datetime(2026, 10, 31, 15, 45, 0, tzinfo=timezone.utc).timestamp()


def at(seconds_ago: float) -> str:
    moment = datetime.fromtimestamp(NOW - seconds_ago, tz=timezone.utc)
    return moment.isoformat(timespec="milliseconds").replace("+00:00", "Z")


def grain(topic, payload, seconds_ago, departed=False):
    row = Grain(topic).report()
    row.update(payload=payload, lastSeen=at(seconds_ago), departed=departed)
    return {topic: row}


def api(token, tick_s=15):
    return json.dumps({"token": token, "kind": "plugin",
                       "liveness": {"tick_s": tick_s, "stall_after_s": 120}})


def bus(*rows):
    out = {}
    for r in rows:
        out.update(r)
    return out


class PluginLive(unittest.TestCase):
    def documents(self, grains):
        return A.plugin_documents_from(grains, ROOT, API, now=NOW)

    def test_a_ticking_plugin_is_live_and_an_exited_one_is_not(self):
        docs = self.documents(bus(
            # PTP: running. Its retained state is an OLD will; the pulse is fresh.
            grain(ROOT + "ptp/incoming/api", api("ptp"), 4000),
            grain(ROOT + "ptp/incoming/state", "unavailable", 4000),
            grain(ROOT + "ptp/incoming/telemetry", '{"uptime_s":5010}', 6),
            # AES70: exited 143 -- retained api and will, no telemetry at all.
            grain(ROOT + "aes70/incoming/api", api("aes70"), 4000),
            grain(ROOT + "aes70/incoming/state", "unavailable", 4000),
        ))
        self.assertEqual(sorted(docs), ["aes70", "ptp"])
        self.assertTrue(all("live" in d for d in docs.values()))
        self.assertIs(docs["ptp"]["live"], True)
        self.assertIs(docs["aes70"]["live"], False)
        self.assertEqual(docs["aes70"]["liveEvidence"]["state"], "unavailable")
        self.assertIn("no incoming/telemetry", docs["aes70"]["liveEvidence"]["reason"])
        # The document is still served whole: stale is said, never hidden.
        self.assertEqual(docs["aes70"]["kind"], "plugin")

    def test_a_pulse_that_stopped_is_dead_after_three_missed_ticks(self):
        rows = bus(grain(ROOT + "sql/incoming/api", api("sql", tick_s=15), 600))
        fresh = dict(rows, **grain(ROOT + "sql/incoming/telemetry", "{}", 44))
        stale = dict(rows, **grain(ROOT + "sql/incoming/telemetry", "{}", 46))
        self.assertIs(self.documents(fresh)["sql"]["live"], True)
        self.assertIs(self.documents(stale)["sql"]["live"], False)
        self.assertEqual(self.documents(stale)["sql"]["liveEvidence"]["windowS"], 45)

    def test_a_cleared_api_is_dead_even_with_a_recent_pulse(self):
        docs = self.documents(bus(
            grain(ROOT + "osc/incoming/api", api("osc"), 2, departed=True),
            grain(ROOT + "osc/incoming/telemetry", "{}", 1),
        ))
        self.assertIs(docs["osc"]["live"], False)
        self.assertTrue(docs["osc"]["liveEvidence"]["apiDeparted"])

    def test_a_non_json_api_still_carries_live(self):
        docs = self.documents(bus(
            grain(ROOT + "odd/incoming/api", "not json", 2),
            grain(ROOT + "odd/incoming/telemetry", "{}", 1),
        ))
        self.assertIn("error", docs["odd"])
        self.assertIs(docs["odd"]["live"], True)
        self.assertEqual(docs["odd"]["liveEvidence"]["windowS"], A.PLUGIN_TICK_DEFAULT_S * 3)

    def test_other_protocol_topics_are_not_plugins(self):
        docs = self.documents(bus(
            grain(ROOT + "ptp/Device/x/status", "online", 1),
            grain(ROOT + "ptp/incoming/telemetry", "{}", 1),
        ))
        self.assertEqual(docs, {})


if __name__ == "__main__":
    unittest.main(verbosity=2)
