#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Tests for the presence ⋈ identity join (`Baremetal.Manager/discovered.py`)
for `Manager.py discover`, which now reads identity through it, and for the
PID-1 serve path (`agent_supervision.ProtocolPlane.on_bus_message`), which
reads it STREAMING.

The bus below is a slice of this bench's retained tree, captured 2026-09-27.

Run directly:
    python3 "PODS/POD.THICK/NODE.BareMetal/SRC/test/check-discovered-join.py"
"""

import argparse
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "Baremetal.Manager"))

import discovered
import instrument_launcher
from instrument_launcher import InstrumentPodManager

DANTE = "APK.audio/System/Protocols/dante/Device/Metro16-DANTE2AVB"
DANTE_PRESENCE = "APK.audio/Discovery/dante/dante:00:0a:92:02:77:5b"
ON = '{"lastDiscovered":"2026-09-27T17:39:48.467Z","lastOffline":null,"lastOnline":"2026-09-27T17:39:48.467Z"}'
OFF = ('{"lastDiscovered":"2026-09-27T17:18:22.000Z","lastOffline":"2026-09-27T17:36:31.014Z",'
       '"lastOnline":"2026-09-27T17:18:22.000Z"}')
LCR = "APK.audio/System/Protocols/visa/Device/LCR/4263A/Dev711"
LCR_PRESENCE = "APK.audio/Discovery/visa/visa:3145J01840"
LCR_DOC = ('{"connected":1,"device_type":"LCR","firmware":"02.00","manufacturer":"HEWLETT-PACKARD",'
           '"model":"4263A","notes":"LCR Meter (100 Hz - 100 kHz test signal)","online_since":1790531160,'
           '"presence_topic":"APK.audio/Discovery/visa/visa:3145J01840",'
           '"raw_idn":"HEWLETT-PACKARD,4263A,3145J01840,02.00","reachable":1,'
           '"resource":"TCPIP::44.44.44.222::gpib7,11::INSTR","serial":"3145J01840","status":"identified"}')
CAST_PRESENCE = "APK.audio/Discovery/ravenna/ravenna:APK-Shop.local"

BENCH = [
    (f"{DANTE}/manufacturer", "PreSonus"),
    (f"{DANTE}/model", "Audinate DCM"),
    (f"{DANTE}/vendor", "-"),
    (f"{DANTE}/addresses", "44.44.44.184"),
    (f"{DANTE}/presence_topic", DANTE_PRESENCE),
    (DANTE_PRESENCE, ON),
    # The id before the MAC was known: a presence document nothing links to.
    ("APK.audio/Discovery/dante/Metro16-DANTE2AVB", OFF),
    (LCR, LCR_DOC),
    (LCR_PRESENCE, OFF),
    # A link with nothing beside it.
    ("APK.audio/System/Protocols/ravenna/Device/APK-Shop_local/presence_topic", CAST_PRESENCE),
    (CAST_PRESENCE, ON),
    ("APK.audio/Discovery/_engine/status", '{"status":"online"}'),
    ("APK.audio/Discovery/dante/_flows", "[]"),
]


class TestJoin(unittest.TestCase):
    def fold(self, messages):
        d = discovered.Discovered()
        for topic, payload in messages:
            d.ingest(topic, payload)
        return d

    def test_leaves_link_and_presence_make_a_registerable_device(self):
        s = self.fold(BENCH).sighting(DANTE_PRESENCE)
        self.assertTrue(s["registerable"])
        self.assertTrue(s["online"])
        self.assertEqual(s["identity"]["make"], "PreSonus", "`vendor -` must not outrank a manufacturer")
        self.assertEqual(s["identity"]["model"], "Audinate DCM")
        self.assertEqual(s["identity"]["address"], "44.44.44.184")
        self.assertEqual(s["device_id"], "dante:00:0a:92:02:77:5b")

    def test_a_visa_document_carries_its_link_inside_it(self):
        d = self.fold(BENCH)
        s = d.sighting(LCR_PRESENCE)
        self.assertTrue(s["registerable"])
        self.assertFalse(s["online"], "lastOffline after lastOnline is offline")
        self.assertEqual(s["identity"]["class"], "LCR")
        self.assertEqual(s["identity"]["serial"], "3145J01840")
        d.ingest(LCR, "")
        self.assertFalse(d.sighting(LCR_PRESENCE)["registerable"], "clearing the document retracts its link")

    def test_a_link_alone_or_a_presence_alone_is_not_registerable(self):
        d = self.fold(BENCH)
        self.assertFalse(d.sighting(CAST_PRESENCE)["registerable"])
        self.assertFalse(d.sighting("APK.audio/Discovery/dante/Metro16-DANTE2AVB")["registerable"])
        self.assertIsNone(d.sighting("APK.audio/Discovery/_engine/status/x"))
        self.assertNotIn("APK.audio/Discovery/_engine/status", d.presence)

    def test_the_presence_rule_is_time_not_text(self):
        doc = '{"lastOnline":"2026-09-27T05:31:57.5Z","lastOffline":"2026-09-27T05:31:57Z","lastDiscovered":null}'
        self.assertTrue(discovered.presence_online(doc))
        self.assertFalse(discovered.presence_online('{"lastOnline":null,"lastOffline":null,"lastDiscovered":null}'))
        self.assertIsNone(discovered.presence_online('{"status":"online"}'))

    def test_readings_and_agent_topics_are_not_identity(self):
        d = self.fold([
            (f"{LCR}/Reading/Read_IDN", '{"schemaVersion":1,"value":"HP"}'),
            ("APK.audio/System/Protocols/visa/config", '{"model":"x"}'),
        ])
        self.assertEqual(d.fields, {})
        self.assertEqual(d.links, {})


class FakeClient:
    """paho's surface as `run_discover` uses it, replaying BENCH on loop_start."""

    def __init__(self, *_a, **_k):
        self.on_message = None

    def connect(self, *_a, **_k):
        pass

    def subscribe(self, *_a, **_k):
        pass

    def publish(self, *_a, **_k):
        pass

    def loop_start(self):
        for topic, payload in BENCH:
            msg = MagicMock()
            msg.topic, msg.payload = topic, payload.encode()
            self.on_message(self, None, msg)

    def loop_stop(self):
        pass

    def disconnect(self):
        pass


class TestManagerDiscover(unittest.TestCase):
    def test_identity_comes_through_the_link_and_liveness_from_presence(self):
        spec = importlib.util.spec_from_file_location("manager_under_test", HERE.parent / "Manager.py")
        manager = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(manager)

        docker = MagicMock()
        docker.socket_available = False
        docker.list_containers.return_value = []
        mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)
        mgr.arp_mac = lambda ip: None
        args = argparse.Namespace(host="127.0.0.1", port=1883, observe=0, rescan=False, json=False)
        with patch.object(instrument_launcher, "get_pod_manager", return_value=mgr), \
                patch("paho.mqtt.client.Client", FakeClient), \
                patch("sys.stdout"):
            self.assertEqual(manager.run_discover(args), 0)

        records = {i.device_id: i for i in mgr.instruments.values()}
        dante = [i for i in records.values() if i.protocol == "dante"]
        self.assertEqual(len(dante), 1, f"one Dante box, not one per id: {sorted(records)}")
        self.assertEqual(dante[0].make, "PreSonus")
        self.assertEqual(dante[0].model, "Audinate DCM")
        self.assertEqual(dante[0].status, "online")

        visa = [i for i in records.values() if i.protocol == "visa"]
        self.assertEqual(len(visa), 1, f"the VISA object and its presence are one record: {sorted(records)}")
        self.assertEqual(visa[0].model, "4263A")

        self.assertFalse([i for i in records.values() if i.protocol == "ravenna"],
                         "a link with nothing beside it created a record")
        self.assertNotIn("Metro16-DANTE2AVB", records, "an unlinked presence document created a record")



class TestPid1Stream(unittest.TestCase):
    """The live launcher folds every message into the manager's join and
    registers a device only when the join knows what it is."""

    def setUp(self):
        import agent_supervision
        docker = MagicMock()
        docker.socket_available = False
        docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)
        self.mgr.arp_mac = lambda ip: None
        plane = MagicMock()
        plane.supervisor.instrument_manager = self.mgr
        self.send = lambda topic, payload, retained=False: agent_supervision.ProtocolPlane.on_bus_message(
            plane, topic, payload, retained)

    def records(self):
        return {i.device_id: i for i in self.mgr.instruments.values()}

    def test_a_presence_document_alone_launches_nothing(self):
        """The bench's `apk-chromecast-44.44.44.163`: a presence nothing links to."""
        self.send("APK.audio/Discovery/chromecast/chromecast:44.44.44.163", ON)
        self.send("APK.audio/System/Protocols/ravenna/Device/APK-Shop_local/presence_topic", CAST_PRESENCE)
        self.send(CAST_PRESENCE, ON)
        self.assertEqual(self.mgr.instruments, {})

    def test_identity_arrives_whichever_half_comes_last(self):
        for order in (BENCH, list(reversed(BENCH))):
            self.setUp()
            for topic, payload in order:
                self.send(topic, payload)
            dante = [i for i in self.records().values() if i.protocol == "dante"]
            self.assertEqual(len(dante), 1, sorted(self.records()))
            self.assertEqual((dante[0].make, dante[0].model, dante[0].status),
                             ("PreSonus", "Audinate DCM", "online"))
            self.assertNotIn("Metro16-DANTE2AVB", self.records())

    def test_a_retained_replay_registers_but_does_not_verify(self):
        for topic, payload in BENCH:
            self.send(topic, payload, retained=True)
        dante = [i for i in self.records().values() if i.protocol == "dante"]
        self.assertEqual(len(dante), 1)
        self.assertNotIn(dante[0].device_id, self.mgr.verified_at)

    def test_a_name_alone_registers_but_launches_nothing(self):
        """The bench's NMOS node: a service name, a role, no model."""
        launched = []
        self.mgr.auto_launch = True
        self.mgr._launch_container_locked = lambda inst: launched.append(inst.device_id) or True
        node = "APK.audio/System/Protocols/nmos/Device/WBS-32ME-RIGHT_local_80"
        presence = "APK.audio/Discovery/nmos/nmos:WBS-32ME-RIGHT.local:80"
        self.send(f"{node}/service", "WBS-32ME-RIGHT")
        self.send(f"{node}/presence_topic", presence)
        self.send(presence, ON)
        self.assertEqual(len(self.mgr.instruments), 1, "it is inventory")
        self.assertEqual(launched, [], "no model, no container")
        for topic, payload in BENCH:
            self.send(topic, payload)
        self.assertIn("dante-00-0a-92-02-77-5b", launched, "the Dante box has a model")
        self.assertFalse([d for d in launched if "wbs" in d.lower()], launched)

    def test_ingest_names_only_what_it_touched(self):
        d = discovered.Discovered()
        self.assertEqual(d.ingest(f"{DANTE}/model", "Audinate DCM"), [], "no link yet: nothing to name")
        self.assertEqual(d.ingest(f"{DANTE}/presence_topic", DANTE_PRESENCE), [DANTE_PRESENCE])
        self.assertEqual(d.ingest(f"{DANTE}/manufacturer", "PreSonus"), [DANTE_PRESENCE])
        self.assertEqual(d.ingest(f"{DANTE}/Reading/level", "1"), [], "a reading is not identity")
        self.assertEqual(d.ingest(DANTE_PRESENCE, ON), [DANTE_PRESENCE])
        self.assertEqual(d.ingest(LCR, LCR_DOC), [LCR_PRESENCE])
        self.assertEqual(d.ingest(LCR, ""), [LCR_PRESENCE], "the retraction names the link it drops")

if __name__ == "__main__":
    unittest.main(verbosity=2)
