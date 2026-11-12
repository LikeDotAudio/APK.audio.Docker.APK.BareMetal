#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Instrument launcher: the containers it makes.

No compose labels on a launched container, and a container whose image
was superseded is made again.

Split out of check-instrument-launcher.py by its test classes (ROAD-3756);
check.sh runs every test/check-*.py, so these run with it.

Run directly:
    python3 "PODS/POD.THICK/NODE.BareMetal/SRC/test/check-instrument-launcher-containers.py"
"""

import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "Baremetal.Manager"))

import instrument_launcher
from instrument_launcher import (
    InstrumentRecord,
    InstrumentPodManager,
)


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
