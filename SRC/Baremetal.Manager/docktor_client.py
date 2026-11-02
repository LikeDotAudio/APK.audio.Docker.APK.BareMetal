#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Docker over the bus, for the instrument launcher (BM-11, owner decision 2026-10-30).

Only DockTor holds the Docker socket (Dockers golden rule, law 9). This node no
longer mounts it: every call the instrument launcher makes is a request to
DockTor on the bus, the same wire the discovery engine uses
(DISCOVERY.Engine ``launcher/docker/bus.rs``, MANAGER.Docktor
``SRC/manager/docker_bus.py``)::

    → APK.audio/System/ContainerManager/docker/request          (not retained)
        {"id": "7", "reply": "<REPLY_BASE>/<client>", "method": "GET",
         "path": "/containers/apk-dmm-34401a-my1/json"}
    ← <REPLY_BASE>/<client>                                     (not retained)
        {"id": "7", "status": 200, "body": "<the daemon's body>"}

Owns: ``DockTorBusClient``, a drop-in for ``instrument_launcher.
DockerEngineClient`` (ping, list, inspect, image inspect, create, start, stop,
remove), one MQTT session for its replies, and a fail-fast backoff after an
unanswered call — the engine's ``REPLY_WAIT`` / ``BACKOFF``.

Must not: hold or reach the socket, and must not send DockTor a call it does
not admit. What DockTor admits today is the old gate's list (inspect, start,
stop, kill, delete for ``apk-``/``APK-``/``Plugin-`` names, health). This
client ALSO sends three calls an instrument launch needs and DockTor does not
answer yet — they come back 403 until it does (handoff to MANAGER.Docktor):

    GET  /containers/json?all=1&filters={"label":["apk.audio.role=instrument"]}
    GET  /images/<image>/json
    POST /apk/instrument/<name>        with "body": the create document

The create is its own ``/apk/`` verb with a body, not ``/containers/create``:
DockTor validates the document (the instrument image, ``NetworkMode: host``,
the ``apk.audio.role=instrument`` label, binds only under the INSTRUMENTS and
PLUGINS trees) before it creates anything.

Who may ask is drawn at the broker (DATABUS.Broker.MQTT ``acl.local``): this
session connects as its own identity from ``APK_LAUNCHER_MQTT_USERNAME`` /
``APK_LAUNCHER_MQTT_PASSWORD`` (minted ``apkaudio-baremetal-launcher``,
handoff filed), else with the node's ``broker_auth`` credentials, which a broker
with the operator ACL refuses for ``docker/request``.
"""

from __future__ import annotations

import json
import logging
import os
import socket
import threading
import time
import urllib.parse
from typing import Any, Dict, List, Optional, Tuple

import bus_client
from apkaudio_contracts import families
from apkaudio_contracts.segments import sanitize_segment

logger = logging.getLogger("docktor_client")

REQUEST_TOPIC = families.topic("containerManagerDockerRequest")
REPLY_BASE = families.topic("containerManagerDockerReply", client="_")[:-2]

CREDENTIAL_PREFIX = "APK_LAUNCHER_MQTT"
REPLY_WAIT = 8.0       # seconds one call waits for DockTor (a create + start)
BACKOFF = 20.0         # after an unanswered call, fail fast for this long
INSTRUMENT_LABEL = "apk.audio.role=instrument"
# Label keys DockTor's checked create refuses outright (MANAGER.Docktor
# docker_bus._FORBIDDEN_LABEL_PREFIXES): compose's own — an instrument carrying
# them would pass for a stack container — and the protected marker. The
# launcher BLANKS the image's compose labels for the socket path
# (instrument_launcher.compose_labels_blanked); over the bus the key itself is
# refused, so it is dropped here, and keeping the image's compose labels off the
# container is DockTor's to do server-side.
FORBIDDEN_LABEL_PREFIXES = ("com.docker.compose.", "apk.audio.protected")
CREATE_KEYS = {"Image", "Env", "Labels", "Cmd", "HostConfig"}


def launcher_credentials() -> Optional[Tuple[str, str]]:
    user = os.environ.get(f"{CREDENTIAL_PREFIX}_USERNAME", "").strip()
    password = os.environ.get(f"{CREDENTIAL_PREFIX}_PASSWORD", "").strip()
    return (user, password) if user and password else None


def request_payload(rid: str, reply: str, method: str, path: str,
                    body: Optional[dict] = None) -> str:
    doc: Dict[str, Any] = {"id": rid, "reply": reply, "method": method, "path": path}
    if body is not None:
        doc["body"] = body
    return json.dumps(doc)


def parse_reply(payload: bytes) -> Optional[Tuple[str, int, str]]:
    try:
        doc = json.loads(payload)
        return str(doc["id"]), int(doc["status"]), str(doc.get("body") or "")
    except (ValueError, KeyError, TypeError):
        return None


def _json(text: str) -> Any:
    try:
        return json.loads(text) if text else {}
    except ValueError:
        return {"raw": text}


def create_labels(labels: Optional[Dict[str, Any]]) -> Dict[str, str]:
    """The labels DockTor's checked create admits: strings only, and none of
    the refused prefixes (it answers 403 `labels not allowed` otherwise)."""
    return {str(k): "" if v is None else str(v)
            for k, v in (labels or {}).items()
            if not str(k).startswith(FORBIDDEN_LABEL_PREFIXES)}


def create_mounts(mounts: Optional[List[Dict[str, Any]]]) -> List[Dict[str, Any]]:
    """Mount entries with only the keys DockTor admits (Type, Source, Target, ReadOnly)."""
    keep = ("Type", "Source", "Target", "ReadOnly")
    return [{k: m[k] for k in keep if k in m} for m in (mounts or [])]


class DockTorBusClient:
    """The launcher's Docker client, every call a request to DockTor."""

    def __init__(self, broker_host: Optional[str] = None, broker_port: Optional[int] = None):
        self.broker_host = broker_host or os.environ.get("MQTT_HOST", "127.0.0.1")
        self.broker_port = int(broker_port or os.environ.get("MQTT_PORT", "1883"))
        node = sanitize_segment(socket.gethostname())
        self.client_id = f"baremetal-launcher-{node}-{os.getpid()}"
        self.reply_topic = f"{REPLY_BASE}/{self.client_id}"
        self._pending: Dict[str, Tuple[threading.Event, list]] = {}
        self._lock = threading.Lock()
        self._next = 1
        self._silent_until = 0.0
        self._client = None
        self._started = False

    # ── the session ────────────────────────────────────────────────────────
    def _session(self):
        if self._started:
            return self._client
        self._started = True
        if not bus_client.MQTT_AVAILABLE:
            logger.warning("paho-mqtt absent: the launcher cannot ask DockTor")
            return None
        client = bus_client.new_client(self.client_id)
        own = launcher_credentials()
        if own:
            client.username_pw_set(*own)
        else:
            logger.warning("%s_USERNAME/_PASSWORD unset: asking DockTor with the node's "
                           "credentials, which the operator ACL refuses", CREDENTIAL_PREFIX)

        def on_connect(c, *_a, **_k):
            c.subscribe(self.reply_topic, qos=1)

        def on_message(_c, _u, msg):
            got = parse_reply(msg.payload)
            if not got:
                return
            with self._lock:
                waiter = self._pending.pop(got[0], None)
            if waiter:
                waiter[1].append((got[1], got[2]))
                waiter[0].set()

        client.on_connect = on_connect
        client.on_message = on_message
        client.reconnect_delay_set(1, 10)
        try:
            client.connect_async(self.broker_host, self.broker_port, 30)
            client.loop_start()
        except Exception as exc:  # noqa: BLE001
            logger.warning("cannot reach the broker for DockTor: %s", exc)
            return None
        self._client = client
        return client

    def request(self, method: str, path: str, body: Optional[dict] = None
                ) -> Optional[Tuple[int, str]]:
        """(status, body text) from DockTor, or None when nobody answered."""
        if time.monotonic() < self._silent_until:
            return None
        client = self._session()
        if client is None:
            return None
        with self._lock:
            rid = str(self._next)
            self._next += 1
            waiter = (threading.Event(), [])
            self._pending[rid] = waiter
        info = client.publish(REQUEST_TOPIC, request_payload(rid, self.reply_topic, method, path, body),
                              qos=1, retain=False)
        answered = info.rc == 0 and waiter[0].wait(REPLY_WAIT)
        with self._lock:
            self._pending.pop(rid, None)
        if not answered:
            logger.warning("DockTor did not answer %s %s; failing fast for %ss", method, path, BACKOFF)
            self._silent_until = time.monotonic() + BACKOFF
            return None
        self._silent_until = 0.0
        status, text = waiter[1][0]
        if status == 403:
            logger.warning("DockTor refused %s %s: %s", method, path, text)
        return status, text

    # ── the DockerEngineClient surface ─────────────────────────────────────
    def ping(self) -> bool:
        answer = self.request("GET", "/apk/health")
        return bool(answer and answer[0] == 200)

    def list_containers(self, all_containers: bool = True,
                        label_filter: Optional[str] = None) -> List[dict]:
        # DockTor lists instruments only; an unfiltered list is never asked for.
        label = label_filter or INSTRUMENT_LABEL
        query = urllib.parse.quote(json.dumps({"label": [label]}))
        path = f"/containers/json?all={'1' if all_containers else '0'}&filters={query}"
        answer = self.request("GET", path)
        data = _json(answer[1]) if answer and answer[0] == 200 else []
        return data if isinstance(data, list) else []

    def get_container(self, name_or_id: str) -> Optional[dict]:
        answer = self.request("GET", f"/containers/{name_or_id}/json")
        data = _json(answer[1]) if answer and answer[0] == 200 else None
        return data if isinstance(data, dict) else None

    def _image(self, image: str) -> dict:
        answer = self.request("GET", f"/images/{urllib.parse.quote(image, safe='')}/json")
        data = _json(answer[1]) if answer and answer[0] == 200 else {}
        return data if isinstance(data, dict) else {}

    def image_id(self, image: str) -> str:
        return str(self._image(image).get("Id") or "")

    def image_labels(self, image: str) -> Dict[str, str]:
        return dict((self._image(image).get("Config") or {}).get("Labels") or {})

    def create_container(self, name: str, image: str, env: Optional[Dict[str, str]] = None,
                         labels: Optional[Dict[str, str]] = None, network_mode: str = "host",
                         command: Optional[List[str]] = None, binds: Optional[List[str]] = None,
                         mounts: Optional[List[Dict[str, Any]]] = None) -> Optional[str]:
        host_config: Dict[str, Any] = {"NetworkMode": network_mode,
                                       "RestartPolicy": {"Name": "unless-stopped"},
                                       "MemoryReservation": 6 * 1024 * 1024}
        if binds:
            host_config["Binds"] = binds
        if mounts:
            host_config["Mounts"] = create_mounts(mounts)
        body: Dict[str, Any] = {"Image": image,
                                "Env": [f"{k}={v}" for k, v in (env or {}).items()],
                                "Labels": create_labels(labels), "HostConfig": host_config}
        if command:
            body["Cmd"] = command
        answer = self.request("POST", f"/apk/instrument/{name}", body)
        if not answer or answer[0] not in (200, 201):
            return None
        # THE NAME, NOT THE ID: the caller starts what this returns, and DockTor
        # admits calls by container NAME (`^(Plugin-|APK-|apk-)`) only.
        return name

    def start_container(self, name_or_id: str) -> bool:
        answer = self.request("POST", f"/containers/{name_or_id}/start")
        return bool(answer and answer[0] in (200, 204, 304))

    def stop_container(self, name_or_id: str, timeout_seconds: int = 5) -> bool:
        answer = self.request("POST", f"/containers/{name_or_id}/stop?t={int(timeout_seconds)}")
        return bool(answer and answer[0] in (200, 204, 304))

    def remove_container(self, name_or_id: str, force: bool = True) -> bool:
        answer = self.request("DELETE", f"/containers/{name_or_id}?force={'true' if force else 'false'}")
        return bool(answer and answer[0] in (200, 204, 404))
