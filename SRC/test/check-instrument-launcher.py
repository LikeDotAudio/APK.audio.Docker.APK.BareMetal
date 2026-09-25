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
            "visa:TCPIP0::44.44.44.222::INSTR",
        )

class TestUnreachableIsDead(unittest.TestCase):
    """ALL THINGS NOT REACHABLE ARE DEAD — the manager buries them itself."""

    def setUp(self):
        self.docker = MagicMock()
        self.docker.socket_available = False
        self.docker.list_containers.return_value = []
        self.mgr = InstrumentPodManager(docker_client=self.docker, auto_launch=False)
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
        doc = dict(self.DOC, connected="0")
        self.send(self.NODE, json.dumps(doc))
        self.assertEqual(self.mgr.instruments["34401a-dev2"].status, "offline")

    def test_non_visa_eight_part_leaf_unchanged(self):
        base = "APK.audio/System/Protocols/chromecast/Device/speaker/garage_speaker"
        self.send(base + "/friendly_name", "Garage")
        self.assertEqual(self.mgr.instruments, {}, "a non-announcing leaf never creates")
        self.send(base + "/resource", "192.168.1.77")
        self.assertIn("garage_speaker", self.mgr.instruments)
        self.assertEqual(self.mgr.instruments["garage_speaker"].protocol, "chromecast")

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


if __name__ == "__main__":
    unittest.main()

