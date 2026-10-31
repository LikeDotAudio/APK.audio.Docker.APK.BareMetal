#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Instrument container worker daemon.

Runs inside the dedicated Docker container for a single discovered instrument.
Owns:
  - Maintaining instrument connection (VISA / VXI-11 / TCPIP / Serial).
  - Subscribing to instrument Write topic on MQTT and dispatching SCPI commands.
  - Publishing instrument query responses on Read topic.
  - Publishing instrument heartbeat and liveness on Discovery & Protocol topics.
  - Responding to shutdown signals gracefully.
"""
from __future__ import annotations

import json
import logging
import os
import signal
import socket
import sys
import threading
import time
from datetime import datetime, timezone

try:
    import paho.mqtt.client as mqtt
    MQTT_AVAILABLE = True
except ImportError:
    MQTT_AVAILABLE = False

# THE NODE'S CLIENT ADAPTER AND TOPIC ROOTS WHEN THEY ARE HERE (2026-10-30).
# This worker runs inside an instrument container, which may carry this file
# without `node_paths` or `contracts/python`; then it builds the same client by
# hand, credentials included (APK_MQTT_USERNAME / APK_MQTT_PASSWORD — the
# `broker_auth` contract), under the contract's root spelled once.
try:
    import bus_client
except Exception:  # noqa: BLE001 — any import failure means "not on the node"
    bus_client = None
try:  # the contract alone, when the container carries contracts/python but not the node
    from apkaudio_contracts import families as _families
except Exception:  # noqa: BLE001
    _families = None
# The last resort's one root, for a container with neither (BM-06: no topic is
# typed whole here; every one is built from this or from the contract).
_ROOT = "APK.audio"


def _visa_topic(family: str, model: str, device: str, leaf: str) -> str:
    if bus_client is not None:
        return bus_client.visa_device_topic(family, model, device, leaf)
    if _families is not None:
        try:
            return _families.topic("protocols", proto="visa", path=["Device", family, model, device, leaf])
        except Exception:  # noqa: BLE001 — a segment the grammar refuses
            pass
    return "/".join((_ROOT, "System", "Protocols", "visa", "Device", family, model, device, leaf))


def _presence_topic(device_id: str) -> str:
    if bus_client is not None:
        return bus_client.discovery_topic("visa", device_id)
    if _families is not None:
        try:
            return _families.topic("discovery", protocol="visa", deviceId=device_id)
        except Exception:  # noqa: BLE001
            pass
    return "/".join((_ROOT, "Discovery", "visa", device_id))


def _new_client():
    if bus_client is not None:
        return bus_client.new_client()
    client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2) if hasattr(mqtt, "CallbackAPIVersion") else mqtt.Client()
    user = os.environ.get("APK_MQTT_USERNAME", "")
    password = os.environ.get("APK_MQTT_PASSWORD", "")
    if user and password:
        client.username_pw_set(user, password)
    return client

try:
    import pyvisa
    PYVISA_AVAILABLE = True
except ImportError:
    PYVISA_AVAILABLE = False

logging.basicConfig(
    level=logging.INFO,
    format="[%(asctime)s] [%(levelname)s] [%(name)s] %(message)s",
)
logger = logging.getLogger("instrument_worker")

INSTRUMENT_ID = os.environ.get("APK_INSTRUMENT_ID", "device")
# THE BUS IDENTITY, which is not the container name.
#
# This worker used to publish its presence at `Discovery/visa/{INSTRUMENT_ID}`,
# and INSTRUMENT_ID is the launcher's container id — `{model}-{serial}`,
# lowercased. The VISA hunter publishes the same instrument at the D2 id
# (`visa:{serial}`), so one 33220A held two rows that nothing could reconcile.
# The launcher now derives the id from the contract and passes it in; there is
# deliberately NO local fallback that guesses, because a guess here is how the
# duplicate came back. Without it this worker keeps its data topics and simply
# does not claim presence, which the hunter is already publishing correctly.
DEVICE_ID = os.environ.get("APK_INSTRUMENT_DEVICE_ID", "").strip()
PRESENCE_TOPIC = _presence_topic(DEVICE_ID) if DEVICE_ID else ""
FAMILY = os.environ.get("APK_INSTRUMENT_FAMILY", "Instrument")
MODEL = os.environ.get("APK_INSTRUMENT_MODEL", "Generic")
MAKE = os.environ.get("APK_INSTRUMENT_MAKE", "")
RESOURCE = os.environ.get("APK_INSTRUMENT_RESOURCE", "")
WRITE_TOPIC = os.environ.get(
    "APK_INSTRUMENT_WRITE_TOPIC",
    _visa_topic(FAMILY, MODEL, INSTRUMENT_ID, "Write"),
)
READ_TOPIC = os.environ.get(
    "APK_INSTRUMENT_READ_TOPIC",
    _visa_topic(FAMILY, MODEL, INSTRUMENT_ID, "Read"),
)
BROKER_HOST = os.environ.get("MQTT_HOST", "127.0.0.1")
BROKER_PORT = int(os.environ.get("MQTT_PORT", "1883"))
HEARTBEAT_INTERVAL = 10.0


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def presence_document(online: bool) -> str:
    """A DiscoveryPresence body: the three keys, and nothing else.

    PLAN-3318.01, twin of contracts/*/discovery_presence.*. A reader takes the
    device to be up when `lastOnline` is later than `lastOffline`; any fourth
    key makes `parse_presence` return None and the document unreadable.
    """
    now = now_iso()
    return json.dumps(
        {
            "lastOnline": now if online else None,
            "lastOffline": None if online else now,
            "lastDiscovered": now,
        }
    )


class InstrumentWorker:
    """Manages the communication between MQTT and the physical or simulated instrument."""

    def __init__(self):
        self.running = False
        self.rm = None
        self.inst = None
        self.client = None
        self.lock = threading.Lock()

    def connect_instrument(self) -> bool:
        """Attempt to open VISA session for this instrument."""
        if not RESOURCE:
            logger.info("No resource string provided; operating in virtual bridge mode.")
            return True

        if PYVISA_AVAILABLE:
            try:
                self.rm = pyvisa.ResourceManager("@py")
                self.inst = self.rm.open_resource(RESOURCE, timeout=3000)
                logger.info("Successfully opened VISA resource: %s", RESOURCE)
                return True
            except Exception as exc:
                logger.warning("PyVISA open_resource(%s) failed: %s; falling back to direct mode", RESOURCE, exc)
                self.inst = None

        # Fallback for plain socket instruments (e.g. TCPIP::ip::port::SOCKET or default port 5025)
        if "TCPIP" in RESOURCE:
            logger.info("TCPIP instrument detected; direct SCPI socket fallback ready.")
            return True

        return False

    def send_command(self, cmd: str) -> Optional[str]:
        """Send command to instrument; read response if query."""
        cmd = cmd.strip()
        if not cmd:
            return None

        is_query = cmd.endswith("?")

        with self.lock:
            # 1. Try PyVISA session
            if self.inst is not None:
                try:
                    if is_query:
                        return self.inst.query(cmd).strip()
                    else:
                        self.inst.write(cmd)
                        return None
                except Exception as exc:
                    logger.warning("VISA error executing %r: %s", cmd, exc)

            # 2. Try raw socket for TCPIP
            if "TCPIP" in RESOURCE:
                try:
                    parts = RESOURCE.split("::")
                    ip = parts[1] if len(parts) > 1 else "127.0.0.1"
                    port = 5025
                    if len(parts) > 2 and parts[2].isdigit():
                        port = int(parts[2])

                    with socket.create_connection((ip, port), timeout=3.0) as s:
                        s.sendall((cmd + "\n").encode("utf-8"))
                        if is_query:
                            raw = s.recv(4096)
                            return raw.decode("utf-8", "replace").strip()
                        return None
                except Exception as exc:
                    logger.debug("Raw socket error for %s (%s): %s", ip, cmd, exc)

            # 3. Virtual response if instrument not physically attached
            if is_query:
                if cmd.upper() == "*IDN?":
                    return f"{MAKE or 'APK.audio'},{MODEL},{INSTRUMENT_ID},1.0.0"
                if cmd.upper() == "*STB?":
                    return "0"
                return "OK"
            return None

    def on_mqtt_connect(self, client, _userdata, _flags, _rc, *_rest):
        logger.info("Connected to MQTT broker at %s:%d", BROKER_HOST, BROKER_PORT)
        client.subscribe(WRITE_TOPIC, qos=1)
        logger.info("Subscribed to command topic: %s", WRITE_TOPIC)

        # Publish initial presence
        self.publish_presence(status="online")

    def on_mqtt_message(self, client, _userdata, message):
        cmd = message.payload.decode("utf-8", "replace").strip()
        if not cmd:
            return
        logger.info("Received command on %s: %s", message.topic, cmd)
        resp = self.send_command(cmd)
        if resp is not None:
            logger.info("Publishing response to %s: %s", READ_TOPIC, resp)
            client.publish(READ_TOPIC, resp.encode("utf-8"), qos=1, retain=False)

    def publish_presence(self, status: str = "online"):
        if not self.client or not MQTT_AVAILABLE:
            return

        # NO /record, NO /reachable. The device node is ONE retained object
        # owned by the VISA hunter (it carries `reachable`); a leaf published
        # beside it here would be a second author of the same device. This
        # container says only whether it is up, on its presence topic.
        try:
            if PRESENCE_TOPIC:
                self.client.publish(
                    PRESENCE_TOPIC,
                    presence_document(status == "online"),
                    qos=1,
                    retain=True,
                )
        except Exception as exc:
            logger.debug("Presence publish error: %s", exc)

    def run(self):
        self.running = True
        self.connect_instrument()

        for sig in (signal.SIGTERM, signal.SIGINT):
            signal.signal(sig, self.on_signal)

        if not MQTT_AVAILABLE:
            logger.error("paho-mqtt not available in container; exiting.")
            return 1

        client = _new_client()
        self.client = client

        # Set LWT — the three keys, on the contract topic, so a container that
        # dies says the instrument went offline in a body a reader can parse.
        if PRESENCE_TOPIC:
            client.will_set(
                PRESENCE_TOPIC, presence_document(False), qos=1, retain=True
            )
        else:
            logger.warning(
                "APK_INSTRUMENT_DEVICE_ID unset - not claiming presence for %s; "
                "the VISA hunter owns that topic",
                INSTRUMENT_ID,
            )

        client.on_connect = self.on_mqtt_connect
        client.on_message = self.on_mqtt_message

        while self.running:
            try:
                client.connect(BROKER_HOST, BROKER_PORT, keepalive=30)
                client.loop_start()
                break
            except OSError as err:
                logger.info("Broker not reachable at %s:%d (%s); retrying in 3s...", BROKER_HOST, BROKER_PORT, err)
                time.sleep(3)

        logger.info("Instrument worker active for [%s %s] at %s", FAMILY, MODEL, RESOURCE or "VIRTUAL")

        while self.running:
            time.sleep(HEARTBEAT_INTERVAL)
            if self.running:
                self.publish_presence(status="online")

        self.publish_presence(status="offline")
        client.loop_stop()
        client.disconnect()
        if self.inst is not None:
            try:
                self.inst.close()
            except Exception:
                pass
        return 0

    def on_signal(self, signum, _frame):
        logger.info("Signal %s received; shutting down instrument worker...", signum)
        self.running = False


def main():
    worker = InstrumentWorker()
    sys.exit(worker.run())


if __name__ == "__main__":
    main()
