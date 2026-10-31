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
sys.path.insert(0, os.path.join(HERE, "..", "Baremetal.Manager"))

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


DOCKTOR_SRC = os.path.normpath(os.path.join(
    HERE, "..", "..", "..", "..", "POD.manager", "MANAGER.Docktor", "SRC"))


def _docktor_validator():
    """MANAGER.Docktor's own `instrument_problems`, or None outside the monorepo."""
    if not os.path.isfile(os.path.join(DOCKTOR_SRC, "manager", "docker_bus.py")):
        return None
    sys.path.insert(0, DOCKTOR_SRC)
    try:
        from manager.docker_bus import instrument_problems
        return instrument_problems
    except Exception:  # noqa: BLE001 — its package failed to import here
        return None
    finally:
        sys.path.remove(DOCKTOR_SRC)


class CreateDocumentPassesDockTor(unittest.TestCase):
    """The live-bench refusal (2026-10-30): `labels not allowed:
    ['com.docker.compose.project', …]`. The launcher's real label set — its own
    keys plus the image's compose labels it blanks — must reach DockTor as a
    document DockTor's validator admits."""

    def _body(self, roots):
        c = Recorder([(201, "{}")])
        labels = {"com.docker.compose.project": "", "com.docker.compose.service": "",
                  "com.docker.compose.version": "", "apk.audio.protected": "true",
                  "apk.audio.role": "instrument", "apk.audio.pod": "POD.THICK",
                  "apk.audio.family": "DMM", "apk.audio.model": "34401A"}
        mounts = [{"Type": "bind", "Source": roots[0], "Target": "/instruments", "ReadOnly": False},
                  {"Type": "bind", "Source": roots[0], "Target": "/APK:PODS/POD:APK_THICK/APK:INSTRUMENTS",
                   "ReadOnly": False, "Consistency": "default"},
                  {"Type": "bind", "Source": roots[1], "Target": "/plugins", "ReadOnly": False}]
        self.assertEqual(c.create_container("apk-dmm-34401a-my1", "apk-plugins:local",
                                            env={"MQTT_PORT": 1883}, labels=labels,
                                            network_mode="host", command=["sh", "-c", "true"],
                                            mounts=mounts), "apk-dmm-34401a-my1")
        return c.calls[0][2]

    def test_no_refused_label_and_only_admitted_keys_leave(self):
        body = self._body(["/repo/PODS/POD.THICK/INSTRUMENTS", "/repo/PODS/POD.THICK/PLUGINS"])
        self.assertEqual(set(body) - docktor_client.CREATE_KEYS, set())
        self.assertFalse([k for k in body["Labels"] if k.startswith(docktor_client.FORBIDDEN_LABEL_PREFIXES)])
        self.assertTrue(all(isinstance(v, str) for v in body["Labels"].values()))
        self.assertEqual(body["Labels"]["apk.audio.role"], "instrument")
        self.assertTrue(all(set(m) <= {"Type", "Source", "Target", "ReadOnly"}
                            for m in body["HostConfig"]["Mounts"]))

    def test_docktors_own_validator_admits_the_document(self):
        problems = _docktor_validator()
        if problems is None:
            self.skipTest("MANAGER.Docktor not beside this node")
        roots = ["/repo/PODS/POD.THICK/INSTRUMENTS", "/repo/PODS/POD.THICK/PLUGINS"]
        saved = {k: os.environ.get(k) for k in ("APK_INSTRUMENT_BIND_ROOTS", "APK_INSTRUMENT_IMAGE")}
        os.environ["APK_INSTRUMENT_BIND_ROOTS"] = ";".join(roots)
        os.environ.pop("APK_INSTRUMENT_IMAGE", None)
        try:
            self.assertEqual(problems("apk-dmm-34401a-my1", self._body(roots)), [])
        finally:
            for k, v in saved.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v


if __name__ == "__main__":
    unittest.main(verbosity=2)
