#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Tests for BareMetal dynamic instrument container launcher & pod supervision.

Verifies:
  1. Name sanitisation produces valid, deterministic Docker container names.
  2. Discovery payloads from MQTT are parsed into complete InstrumentInfo structures.
  3. Dynamic container creation arguments follow POD:APK_THICK conventions (labels, network, env).
  4. DockerEngineClient fallback and container lifecycle operations.

The rest of the launcher's tests are split out by class (ROAD-3756):
check-instrument-launcher-identity.py, -trust.py and -containers.py.

Run directly:
    python3 "APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/test/check-instrument-launcher.py"
"""

import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "Baremetal.Manager"))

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


if __name__ == "__main__":
    unittest.main()
