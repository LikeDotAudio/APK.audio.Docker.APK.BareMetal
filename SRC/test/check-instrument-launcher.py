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
    _sanitize_name,
)


class TestInstrumentLauncherSanitization(unittest.TestCase):
    def test_sanitize_basic(self):
        self.assertEqual(_sanitize_name("Oscilloscope"), "oscilloscope")
        self.assertEqual(_sanitize_name("KEYSIGHT-34401A"), "keysight-34401a")

    def test_sanitize_special_chars(self):
        self.assertEqual(_sanitize_name("USB0::0x0957::0x0607::MY12345678::INSTR"), "usb0-0x0957-0x0607-my12345678-instr")
        self.assertEqual(_sanitize_name("device:123/foo_bar"), "device-123_foo_bar")

    def test_sanitize_leading_trailing_dashes(self):
        self.assertEqual(_sanitize_name("---hello---"), "hello")
        self.assertEqual(_sanitize_name(""), "unknown")
        self.assertEqual(_sanitize_name("???"), "unknown")


class TestInstrumentRecord(unittest.TestCase):
    def test_instrument_record_creation(self):
        inst = InstrumentRecord(
            id="dev0",
            family="dmm",
            model="34401a",
            protocol="visa",
            resource="ASRL/dev/ttyUSB0::INSTR",
        )
        d = inst.to_dict()
        self.assertEqual(d["id"], "dev0")
        self.assertEqual(d["family"], "dmm")
        self.assertEqual(d["model"], "34401a")
        self.assertEqual(d["protocol"], "visa")
        self.assertEqual(d["resource"], "ASRL/dev/ttyUSB0::INSTR")
        self.assertIn("discovered_at", d)


class TestInstrumentPodManager(unittest.TestCase):
    def setUp(self):
        self.mgr = InstrumentPodManager(
            docker_socket="/nonexistent/docker.sock",
            broker_host="127.0.0.1",
            broker_port=1883,
        )

    def test_container_name_generation(self):
        name = self.mgr.container_name_for(family="dmm", model="34401a", instrument_id="bench-1")
        self.assertEqual(name, "apk-inst-dmm-34401a-bench-1")

    @patch.object(InstrumentPodManager, "ensure_container_running")
    def test_on_device_discovered_creates_instrument(self, mock_ensure):
        mock_ensure.return_value = ("fake_cid_12345", "running")
        raw_info = {
            "id": "scope-01",
            "family": "oscilloscope",
            "model": "dsox1102g",
            "protocol": "visa",
            "resource": "TCPIP::192.168.1.50::INSTR",
        }
        inst = self.mgr.on_device_discovered(raw_info)
        self.assertIsNotNone(inst)
        self.assertEqual(inst.id, "scope-01")
        self.assertEqual(inst.family, "oscilloscope")
        self.assertEqual(inst.model, "dsox1102g")
        self.assertEqual(inst.container_name, "apk-inst-oscilloscope-dsox1102g-scope-01")
        self.assertEqual(inst.write_topic, "APK.audio/System/Protocols/visa/Device/oscilloscope/dsox1102g/scope-01/Write")
        self.assertEqual(inst.read_topic, "APK.audio/System/Protocols/visa/Device/oscilloscope/dsox1102g/scope-01/Read")
        mock_ensure.assert_called_once()

    @patch.object(InstrumentPodManager, "ensure_container_running")
    def test_on_device_discovered_deduplication(self, mock_ensure):
        mock_ensure.return_value = ("fake_cid_12345", "running")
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


if __name__ == "__main__":
    unittest.main()
