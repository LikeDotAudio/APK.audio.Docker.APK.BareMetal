#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Instrument launcher: what a sighting says a device IS.

Device ids against the contract rule, the VISA device object, host names
that are not models, and family/model that does not flap.

Split out of check-instrument-launcher.py by its test classes (ROAD-3756);
check.sh runs every test/check-*.py, so these run with it.

Run directly:
    python3 "PODS/POD.THICK/NODE.BareMetal/SRC/test/check-instrument-launcher-identity.py"
"""

import json
import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "Baremetal.Manager"))

import instrument_launcher
from instrument_launcher import (
    InstrumentPodManager,
)


class TestDeviceIdentity(unittest.TestCase):
    """The D2 rule, as this launcher actually resolves it.

    The launcher stamps APK_INSTRUMENT_DEVICE_ID into every instrument
    container, so a drift here mints a second bus row for a live instrument —
    the duplicate-34401A bug. Pinned against the same golden vectors the
    TypeScript and Rust twins use.
    """

    def _vectors(self):
        for parent in Path(__file__).resolve().parents:
            candidate = parent / "contracts" / "vectors" / "identity.json"
            if candidate.is_file():
                return json.loads(candidate.read_text())
        self.skipTest("contracts/vectors/identity.json not in this tree")

    def test_launcher_ids_match_d2(self):
        for case in self._vectors()["deviceId"]:
            given = case["input"]
            self.assertEqual(
                instrument_launcher.device_id_for(
                    given.get("protocol"),
                    given.get("serial"),
                    given.get("address"),
                    given.get("make"),
                    given.get("model"),
                ),
                case["deviceId"],
                case["why"],
            )

    def test_identity_is_the_serial_not_the_container_name(self):
        """One 33220A: named visa-33220a-my44044028, identified visa:MY44044028."""
        device_id = instrument_launcher.device_id_for(
            "visa",
            "MY44044028",
            "TCPIP0::44.44.44.33::5025::SOCKET",
            "Agilent Technologies",
            "33220A",
        )
        self.assertEqual(device_id, "visa:MY44044028")
        self.assertNotIn("33220a", device_id)
        # And a box with no serial still gets one stable id, not an invented one.
        self.assertEqual(
            instrument_launcher.device_id_for("visa", "", "TCPIP0::44.44.44.222::INSTR"),
            "visa:TCPIP::44.44.44.222::INSTR",  # board 0 canonicalised by the contract
        )


class TestVisaDeviceObject(unittest.TestCase):
    """ONE RETAINED OBJECT PER VISA DEVICE, driven through on_bus_message."""

    NODE = "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev2"
    DOC = {
        "manufacturer": "HEWLETT-PACKARD", "model": "34401A", "serial": "0",
        "firmware": "11-5-3", "raw_idn": "HEWLETT-PACKARD,34401A,0,11-5-3",
        "resource": "TCPIP::44.44.44.222::gpib7,5::INSTR", "status": "identified",
        "device_type": "DMM", "last_online": "-1", "online_since": 1790294752,
        "connected": 1, "reachable": 1,
        "presence_topic": "APK.audio/Discovery/visa/visa:TCPIP::44.44.44.222::gpib7,5::INSTR",
    }

    def setUp(self):
        import agent_supervision
        docker = MagicMock()
        docker.socket_available = False
        docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)
        self.mgr.arp_mac = lambda ip: None
        plane = MagicMock()
        plane.supervisor.instrument_manager = self.mgr
        self.send = lambda topic, payload: agent_supervision.ProtocolPlane.on_bus_message(
            plane, topic, payload, True)

    def test_object_creates_instrument(self):
        self.send(self.NODE, json.dumps(self.DOC))
        self.assertEqual(list(self.mgr.instruments), ["34401a-dev2"])
        inst = self.mgr.instruments["34401a-dev2"]
        self.assertEqual(inst.resource, self.DOC["resource"])
        self.assertEqual(inst.model, "34401A")
        self.assertEqual(inst.make, "HEWLETT-PACKARD")
        self.assertEqual(inst.status, "online")
        self.assertEqual(inst.write_topic, self.NODE + "/Write")
        self.assertEqual(inst.read_topic, self.NODE + "/Read")

    def test_a_declared_asset_tag_is_the_record_s_serial(self):
        """Serial "0" + asset_tag: filed, and given a device id, under the tag."""
        doc = dict(self.DOC, asset_tag="BENCH-DMM-1",
                   presence_topic="APK.audio/Discovery/visa/visa:BENCH-DMM-1")
        self.send(self.NODE, json.dumps(doc))
        inst = self.mgr.instruments["34401a-dev2"]
        self.assertEqual(inst.serial, "BENCH-DMM-1")
        self.assertEqual(instrument_launcher.device_id_for("visa", inst.serial, inst.resource,
                                                           inst.make, inst.model), "visa:BENCH-DMM-1")
        self.send(self.NODE.replace("Dev2", "Dev3"), json.dumps(self.DOC))
        self.assertEqual(self.mgr.instruments["34401a-dev3"].serial, "0", "undeclared keeps its own")

    def test_object_without_resource_or_idn_does_not_create(self):
        self.send(self.NODE, json.dumps({"model": "34401A", "connected": "1"}))
        self.assertEqual(self.mgr.instruments, {})

    def test_empty_payload_does_not_create(self):
        self.send(self.NODE, "")
        self.assertEqual(self.mgr.instruments, {})

    def test_empty_payload_marks_existing_offline(self):
        self.send(self.NODE, json.dumps(self.DOC))
        self.send(self.NODE, "")
        self.assertEqual(self.mgr.instruments["34401a-dev2"].status, "offline")

    def test_connected_zero_is_offline(self):
        self.send(self.NODE, json.dumps(self.DOC))
        doc = dict(self.DOC, connected="0")
        self.send(self.NODE, json.dumps(doc))
        self.assertEqual(self.mgr.instruments["34401a-dev2"].status, "offline")

    def test_connected_zero_mints_nothing(self):
        """/dev/ttyS0 with nothing on it, re-published every sweep: no record,
        so nothing for the patrol to bury and no container to "remove"."""
        node = "APK.audio/System/Protocols/visa/Device/Serial_Port/ttyS0/DevttyS0"
        doc = {"connected": "0", "device_type": "Serial Port", "model": "ttyS0",
               "port": "/dev/ttyS0", "reachable": "0", "resource": "ASRL/dev/ttyS0::INSTR",
               "status": "unidentified"}
        for _ in range(5):
            self.send(node, json.dumps(doc))
            self.mgr.patrol_liveness()
        self.assertEqual(self.mgr.instruments, {})

    def test_a_non_visa_leaf_never_mints_a_device_of_its_own(self):
        """Not even `resource`: under the eight-segment shape it is an address,
        and what the device IS arrives through the join (link + identity)."""
        base = "APK.audio/System/Protocols/chromecast/Device/speaker/garage_speaker"
        self.send(base + "/friendly_name", "Garage")
        self.send(base + "/resource", "192.168.1.77")
        self.assertEqual(self.mgr.instruments, {}, "an address is not an identity")
        presence = "APK.audio/Discovery/chromecast/chromecast:0bb426e5069e6ecc0866a8a9f387e649"
        self.send(base + "/model", "Google Nest Mini")
        self.send(base + "/presence_topic", presence)
        self.send(presence, '{"lastDiscovered":"2026-10-25T04:43:17.000Z","lastOffline":null,'
                            '"lastOnline":"2026-10-25T04:43:17.000Z"}')
        recs = list(self.mgr.instruments.values())
        self.assertEqual(len(recs), 1, sorted(self.mgr.instruments))
        self.assertEqual((recs[0].protocol, recs[0].model), ("chromecast", "Google Nest Mini"))

    def test_legacy_visa_leaf_still_works(self):
        self.send(self.NODE + "/resource", "TCPIP::44.44.44.222::gpib7,5::INSTR")
        self.assertIn("34401a-dev2", self.mgr.instruments)
        self.send(self.NODE + "/manufacturer", "HEWLETT-PACKARD")
        self.assertEqual(self.mgr.instruments["34401a-dev2"].make, "HEWLETT-PACKARD")
        self.assertEqual(len(self.mgr.instruments), 1)

    def test_object_then_legacy_leaf_is_one_instrument(self):
        self.send(self.NODE, json.dumps(self.DOC))
        self.send(self.NODE + "/resource", self.DOC["resource"])
        self.assertEqual(list(self.mgr.instruments), ["34401a-dev2"])


class TestIdentityDoesNotFlap(unittest.TestCase):
    """Two announcers spelling one box differently must not rename it forever."""

    def test_specific_never_yields_to_specific(self):
        f = instrument_launcher.identity_improves
        self.assertTrue(f("", "chromecast"))
        self.assertTrue(f("dnssd", "chromecast"))
        self.assertFalse(f("chromecast", "dnssd"))
        self.assertFalse(f("Chromecast Audio", "Google Cast Group"))
        self.assertFalse(f("chromecast", ""))

    def test_alternating_announcements_rename_at_most_once(self):
        docker = MagicMock()
        docker.socket_available = False
        docker.list_containers.return_value = []
        mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)
        dev = "9ea09f3e-b810-4113-87ad-c9c7d3764d3a"
        names = []
        for proto, fam, model in [("dnssd", "dnssd", "Google Cast Group"),
                                  ("chromecast", "chromecast", "Chromecast Audio"),
                                  ("dnssd", "dnssd", "Google Cast Group"),
                                  ("chromecast", "chromecast", "Chromecast Audio")] * 3:
            inst = mgr.on_device_discovered({"id": dev, "protocol": proto, "family": fam, "model": model})
            names.append(inst.container_name)
        changes = sum(1 for a, b in zip(names, names[1:]) if a != b)
        self.assertLessEqual(changes, 1, f"renamed back and forth: {names}")


class TestAHostNameIsNotAModel(unittest.TestCase):
    """`apk-nmos-wbs-32me.local-44.44.44.158`, `apk-chromecast-5587bfe3-…local-4google-…`."""

    def setUp(self):
        docker = MagicMock()
        docker.socket_available = False
        docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)

    def test_is_hostname(self):
        f = instrument_launcher.is_hostname
        for yes in ("WBS-32me.local", "5587bfe3-8c16-3163-3227-6dea2a38b946.local",
                    "APK-Shop.local.", "WBS-32me_local"):
            self.assertTrue(f(yes), yes)
        for no in ("34401A", "Google Cast Group", "HL-L2405W", "ttyS0", "", "localhost", "44.44.44.158"):
            self.assertFalse(f(no), no)

    def test_no_hostname_in_the_container_name(self):
        name = self.mgr.make_container_name(
            "chromecast", "5587bfe3-8c16-3163-3227-6dea2a38b946.local",
            "4Google-Cast-Group-68fc1b573d024b5494a8824b6fe64cd6-1")
        self.assertNotIn("local", name)
        self.assertEqual(name, "apk-chromecast-4google-cast-group-68fc1b573d024b5494a8824b6fe64cd6-1")

    def test_a_hostname_id_is_named_by_identity(self):
        f = self.mgr.make_container_name
        name = f("media-player", "Apple TV HD (4th gen)", "appletv-living-room.local", mac="aa:bb:cc:dd:ee:ff")
        self.assertEqual(name, "apk-media-player-apple-tv-hd-4th-gen-aa-bb-cc-dd-ee-ff")
        self.assertEqual(f("dnssd", "", "c65c0e03-08f6-c397-70ee-7bc4bf7f5e27.local"),
                         "apk-dnssd-c65c0e0308f6c39770ee7bc4bf7f5e27", "the uuid in the host is the identity")
        for dev in ("appletv-living-room.local", "nmos-WBS-32ME-RIGHT.local-80", "WBS-32ME-RIGHT_local_80"):
            self.assertNotIn("local", f("nmos", "", dev), dev)
        self.assertEqual(f("visa", "33210A", "33210a-dev0", serial="MY48000299"),
                         "apk-visa-33210a-dev0", "an id with no host in it is left alone")

    def test_a_hostname_model_is_no_model(self):
        self.assertEqual(self.mgr.resolve_identity("", "WBS-32me.local", "nmos"), ("nmos", ""))
        inst = self.mgr.on_device_discovered({"id": "nmos-44.44.44.158", "protocol": "nmos",
                                              "model": "WBS-32me.local", "resource": "44.44.44.158"})
        self.assertEqual(inst.model, "")
        self.assertNotIn("local", inst.container_name)

    def test_the_real_model_replaces_a_hostname(self):
        self.assertTrue(instrument_launcher.identity_improves("WBS-32me.local", "WBS-32me"))
        self.assertFalse(instrument_launcher.identity_improves("Google Cast Group", "x.local"))


if __name__ == "__main__":
    unittest.main()
