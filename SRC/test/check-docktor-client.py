#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""docktor_client: the launcher's Docker calls, as DockTor bus requests (BM-11).

No broker: `request` is replaced, and each test holds what the launcher would
put on the wire against DockTor's protocol (MANAGER.Docktor docker_bus.py).

    python3 PODS/POD.THICK/NODE.BareMetal/SRC/test/check-docktor-client.py
"""
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "Baremetal:Manager"))

import docktor_client  # noqa: E402
import instrument_launcher  # noqa: E402


class Recorder(docktor_client.DockTorBusClient):
    def __init__(self, answers=None):
        super().__init__("127.0.0.1", 9)
        self.calls, self.answers = [], list(answers or [])

    def request(self, method, path, body=None):
        self.calls.append((method, path, body))
        return self.answers.pop(0) if self.answers else None


class Wire(unittest.TestCase):
    def test_requests_carry_the_engines_shape_and_a_reply_under_the_base(self):
        doc = json.loads(docktor_client.request_payload("7", "r", "GET", "/x"))
        self.assertEqual(doc, {"id": "7", "reply": "r", "method": "GET", "path": "/x"})
        self.assertTrue(Recorder().reply_topic.startswith(docktor_client.REPLY_BASE + "/"))
        self.assertEqual(docktor_client.REQUEST_TOPIC, "APK.audio/System/ContainerManager/docker/request")
        self.assertEqual(docktor_client.parse_reply(b'{"id":"7","status":204}'), ("7", 204, ""))
        self.assertIsNone(docktor_client.parse_reply(b"nope"))

    def test_the_container_list_is_only_ever_the_instruments(self):
        c = Recorder([(200, "[]")])
        c.list_containers(all_containers=True)
        method, path, _ = c.calls[0]
        self.assertEqual(method, "GET")
        self.assertIn("apk.audio.role%3Dinstrument", path)

    def test_create_is_the_apk_verb_with_a_body_and_returns_the_name(self):
        c = Recorder([(201, json.dumps({"Id": "abc123"}))])
        got = c.create_container("apk-dmm-34401a-my1", "apk-plugins:local", env={"A": "1"},
                                 labels={"apk.audio.role": "instrument"}, command=["sh"])
        self.assertEqual(got, "apk-dmm-34401a-my1", "start is called with this, and DockTor admits names")
        method, path, body = c.calls[0]
        self.assertEqual((method, path), ("POST", "/apk/instrument/apk-dmm-34401a-my1"))
        self.assertEqual(body["Image"], "apk-plugins:local")
        self.assertEqual(body["HostConfig"]["NetworkMode"], "host")
        self.assertEqual(body["Env"], ["A=1"])

    def test_a_refusal_or_silence_is_a_failure_not_a_success(self):
        c = Recorder([(403, "refused"), None])
        self.assertIsNone(c.create_container("apk-x", "img"))
        self.assertFalse(c.start_container("apk-x"))

    def test_lifecycle_paths_are_the_ones_docktor_admits(self):
        c = Recorder([(204, ""), (204, ""), (204, ""), (200, "{}")])
        self.assertTrue(c.start_container("apk-x"))
        self.assertTrue(c.stop_container("apk-x", 3))
        self.assertTrue(c.remove_container("apk-x"))
        self.assertEqual(c.get_container("apk-x"), {})
        self.assertEqual([p for _m, p, _b in c.calls],
                         ["/containers/apk-x/start", "/containers/apk-x/stop?t=3",
                          "/containers/apk-x?force=true", "/containers/apk-x/json"])

    def test_the_pod_manager_defaults_to_docktor_not_the_socket(self):
        mgr = instrument_launcher.InstrumentPodManager(auto_launch=False, broker_port=9)
        self.assertIsInstance(mgr.docker, docktor_client.DockTorBusClient)


if __name__ == "__main__":
    unittest.main(verbosity=2)
