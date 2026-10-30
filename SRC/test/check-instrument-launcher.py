#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Tests for BareMetal dynamic instrument container launcher & pod supervision.

Verifies:
  1. Name sanitisation produces valid, deterministic Docker container names.
  2. Discovery payloads from MQTT are parsed into complete InstrumentInfo structures.
  3. Dynamic container creation arguments follow POD:APK_THICK conventions (labels, network, env).
  4. DockerEngineClient fallback and container lifecycle operations.

Run directly:
    python3 "APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/test/check-instrument-launcher.py"
"""

import json
import os
import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "Baremetal:Manager"))

import instrument_launcher
from instrument_launcher import (
    InstrumentRecord,
    InstrumentPodManager,
    sanitize_container_name,
)


class TestInstrumentLauncherSanitization(unittest.TestCase):
    def test_sanitize_basic(self):
        self.assertEqual(sanitize_container_name("Oscilloscope"), "Oscilloscope")
        self.assertEqual(sanitize_container_name("KEYSIGHT-34401A"), "KEYSIGHT-34401A")

    def test_sanitize_special_chars(self):
        self.assertEqual(sanitize_container_name("USB0::0x0957::0x0607::MY12345678::INSTR"), "USB0-0x0957-0x0607-MY12345678-INSTR")
        self.assertEqual(sanitize_container_name("device:123/foo_bar"), "device-123-foo_bar")

    def test_sanitize_leading_trailing_dashes(self):
        self.assertEqual(sanitize_container_name("---hello---"), "hello")
        self.assertEqual(sanitize_container_name(""), "device")
        self.assertEqual(sanitize_container_name("???"), "device")


class TestInstrumentRecord(unittest.TestCase):
    def test_instrument_record_creation(self):
        inst = InstrumentRecord(
            device_id="dev0",
            family="dmm",
            model="34401a",
            make="hp",
            resource="ASRL/dev/ttyUSB0::INSTR",
        )
        d = inst.as_dict()
        self.assertEqual(d["device_id"], "dev0")
        self.assertEqual(d["family"], "dmm")
        self.assertEqual(d["model"], "34401a")
        self.assertEqual(d["make"], "hp")
        self.assertEqual(d["resource"], "ASRL/dev/ttyUSB0::INSTR")
        self.assertIn("first_seen", d)


class TestInstrumentPodManager(unittest.TestCase):
    def setUp(self):
        mock_docker = MagicMock()
        mock_docker.socket_available = False
        mock_docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(
            docker_client=mock_docker,
            broker_host="127.0.0.1",
            broker_port=1883,
            auto_launch=False,
        )
        # Never the host's real /proc/net/arp: a test's verdict must not
        # depend on which bench it runs next to.
        self.mgr.arp_mac = lambda ip: None

    def test_container_name_generation(self):
        name = self.mgr.make_container_name(family="dmm", model="34401a", device_id="bench-1")
        self.assertEqual(name, "apk-dmm-34401a-bench-1")

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_on_device_discovered_creates_instrument(self, mock_launch):
        mock_launch.return_value = True
        raw_info = {
            "id": "scope-01",
            "family": "oscilloscope",
            "model": "dsox1102g",
            "protocol": "visa",
            "resource": "TCPIP::192.168.1.50::INSTR",
        }
        inst = self.mgr.on_device_discovered(raw_info)
        self.assertIsNotNone(inst)
        self.assertEqual(inst.device_id, "scope-01")
        self.assertEqual(inst.family, "oscilloscope")
        self.assertEqual(inst.model, "dsox1102g")
        self.assertEqual(inst.container_name, "apk-oscilloscope-dsox1102g-scope-01")
        self.assertEqual(inst.write_topic, "APK.audio/System/Protocols/visa/Device/oscilloscope/dsox1102g/scope-01/Write")
        self.assertEqual(inst.read_topic, "APK.audio/System/Protocols/visa/Device/oscilloscope/dsox1102g/scope-01/Read")

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_on_device_discovered_deduplication(self, mock_launch):
        mock_launch.return_value = True
        info = {"id": "dmm-01", "family": "dmm", "model": "fluke45"}
        inst1 = self.mgr.on_device_discovered(info)
        self.assertEqual(len(self.mgr.instruments), 1)

        # Update with resource string
        info_updated = {"id": "dmm-01", "family": "dmm", "model": "fluke45", "resource": "/dev/ttyS0"}
        inst2 = self.mgr.on_device_discovered(info_updated)
        self.assertEqual(len(self.mgr.instruments), 1)
        self.assertEqual(inst2.resource, "/dev/ttyS0")

    # ── NOTHING IS GENERIC ────────────────────────────────────────────────
    # The four shapes the old `apk-inst-{family}-{model}-{id}` produced when
    # discovery had not identified the device yet. Each asserts on the NAME,
    # because the name is the artefact that was wrong.

    def test_type_comes_from_the_instrument_catalogue(self):
        """A known model number names its own type: 33210A is a Generator."""
        family, model = self.mgr.resolve_identity("Generic", "33210A", "visa")
        self.assertEqual(family, "Generator")
        self.assertEqual(model, "33210A")
        self.assertEqual(
            self.mgr.make_container_name(family, model, "TCPIP-44.44.44.171-INSTR"),
            "apk-generator-33210a-tcpip-44.44.44.171-instr",
        )

    def test_make_prefixed_catalogue_folder_answers_to_the_bare_model(self):
        """The bench says 8903B; the catalogue files it under Distortion/HP_8903B."""
        family, model = self.mgr.resolve_identity("Generic", "8903B", "visa")
        self.assertEqual(family, "Distortion")
        self.assertEqual(model, "HP_8903B")

    def test_reported_model_spelling_survives_an_exact_catalogue_hit(self):
        """Only a genuinely different spelling is adopted — case is left alone,
        because the reported spelling is also in the device's MQTT topic."""
        _, model = self.mgr.resolve_identity("oscilloscope", "dsox1102g", "visa")
        self.assertEqual(model, "dsox1102g")

    def test_protocol_is_the_type_of_last_resort(self):
        """Nothing will ever ask a Chromecast for its model number."""
        family, model = self.mgr.resolve_identity("Generic", "Device", "chromecast")
        self.assertEqual(family, "chromecast")
        self.assertEqual(model, "")
        # …and the id does not say `chromecast` a second time.
        self.assertEqual(
            self.mgr.make_container_name(family, model, "chromecast-44.44.44.155"),
            "apk-chromecast-44.44.44.155",
        )

    def test_an_unknown_segment_is_dropped_not_filled(self):
        """A type with no model is named by its type alone — never 'device'."""
        name = self.mgr.make_container_name("Oscilloscope", "", "TCPIP-44.44.44.222-gpib7-6-INSTR")
        self.assertEqual(name, "apk-oscilloscope-tcpip-44.44.44.222-gpib7-6-instr")
        self.assertNotIn("generic", name)
        self.assertNotIn("-device-", name)

    def test_no_placeholder_survives_any_shape(self):
        """The regression itself: not one of these may contain either word."""
        shapes = [
            ("Generic", "Device", "visa-3145J01840", "visa"),
            ("Generic", "Device", "status", "engine"),
            ("Generic", "34401A", "gpib0-22-INSTR", "visa"),
            ("DMM", "Device", "TCPIP-44.44.44.222-gpib7-5-INSTR", "visa"),
            ("", "", "lonely-device", ""),
        ]
        for family, model, device_id, protocol in shapes:
            f, m = self.mgr.resolve_identity(family, model, protocol)
            name = self.mgr.make_container_name(f, m, device_id)
            self.assertFalse(name.startswith("apk-generic"), name)
            self.assertNotIn("-generic-", name)
            self.assertNotIn("-device-", name)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_identity_improving_renames_the_container(self, mock_launch):
        """Named before it was identified, renamed once it answers."""
        mock_launch.return_value = True
        self.mgr.on_device_discovered({"id": "gpib0-22-INSTR", "protocol": "visa"})
        inst = self.mgr.instruments["gpib0-22-INSTR"]
        self.assertEqual(inst.container_name, "apk-visa-gpib0-22-instr")

        self.mgr.on_device_discovered(
            {"id": "gpib0-22-INSTR", "protocol": "visa", "model": "34401A"}
        )
        self.assertEqual(inst.family, "DMM")
        self.assertEqual(inst.container_name, "apk-dmm-34401a-gpib0-22-instr")
        self.assertEqual(len(self.mgr.instruments), 1)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_presence_topic_folds_two_records_into_one(self, mock_launch):
        """One meter, one record: the protocol layer names the Discovery topic
        it came from, so the nameless duplicate is absorbed rather than run."""
        mock_launch.return_value = True
        presence = "APK.audio/Discovery/visa/visa:TCPIP::44.44.44.222::gpib7-2::INSTR"

        # Discovery sees it first and knows only that something is there.
        self.mgr.on_device_discovered(
            {"id": "visa:TCPIP::44.44.44.222::gpib7-2::INSTR", "protocol": "visa",
             "presence_topic": presence}
        )
        self.assertEqual(len(self.mgr.instruments), 1)

        # Then apkaudio-visa answers *IDN? and files it as DMM/34401A/Dev0.
        self.mgr.on_device_discovered(
            {"id": "Dev0", "family": "DMM", "model": "34401A", "protocol": "visa",
             "presence_topic": presence}
        )
        self.assertEqual(len(self.mgr.instruments), 1)
        self.assertIn("Dev0", self.mgr.instruments)
        self.assertEqual(self.mgr.instruments["Dev0"].container_name, "apk-dmm-34401a-dev0")

    # ── AN ATTRIBUTE IS NOT A DEVICE ──────────────────────────────────────

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_a_topic_leaf_does_not_mint_a_device(self, mock_launch):
        """`.../Device/speaker/garage_speaker/friendly_name` is one Chromecast's
        NAME, not a seventh Chromecast."""
        mock_launch.return_value = True
        for leaf_id in ("friendly_name", "service_type", "sample_rate", "hostname"):
            got = self.mgr.on_device_discovered(
                {"id": leaf_id, "family": "speaker", "model": "garage_speaker",
                 "protocol": "dnssd"},
                allow_create=False,
            )
            self.assertIsNone(got, leaf_id)
        self.assertEqual(len(self.mgr.instruments), 0)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_an_announcing_leaf_still_mints_a_device(self, mock_launch):
        """`resource` and `raw_idn` are how a device says it is there."""
        mock_launch.return_value = True
        inst = self.mgr.on_device_discovered(
            {"id": "Dev0", "family": "DMM", "model": "34401A", "protocol": "visa",
             "resource": "TCPIP::44.44.44.222::gpib7,2::INSTR"},
            allow_create=True,
        )
        self.assertIsNotNone(inst)
        self.assertEqual(inst.container_name, "apk-dmm-34401a-dev0")

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_a_non_announcing_leaf_still_updates_a_known_device(self, mock_launch):
        """Update-only is not ignore-only: the device exists, so the value lands."""
        mock_launch.return_value = True
        inst = self.mgr.on_device_discovered({"id": "Dev0", "family": "DMM", "model": "34401A",
                                       "protocol": "visa"})
        self.mgr.on_device_discovered(
            {"id": "Dev0", "status": "online"}, allow_create=False
        )
        self.assertEqual(len(self.mgr.instruments), 1)
        self.assertEqual(self.mgr.instruments[inst.device_id].status, "online")

    def test_report_structure(self):
        report = self.mgr.report()
        self.assertIn("instruments", report)
        self.assertIn("running", report)
        self.assertIn("dockerConnected", report)
        self.assertIn("defaultImage", report)
        self.assertIn("instrumentsDirectory", report)
        self.assertIn("pluginsDirectory", report)

    def test_build_mounts(self):
        inst = InstrumentRecord(
            device_id="dev0",
            family="dmm",
            model="34401a",
            make="hp",
            resource="TCPIP::1.2.3.4::INSTR",
        )
        mounts = self.mgr._build_mounts(inst)
        targets = [m["Target"] for m in mounts]
        self.assertIn("/instruments", targets)
        self.assertIn("/plugins", targets)
        self.assertIn("/APK:PODS/POD:APK_THICK/APK:INSTRUMENTS", targets)
        self.assertIn("/APK:PODS/POD:APK_THICK/APK:plugin", targets)

    def test_find_specific_instrument_dir(self):
        found = self.mgr._find_specific_instrument_dir("DMM", "34401A")
        if found:
            self.assertTrue(found.endswith("34401A"))

    # ── GROUPING & DEDUPLICATION ACROSS PROTOCOLS ─────────────────────────

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_grouping_by_ip_across_protocols(self, mock_launch):
        """DNS-SD and AppleTV sighting the same IP are grouped into one device."""
        mock_launch.return_value = True
        inst1 = self.mgr.on_device_discovered({
            "id": "dnssd-44.44.44.150",
            "protocol": "dnssd",
            "ip": "44.44.44.150",
        })
        self.assertIsNotNone(inst1)
        self.assertEqual(len(self.mgr.instruments), 1)

        # Second sighting from appletv with the same IP
        inst2 = self.mgr.on_device_discovered({
            "id": "appletv-44.44.44.150",
            "protocol": "appletv",
            "ip": "44.44.44.150",
            "model": "Apple TV HD",
        })
        self.assertIsNotNone(inst2)
        self.assertEqual(len(self.mgr.instruments), 1)
        self.assertEqual(inst2.protocol, "appletv")
        self.assertEqual(inst2.model, "Apple TV HD")

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_grouping_by_hostname_across_protocols(self, mock_launch):
        """DNS-SD and AppleTV sighting living-room.local are grouped into one device."""
        mock_launch.return_value = True
        self.mgr.on_device_discovered({
            "id": "dnssd:Living-Room.local",
            "protocol": "dnssd",
            "hostname": "Living-Room.local",
        })
        self.assertEqual(len(self.mgr.instruments), 1)

        self.mgr.on_device_discovered({
            "id": "appletv:Living-Room.local",
            "protocol": "appletv",
            "hostname": "living-room",
        })
        self.assertEqual(len(self.mgr.instruments), 1)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_grouping_discovery_presence_ids_by_host(self, mock_launch):
        """Discovery presence ids carry protocol:host[:port] and NO address. One
        RAVENNA/NMOS box announced by three protocols is one device — this was
        three containers (apk-nmos-wbs-32me-right, …-right.local-80, ravenna-…)."""
        mock_launch.return_value = True
        for proto, dev in (("nmos", "nmos:WBS-32ME-RIGHT.local:80"),
                           ("ravenna", "ravenna:WBS-32ME-RIGHT.local"),
                           ("dnssd", "dnssd:WBS-32ME-RIGHT.local"),
                           ("nmos", "WBS-32ME-RIGHT")):
            self.mgr.on_device_discovered({"id": dev, "protocol": proto,
                                           "presence_topic": f"APK.audio/Discovery/{proto}/{dev}"})
        self.assertEqual(len(self.mgr.instruments), 1)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_protocol_prefix_is_not_a_host(self, mock_launch):
        """`ptp:` and `nmos:` are protocols. Keying the host as text-before-the-colon
        merged every PTP clock, and every NMOS node, into one device."""
        mock_launch.return_value = True
        self.mgr.on_device_discovered({"id": "ptp:00:07:f5:ff:fe:42:06:a2", "protocol": "ptp"})
        self.mgr.on_device_discovered({"id": "ptp:00:0a:92:ff:fe:02:77:5b", "protocol": "ptp"})
        self.mgr.on_device_discovered({"id": "nmos:WBS-32ME-RIGHT.local:80", "protocol": "nmos"})
        self.mgr.on_device_discovered({"id": "nmos:Desk-preMO.local:80", "protocol": "nmos"})
        self.assertEqual(len(self.mgr.instruments), 4)

    def test_extract_mac_from_eight_octet_ptp_ids(self):
        """Every spelling of the Dante box's PTP identity is its one MAC."""
        for raw in ("ptp:01:01:00:0a:92:02:77:5b", "ptp:02:01:00:0a:92:02:77:5b",
                    "ptp:00_0A_92_FF_FE_02_77_5B-1-d0", "dante-00-0a-92-02-77-5b",
                    "ptp:00:0a:92:ff:fe:02:77:5b"):
            self.assertEqual(instrument_launcher.extract_mac(raw), "00:0a:92:02:77:5b", raw)

    def test_extract_hostname_spellings(self):
        for raw, proto in (("nmos:WBS-32ME-RIGHT.local:80", "nmos"),
                           ("WBS-32ME-RIGHT_local_80", "nmos"),
                           ("nmos-WBS-32ME-RIGHT.local-80", "nmos"),
                           ("ravenna-WBS-32ME-RIGHT.local", "ravenna"),
                           ("WBS-32ME-RIGHT", "")):
            self.assertEqual(instrument_launcher.extract_hostname(raw, proto), "wbs-32me-right", raw)
        for raw in ("ptp:01:01:00:0a:92:02:77:5b", "Dev0", "44.44.44.1:80",
                    "chromecast:52d674149f6a88568c6f6a48f042a4bb"):
            self.assertIsNone(instrument_launcher.extract_hostname(raw), raw)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_grouping_by_uuid(self, mock_launch):
        """Chromecast UUID sightings with dashes or bare hex map to the same device."""
        mock_launch.return_value = True
        self.mgr.on_device_discovered({
            "id": "chromecast:52d674149f6a88568c6f6a48f042a4bb",
            "protocol": "chromecast",
            "uuid": "52d67414-9f6a-8856-8c6f-6a48f042a4bb",
        })
        self.assertEqual(len(self.mgr.instruments), 1)

        self.mgr.on_device_discovered({
            "id": "dnssd:52d67414-9f6a-8856-8c6f-6a48f042a4bb.local",
            "protocol": "dnssd",
        })
        self.assertEqual(len(self.mgr.instruments), 1)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_grouping_by_mac_and_ptp_clock_id(self, mock_launch):
        """PTP EUI-64 clock identity correlates with device MAC address."""
        mock_launch.return_value = True
        # PTP clock identity holding MAC 00:0a:92:02:77:5b
        self.mgr.on_device_discovered({
            "id": "ptp:00_0A_92_FF_FE_02_77_5B-1-d0",
            "protocol": "ptp",
        })
        self.assertEqual(len(self.mgr.instruments), 1)

        # Dante device with same MAC
        self.mgr.on_device_discovered({
            "id": "dante:Metro16-DANTE2AVB",
            "protocol": "dante",
            "mac": "00:0a:92:02:77:5b",
        })
        self.assertEqual(len(self.mgr.instruments), 1)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_a_serial_from_another_protocol_contradicts_nothing(self, mock_launch):
        """The bench's Metro16: Dante files it by MAC, its PTP clock by clock
        identity. Both are that protocol's serial, not comparable ones, so the
        MAC match folds them instead of burying the Dante box as `superseded`."""
        mock_launch.return_value = True
        self.mgr.on_device_discovered({
            "id": "dante:00:0a:92:02:77:5b", "protocol": "dante", "model": "Audinate DCM",
            "make": "PreSonus", "serial": "00:0a:92:02:77:5b", "mac": "00:0a:92:02:77:5b",
        })
        self.mgr.on_device_discovered({
            "id": "ptp:00_0A_92_FF_FE_02_77_5B-1-d0", "protocol": "ptp", "model": "PTP Clock",
            "class": "Clock", "serial": "00_0A_92_FF_FE_02_77_5B-1-d0",
        })
        recs = list(self.mgr.instruments.values())
        self.assertEqual(len(recs), 1, sorted(self.mgr.instruments))
        self.assertEqual((recs[0].protocol, recs[0].model), ("dante", "Audinate DCM"))
        self.mgr.docker.remove_container.assert_not_called()

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_a_serial_from_the_same_protocol_still_contradicts(self, mock_launch):
        mock_launch.return_value = True
        self.mgr.on_device_discovered({"id": "visa:MY1", "protocol": "visa", "model": "33210A",
                                       "serial": "MY1", "mac": "00:30:d3:1e:2a:01"})
        self.mgr.on_device_discovered({"id": "visa:MY2", "protocol": "visa", "model": "33210A",
                                       "serial": "MY2", "mac": "00:30:d3:1e:2a:01"})
        self.assertEqual(len(self.mgr.instruments), 2)

    # ── FILTERING GHOSTS & METADATA ───────────────────────────────────────

    def test_ignored_meta_topics_and_numbers(self):
        """Event, status, channels, and numeric IDs are never created as devices."""
        for token in (
            "event", "status", "channels", "n-a", "1", "16", "device",
            "Ch10-Metro16", "ch3", "Chan5", "Ch3@Metro16-DANTE2AVB",
            "Ch10@Metro16-DANTE2AVB", "dante-ch10-metro16-dante2avb",
            "midi:Midi-Through:Midi-Through-Port-0-14:0", "midi-through-port-0", ""
        ):
            res = self.mgr.on_device_discovered({"id": token, "protocol": "ptp"})
            self.assertIsNone(res, f"Token {token} should be ignored")
        self.assertEqual(len(self.mgr.instruments), 0)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_row_fields_correlation(self, mock_launch):
        """Discovered table rows with 'device' and 'addresses' correlate properly."""
        mock_launch.return_value = True
        inst = self.mgr.on_device_discovered({
            "device": "Living Room",
            "addresses": "44.44.44.150",
            "protocol": "appletv",
        })
        self.assertIsNotNone(inst)
        self.assertEqual(len(self.mgr.instruments), 1)

        # Later sighting with ID appletv:44.44.44.150 groups into the same instrument
        inst2 = self.mgr.on_device_discovered({
            "id": "appletv:44.44.44.150",
            "ip": "44.44.44.150",
            "protocol": "appletv",
        })
        self.assertIsNotNone(inst2)
        self.assertEqual(len(self.mgr.instruments), 1)
        self.assertEqual(inst2.device_id, inst.device_id)

    def test_ignored_loopback_and_bridge_ips(self):
        """Loopback (127.0.0.1) and Docker bridges (172.18.0.1) are ignored."""
        for ip in ("127.0.0.1", "172.17.0.1", "172.18.0.1", "172.20.0.1"):
            res = self.mgr.on_device_discovered({
                "id": f"chromecast:{ip}",
                "protocol": "chromecast",
                "ip": ip,
            })
            self.assertIsNone(res, f"IP {ip} should be ignored")
        self.assertEqual(len(self.mgr.instruments), 0)

    @patch.object(InstrumentPodManager, "_launch_container_locked")
    def test_gateway_instruments_not_deduplicated_by_ip(self, mock_launch):
        """Multiple instruments sharing a gateway IP (e.g. 34401A multimeters on E5810) are kept distinct."""
        mock_launch.return_value = True
        dmm0 = self.mgr.on_device_discovered({
            "id": "Dev0",
            "family": "DMM",
            "model": "34401A",
            "resource": "TCPIP::44.44.44.222::gpib7,2::INSTR",
        })
        dmm1 = self.mgr.on_device_discovered({
            "id": "Dev1",
            "family": "DMM",
            "model": "34401A",
            "resource": "TCPIP::44.44.44.222::gpib7,4::INSTR",
        })
        dmm2 = self.mgr.on_device_discovered({
            "id": "Dev2",
            "family": "DMM",
            "model": "34401A",
            "resource": "TCPIP::44.44.44.222::gpib7,5::INSTR",
        })
        self.assertEqual(len(self.mgr.instruments), 3)
        self.assertIn(dmm0.device_id, self.mgr.instruments)
        self.assertIn(dmm1.device_id, self.mgr.instruments)
        self.assertIn(dmm2.device_id, self.mgr.instruments)
        self.assertEqual(dmm0.container_name, "apk-dmm-34401a-dev0")
        self.assertEqual(dmm1.container_name, "apk-dmm-34401a-dev1")
        self.assertEqual(dmm2.container_name, "apk-dmm-34401a-dev2")

    def test_gateway_instruments_reconcile_preserves_all(self):
        """Reconcile adopts multiple gateway containers sharing an IP without deleting any."""
        mock_containers = [
            {
                "Id": "111111111111",
                "Names": ["/apk-dmm-34401a-dev0"],
                "State": "running",
                "Labels": {
                    "apk.audio.pod": "POD:APK_THICK",
                    "apk.audio.role": "instrument",
                    "apk.audio.device_id": "Dev0",
                    "apk.audio.family": "DMM",
                    "apk.audio.model": "34401A",
                    "apk.audio.resource": "TCPIP::44.44.44.222::gpib7,2::INSTR",
                },
            },
            {
                "Id": "222222222222",
                "Names": ["/apk-dmm-34401a-dev1"],
                "State": "running",
                "Labels": {
                    "apk.audio.pod": "POD:APK_THICK",
                    "apk.audio.role": "instrument",
                    "apk.audio.device_id": "Dev1",
                    "apk.audio.family": "DMM",
                    "apk.audio.model": "34401A",
                    "apk.audio.resource": "TCPIP::44.44.44.222::gpib7,4::INSTR",
                },
            },
            {
                "Id": "333333333333",
                "Names": ["/apk-dmm-34401a-dev2"],
                "State": "running",
                "Labels": {
                    "apk.audio.pod": "POD:APK_THICK",
                    "apk.audio.role": "instrument",
                    "apk.audio.device_id": "Dev2",
                    "apk.audio.family": "DMM",
                    "apk.audio.model": "34401A",
                    "apk.audio.resource": "TCPIP::44.44.44.222::gpib7,5::INSTR",
                },
            },
        ]
        self.mgr.docker.list_containers = MagicMock(return_value=mock_containers)
        self.mgr.docker.remove_container = MagicMock()

        self.mgr.reconcile()

        self.assertEqual(len(self.mgr.instruments), 3)
        self.assertIn("34401a-dev0", self.mgr.instruments)
        self.assertIn("34401a-dev1", self.mgr.instruments)
        self.assertIn("34401a-dev2", self.mgr.instruments)
        self.mgr.docker.remove_container.assert_not_called()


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

class TestUnreachableIsDead(unittest.TestCase):
    """ALL THINGS NOT REACHABLE ARE DEAD — the manager buries them itself."""

    def setUp(self):
        self.docker = MagicMock()
        self.docker.socket_available = False
        self.docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=self.docker, auto_launch=False)
        self.mgr.arp_mac = lambda ip: None
        self.alive = {"44.44.44.222": False, "44.44.44.33": True}
        self.probed = []

        def reachable(ip):
            self.probed.append(ip)
            return self.alive[ip]

        self.mgr.reachable = reachable
        for dev_id, res in [
            ("34401a-dev0", "TCPIP::44.44.44.222::gpib7,2::INSTR"),
            ("54641d-dev0", "TCPIP::44.44.44.222::gpib7,16::INSTR"),
            ("33220a-my44044028", "TCPIP0::44.44.44.33::5025::SOCKET"),
        ]:
            self.mgr.instruments[dev_id] = InstrumentRecord(
                device_id=dev_id, family="visa", model="", make="", resource=res,
                container_name=f"apk-{dev_id}", container_status="running",
            )
        self.mgr.by_ip["44.44.44.33"] = "33220a-my44044028"

    def test_unreachable_instruments_are_buried_after_the_strikes(self):
        for _ in range(instrument_launcher.LIVENESS_STRIKES - 1):
            self.assertEqual(self.mgr.patrol_liveness(), [])
        buried = self.mgr.patrol_liveness()
        self.assertEqual(sorted(buried), ["34401a-dev0", "54641d-dev0"])
        self.assertEqual(set(self.mgr.instruments), {"33220a-my44044028"})
        removed = sorted(c.args[0] for c in self.docker.remove_container.call_args_list)
        self.assertEqual(removed, ["apk-34401a-dev0", "apk-54641d-dev0"])

    def test_one_probe_per_gateway_not_per_instrument(self):
        self.mgr.patrol_liveness()
        self.assertEqual(sorted(self.probed), ["44.44.44.222", "44.44.44.33"])

    def test_a_reply_resets_the_count(self):
        self.mgr.patrol_liveness()
        self.mgr.patrol_liveness()
        self.alive["44.44.44.222"] = True
        self.mgr.patrol_liveness()
        self.alive["44.44.44.222"] = False
        self.mgr.patrol_liveness()
        self.assertEqual(len(self.mgr.instruments), 3, "a flap is not LIVENESS_STRIKES in a row")

    def test_forgotten_everywhere(self):
        self.alive["44.44.44.33"] = False
        for _ in range(instrument_launcher.LIVENESS_STRIKES):
            self.mgr.patrol_liveness()
        self.assertEqual(self.mgr.by_ip, {})
        self.assertEqual(self.mgr.instruments, {})

    def test_no_address_is_left_alone(self):
        self.mgr.instruments["usb"] = InstrumentRecord(
            device_id="usb", family="visa", model="", make="",
            resource="USB0::0x0957::0x0607::MY1::INSTR")
        for _ in range(instrument_launcher.LIVENESS_STRIKES):
            self.mgr.patrol_liveness()
        self.assertIn("usb", self.mgr.instruments)

    def test_offline_announcement_launches_nothing(self):
        self.mgr.auto_launch = True
        with patch.object(self.mgr, "_launch_container_locked") as launch:
            self.mgr.on_device_discovered({
                "id": "n9340b-dev0", "protocol": "visa", "model": "N9340B",
                "resource": "TCPIP0::44.44.44.66::INSTR", "status": "offline",
            })
            launch.assert_not_called()

    def test_arp_reads_complete_entries_only(self):
        import tempfile
        with tempfile.NamedTemporaryFile("w", delete=False) as f:
            f.write("IP address       HW type     Flags       HW address            Mask     Device\n")
            f.write("44.44.44.222     0x1         0x0         00:00:00:00:00:00     *        enp12s0\n")
            f.write("44.44.44.33      0x1         0x2         00:30:d3:05:70:7e     *        enp12s0\n")
        try:
            self.assertFalse(instrument_launcher.arp_resolved("44.44.44.222", f.name))
            self.assertTrue(instrument_launcher.arp_resolved("44.44.44.33", f.name))
            self.assertFalse(instrument_launcher.arp_resolved("44.44.44.9", f.name))
        finally:
            os.unlink(f.name)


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


class TestIdentityVerifiedNow(unittest.TestCase):
    """IT SHOULD NOT TRUST ANYTHING. DHCP moved the 33210A (MY48000299) from
    44.44.44.155 to .152 and a Google Cast group took .155 — and ANSWERS. An
    address is a hint; a container lives only while its device is verified
    present as itself, and trust lasts VERIFIED_TTL_SECS."""

    NODE = "APK.audio/System/Protocols/visa/Device/Generator/33210A/Dev0"
    MAC_33210A = "00:30:d3:1e:2a:01"
    MAC_CAST = "f4:f5:d8:aa:bb:cc"
    CAST_UUID = "52d67414-9f6a-8856-8c6f-6a48f042a4bb"

    def setUp(self):
        import agent_supervision
        self.bus = agent_supervision.ProtocolPlane
        self.docker = MagicMock()
        self.docker.socket_available = False
        self.docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=self.docker, auto_launch=False)
        self.t = [1000.0]
        self.mgr.clock = lambda: self.t[0]
        self.mgr.started_at = self.t[0]
        self.alive = {}
        self.arp = {}
        self.mgr.reachable = lambda ip: self.alive.get(ip, True)
        self.mgr.arp_mac = lambda ip: self.arp.get(ip)
        self.plane = MagicMock()
        self.plane.supervisor.instrument_manager = self.mgr

    def send(self, topic, payload, retained=False):
        self.bus.on_bus_message(self.plane, topic, payload, retained)

    def doc(self, ip, **over):
        import time
        base = {
            "manufacturer": "Agilent Technologies", "model": "33210A",
            "serial": "MY48000299", "raw_idn": "Agilent Technologies,33210A,MY48000299,1.04",
            "resource": f"TCPIP::{ip}::gpib7,1::INSTR", "status": "identified",
            "device_type": "Generator", "last_online": "-1",
            "online_since": int(time.time()) - 86400, "connected": "1", "reachable": "1",
        }
        base.update(over)
        return json.dumps(base)

    def patrol(self, passes=1):
        buried = []
        for _ in range(passes):
            buried += self.mgr.patrol_liveness()
        return buried

    def removed(self):
        return [c.args[0] for c in self.docker.remove_container.call_args_list]

    # ── THE MOVED INSTRUMENT ─────────────────────────────────────────────

    def test_moved_instrument_buried_although_its_old_ip_answers(self):
        """A different MAC at the IP is the device NOT being there."""
        self.arp["44.44.44.155"] = self.MAC_33210A
        self.send(self.NODE, self.doc("44.44.44.155"))
        inst = self.mgr.instruments["33210a-dev0"]
        self.assertEqual(inst.mac, self.MAC_33210A, "the MAC it was verified with is stored")
        self.assertEqual(self.patrol(), [])

        self.arp["44.44.44.155"] = self.MAC_CAST      # the Cast group, which answers
        self.alive["44.44.44.155"] = True
        self.assertEqual(self.patrol(instrument_launcher.LIVENESS_STRIKES - 1), [])
        self.assertEqual(self.patrol(), ["33210a-dev0"])
        self.assertIn(inst.container_name, self.removed())
        self.assertEqual(self.mgr.instruments, {})

    def test_hunter_saying_unreachable_buries_although_the_ip_answers(self):
        """The hunter re-*IDN?s by resource; connected 0 / unreachable = gone."""
        self.send(self.NODE, self.doc("44.44.44.155"))
        self.send(self.NODE, self.doc("44.44.44.155", connected="0", reachable="0",
                                      status="unreachable"))
        self.assertEqual(self.mgr.instruments["33210a-dev0"].status, "offline")
        self.assertEqual(self.patrol(instrument_launcher.LIVENESS_STRIKES - 1), [])
        self.assertEqual(self.patrol(), ["33210a-dev0"])

    def test_wiped_document_buries(self):
        self.send(self.NODE, self.doc("44.44.44.155"))
        self.send(self.NODE, "")
        self.assertEqual(self.patrol(instrument_launcher.LIVENESS_STRIKES), ["33210a-dev0"])

    def test_same_node_at_a_new_ip_replaces_the_container(self):
        """The hunter re-files Dev0 at .152: the old container (resource baked
        into its env) goes, and the record follows the device."""
        self.arp["44.44.44.155"] = self.MAC_33210A
        self.send(self.NODE, self.doc("44.44.44.155"))
        old_name = self.mgr.instruments["33210a-dev0"].container_name
        self.arp["44.44.44.152"] = self.MAC_33210A
        self.send(self.NODE, self.doc("44.44.44.152"))
        self.assertEqual(list(self.mgr.instruments), ["33210a-dev0"])
        self.assertIn("44.44.44.152", self.mgr.instruments["33210a-dev0"].resource)
        self.assertIn(old_name, self.removed())
        self.assertEqual(self.patrol(instrument_launcher.LIVENESS_STRIKES), [])

    # ── ADOPTED FROM DOCKER: STALE UNTIL VERIFIED ────────────────────────

    def adopt(self, resource="TCPIP::44.44.44.155::gpib7,1::INSTR"):
        self.docker.list_containers.return_value = [{
            "Id": "abcdefabcdef", "Names": ["/apk-generator-33210a-dev0"], "State": "running",
            "Labels": {"apk.audio.role": "instrument", "apk.audio.device_id": "33210a-dev0",
                       "apk.audio.family": "Generator", "apk.audio.model": "33210A",
                       "apk.audio.protocol": "visa", "apk.audio.resource": resource},
        }]
        self.mgr.reconcile()
        self.docker.list_containers.return_value = []
        self.assertIn("33210a-dev0", self.mgr.instruments)
        return self.mgr.instruments["33210a-dev0"].container_name

    def test_adopted_container_with_no_confirming_document_is_buried_after_the_ttl(self):
        name = self.adopt()
        self.assertEqual(self.patrol(), [])
        self.t[0] += instrument_launcher.VERIFIED_TTL_SECS - 1
        self.assertEqual(self.patrol(), [], "within the TTL it is only a hint")
        self.t[0] += 2
        self.assertEqual(self.patrol(), ["33210a-dev0"])
        self.assertIn(name, self.removed())

    def test_a_stale_retained_replay_does_not_verify(self):
        """Retained messages replay on subscribe at any age."""
        self.adopt()
        self.send(self.NODE, self.doc("44.44.44.155"), retained=True)
        self.t[0] += instrument_launcher.VERIFIED_TTL_SECS + 1
        self.assertEqual(self.patrol(), ["33210a-dev0"])

    def test_a_freshly_stamped_retained_document_verifies(self):
        import time
        self.adopt()
        self.send(self.NODE, self.doc("44.44.44.155", online_since=int(time.time()) - 30),
                  retained=True)
        self.t[0] += instrument_launcher.VERIFIED_TTL_SECS - 1
        self.assertEqual(self.patrol(), [])

    def test_a_live_document_verifies_an_adopted_container(self):
        self.adopt()
        self.t[0] += 200
        self.send(self.NODE, self.doc("44.44.44.155"))
        self.t[0] += 200
        self.assertEqual(self.patrol(), [], "verified 200s ago, not 400s")

    # ── THE FIVE-MINUTE DECAY ────────────────────────────────────────────

    def test_trust_decays_after_five_minutes_without_reverification(self):
        self.assertEqual(instrument_launcher.VERIFIED_TTL_SECS, 300)
        self.send(self.NODE, self.doc("44.44.44.155"))   # no MAC known: nothing re-proves it
        self.t[0] += 299
        self.assertEqual(self.patrol(), [])
        self.t[0] += 2
        self.assertEqual(self.patrol(), ["33210a-dev0"])

    def test_its_own_mac_at_its_ip_keeps_reverifying_it(self):
        self.arp["44.44.44.155"] = self.MAC_33210A
        self.send(self.NODE, self.doc("44.44.44.155"))
        for _ in range(4):
            self.t[0] += 200
            self.assertEqual(self.patrol(), [])
        self.assertIn("33210a-dev0", self.mgr.instruments)

    def test_unverified_record_launches_nothing(self):
        self.mgr.auto_launch = True
        with patch.object(self.mgr, "_launch_container_locked") as launch:
            self.send(self.NODE, self.doc("44.44.44.155"), retained=True)
            launch.assert_not_called()
            self.send(self.NODE, self.doc("44.44.44.155"))
            launch.assert_called_once()

    def test_document_freshness(self):
        now = 1_790_300_000
        fresh = instrument_launcher.document_is_fresh
        self.assertTrue(fresh({"last_online": "-1", "online_since": str(now - 60)}, now))
        self.assertFalse(fresh({"last_online": "-1", "online_since": str(now - 3600)}, now))
        self.assertFalse(fresh({"last_online": str(now - 5), "online_since": str(now - 60)}, now))
        self.assertTrue(fresh({"last_seen": str((now - 10) * 1000)}, now))
        self.assertTrue(fresh({"last_seen": "2026-09-24T00:00:00Z"},
                              datetime_epoch("2026-09-24T00:01:00+00:00")))
        self.assertFalse(fresh({}, now))

    # ── AN ADDRESS IS NOT AN IDENTITY ────────────────────────────────────

    def test_two_devices_one_after_another_on_one_ip_stay_two(self):
        self.arp["44.44.44.155"] = self.MAC_33210A
        gen = self.mgr.on_device_discovered({
            "id": "33210a-my48000299", "model": "33210A", "serial": "MY48000299",
            "protocol": "visa", "resource": "TCPIP0::44.44.44.155::INSTR"})
        self.arp["44.44.44.155"] = self.MAC_CAST          # DHCP gave .155 away
        cast = self.mgr.on_device_discovered({
            "id": f"chromecast:{self.CAST_UUID}", "protocol": "chromecast",
            "ip": "44.44.44.155", "uuid": self.CAST_UUID})
        self.assertIsNot(gen, cast)
        self.assertEqual(len(self.mgr.instruments), 2)
        self.assertEqual(gen.mac, self.MAC_33210A)
        self.assertEqual(cast.mac, self.MAC_CAST)
        self.assertEqual(self.mgr.by_ip["44.44.44.155"], cast.device_id)
        buried = self.patrol(instrument_launcher.LIVENESS_STRIKES)
        self.assertEqual(buried, [gen.device_id])
        self.assertEqual(list(self.mgr.instruments), [cast.device_id])

    def test_different_serials_on_one_ip_do_not_fold(self):
        """No ARP at all: the serial alone keeps them apart."""
        a = self.mgr.on_device_discovered({"id": "visa-a", "serial": "MY1", "model": "34401A",
                                           "resource": "TCPIP0::44.44.44.160::INSTR"})
        b = self.mgr.on_device_discovered({"id": "visa-b", "serial": "MY2", "model": "34401A",
                                           "resource": "TCPIP0::44.44.44.160::INSTR"})
        self.assertIsNot(a, b)
        self.assertEqual(len(self.mgr.instruments), 2)
        self.assertEqual(a.serial, "MY1")

    def test_ip_match_never_folds_into_an_unverified_record(self):
        """The Cast group's own sighting must not re-verify the adopted 33210A."""
        self.adopt(resource="TCPIP0::44.44.44.155::INSTR")
        self.mgr.on_device_discovered({"id": "cast-group", "protocol": "chromecast",
                                       "ip": "44.44.44.155"})
        self.assertEqual(sorted(self.mgr.instruments), ["33210a-dev0", "cast-group"])
        self.assertEqual(self.mgr.instruments["33210a-dev0"].protocol, "visa")
        self.t[0] += instrument_launcher.VERIFIED_TTL_SECS + 1
        self.assertIn("33210a-dev0", self.patrol(), "never verified: buried")

    def test_a_stale_index_entry_does_not_win(self):
        self.mgr.by_ip["44.44.44.170"] = "ghost"
        inst = self.mgr.on_device_discovered({"id": "real", "ip": "44.44.44.170",
                                              "protocol": "dnssd"})
        self.assertEqual(inst.device_id, "real")
        self.assertNotIn("ghost", self.mgr.instruments)

    def test_reconcile_keeps_a_container_whose_ip_another_record_claims(self):
        self.mgr.on_device_discovered({"id": "cast-group", "protocol": "chromecast",
                                       "ip": "44.44.44.155"})
        self.adopt(resource="TCPIP0::44.44.44.155::INSTR")
        self.assertEqual(self.removed(), [])
        self.assertEqual(sorted(self.mgr.instruments), ["33210a-dev0", "cast-group"])
        self.assertEqual(self.mgr.by_ip["44.44.44.155"], "cast-group",
                         "an unverified adoption takes no address from a live record")

    # ── NO SERIAL, NO MAC: STILL GOVERNED ────────────────────────────────

    def test_serialless_macless_record_is_governed_by_reachability_and_document(self):
        node = "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev2"
        doc = json.loads(self.doc("44.44.44.222", model="34401A", serial="0",
                                  resource="TCPIP::44.44.44.222::gpib7,5::INSTR"))
        self.send(node, json.dumps(doc))
        inst = self.mgr.instruments["34401a-dev2"]
        self.assertEqual((inst.mac, instrument_launcher.usable_serial(inst.serial)), ("", ""))
        self.assertEqual(self.patrol(5), [], "reachable and confirmed: alive")
        self.alive["44.44.44.222"] = False
        self.assertEqual(self.patrol(instrument_launcher.LIVENESS_STRIKES), ["34401a-dev2"])

    def test_non_serials_contradict_nothing(self):
        for junk in ("", "0", "none", "N/A", "n/a", "unknown"):
            self.assertEqual(instrument_launcher.usable_serial(junk), "", junk)
        a = self.mgr.on_device_discovered({"id": "box", "serial": "0", "protocol": "dnssd",
                                           "ip": "44.44.44.180"})
        b = self.mgr.on_device_discovered({"id": "box-too", "serial": "N/A", "protocol": "appletv",
                                           "ip": "44.44.44.180"})
        self.assertIs(a, b, "serial-less, MAC-less, same IP, verified: one box")


def datetime_epoch(iso):
    from datetime import datetime
    return datetime.fromisoformat(iso).timestamp()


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


class TestLiveHunterVouches(unittest.TestCase):
    """2026-10-25 05:05:01: seven apk-usb-*, a serial and a PTP container
    buried as "stale: last verified ~300s ago" — no IP, no MAC, and presence is
    only written on a transition. A LIVE hunter's "online" re-verifies them; a
    dead hunter's retained "online" does not."""

    PREFIX = "APK.audio/System/Protocols/serial_com/Device/usb-0403-6001-A10KXYZ"
    PRESENCE = "APK.audio/Discovery/serial_com/usb:0403:6001:A10KXYZ"
    TICK = "APK.audio/System/Protocols/serial_com/incoming/telemetry"

    def setUp(self):
        import agent_supervision
        self.docker = MagicMock()
        self.docker.socket_available = False
        self.docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=self.docker, auto_launch=False)
        self.t = [1000.0]
        self.mgr.clock = lambda: self.t[0]
        self.mgr.started_at = self.t[0]
        self.mgr.reachable = lambda ip: True
        self.mgr.arp_mac = lambda ip: None
        plane = MagicMock()
        plane.supervisor.instrument_manager = self.mgr
        self.send = lambda topic, payload, retained=False: \
            agent_supervision.ProtocolPlane.on_bus_message(plane, topic, payload, retained)
        self.send(self.PREFIX + "/model", "FT232R")
        self.send(self.PREFIX + "/manufacturer", "FTDI")
        self.send(self.PREFIX + "/presence_topic", self.PRESENCE)
        self.send(self.PRESENCE, json.dumps({"lastOnline": "2026-10-25T05:00:00Z",
                                             "lastOffline": None,
                                             "lastDiscovered": "2026-10-25T05:00:00Z"}))
        ids = list(self.mgr.instruments)
        self.assertEqual(len(ids), 1, ids)
        self.dev = ids[0]

    def run_for(self, seconds, tick=True, retained=False):
        """Advance the clock in patrol steps, the hunter ticking (or not)."""
        buried = []
        step = instrument_launcher.LIVENESS_INTERVAL_SECS
        elapsed = 0.0
        since_tick = 0.0
        while elapsed < seconds:
            self.t[0] += step
            elapsed += step
            since_tick += step
            if tick and since_tick >= instrument_launcher.HUNTER_TICK_SECS:
                self.send(self.TICK, '{"uptime_s": 1}', retained)
                since_tick = 0.0
            buried += self.mgr.patrol_liveness()
        return buried

    def test_a_live_hunter_keeps_an_addressless_device_trusted(self):
        ttl = instrument_launcher.VERIFIED_TTL_SECS
        self.assertEqual(self.run_for(3 * ttl), [])
        self.assertIn(self.dev, self.mgr.instruments)

    def test_a_dead_hunter_s_online_is_not_trusted(self):
        self.run_for(60)
        buried = self.run_for(instrument_launcher.VERIFIED_TTL_SECS + 60, tick=False)
        self.assertEqual(buried, [self.dev])

    def test_a_retained_tick_is_not_a_live_hunter(self):
        buried = self.run_for(instrument_launcher.VERIFIED_TTL_SECS + 30, retained=True)
        self.assertEqual(buried, [self.dev])

    def test_offline_presence_is_not_vouched_for(self):
        self.send(self.PRESENCE, json.dumps({"lastOnline": "2026-10-25T05:00:00Z",
                                             "lastOffline": "2026-10-25T05:01:00Z",
                                             "lastDiscovered": "2026-10-25T05:00:00Z"}))
        buried = self.run_for(instrument_launcher.VERIFIED_TTL_SECS + 30)
        self.assertEqual(buried, [self.dev])

    def test_another_protocol_s_hunter_does_not_vouch(self):
        def other(seconds):
            for _ in range(int(seconds // 15) + 1):
                self.t[0] += 15
                self.send("APK.audio/System/Protocols/ptp/incoming/telemetry", "{}")
                self.mgr.patrol_liveness()
        other(instrument_launcher.VERIFIED_TTL_SECS + 30)
        self.assertNotIn(self.dev, self.mgr.instruments)


class TestNothingToRemove(unittest.TestCase):
    """Burying a record whose container does not exist removes nothing."""

    def test_no_container_no_remove(self):
        docker = MagicMock()
        docker.socket_available = False
        docker.list_containers.return_value = []
        docker.get_container.return_value = None
        mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)
        mgr.instruments["ttys0-devttys0"] = InstrumentRecord(
            device_id="ttys0-devttys0", family="serial_port", model="ttyS0", make="",
            resource="ASRL/dev/ttyS0::INSTR", container_name="apk-serial_port-ttys0-devttys0")
        mgr._bury_locked("ttys0-devttys0", "test")
        docker.remove_container.assert_not_called()
        self.assertEqual(mgr.instruments, {})

    def test_an_existing_container_is_removed(self):
        docker = MagicMock()
        docker.socket_available = False
        docker.get_container.return_value = {"Id": "abc"}
        mgr = InstrumentPodManager(docker_client=docker, auto_launch=False)
        mgr.instruments["x"] = InstrumentRecord(device_id="x", family="f", model="m", make="", resource="",
                                                 container_name="apk-f-m-x")
        mgr._bury_locked("x", "test")
        docker.remove_container.assert_called_once_with("apk-f-m-x", force=True)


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


class TestNoComposeLabels(unittest.TestCase):
    """The shared image carries `com.docker.compose.service=serial_com`; a
    launched instrument container must not."""

    def setUp(self):
        self.docker = MagicMock()
        self.docker.socket_available = False
        self.docker.list_containers.return_value = []
        self.docker.get_container.return_value = None
        self.docker.image_labels.return_value = {
            "com.docker.compose.project": "apk-audio",
            "com.docker.compose.service": "serial_com",
            "com.docker.compose.version": "2.40.3",
            "org.opencontainers.image.title": "plugins",
        }
        self.docker.create_container.return_value = "f" * 64
        self.docker.start_container.return_value = True
        self.mgr = InstrumentPodManager(docker_client=self.docker, auto_launch=False)
        self.inst = InstrumentRecord(device_id="33220a-my44044028", family="Generator", model="33220A",
                                     make="Agilent", resource="TCPIP0::44.44.44.33::5025::SOCKET")

    def labels(self):
        return self.docker.create_container.call_args.kwargs["labels"]

    def test_compose_labels_are_blanked(self):
        self.assertTrue(self.mgr._launch_container_locked(self.inst))
        labels = self.labels()
        for key in ("project", "service", "version"):
            self.assertEqual(labels["com.docker.compose." + key], "", key)
        self.assertNotIn("org.opencontainers.image.title", labels, "only compose's are touched")
        self.assertEqual(labels["apk.audio.role"], "instrument")

    def test_a_container_still_claiming_a_service_is_remade(self):
        self.docker.get_container.return_value = {
            "Id": "abc", "State": {"Running": True},
            "Mounts": [{"Destination": "/instruments"}],
            "Config": {"Labels": {"com.docker.compose.service": "serial_com"}},
        }
        self.assertTrue(self.mgr._launch_container_locked(self.inst))
        self.docker.remove_container.assert_called()
        self.docker.create_container.assert_called_once()

    def test_a_clean_container_is_adopted(self):
        self.docker.get_container.return_value = {
            "Id": "abc", "State": {"Running": True},
            "Mounts": [{"Destination": "/instruments"}],
            "Config": {"Labels": {"com.docker.compose.service": ""}},
        }
        self.assertTrue(self.mgr._launch_container_locked(self.inst))
        self.docker.create_container.assert_not_called()


class TestSupersededImageIsRemade(unittest.TestCase):
    """A rebuild moves `apk-plugins:local`; a container this launcher made must
    follow it (measured: apk-media-player-* left on 4040f3715582 after up-stack)."""

    OLD, NEW = "sha256:" + "4" * 64, "sha256:" + "7" * 64

    def setUp(self):
        self.docker = MagicMock()
        self.docker.socket_available = False
        self.docker.image_labels.return_value = {}
        self.docker.image_id.return_value = self.NEW
        self.docker.create_container.return_value = "f" * 64
        self.docker.start_container.return_value = True
        self.docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=self.docker, auto_launch=True)
        self.inst = InstrumentRecord(device_id="appletv-x", family="Media Player", model="AppleTV5,3",
                                     make="Apple", resource="44.44.44.152", protocol="appletv",
                                     container_name="apk-media-player-appletv5-3-x",
                                     container_status="running")
        self.mgr.instruments["appletv-x"] = self.inst

    def running(self, image_id):
        return {"Id": "abc", "Image": image_id, "State": {"Running": True},
                "Mounts": [{"Destination": "/instruments"}], "Config": {"Labels": {}}}

    def listed(self, image_id):
        return [{"Id": "abc", "Names": ["/apk-media-player-appletv5-3-x"], "State": "running",
                 "ImageID": image_id, "Labels": {"apk.audio.device_id": "appletv-x",
                                                 "apk.audio.role": "instrument"}}]

    def test_superseded(self):
        f = instrument_launcher.image_superseded
        self.assertTrue(f(self.OLD, self.NEW))
        self.assertFalse(f(self.NEW, self.NEW))
        self.assertFalse(f("", self.NEW), "unknown container image is not a reason to kill")
        self.assertFalse(f(self.OLD, ""), "unknown current image is not a reason to kill")
        self.assertFalse(f(MagicMock(), self.NEW))

    def test_launch_remakes_a_container_on_an_old_image(self):
        self.docker.get_container.return_value = self.running(self.OLD)
        self.assertTrue(self.mgr._launch_container_locked(self.inst))
        self.docker.remove_container.assert_called_once_with("apk-media-player-appletv5-3-x", force=True)
        self.docker.create_container.assert_called_once()

    def test_launch_adopts_a_container_on_the_current_image(self):
        self.docker.get_container.return_value = self.running(self.NEW)
        self.assertTrue(self.mgr._launch_container_locked(self.inst))
        self.docker.create_container.assert_not_called()

    def test_reconcile_remakes_a_verified_running_container(self):
        self.mgr.verified_at["appletv-x"] = self.mgr.clock()
        self.docker.list_containers.return_value = self.listed(self.OLD)
        self.docker.get_container.return_value = self.running(self.OLD)
        self.mgr.reconcile()
        self.docker.create_container.assert_called_once()
        # Remade: the next pass sees the current id and leaves it alone.
        self.docker.create_container.reset_mock()
        self.docker.list_containers.return_value = self.listed(self.NEW)
        self.mgr.reconcile()
        self.docker.create_container.assert_not_called()

    def test_reconcile_leaves_an_unverified_record(self):
        self.docker.list_containers.return_value = self.listed(self.OLD)
        self.docker.get_container.return_value = self.running(self.OLD)
        self.mgr.reconcile()
        self.docker.create_container.assert_not_called()
        self.docker.remove_container.assert_not_called()


if __name__ == "__main__":
    unittest.main()

