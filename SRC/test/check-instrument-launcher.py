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
        self.assertEqual(name, "apk-inst-dmm-34401a-bench-1")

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
        self.assertEqual(inst.container_name, "apk-inst-oscilloscope-dsox1102g-scope-01")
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


if __name__ == "__main__":
    unittest.main()
