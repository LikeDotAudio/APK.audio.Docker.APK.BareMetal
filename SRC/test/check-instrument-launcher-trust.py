#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Instrument launcher: unreachable is dead, and trust decays.

The liveness patrol buries what does not answer, a record is trusted only
VERIFIED_TTL_SECS past its last proof, a live hunter vouches, and burying a
never-launched record removes nothing.

Split out of check-instrument-launcher.py by its test classes (ROAD-3756);
check.sh runs every test/check-*.py, so these run with it.

Run directly:
    python3 "PODS/POD.THICK/NODE.BareMetal/SRC/test/check-instrument-launcher-trust.py"
"""

import json
import os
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


if __name__ == "__main__":
    unittest.main()
