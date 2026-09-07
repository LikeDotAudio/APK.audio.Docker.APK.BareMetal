#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🕹️ APK:BareMetal 3Dconnexion SpaceNavigator Probe (spacenavigator_probe.py)
-------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)
Location: APK:BareMetal/Monitor Probes/SpaceNavigator/spacenavigator_probe.py

A 3Dconnexion SpaceNavigator is a GENERATOR: six axes and two buttons that
produce values nobody asked for, continuously, because a hand is resting on the
puck. In this shop a generator is not a device driver bolted to whichever
application happens to want it — it is a CONNECTION POINT on the bus, publishing
what it generates under its own topic, where anything may listen and nothing has
to be told about it in advance.

That is the whole argument for this file existing rather than a `navigator.hid`
call inside a canvas. Wire the puck to the schematic canvas and you have one
canvas that pans. Wire the puck to the bus and you have a six-axis controller
that the schematic canvas, the Scanalyzer point cloud, the vision mixer, the
CAD elevations and anything built next year can all subscribe to without this
file learning any of their names.

It also never touches a database. Nothing here opens SQLite, and that is
deliberate: everything that contributes to a database in this shop does it
THROUGH the bus, so the record of what the puck did is written by the same
bridge that writes what every other node did, in one place, in one shape. A
probe that wrote its own rows would be a second truth.

    APK.audio/System/BareMetal/HID/SpaceNavigator/<host>/telemetry   the six axes
    APK.audio/System/BareMetal/HID/SpaceNavigator/<host>/status      retained, online/offline
    APK.audio/System/BareMetal/HID/SpaceNavigator/<host>/control     ping | poll | zero
    APK.audio/System/BareMetal/HID/SpaceNavigator/<host>/config      retained, how it is tuned

The fourth topic is the newest and is the reason the other three now have
settings rather than literals. A puck has far more settings than it has axes —
which body, read through which transport, decoded with which report map,
conditioned by which curve, paced at which rate — and the prototype this grew
out of carried them as constants in three separate programs that disagreed with
each other about the full scale. So they are declared once, in
`APK:OS/SpaceMouse/settings/space-mouse-settings.js`, edited in the SpaceMouse
window, and published RETAINED on `config` where this probe reads them.

Retained matters. It means the tuning of this bench's puck is waiting on the
wire before the probe has started, so a probe that restarts comes back
configured rather than stock, and nothing had to write a file for that to be
true. It is the same argument as everything else here: through the bus, or not
at all.

What this probe HONOURS off that topic is the part of it that applies to reading
a kernel event node — the axes, the pacing, the buttons' debounce, the bus's own
QoS. What it cannot honour it says so about, once, rather than accepting a
setting and quietly not applying it. See `honour_settings`.

No root and no udev rule: the event node is world-readable on this machine
already. If it is not on yours, that is a `plugdev` rule, not a reason to run
this as root.
"""

import os
import sys
import time
import json
import glob
import math
import fcntl
import errno
import socket
import struct
import select
import argparse
import configparser
from datetime import datetime

try:
    import paho.mqtt.client as mqtt
except ImportError:
    print("❌ Error: 'paho-mqtt' module is required. Install it using: pip install paho-mqtt")
    sys.exit(1)

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
NODE_ROOT = os.path.normpath(os.path.join(SCRIPT_DIR, "..", ".."))
LOCAL_CONFIG = os.path.join(SCRIPT_DIR, "config.ini")

# THE MASTER'S DIRECTORY IS A LIST OF SPELLINGS, NOT A LITERAL. `MQTT Data base`
# became `Storage:MQTT` on 2026-09-04 and this constant went on naming the old
# one, so the tree-wide master was read by nobody for three days and nothing
# said so: `configparser.read()` skips a file it cannot open, and every key the
# master sets is repeated as a `fallback=` below. Newest name first; the first
# is returned when neither is on disk so the warning has a path to name. Same
# list, same order, as `Protocol-RS232/SERIAL.py`.
EXCHANGE_DIRECTORIES = ("Storage:MQTT", "MQTT Data base")


def _master_config():
    for name in EXCHANGE_DIRECTORIES:
        candidate = os.path.join(NODE_ROOT, name, "config.ini")
        if os.path.isfile(candidate):
            return candidate
    return os.path.join(NODE_ROOT, EXCHANGE_DIRECTORIES[0], "config.ini")


MASTER_CONFIG = _master_config()


def load_configurations():
    config = configparser.ConfigParser()
    # Missing master: warn, do not exit. The puck still publishes what it
    # generates using the local file and the fallbacks; what the operator must
    # not have is a silent no-op, which is what this was until 2026-09-07.
    read = config.read([MASTER_CONFIG, LOCAL_CONFIG])
    if MASTER_CONFIG not in read:
        print("⚠️  master config not read: %s — using local + fallbacks" % MASTER_CONFIG,
              file=sys.stderr)
    return config


element_configuration = load_configurations()

DEFAULT_BROKER_HOST = element_configuration.get("mqtt", "host", fallback="127.0.0.1")
DEFAULT_BROKER_PORT = element_configuration.getint("mqtt", "tcp_port", fallback=1883)
DEFAULT_TOPIC_BASE = element_configuration.get("topics", "baremetal_base", fallback="APK.audio/System/BareMetal")

# 🔒 No public fallback. This probe publishes this bench's host name and six-axis input from a puck on a desk,
# and it used to walk on to test.mosquitto.org, broker.hivemq.com and
# broker.emqx.io when the local mosquitto was merely DOWN - onto an
# unauthenticated broker anyone may also publish into. The ordering was never
# this file's defect: the configured broker and the loopback were already ahead
# of them (PLAN-06.01 fixed `MQTT Data base/config.ini` to say 127.0.0.1). The
# TAIL was. A fallback to a public broker turns a local outage into a disclosure
# at exactly the moment nobody is watching, which is why mqtt_agent.py dropped
# its public entries outright and why this probe now does too.
#
# The candidate list lives in `APK:BareMetal/mqtt_broker_discovery.py`, shared
# with rust.py and the other probe, because three copies of one constant had
# already drifted as a class. This caller passes no `allow_public`, so
# APK_ALLOW_PUBLIC_BROKERS cannot put a telemetry probe on a public bus - the
# opt-in is a decision rust.py may take and this file may not. See PLAN-101.01.
# `Baremetal:Manager/` holds the shared list, two directories up and then
# into the module folder. It sat at the node root until 2026-09-04.
sys.path.insert(0, os.path.abspath(
    os.path.join(SCRIPT_DIR, "..", "..", "Baremetal:Manager")))
import mqtt_broker_discovery


def broker_candidates():
    """Configured broker, then loopback. No public fallback, by design."""
    return mqtt_broker_discovery.candidates(
        configured=(DEFAULT_BROKER_HOST, DEFAULT_BROKER_PORT)
    )


# 3Dconnexion. c626 is the SpaceNavigator on this bench; the rest of the family
# speaks the same six axes and is listed so a swapped puck is found rather than
# reported missing.
VENDOR_3DCONNEXION = "046d"
KNOWN_PUCKS = {
    "c626": "SpaceNavigator",
    "c621": "SpaceBall 5000",
    "c623": "SpaceTraveller",
    "c625": "SpacePilot",
    "c627": "SpaceExplorer",
    "c628": "SpaceNavigator for Notebooks",
    "c62b": "SpaceMouse Pro",
}

# linux/input-event-codes.h. EV_REL on this puck, EV_ABS on some of the family —
# both are read, because which one a given unit emits is a kernel-version
# question and not a thing worth being wrong about.
EV_SYN, EV_KEY, EV_REL, EV_ABS = 0x00, 0x01, 0x02, 0x03

# The order is the device's, not ours: 0..2 translate, 3..5 rotate.
AXIS_NAMES = ["x", "y", "z", "pitch", "roll", "yaw"]

# What the puck reports at full deflection. Used only to publish a normalised
# −1..1 beside the raw count, because a subscriber that wants to pan a canvas
# should not have to know the make of the hardware to do it.
FULL_SCALE = 350.0

# ------------------------------------------------------------ the convention
#
# WHICH WAY IS UP, STATED ONCE. Four surfaces were named as candidates for these
# axes -- the Scanalyzer point cloud, the schematic canvas, the CAD elevations
# and the vision mixer -- and four consumers each deciding what a positive `y`
# means is four different pucks. So the frame and the sense are declared HERE,
# at the producer, and published on the retained `status` where a subscriber
# reads them off the wire rather than out of somebody's comment. PLAN-252.01
# step 3 asks for exactly this, and asks for it here rather than per consumer.
#
# `motion` is the same six phrases the SpaceMouse window's axis meters carry
# (`OS.SPACE_MOUSE_AXES` in space-mouse-settings.js) and the same six the Bare
# Metal declaration's per-axis notes carry. Three copies, one wording, and
# `check_hid_declaration.py` fails when they stop agreeing -- which is the only
# reason three copies is tolerable.
#
# `sense_confirmed` is FALSE and is published as false. The frame is a decision
# and this file is where it was taken; the mapping of raw counts onto it is a
# MEASUREMENT, and it wants a hand on a puck that is not on this bench. Naming
# it unconfirmed costs a subscriber nothing and stops a guess being read as a
# fact -- and when the puck arrives, a wrong sense is corrected by the `invert`
# setting on one axis, in one place, for every subscriber at once.
#
# WHAT A SUBSCRIBER DOES WHILE THE FLAG IS FALSE. The rule belongs here, beside
# the flag, because the point of declaring a convention on a retained topic is
# that the next surface never has to find the last surface to learn how to
# behave:
#
#   FLY IT, AND SAY SO. An unconfirmed frame is neither refused nor passed over
#   in silence. Refusing makes the puck inert on every bench in the tree --
#   `sense_confirmed` is false everywhere until somebody puts a hand on one, and
#   inert-with-a-tooltip teaches nobody. Staying quiet IS the deleted flag,
#   arrived at by default rather than by decision. So a surface acts on the axes
#   and shows, on itself, that the sense behind them is unverified.
#
#   NO CONSUMER CORRECTS A SIGN. That is `invert` on one axis, above, for every
#   subscriber at the same instant. A consumer that compensates for itself is
#   invisible to the others and survives the fix that was meant to end it.
#
#   THE CONDITION HAS AN EXIT: `--confirm-sense` on this file. A hand on a real
#   puck, six answers recorded. This is a state, not a permanent caveat.
#
# The rule is a contract and does not go on the wire. `status` carries the flag;
# a rule published beside it would have to be versioned on the wire, and every
# subscriber would then hold a copy of it. PLAN-430.01.
AXIS_FRAME = "right-handed · +X right, +Y forward (away from the operator), +Z up"

AXIS_CONVENTION = {
    "x":     {"kind": "translate", "motion": "left / right",
              "positive": "right"},
    "y":     {"kind": "translate", "motion": "push / pull",
              "positive": "forward, away from the operator"},
    "z":     {"kind": "translate", "motion": "lift / press",
              "positive": "up"},
    "pitch": {"kind": "rotate", "motion": "nose up / down",
              "positive": "nose up"},
    "roll":  {"kind": "rotate", "motion": "tilt left / right",
              "positive": "tilt right"},
    "yaw":   {"kind": "rotate", "motion": "twist",
              "positive": "counter-clockwise seen from above"},
}

EVENT_FORMAT = "llHHi"
EVENT_SIZE = struct.calcsize(EVENT_FORMAT)

# linux/input.h. Taking the event node exclusively, so nothing else on this
# machine sees the puck. Off unless the configuration asks — see apply_grab.
EVIOCGRAB = 0x40044590

# linux/input.h, the other direction: ask a node OPEN IN THIS NAMESPACE what it
# is, rather than asking sysfs what exists and deriving a path from the answer.
# EVIOCGID fills `struct input_id` — bustype, vendor, product, version, four
# __u16 — and EVIOCGNAME copies the device's own name string. See find_puck for
# why identification has to be available both ways round.
EVIOCGID = 0x80084502
EVIOCGNAME_LEN = 256
EVIOCGNAME = 0x80000000 | (EVIOCGNAME_LEN << 16) | (0x45 << 8) | 0x06
INPUT_ID_FORMAT = "HHHH"


# --------------------------------------------------------------- the settings
#
# The defaults below are the SAME defaults the declaration carries, and they are
# what this probe did before there was a config topic at all. That is deliberate
# twice over: a probe with no bus configuration behaves exactly as it always
# has, and a configuration that has never been touched changes nothing.
#
# ONE default has been moved since, and it is named here rather than left for
# somebody to find by diffing: `pacing.heartbeat_s` was 0 and is now 2. The
# argument is written where the key is. PLAN-694.01.

AXIS_DEFAULTS = {
    "enabled": True,
    "invert": False,
    "full_scale": FULL_SCALE,
    "deadband": 4,
    "sensitivity": 1.0,
    "curve": "linear",
    "gamma": 2.0,
    "smoothing": 0.0,
    "clamp": True,
    "role": "",
}

DEFAULT_SETTINGS = {
    "axes": {name: dict(AXIS_DEFAULTS) for name in AXIS_NAMES},
    "pacing": {
        "rate_hz": 20,
        "when": "on_change",
        # NOT ZERO, AND THE REASON IT IS NOT ZERO IS THE WHOLE OF PLAN-694.01.
        # `on_change` means a HELD deflection publishes once and then says
        # nothing, with no upper bound -- the kernel does not de-duplicate a
        # non-zero EV_REL, but this loop compares the coalesced state and
        # returns early when it is unchanged. So a hand pushing and a dead
        # transport are the same silence on this wire, and no subscriber can
        # write a staleness guard at all: any window it picks cuts a legitimate
        # hold. Measured on the real puck at /dev/input/event9 (200 beats at
        # 20 Hz, raw +Y=175 held): heartbeat 0 published 1 frame and was silent
        # for the whole 10.06 s; heartbeat 2 published 5, longest silence
        # 2.03 s.
        #
        # THE ARGUMENT THIS ANSWERS is the one the group exists for -- an
        # untouched puck costing the broker nothing. It costs 0.5 messages a
        # second, which is 40x below the 20 Hz this same loop already runs at
        # the moment a hand touches the device, and roughly 200x below the
        # ~100 Hz stream the coalescing was introduced to stop. That is the
        # price of silence meaning something.
        #
        # Two is chosen and not a rounder number: it is far enough under the
        # ~10 s in which the point cloud's dolly saturates its own 1.5-500
        # clamp (PLAN-625.01) that a guard fires before the runaway matters,
        # and long enough that a consumer can allow two missed beats -- which
        # it must, because telemetry ships at QoS 0. The consumer's window is
        # NOT decided here; this only makes it possible to decide one.
        "heartbeat_s": 2,
        "zero_frame": True,
        "zero_after_ms": 250,
    },
    "buttons": {"repeat_ms": 30},
    "bus": {"telemetry_qos": "0", "status_qos": "1", "retain_status": True},
    "transport": {"mode": "evdev", "grab": False, "drain_to_exhaustion": True},
}

# Groups this probe reads an event node and therefore cannot act on. Named
# rather than ignored: a setting that is accepted and not applied is worse than
# one that is refused, because the window shows it taking effect.
UNHONOURED = {
    "reports": "this probe reads the kernel event node, which has already decoded the reports",
    "device": "the device is found by walking sysfs; matching is not configurable at runtime",
    "consumers": "a note about who subscribes, which is not the probe's business",
    "diag": "drawn by the window, not published by the probe",
}


def merge(base, overlay):
    """Overlay onto a copy of base, key by key, nested dicts recursed.

    Not `dict.update`: a config payload naming one axis must not replace the
    other five with nothing, and a payload from a newer window carrying a group
    this probe has never heard of must not erase the groups it has."""
    out = dict(base)
    for key, value in (overlay or {}).items():
        if isinstance(value, dict) and isinstance(out.get(key), dict):
            out[key] = merge(out[key], value)
        else:
            out[key] = value
    return out


def shape(value, axis, previous):
    """One raw count, conditioned — the whole of what a setting can do to an axis.

    In this order, and the order is the point: invert before the deadband, so
    the deadband is symmetric about the hardware's zero rather than about a
    flipped one; the deadband before the scale, so raising sensitivity does not
    raise the noise floor with it; the curve after the scale, so the curve
    shapes the OUTPUT range and not an arbitrary intermediate; smoothing last,
    because smoothing a number that is about to be clamped is smoothing the
    clamp.

    Returns (unit, moving). `moving` is decided at the deadband and not at the
    end — an axis conditioned down to a very small number by a low sensitivity
    is still an axis a hand is on."""
    if not axis.get("enabled", True):
        return 0.0, False

    raw = -value if axis.get("invert") else value

    deadband = float(axis.get("deadband", 0) or 0)
    if abs(raw) <= deadband:
        return 0.0, False

    full = float(axis.get("full_scale", FULL_SCALE) or FULL_SCALE)
    unit = (raw / full) * float(axis.get("sensitivity", 1.0) or 1.0)

    curve = axis.get("curve", "linear")
    if curve == "squared":
        unit = math.copysign(unit * unit, unit)
    elif curve == "cubed":
        unit = math.copysign(abs(unit) ** 3, unit)
    elif curve == "gamma":
        unit = math.copysign(abs(unit) ** float(axis.get("gamma", 2.0) or 2.0), unit)

    alpha = float(axis.get("smoothing", 0.0) or 0.0)
    if alpha > 0:
        unit = alpha * previous + (1.0 - alpha) * unit

    if axis.get("clamp", True):
        unit = max(-1.0, min(1.0, unit))

    return round(unit, 4), True


def identify_node(node):
    """What the event node at `node` actually is, or None.

    Asks the OPEN FILE DESCRIPTOR, so the answer is about a device this process
    can really read. Anything that walks sysfs instead is answering a different
    question — see find_puck."""
    try:
        fd = os.open(node, os.O_RDONLY | os.O_NONBLOCK)
    except OSError:
        return None
    try:
        raw = fcntl.ioctl(fd, EVIOCGID, b"\x00" * struct.calcsize(INPUT_ID_FORMAT))
        _bus, vendor, product, _version = struct.unpack(INPUT_ID_FORMAT, raw)
        name = fcntl.ioctl(fd, EVIOCGNAME, b"\x00" * EVIOCGNAME_LEN)
    except OSError:
        return None
    finally:
        os.close(fd)
    return {"name": name.split(b"\x00")[0].decode("utf-8", "replace"),
            "vendor": "%04x" % vendor, "product": "%04x" % product}


def find_puck():
    """The event node for a 3Dconnexion device, or (None, None).

    Found by walking sysfs rather than by hardcoding /dev/input/eventN, because
    that number is assigned in plug order and changes the moment somebody
    reboots with a different USB device attached.

    SYSFS NAMES DEVICES, IT DOES NOT NAME NODES YOU CAN OPEN, and those are the
    same list only on bare metal. Input devices are not namespaced, so a
    container sees the host's whole /sys/class/input while its /dev/input holds
    only the nodes that were handed to it one at a time — this probe's own
    hardware overlay maps the puck in as event0 by-id, and the sysfs walk
    derived event9 from the host numbering and failed to open a path that was
    never going to exist. So the derived node is CONFIRMED before it is
    returned, and when it is not there the identification runs the other way
    round: over the nodes /dev/input actually has, asking each one what it is."""
    for path in sorted(glob.glob("/sys/class/input/event*")):
        try:
            uevent = open(os.path.join(path, "device", "id", "vendor")).read().strip()
        except OSError:
            continue
        if uevent.lower() != VENDOR_3DCONNEXION:
            continue
        try:
            product = open(os.path.join(path, "device", "id", "product")).read().strip().lower()
            name = open(os.path.join(path, "device", "name")).read().strip()
        except OSError:
            continue
        if product not in KNOWN_PUCKS:
            continue
        node = "/dev/input/" + os.path.basename(path)
        if not os.path.exists(node):
            continue
        return node, {"name": name, "vendor": VENDOR_3DCONNEXION,
                      "product": product, "model": KNOWN_PUCKS[product]}

    for node in sorted(glob.glob("/dev/input/event*")):
        identity = identify_node(node)
        if not identity:
            continue
        if identity["vendor"] != VENDOR_3DCONNEXION:
            continue
        if identity["product"] not in KNOWN_PUCKS:
            continue
        identity["model"] = KNOWN_PUCKS[identity["product"]]
        return node, identity
    return None, None


class SpaceNavigatorProbe:
    def __init__(self, broker=None, port=None, topic_base=None, client_id=None,
                 rate=20, deadband=4, node=None, synthetic=False):
        self.hostname = socket.gethostname()
        self.broker = broker
        self.port = port
        self.topic_base = topic_base or DEFAULT_TOPIC_BASE
        self.client_id = client_id or f"APK_SpaceNavigator_{self.hostname}"

        self.probe_topic = f"{self.topic_base}/HID/SpaceNavigator/{self.hostname}"
        self.telemetry_topic = f"{self.probe_topic}/telemetry"
        self.status_topic = f"{self.probe_topic}/status"
        self.control_topic = f"{self.probe_topic}/control"
        self.config_topic = f"{self.probe_topic}/config"

        self.client = None
        self.running = True
        self.fd = None
        self.node = node
        self.identity = None

        # No puck on the bench, and three plans behind it.
        #
        # PLAN-05.01, PLAN-05.02 and PLAN-49.03 are each filed behind one absent
        # USB device (046d:c626), and this file's own header is the argument for
        # why they need not be: a subscriber learns the six axes, the retained
        # status and the Last Will, and it CANNOT learn the producer's name. The
        # puck is a connection point on the bus, not a party to the contract.
        #
        # So --synthetic drives the identical publishing path with a generated
        # hand instead of a read from an event node. Everything downstream --
        # coalescing, the deadband, the smoothing, the retained status, the Will
        # -- is the code that runs with the real device, because a second
        # publisher would prove nothing about the first. It announces itself as
        # synthetic in the status so nobody can mistake a demonstration for a
        # measurement. See PLAN-105.03.
        self.synthetic = synthetic
        self.synthetic_t = 0.0

        # The puck sends a stream while a hand rests on it, and a hand resting
        # on it is not news. Publishing every kernel event would put a hundred
        # messages a second on a shared broker to say the same thing, so the
        # axes are coalesced and sent on a fixed beat — and only when they have
        # actually changed by more than the noise floor.
        self.rate = max(1, rate)
        self.period = 1.0 / self.rate
        self.deadband = deadband

        self.axes = [0] * 6
        self.buttons = [0, 0]
        self.published = None

        # How this puck is tuned. Defaults until the retained config topic says
        # otherwise, and `settings_from` is published in the status so a window
        # can tell a bench that was tuned from one that is stock — which is the
        # first thing worth knowing about a configuration you did not write.
        # The two flags this probe has always had seed the declared defaults,
        # so `--rate 50` is visible as `pacing.rate_hz` in the status rather
        # than contradicting it. A configuration arriving on the bus outranks
        # both, which is the right way round: the flag is what this process was
        # started with, the topic is what the bench decided.
        self.settings = merge(DEFAULT_SETTINGS, {
            "pacing": {"rate_hz": self.rate},
            "axes": {name: {"deadband": self.deadband} for name in AXIS_NAMES},
        })
        self.settings_from = "default"
        self.smoothed = {name: 0.0 for name in AXIS_NAMES}
        self.moving_at = 0.0
        self.published_at = 0.0
        self.zeroed = True
        self.grabbed = False

    # ------------------------------------------------------------------ bus
    def discover_broker(self):
        if self.broker:
            candidates = [(self.broker, self.port or 1883, "User Specified Broker")]
        else:
            candidates = broker_candidates()

        print("🔍 [SpaceNavigator] Searching for an active MQTT broker...")
        for host, port, label in candidates:
            print(f"   • Testing {label} ({host}:{port})...", end=" ")
            try:
                sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
                sock.settimeout(2.0)
                result = sock.connect_ex((host, port))
                sock.close()
                if result == 0:
                    print("✅ CONNECTED!")
                    return host, port
                print("❌ Unreachable")
            except Exception as exc:
                print(f"❌ Failed ({exc})")

        print("⚠️ No remote broker reachable. Defaulting to 127.0.0.1:1883...")
        return "127.0.0.1", 1883

    def on_connect(self, client, userdata, flags, rc, properties=None):
        if rc != 0:
            print(f"❌ [SpaceNavigator] Connection failed (rc={rc})")
            return
        print(f"✅ [SpaceNavigator] Connected to {self.broker}:{self.port}")
        client.subscribe(self.control_topic)
        print(f"📡 [Subscribed] {self.control_topic}")
        # The retained config is waiting on the wire before this probe started,
        # so subscribing IS the read — there is nothing to request and nothing
        # to time out on. A bench that has never been tuned simply has nothing
        # retained here, and the defaults stand.
        client.subscribe(self.config_topic)
        print(f"📡 [Subscribed] {self.config_topic}")
        self.publish_status("online")

    def on_message(self, client, userdata, message):
        """`control` is three words and no more. A connection point that accepts
        arbitrary instructions is an attack surface; one that accepts three is a
        connection point.

        `config` is not a fourth word — it is a document, on its own topic, and
        it can only ever change how this probe SHAPES what it already publishes.
        It cannot make it open a different device, run a command, or speak to a
        different broker, and that boundary is what makes a retained payload
        somebody else wrote safe to adopt without a prompt."""
        if message.topic == self.config_topic:
            self.honour_settings(message.payload)
            return

        try:
            command = json.loads(message.payload.decode()).get("command", "")
        except Exception:
            command = message.payload.decode(errors="replace").strip()

        if command == "ping":
            self.publish_status("online")
        elif command == "poll":
            self.publish_telemetry(force=True)
        elif command == "zero":
            # Not a calibration — the kernel already centres the puck. This is
            # "forget what you last sent", so the next beat republishes even if
            # the hand has not moved.
            self.published = None
            self.publish_telemetry(force=True)

    def honour_settings(self, payload):
        """Take the retained configuration, and say what of it was taken.

        An empty payload is how a retained topic is cleared, and it means back
        to defaults rather than "keep whatever was last applied" — otherwise
        clearing the topic would leave the bench tuned by a document that no
        longer exists anywhere."""
        text = payload.decode(errors="replace").strip() if payload else ""
        if not text:
            # Clearing takes the SAME tail as adopting, and that is the whole
            # point of not returning early here. An earlier version returned
            # after apply_pacing, which left three of the four effects of a
            # configuration still standing after the document was withdrawn:
            # the node stayed grabbed, the last frame kept its old shape, and
            # the retained status went on advertising `settings_from` and a
            # `full_scale` nobody had asked for since. Measured on 2026-09-06 —
            # clearing the topic left the retained status reading
            # `settings_from: "PLAN-368.01 bench exercise"` indefinitely, which
            # is exactly the "tuned by a document that no longer exists"
            # this docstring promises cannot happen. See PLAN-368.01.
            self.settings = DEFAULT_SETTINGS
            self.settings_from = "default"
            print("⚙️ [SpaceNavigator] configuration cleared — back to defaults")
        else:
            try:
                doc = json.loads(text)
            except ValueError as exc:
                print(f"⚠️ [SpaceNavigator] configuration ignored, it does not parse — {exc}")
                return

            incoming = doc.get("settings", doc)
            if not isinstance(incoming, dict):
                print("⚠️ [SpaceNavigator] configuration ignored, it is not an object")
                return

            self.settings = merge(DEFAULT_SETTINGS, incoming)
            self.settings_from = doc.get("by") or "bus"

            # What arrived that this probe cannot act on, said once and by name. A
            # setting accepted and quietly not applied is worse than one refused,
            # because the window that sent it shows it taking effect.
            ignored = [group for group in UNHONOURED if group in incoming]
            print(f"⚙️ [SpaceNavigator] configuration adopted from {self.settings_from}")
            for group in ignored:
                print(f"   • '{group}' not applied — {UNHONOURED[group]}")

        self.apply_pacing()
        self.apply_grab()
        self.published = None      # republish on the next beat under the new shape
        self.publish_status("online")

    def apply_pacing(self):
        """The beat, re-read. Kept in one place because the rate is held three
        ways — as Hz, as a period, and as the select() timeout — and three
        copies of one number is three chances for the loop to run at a rate
        nobody asked for."""
        pacing = self.settings.get("pacing", {})
        self.rate = max(1, int(pacing.get("rate_hz", self.rate) or self.rate))
        self.period = 1.0 / self.rate

    def apply_grab(self):
        """EVIOCGRAB — take the event node, or give it back.

        Off by default and it must stay that way: a control surface that
        silently stops the window manager from seeing the puck is a support
        call, not a feature. On, nothing else on this machine sees the device,
        which is what you want when the puck is driving a console and a stray
        pan of the desktop behind it would be a distraction.

        Applied here rather than at open, because the setting arrives on a
        retained topic some milliseconds AFTER the device is opened, and the
        node can be grabbed and released at any time."""
        if self.fd is None:
            return
        want = bool(self.settings.get("transport", {}).get("grab", False))
        if want == self.grabbed:
            return
        try:
            fcntl.ioctl(self.fd, EVIOCGRAB, 1 if want else 0)
            self.grabbed = want
            print(f"🕹️ [SpaceNavigator] event node {'grabbed' if want else 'released'}")
        except OSError as exc:
            # A failed grab is worth saying and is not worth stopping for: the
            # puck still reads, it is just also still visible to everything else.
            print(f"⚠️ [SpaceNavigator] could not {'grab' if want else 'release'} the node — {exc}")

    def axis_settings(self, name):
        return self.settings.get("axes", {}).get(name, AXIS_DEFAULTS)

    def publish_status(self, state):
        bus = self.settings.get("bus", {})
        payload = {
            "probe": "SpaceNavigator",
            "host": self.hostname,
            "state": state,
            "device": self.identity,
            "node": self.node,
            "axes": AXIS_NAMES,
            # The frame and the sense, on the wire. A subscriber that has the
            # retained status has the convention before it has a single frame,
            # which is the point: it never has to guess and it never has to be
            # told out of band.
            "frame": AXIS_FRAME,
            "convention": AXIS_CONVENTION,
            "sense_confirmed": False,
            # The declared full scale is per-axis now, so the status reports all
            # six rather than one number that happens to be true of most of them.
            "full_scale": {name: self.axis_settings(name).get("full_scale", FULL_SCALE)
                           for name in AXIS_NAMES},
            # HOW OFTEN THIS TOPIC WILL SPEAK, which `rate_hz` alone does not
            # answer and was read as answering. `rate_hz` is the rate the loop
            # COALESCES at; what decides whether a frame goes out is `when`,
            # and how long the silence between two of them may run is
            # `heartbeat_s`. A subscriber holding only the first cannot tell a
            # held deflection from a dead transport, and PLAN-625.01 blocked on
            # exactly that.
            #
            # THE WHOLE GROUP, not the three keys today's reader wants. A status
            # that answers three of five questions gets read as answering all
            # five, and the next consumer will want `zero_after_ms` -- a
            # subscriber cannot otherwise know how long after the hand comes off
            # the zero frame is owed. `rate_hz` is reconciled to `self.rate`
            # because that is the number the loop is actually running at:
            # `apply_pacing` clamps it with `max(1, int(...))` and the settings
            # may still carry what was asked for.
            "pacing": {**self.settings.get("pacing", {}), "rate_hz": self.rate},
            # The pre-`pacing` spelling of the same number, kept because a
            # subscriber written against it should not break on the day the
            # group arrived. Both come off `self.rate` in one shape, so the two
            # cannot disagree -- which is the only condition under which two
            # spellings of one number are allowed to coexist here.
            "rate_hz": self.rate,
            # Where the tuning came from. A window can tell a bench that was
            # configured from one that is stock without diffing the documents.
            "settings_from": self.settings_from,
            "config_topic": self.config_topic,
            "at": datetime.now().isoformat()
        }
        if self.client:
            self.client.publish(self.status_topic, json.dumps(payload),
                                qos=int(bus.get("status_qos", 1) or 1),
                                retain=bool(bus.get("retain_status", True)))

    def publish_telemetry(self, force=False):
        """One beat of the puck, shaped by the settings, sent when it says
        something new.

        `force` is the three cases where "new" is the wrong test: a `poll`, a
        `zero`, and the heartbeat. All three are somebody asking for the current
        truth rather than for a change, and a probe that only speaks on change
        cannot answer them."""
        pacing = self.settings.get("pacing", {})
        every_beat = pacing.get("when") == "every_beat"

        state = (tuple(self.axes), tuple(self.buttons))
        if not force and not every_beat and state == self.published:
            # Nothing moved. Two things still might need saying: a heartbeat is
            # due, or the hand has come off and the last frame anybody has is a
            # deflection they are still integrating.
            if self.due_heartbeat() or self.due_zero():
                pass
            else:
                return
        self.published = state

        units = {}
        moving = False
        for name, value in zip(AXIS_NAMES, self.axes):
            unit, active = shape(value, self.axis_settings(name), self.smoothed[name])
            self.smoothed[name] = unit
            units[name] = unit
            moving = moving or active

        now = time.time()
        if moving:
            self.moving_at = now
            self.zeroed = False
        self.published_at = now

        bus = self.settings.get("bus", {})
        payload = {
            "probe": "SpaceNavigator",
            "host": self.hostname,
            "at": datetime.now().isoformat(),
            "raw": {name: value for name, value in zip(AXIS_NAMES, self.axes)},
            # Normalised beside the raw count, never instead of it. The raw
            # number is what the hardware said and is the thing worth logging;
            # the normalised one is a convenience for whoever is panning — and
            # it is now SHAPED, once, here, so that every surface subscribing
            # gets the same feel rather than each inventing its own.
            "unit": units,
            "buttons": {"left": self.buttons[0], "right": self.buttons[1]},
            "moving": moving
        }
        if self.client:
            self.client.publish(self.telemetry_topic, json.dumps(payload),
                                qos=int(bus.get("telemetry_qos", 0) or 0))

    def due_heartbeat(self):
        """A frame is owed even with nothing moving, so a subscriber can tell a
        still puck from a dead one without also subscribing to status. Zero is
        off, which is the default and is what this probe always did."""
        beat = float(self.settings.get("pacing", {}).get("heartbeat_s", 0) or 0)
        return beat > 0 and (time.time() - self.published_at) >= beat

    def due_zero(self):
        """The hand has come off.

        When it does, the last frame anybody received is the last DEFLECTION,
        and a surface integrating it keeps moving forever. The deadband alone
        does not fix that: it makes the axes read zero, and a probe that only
        speaks on change has nothing to say about it. So one explicit zero frame
        is sent, once, and `zeroed` is what stops it being sent every beat
        after."""
        pacing = self.settings.get("pacing", {})
        if not pacing.get("zero_frame", True) or self.zeroed:
            return False
        if any(abs(value) > float(self.axis_settings(name).get("deadband", self.deadband) or 0)
               for name, value in zip(AXIS_NAMES, self.axes)):
            return False
        after = float(pacing.get("zero_after_ms", 250) or 250) / 1000.0
        if (time.time() - self.moving_at) < after:
            return False
        self.zeroed = True
        return True

    # --------------------------------------------------------------- the puck
    def open_puck(self):
        if self.synthetic:
            self.node = "synthetic"
            self.identity = {"name": "Synthetic SpaceNavigator", "model": "synthetic"}
            print("🎛️ [SpaceNavigator] SYNTHETIC — no device is attached; "
                  "the axes below are generated.")
            return True

        node, identity = (self.node, None) if self.node else find_puck()
        if not node:
            return False
        if identity is None:
            identity = {"name": "3Dconnexion device", "model": "unknown"}
        try:
            self.fd = os.open(node, os.O_RDONLY | os.O_NONBLOCK)
        except OSError as exc:
            if exc.errno == errno.EACCES:
                print(f"❌ [SpaceNavigator] {node} is not readable as this user.")
                print("   Add a udev rule for plugdev rather than running this as root.")
            else:
                print(f"❌ [SpaceNavigator] {node}: {exc}")
            return False
        self.node = node
        self.identity = identity
        print(f"🕹️ [SpaceNavigator] {identity['model']} on {node}")
        return True

    def drain(self):
        if self.synthetic:
            return self.drain_synthetic()
        return self.drain_device()

    def drain_synthetic(self):
        """A hand on the puck, generated.

        Six axes on slow incommensurable periods, so no two are ever in phase
        and the frame is never a pattern a subscriber could special-case. The
        amplitudes are inside the real device's +/-350 range, and the whole
        thing crosses the deadband and returns to rest, because a producer that
        never rests would never exercise the zero-report path that PLAN-05.01's
        subscribers care about."""
        self.synthetic_t += self.period
        t = self.synthetic_t
        # A rest every twelve seconds, held for three: the puck is let go.
        resting = (t % 12.0) > 9.0
        if resting:
            self.axes = [0] * 6
        else:
            self.axes = [
                int(320 * math.sin(t / 2.3)),
                int(300 * math.sin(t / 3.1 + 1.0)),
                int(280 * math.sin(t / 4.7 + 2.0)),
                int(250 * math.sin(t / 5.3 + 0.5)),
                int(240 * math.sin(t / 6.1 + 1.5)),
                int(260 * math.sin(t / 7.9 + 2.5)),
            ]
        # One button, pressed briefly every twenty seconds.
        self.buttons = [1 if 0.0 <= (t % 20.0) < 0.4 else 0, 0]
        return True

    def drain_device(self):
        """Every event waiting, folded into the axis state. The puck is read to
        exhaustion each beat rather than one event at a time: the six axes
        arrive as six separate events followed by a SYN, and publishing between
        them would put a frame on the bus in which the hand is somewhere it has
        never been."""
        try:
            data = os.read(self.fd, EVENT_SIZE * 256)
        except BlockingIOError:
            return True
        except OSError as exc:
            # The puck was unplugged. That is a normal end, not a crash.
            print(f"🔌 [SpaceNavigator] device went away ({exc})")
            return False

        for offset in range(0, len(data) - EVENT_SIZE + 1, EVENT_SIZE):
            _, _, etype, code, value = struct.unpack(EVENT_FORMAT, data[offset:offset + EVENT_SIZE])
            if etype in (EV_REL, EV_ABS) and code < 6:
                self.axes[code] = value
            elif etype == EV_KEY and code in (0x100, 0x101):
                self.buttons[code - 0x100] = value
        return True

    # ------------------------------------------------------------------- run
    def run(self, run_once=False):
        if not self.open_puck():
            print("❌ [SpaceNavigator] No 3Dconnexion device found.")
            print("   Plug the puck in, or pass --node /dev/input/eventN.")
            return 1

        if not self.broker or not self.port:
            self.broker, self.port = self.discover_broker()

        self.client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id=self.client_id)
        self.client.on_connect = self.on_connect
        self.client.on_message = self.on_message
        # The bus is told the puck is gone even if this process is killed
        # outright, which is the case that matters — a probe that only says
        # goodbye when it exits cleanly never says goodbye.
        self.client.will_set(self.status_topic,
                             json.dumps({"probe": "SpaceNavigator", "host": self.hostname,
                                         "state": "offline", "at": datetime.now().isoformat()}),
                             qos=1, retain=True)

        try:
            self.client.connect(self.broker, self.port, 60)
        except Exception as exc:
            print(f"❌ [SpaceNavigator] Cannot reach {self.broker}:{self.port} — {exc}")
            return 1

        self.client.loop_start()

        if run_once:
            deadline = time.time() + 2.0
            while time.time() < deadline:
                if not self.drain():
                    break
                time.sleep(self.period)
            self.publish_telemetry(force=True)
            self.shutdown()
            return 0

        print(f"📤 [SpaceNavigator] Publishing to {self.telemetry_topic} at {self.rate} Hz")
        try:
            while self.running:
                if self.synthetic:
                    # No descriptor to wait on: the beat IS the pacing.
                    time.sleep(self.period)
                    self.drain()
                else:
                    ready, _, _ = select.select([self.fd], [], [], self.period)
                    if ready and not self.drain():
                        break
                self.publish_telemetry()
        except KeyboardInterrupt:
            print("\n🛑 [SpaceNavigator] Stopping...")
        finally:
            self.shutdown()
        return 0

    def shutdown(self):
        self.running = False
        self.publish_status("offline")
        if self.client:
            self.client.loop_stop()
            self.client.disconnect()
        if self.fd is not None:
            # Handed back before the descriptor closes. Closing releases it
            # anyway; doing it explicitly means the log says so, which is the
            # difference between "the puck came back" and "the puck came back,
            # eventually, for reasons nobody wrote down".
            if self.grabbed:
                try:
                    fcntl.ioctl(self.fd, EVIOCGRAB, 0)
                    print("🕹️ [SpaceNavigator] event node released")
                except OSError:
                    pass
                self.grabbed = False
            os.close(self.fd)
            self.fd = None


# ------------------------------------------------------- confirming the sense
#
# `sense_confirmed` is published false because AXIS_CONVENTION is a decision and
# not a measurement, and PLAN-368.01 is the plan that says so. That plan's step 1
# is "put a hand on the puck and record it", and it correctly says the step needs
# a person rather than a script — but a person still needs somewhere to put the
# answer, and until this mode existed there was nowhere. So this is the script
# the person runs: it does not replace the hand, it gives the hand a form to
# fill in.
#
# It touches NO broker. Confirming which way a puck pushes is a bench
# measurement of a device, not a thing to publish while it is half done, and a
# partially-confirmed convention on a retained topic is worse than an
# unconfirmed one.
#
# It also does not set `sense_confirmed`, and must not be made to. PLAN-368.01's
# first "must not be broken" is that the flag is only ever moved by a human
# reading a recorded observation; a mode that flipped it automatically would
# make the flag mean "this mode ran" instead of "somebody checked".
#
# WHAT IT CHECKS IS WIDER THAN THE SENSE. For each prompt it records the axis
# with the largest deflection, not merely the sign of the expected one. A sign
# error and an ORDER error look identical on the wire — a puck whose roll and
# pitch are transposed publishes six plausible numbers — and AXIS_NAMES has
# never been confirmed against a hand either. So the report names both.

# Counts, out of FULL_SCALE, that count as a deliberate push rather than a
# resting hand or a knocked desk. The puck's own deadband is 4.
CONFIRM_THRESHOLD = 60
CONFIRM_TIMEOUT_S = 20.0


def confirm_sense(node=None):
    """Walk a person through the six axes and report observed against declared.

    Returns 0 if every axis was observed and every one agreed with
    AXIS_CONVENTION, 1 otherwise — so it can gate something later without
    anybody having to read the table."""
    if node is None:
        node, identity = find_puck()
        if not node:
            print("❌ No 3Dconnexion device found. Plug the puck in, or pass --node.")
            return 1
    else:
        identity = {"model": "declared by --node", "name": node}

    try:
        fd = os.open(node, os.O_RDONLY | os.O_NONBLOCK)
    except OSError as exc:
        print(f"❌ Cannot read {node} — {exc}")
        return 1

    print(f"🕹️ Confirming the axis sense of {identity['model']} on {node}")
    print(f"   Declared frame: {AXIS_FRAME}")
    print("   Six prompts. Push and HOLD, firmly, then let the puck centre.")
    print(f"   Each prompt gives up after {CONFIRM_TIMEOUT_S:.0f}s and is recorded as not observed.\n")

    results = []
    for index, name in enumerate(AXIS_NAMES):
        convention = AXIS_CONVENTION[name]
        print(f"  [{index + 1}/6] {name:5s} — {convention['motion']}. "
              f"Push {convention['positive'].upper()}.")

        # Drain whatever is already queued, so the previous axis's release does
        # not answer this prompt.
        while True:
            try:
                if not os.read(fd, EVENT_SIZE * 64):
                    break
            except (BlockingIOError, OSError):
                break

        peak = [0] * len(AXIS_NAMES)
        deadline = time.time() + CONFIRM_TIMEOUT_S
        last_event = None
        while time.time() < deadline:
            ready, _, _ = select.select([fd], [], [], 0.2)
            if ready:
                try:
                    data = os.read(fd, EVENT_SIZE * 64)
                except (BlockingIOError, OSError):
                    data = b""
                for offset in range(0, len(data) - EVENT_SIZE + 1, EVENT_SIZE):
                    _, _, etype, code, value = struct.unpack(
                        EVENT_FORMAT, data[offset:offset + EVENT_SIZE])
                    # BOTH event types, exactly as `drain_device` reads them and
                    # as the EV_REL/EV_ABS comment above declares. This filter
                    # read EV_ABS alone until 2026-09-06, and on the one device
                    # the check exists for that is a filter that matches
                    # nothing: `/proc/bus/input/devices` reports the
                    # SpaceNavigator as `EV=20017` -- SYN, KEY, REL, MSC, LED,
                    # and NO EV_ABS bit -- with six axes on `REL=3f`. The input
                    # core drops an event whose type the device never
                    # registered, so no hand on this puck could ever have moved
                    # a number here. Six `NOT OBSERVED` was the instrument, not
                    # the bench. PLAN-368.01.
                    if etype in (EV_REL, EV_ABS) and code < len(AXIS_NAMES):
                        if abs(value) > abs(peak[code]):
                            peak[code] = value
                        if value:
                            last_event = time.time()
            # Over the bar, and then half a second of stillness: the hand has
            # come off and the gesture is complete. Ending on the gesture rather
            # than on the clock is what makes six prompts take a minute instead
            # of two, which is the difference between a check somebody runs and
            # one they mean to run.
            if (last_event is not None
                    and max(abs(v) for v in peak) >= CONFIRM_THRESHOLD
                    and time.time() - last_event > 0.5):
                break

        loudest = max(range(len(AXIS_NAMES)), key=lambda i: abs(peak[i]))
        if abs(peak[loudest]) < CONFIRM_THRESHOLD:
            print("        ⏭️  not observed — nothing moved\n")
            results.append((name, None, None, None))
            continue

        results.append((name, AXIS_NAMES[loudest], peak[loudest], peak[index]))
        moved = AXIS_NAMES[loudest]
        sign = "+" if peak[loudest] > 0 else "−"
        note = "" if moved == name else f"  ⚠️ that is {moved}, not {name}"
        print(f"        saw {sign}{abs(peak[loudest])} on {moved}{note}\n")

    os.close(fd)
    return _report_sense(results, node)


def _report_sense(results, node):
    """The table a person reads, and the paragraph they paste into the plan."""
    print("─" * 72)
    print(f"  axis    declared positive                      observed        verdict")
    print("─" * 72)

    ok = True
    for name, moved, value, own in results:
        declared = AXIS_CONVENTION[name]["positive"]
        if moved is None:
            verdict = "NOT OBSERVED"
            observed = "—"
            ok = False
        elif moved != name:
            verdict = f"WRONG AXIS ({moved})"
            observed = f"{'+' if value > 0 else '−'}{abs(value)}"
            ok = False
        elif value > 0:
            verdict = "agrees"
            observed = f"+{value}"
        else:
            verdict = "INVERTED"
            observed = f"−{abs(value)}"
            ok = False
        print(f"  {name:6s}  {declared:38s} {observed:>8s}  {verdict}")

    print("─" * 72)
    if ok:
        print("\n✅ All six agree with AXIS_CONVENTION as declared.")
        print("   This is the recorded observation PLAN-368.01 step 2 asks for.")
        print("   `sense_confirmed` is STILL published false: flipping it is a")
        print("   deliberate edit by the person who watched this run, not")
        print("   something this mode does on its own.")
    else:
        print("\n⚠️  The declaration and the puck disagree, or an axis went unseen.")
        print("   An INVERTED axis is corrected by `invert: true` on that axis in")
        print("   the retained config — one place, every subscriber at once — and")
        print("   NOT by a sign flip in a consumer.")
        print("   A WRONG AXIS result is an AXIS_NAMES ordering fault and is not")
        print("   fixable from the config at all.")
    print(f"\n   node {node} · {datetime.now().isoformat()}")
    return 0 if ok else 1


def main():
    parser = argparse.ArgumentParser(description="APK:BareMetal 3Dconnexion SpaceNavigator MQTT probe")
    parser.add_argument("--broker", help="MQTT broker host (default: discover)")
    parser.add_argument("--port", type=int, help="MQTT broker port")
    parser.add_argument("--topic-base", help=f"Topic base (default: {DEFAULT_TOPIC_BASE})")
    parser.add_argument("--node", help="Event node, e.g. /dev/input/event25 (default: find it)")
    parser.add_argument("--rate", type=int, default=20, help="Publish rate in Hz (default: 20)")
    parser.add_argument("--deadband", type=int, default=4, help="Counts below which the puck is at rest")
    parser.add_argument("--once", action="store_true", help="Publish one reading and exit")
    parser.add_argument("--find", action="store_true", help="Report the device and exit, touching no broker")
    parser.add_argument("--confirm-sense", action="store_true",
                        help="Walk the six axes with a hand on the puck and report observed "
                             "against AXIS_CONVENTION. Touches no broker, and does NOT set "
                             "sense_confirmed -- see PLAN-368.01.")
    parser.add_argument("--synthetic", action="store_true",
                        help="Publish generated axes with no puck attached. The subscribers "
                             "cannot tell the difference and that is the point -- see PLAN-105.03.")
    args = parser.parse_args()

    if args.confirm_sense:
        return confirm_sense(node=args.node)

    if args.find:
        node, identity = find_puck()
        if node:
            print(f"🕹️ {identity['model']} — {identity['name']}")
            print(f"   node    {node}")
            print(f"   usb id  {identity['vendor']}:{identity['product']}")
            return 0
        print("❌ No 3Dconnexion device found.")
        return 1

    probe = SpaceNavigatorProbe(broker=args.broker, port=args.port,
                                topic_base=args.topic_base, node=args.node,
                                rate=args.rate, deadband=args.deadband,
                                synthetic=args.synthetic)
    return probe.run(run_once=args.once)


if __name__ == "__main__":
    sys.exit(main())
