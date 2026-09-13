# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
import unittest
from apkaudio_contracts import (
    ROOT,
    DIR_INCOMING,
    DIR_OUTGOING,
    module_incoming,
    module_outgoing,
    device_incoming,
    retains,
    AgentState,
    create_heartbeat,
)


class TestContracts(unittest.TestCase):
    def test_topic_shapes(self):
        topic, retain = module_incoming("ptp", "state")
        self.assertEqual(topic, "APK.audio/System/Protocols/ptp/incoming/state")
        self.assertTrue(retain)

        topic, retain = module_outgoing("ptp", "command")
        self.assertEqual(topic, "APK.audio/System/Protocols/ptp/outgoing/command")
        self.assertFalse(retain)

    def test_device_topic_shapes(self):
        topic, retain = device_incoming("PI", ["bench1"], "telemetry")
        self.assertEqual(topic, "APK.audio/System/BareMetal/PI/bench1/incoming/telemetry")
        self.assertFalse(retain)

    def test_retain_rules(self):
        self.assertTrue(retains(DIR_INCOMING, "state"))
        self.assertTrue(retains(DIR_INCOMING, "interface"))
        self.assertFalse(retains(DIR_INCOMING, "telemetry"))
        self.assertFalse(retains(DIR_OUTGOING, "command"))
        self.assertTrue(retains(DIR_OUTGOING, "enable"))

    def test_heartbeat_payload(self):
        hb = create_heartbeat("agent-123", AgentState.RUNNING, "OK")
        self.assertEqual(hb["agent_id"], "agent-123")
        self.assertEqual(hb["state"], "RUNNING")
        self.assertIn("timestamp_ms", hb)


if __name__ == "__main__":
    unittest.main()
