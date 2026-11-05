#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Instrument container lifecycle manager for POD:APK_THICK.

Owns:
  - Docker through DockTor on the bus (docktor_client.py); DockerEngineClient
    (the old socket/CLI client) is kept for tests and is the default of nothing
    with seamless CLI fallback when socket is unavailable.
  - Tracking discovered bench & protocol instruments on the bus.
  - Automatically creating, starting, and supervising a dedicated Docker
    container in POD:APK_THICK for each discovered instrument.
  - Providing status reports and operational controls (start/stop/restart)
    for instrument containers.
"""
from __future__ import annotations

import collections
import dataclasses
import http.client
import json
import logging
import os
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import threading
import time
import urllib.parse
from datetime import datetime, timezone
from typing import Any, Callable, Dict, List, Optional, Tuple

import bus_client
from discovered import PROTOCOLS_ROOT, Discovered

# A bench family's FOLDER is `INSTRUMENT.<Family>`; its NAME — the type, the
# topic, the container name — is `<Family>`. Kept here rather than imported
# from node_paths because this module also runs where node_paths is absent.
FAMILY_PREFIX = "INSTRUMENT."
# The spelling before the 2026-10 dot rename, still read so an old tree resolves.
LEGACY_FAMILY_PREFIX = "INSTRUMENT:"


def family_name(directory_name: str) -> str:
    """`INSTRUMENT.DMM` -> `DMM`; a bare folder name comes back unchanged."""
    for prefix in (FAMILY_PREFIX, LEGACY_FAMILY_PREFIX):
        if directory_name.startswith(prefix):
            return directory_name[len(prefix):]
    return directory_name

logger = logging.getLogger("instrument_launcher")

DOCKER_SOCKET_PATH = os.environ.get("DOCKER_SOCKET", "/var/run/docker.sock")
# apk-plugins:local, the one plugin image: apk-plugins-python is gone (every
# plugin is a Rust runner binary now), and the worker below needs only `sh`.
DEFAULT_INSTRUMENT_IMAGE = os.environ.get(
    "APK_INSTRUMENT_IMAGE", "apk-plugins:local"
)
FALLBACK_IMAGES = ("apk-plugins:local", "node-baremetal:local")
CONTAINER_PREFIX = "apk"
POD_NAME = "POD:APK_THICK"

NAME_SANITIZE_RE = re.compile(r"[^a-zA-Z0-9_.-]+")
IPV4_RE = re.compile(r"\b((?:[0-9]{1,3}\.){3}[0-9]{1,3})\b")
MAC_RE = re.compile(r"([0-9a-fA-F]{2}[:-]){5}([0-9a-fA-F]{2})")
OCTETS8_RE = re.compile(r"(?<![0-9a-fA-F])((?:[0-9a-fA-F]{2}[-_:]){7}[0-9a-fA-F]{2})(?![0-9a-fA-F])")
MAC_HEX12_RE = re.compile(r"\b([0-9a-fA-F]{12})\b")
EUI64_RE = re.compile(
    r"([0-9a-fA-F]{2})[-_:]([0-9a-fA-F]{2})[-_:]([0-9a-fA-F]{2})[-_:][fF]{2}[-_:][fF][eE][-_:]([0-9a-fA-F]{2})[-_:]([0-9a-fA-F]{2})[-_:]([0-9a-fA-F]{2})"
)
UUID_RE = re.compile(
    r"\b([0-9a-fA-F]{8}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{12})\b"
)

# THE WORDS THAT ARE NOT AN ANSWER.
PLACEHOLDER_SEGMENTS = frozenset({"generic", "device", "unknown", "unidentified", "inst", ""})

# A HOST NAME IS NOT A MODEL. Measured 2026-10-25: the DNS-SD and NMOS hunters
# put the mDNS host in `model` (`WBS-32me.local`, `5587bfe3-…-6dea2a38b946.local`),
# and the launcher named containers `apk-nmos-wbs-32me.local-44.44.44.158` and
# `apk-chromecast-5587bfe3-…local-4google-cast-group-…`, launched a driver for
# a "model" no catalogue has, and — since a specific model never yields to
# another — kept the hostname even after the Cast hunter said "Google Cast Group".
# The wire spelling `_local` (a topic segment cannot hold `.`) counts too.
HOSTNAME_MODEL_RE = re.compile(r"^[a-z0-9-]+(?:[._][a-z0-9-]+)*[._]local\.?$", re.IGNORECASE)

# Compose's bookkeeping labels. The one plugin image is BUILT by compose, so it
# carries `com.docker.compose.project/service/version` of whichever service built
# it last, and Docker copies image labels onto every container made from it:
# 17 instrument containers claimed to be compose service `serial_com` (or
# `dante`) of project `apk-audio` — so `compose down --remove-orphans` on that
# project owns them, and DockTor files them under a service they are not.
# An mDNS host inside an id: `appletv-living-room.local`, `nmos:WBS-32me.local:80`,
# `WBS-32ME-RIGHT_local_80` (topic spelling).
HOST_IN_ID_RE = re.compile(r"[._]local(?=$|[-_:.])", re.IGNORECASE)

COMPOSE_LABEL_PREFIX = "com.docker.compose."


def image_superseded(container_image_id: Any, current_image_id: Any) -> bool:
    """True when a container runs an image its tag no longer names.

    `docker build` / `up-stack` moves the tag (`apk-plugins:local`) to a new
    image; compose recreates its own services, but a container this launcher
    made keeps the old image id until something makes it again. Unknown on
    either side is NOT superseded — a guess must not cost a live container.
    """
    return (isinstance(container_image_id, str) and isinstance(current_image_id, str)
            and bool(container_image_id) and bool(current_image_id)
            and container_image_id != current_image_id)


def is_hostname(value: Any) -> bool:
    """True for an mDNS host name (`x.local`, or `x_local` as a topic spells it)."""
    return bool(HOSTNAME_MODEL_RE.match(_text(value)))


def compose_labels_blanked(image_labels: Optional[Dict[str, str]]) -> Dict[str, str]:
    """`{key: ""}` for every compose label the image would hand a container.

    A container cannot drop a label its image carries; it can only overwrite
    it. Empty is the overwrite: `com.docker.compose.project=` matches no
    project, so compose neither lists nor removes the container.
    """
    return {k: "" for k in (image_labels or {}) if k.startswith(COMPOSE_LABEL_PREFIX)}


def carries_compose_labels(labels: Optional[Dict[str, str]]) -> bool:
    """A launched container still claiming a compose project or service."""
    return any(k.startswith(COMPOSE_LABEL_PREFIX) and _text(v) for k, v in (labels or {}).items())

IGNORED_DEVICE_TOKENS = frozenset({
    "event", "_event", "status", "_status", "lifecycle", "_lifecycle",
    "channels", "n-a", "device", "generic", "unknown", "unidentified", "inst", ""
})

_CACHED_HOST_IPS: Optional[set[str]] = None


def get_host_ips() -> set[str]:
    """Discover host machine local IPv4 addresses (excluding loopback & docker bridges)."""
    global _CACHED_HOST_IPS
    if _CACHED_HOST_IPS is not None:
        return _CACHED_HOST_IPS
    ips = {"127.0.0.1", "0.0.0.0"}
    try:
        res = subprocess.run(["ip", "-4", "-o", "addr", "show"], capture_output=True, text=True, timeout=2)
        if res.returncode == 0:
            for line in res.stdout.splitlines():
                parts = line.split()
                if len(parts) >= 4:
                    iface = parts[1]
                    if iface == "lo" or iface.startswith(("docker", "br-", "veth")):
                        continue
                    addr = parts[3].split("/")[0]
                    ips.add(addr)
    except Exception:
        pass
    _CACHED_HOST_IPS = ips
    return ips


def is_ignored_ip(ip_str: str) -> bool:
    """True if IP is loopback, docker bridge, link-local, or host local interface IP."""
    clean = ip_str.strip()
    if not clean or clean == "0.0.0.0":
        return True
    host_ips = get_host_ips()
    if clean in host_ips:
        return True
    parts = clean.split(".")
    if len(parts) == 4 and all(p.isdigit() for p in parts):
        first = int(parts[0])
        second = int(parts[1])
        if first == 127:  # loopback
            return True
        if first == 172 and 16 <= second <= 31:  # docker bridges
            return True
        if first == 169 and second == 254:  # link-local
            return True
    return False


def is_ignored_device(dev_id: str, proto: str = "") -> bool:
    """True if device identifier is a meta-topic, channel index, or placeholder."""
    dev = dev_id.strip().lower()
    if not dev or dev in IGNORED_DEVICE_TOKENS:
        return True
    if dev.startswith(("_", ".")):
        return True
    if dev.isdigit():  # e.g. 1..16 audio channels
        return True
    if dev in {
        "all_discovered", "alldiscovered", "all-discovered",
        "connectionmap", "dante_channels", "cast_speaker",
        "cast_speaker_group", "cast_video_cast",
    }:
        return True
    if re.search(r"(^|[-_@])(ch|chan|channel)\d+([-_@]|$)", dev):  # audio channels like Ch10-Metro16, Ch3@Metro16, dante-ch10
        return True
    if "midi-through" in dev:  # ALSA loopback MIDI through port
        return True
    # `ping` is liveness, not a device: Plugin-PING says "this address answered
    # hello", which is nothing a per-device container could drive. Launching
    # one per reply put thirty `apk-ping-*` containers on the bench at once.
    if proto.lower() in {
        "engine", "lifecycle", "events", "all_discovered",
        "dante_channels", "connectionmap", "ping",
    }:
        return True
    return False


def extract_ip(s: str) -> Optional[str]:
    if not s:
        return None
    m = IPV4_RE.search(s)
    return m.group(0) if m else None


def is_gateway_resource(resource: str) -> bool:
    if not resource:
        return False
    return bool(
        re.search(r"::(gpib|asrl|serial|vxi|slot|sub)\d*|\b(gpib\d*,\d+)\b", resource, re.I)
        or ("," in resource and "::" in resource)
    )


def is_gateway_entity(family: str = "", model: str = "", resource: str = "") -> bool:
    fam = (family or "").lower()
    mod = (model or "").lower()
    if fam in ("gateway",) or mod in ("e5810", "e5810a", "e5810b"):
        return True
    return is_gateway_resource(resource)


def extract_mac(s: str) -> Optional[str]:
    if not s:
        return None
    m64 = EUI64_RE.search(s)
    if m64:
        g = m64.groups()
        return f"{g[0]}:{g[1]}:{g[2]}:{g[3]}:{g[4]}:{g[5]}".lower()
    # EIGHT OCTETS THAT ARE NOT AN EUI-64: a PTP identity whose last six are
    # the MAC (`01:01:00:0a:92:02:77:5b`). Read as six from the left it was
    # `01:01:00:0a:92:02` — no NIC's — and every such clock became its own box.
    m8 = OCTETS8_RE.search(s)
    if m8:
        return ":".join(re.split(r"[-_:]", m8.group(1).lower())[-6:])
    m = MAC_RE.search(s)
    if m:
        return m.group(0).replace("-", ":").lower()
    # A UUID's last group is twelve hex digits too, and is not a MAC: a MAC
    # is now checked against ARP, so a false one would bury a live device.
    m12 = MAC_HEX12_RE.search(UUID_RE.sub(" ", s))
    if m12:
        val = m12.group(1).lower()
        return ":".join(val[i : i + 2] for i in range(0, 12, 2))
    return None


def extract_uuid(s: str) -> Optional[str]:
    if not s:
        return None
    m = UUID_RE.search(s)
    if m:
        return m.group(0).replace("-", "").lower()
    return None


def extract_hostname(s: str, protocol: str = "") -> Optional[str]:
    """The device's host name out of any spelling a sighting uses, or None.

    ONE BOX, EVERY SPELLING, ONE ANSWER. The same device arrives as
    `nmos:WBS-32ME-RIGHT.local:80` and `ravenna:WBS-32ME-RIGHT.local` (Discovery
    presence ids — protocol, host, port), `WBS-32ME-RIGHT_local_80` (a topic
    segment, where `.` cannot go), and `nmos-WBS-32ME-RIGHT.local-80` (the id
    once sanitised for a container name). Every one must reduce to
    `wbs-32me-right`, or the correlation index sees three devices.
    ⚠️ The leading `<protocol>:` is NOT the host. Taking text-before-the-colon
    keyed every NMOS node as `nmos` and every PTP clock as `ptp`, which split
    one box into three containers AND merged unrelated boxes into one.
    A MAC, a UUID or an IP is not a host name either — they have their own
    indices — so those answer None.
    """
    if not s:
        return None
    clean = s.strip().lower()
    proto = (protocol or "").strip().lower()
    # `<protocol>:` — the Discovery presence form. The protocol that found it
    # is stripped by name; any other leading word is stripped only when a host
    # follows it, so `host:port` keeps its host.
    head, sep, rest = clean.partition(":")
    if sep and rest and (head == proto or re.fullmatch(r"[a-z][a-z0-9_+]*", head)
                         and not re.fullmatch(r"[0-9a-f]{2}", head)):
        clean = rest
    # `<protocol>-` — the same, after sanitising turned the colon into a dash.
    if proto and clean.startswith(proto + "-"):
        clean = clean[len(proto) + 1:]
    # `_local` is `.local` in a topic segment.
    clean = re.sub(r"_local(?=$|[_:-])", ".local", clean)
    if ".local" in clean:
        clean = clean.split(".local")[0]
    elif ":" in clean:                                  # host:port
        clean = clean.split(":")[0]
    clean = re.sub(r"[\s_]+", "-", clean)
    clean = clean.strip("-.")
    if extract_uuid(clean) or extract_ip(clean) or extract_mac(clean):
        return None
    # `Dev0` is a slot behind a gateway, one per model — not one box.
    if re.fullmatch(r"dev\d+", clean):
        return None
    return clean if len(clean) >= 3 else None


# TOPICS KEEP A FIXED DEPTH AND SO KEEP THE OLD LITERALS. Manager.py reads
# .../Device/<family>/<model>/<id>/<leaf> BY INDEX, so a topic that dropped a
# segment would shift every field after it. The container name is what a person
# reads and it drops them; the topic is machine-facing and keeps its arity.
TOPIC_FAMILY_FALLBACK = "Generic"
TOPIC_MODEL_FALLBACK = "Device"

# THE LEAVES THAT ANNOUNCE A DEVICE — and they are the only two.
# `APK.audio/System/Protocols/{proto}/{...path}` is a WILDCARD TAIL in
# contracts/generated/topic-grammar.json: the `Device/…` sub-tree under it is
# not declared, so its depth is not fixed and cannot be parsed by index. It was
# parsed by index anyway — dev_id = parts[7], leaf = parts[8] — which is right
# for the nine-segment VISA shape (…/Device/DMM/34401A/Dev0/resource) and wrong
# for the eight-segment one every other protocol publishes
# (…/Device/speaker/garage_speaker/friendly_name). There, parts[7] is the LEAF,
# so every attribute of every device was read as a device of its own and got a
# container: 7 for one Chromecast, 12 for one NMOS node, 13 for one SAP stream,
# 162 in all after a bench restart replayed the retained tree.
# SO: under Device/, only these two leaves may CREATE. Every other leaf updates
# a device that already exists and otherwise does nothing at all. A
# Discovery/{protocol}/{deviceId} presence document does NOT create either: it
# carries no identity, and a device registers through the join (`on_sighting`).
DEVICE_ANNOUNCING_LEAVES = frozenset({"resource", "raw_idn"})


def leaf_may_create(leaf: str, model: str) -> bool:
    """May this per-field leaf mint a record? Only an announcing leaf, and only
    where the topic itself says WHAT the device is — the nine-segment VISA
    shape `…/Device/{family}/{model}/{dev}/{leaf}`. Under every other shape a
    `resource` leaf is an address and nothing more; it minted identity-less
    records (`garage_speaker`, model empty) that the join now registers with
    their identity instead."""
    return leaf in DEVICE_ANNOUNCING_LEAVES and bool(_text(model))

# ONE RETAINED OBJECT PER VISA DEVICE. The hunter now publishes the whole
# device as a JSON object on .../visa/Device/<Type>/<Model>/<DevId> (eight
# segments) instead of one leaf per field; an EMPTY payload there means gone.
# Same announcing rule as the leaves: only resource or raw_idn may create.
_META_DEV_IDS = {"event", "status", "lifecycle", "channels", "n-a", "state", "device", ""}
_NOT_FAMILIES = ("all_discovered", "alldiscovered", "all-discovered", "connectionmap")


def visa_device_object(parts: List[str], payload: str, retained: bool = False,
                       now: Optional[float] = None) -> Optional[Tuple[dict, bool]]:
    """(info, allow_create) for a VISA device-object topic, else None.

    None means "not an object" — the caller keeps its leaf handling. An empty
    payload yields an offline update that never creates.

    info["_verified"] says whether THIS document proves the device present
    now: connected == "1", no absent status, and either received live or
    stamped fresh (see document_is_fresh). A retained replay is history.
    """
    if len(parts) != 8 or parts[3] != "visa":
        return None
    family, model, dev_id = parts[5], parts[6], parts[7]
    if family.lower() in _NOT_FAMILIES or dev_id.lower() in _META_DEV_IDS or dev_id.isdigit():
        return None
    if is_ignored_device(dev_id, "visa"):
        return None
    node = "/".join(parts)
    lookup_id = f"{model.lower()}-{dev_id.lower()}" if (dev_id.lower().startswith("dev") and model) else dev_id
    info = {"id": lookup_id, "family": family, "model": model, "protocol": "visa", "raw_dev": dev_id,
            "write_topic": f"{node}/Write", "read_topic": f"{node}/Read", "_verified": False}
    if not payload.strip():
        info["status"] = "offline"
        return info, False
    try:
        obj = json.loads(payload)
    except ValueError:
        return None
    if not isinstance(obj, dict):
        return None
    doc = {k: _text(v) for k, v in obj.items()}
    resource = doc.get("resource", "")
    if resource:
        info["resource"] = resource
        info["ip"] = resource
    for src, dst in (("manufacturer", "make"), ("model", "model"), ("serial", "serial"),
                     ("uuid", "uuid"), ("hostname", "hostname"), ("mac", "mac"),
                     ("presence_topic", "presence_topic")):
        if doc.get(src):
            info[dst] = doc[src]
    # NO SERIAL OF ITS OWN ("0"): the operator's declared asset tag is the one
    # the VISA hunter files it under (apkaudio_visa::asset_tags), so the record
    # — and APK_INSTRUMENT_DEVICE_ID — carry the same id as its presence.
    if not usable_serial(doc.get("serial")) and usable_serial(doc.get("asset_tag")):
        info["serial"] = doc["asset_tag"]
    if not family and doc.get("device_type"):
        info["family"] = doc["device_type"]
    if "connected" in doc:
        info["status"] = "online" if doc["connected"] == "1" else "offline"
    # The hunter's heartbeat re-*IDN?s by resource and says so here when the
    # instrument stops answering: that is the device NOT being there.
    if doc.get("status", "").lower() in ABSENT_STATUSES or doc.get("reachable") == "0":
        info["status"] = "offline"
    present = doc.get("connected") == "1" and info.get("status") != "offline"
    info["_verified"] = present and (not retained or document_is_fresh(doc, now))
    return info, bool(resource or doc.get("raw_idn"))


def _epoch(value: str) -> Optional[float]:
    """Seconds since the epoch from a number (s or ms) or an ISO-8601 string."""
    value = _text(value)
    if not value or value == "-1":
        return None
    try:
        number = float(value)
        return number / 1000.0 if number > 1e12 else number
    except ValueError:
        pass
    try:
        return datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def document_is_fresh(doc: Dict[str, str], now: Optional[float] = None) -> bool:
    """Does a (retained) document's OWN timestamp prove it is recent?

    RETAINED MESSAGES REPLAY ON SUBSCRIBE, so a document can be any age. It
    counts only when it proves it was written within VERIFIED_TTL_SECS:
    `last_seen` if it carries one, else `online_since` while `last_online` is
    "-1" (online now) — a document cannot predate the moment its device came
    online, so a recent online_since is a recent document. An old
    online_since proves nothing about when the document was written.
    """
    now = time.time() if now is None else now
    stamp = _epoch(doc.get("last_seen", ""))
    if stamp is None and _text(doc.get("last_online")) == "-1":
        stamp = _epoch(doc.get("online_since", ""))
    return stamp is not None and -60.0 <= now - stamp <= VERIFIED_TTL_SECS

# ── ALL THINGS NOT REACHABLE ARE DEAD.
# A container here is a CONSEQUENCE of an instrument, and nothing used to take
# it away again: reconcile() adopted every labelled container from Docker and
# kept it for ever. So when the E5810 at 44.44.44.222 dropped off the wire, its
# five GPIB instruments (34401A ×2, 4263A, 54641D …) stayed green in DockTor for
# 18 hours — ARP FAILED, no route to host — while the Discovery Engine, which
# had restarted after the gateway left, correctly never saw them at all. The
# engine's killer cannot bury what it never knew, and the bus carried no death
# because it carried no life. So the manager asks the wire itself.
#
# ⚠️ NEVER 5025. The 33220A takes ONE SCPI session; a liveness knock on its
#    SCPI port steals the session a real client holds. 111 (portmapper) and 80
#    are free to knock on, and a REFUSED connect is as good an answer as an
#    accepted one — an RST means a live host sent it.
LIVENESS_PORTS = (111, 80)
LIVENESS_TIMEOUT_SECS = 1.5
# One silent probe is a dropped packet; this many in a row is a dead box.
LIVENESS_STRIKES = 3
LIVENESS_INTERVAL_SECS = 5.0
PROC_NET_ARP = "/proc/net/arp"
ATF_COM = 0x2  # neighbour entry complete — the host answered ARP

# ── IT SHOULD NOT TRUST ANYTHING.
# DHCP reshuffled the bench: the 33210A (MY48000299) left 44.44.44.155 for .152
# and a Google Cast group took .155. The Cast group ANSWERS, so a liveness test
# that only asked "is anything at this IP?" kept apk-visa-33210a-dev0 green for
# ever. An address is a HINT to try, never an identity. A record is trusted for
# VERIFIED_TTL_SECS after its identity was last proven at that address:
#   * a hunter document saying connected=1, received live or stamped fresh
#     (retained replays are history — see document_is_fresh), or any other
#     LIVE announcement of the device;
#   * the ARP entry at its IP holding the MAC the device was verified with.
# Past the TTL the record is stale and its container is buried outright; that
# includes containers adopted from Docker at boot, which start stale. Negative
# evidence (unreachable, a different MAC at the IP, the hunter saying
# unreachable/offline/wiped) buries sooner, after LIVENESS_STRIKES passes.
VERIFIED_TTL_SECS = 300.0

# ── A LIVE HUNTER'S "ONLINE" IS PROOF; A DEAD HUNTER'S IS HISTORY.
# Measured 2026-10-25 05:05:01: seven apk-usb-*, a serial and a PTP container
# buried together as "stale: last verified ~300s ago" and re-created. They have
# no IP and no MAC, so the patrol had nothing to re-check, and a presence
# document is written only on a TRANSITION — a device that stays online says so
# once. So the join's `online` re-verifies a record on every patrol pass, but
# only while the hunter that wrote it is ALIVE. A retained "online" left by a
# hunter that has since died must not: that is trusting something nobody has
# verified for five minutes.
#
# HOW "ALIVE" IS READ: the runner's `{proto}/incoming/telemetry` tick (every
# 15 s, apkaudio-plugin-runner's TICK), counted only when it arrives LIVE. A
# retained copy is the broker's memory of a tick, delivered at subscribe time
# whether or not the process still exists. Not `{proto}/status`: it is a
# retained "online" that read online for Plugin-NETGEAR while it crash-looped.
# Not `{proto}/incoming/state`: its last-will word "unavailable" is ALSO what a
# live hunter that sees nothing says — 20 healthy hunters read "unavailable".
HUNTER_TELEMETRY_LEAF = "incoming/telemetry"
HUNTER_TICK_SECS = 15.0
# Four ticks: three missed in a row is a dead hunter, one is a slow broker.
HUNTER_FRESH_SECS = 4 * HUNTER_TICK_SECS
ABSENT_STATUSES = frozenset({"offline", "unreachable", "gone", "dead"})
# Serial numbers that identify nothing: the 34401A answers *IDN? with "0".
# THE ONE RULE, NOT A LIST OF ITS OWN (2026-10-30, LIB.BENCH IMPROVEMENTS #1):
# `apkaudio_contracts.identity.is_placeholder_serial` — all zeros (any length,
# empty included) or none / n/a / na / unknown, case-insensitive. This file kept
# its own NON_SERIALS that also called `null` and `-` placeholders and missed
# `00`; the vectors in PODS/POD.THICK/LIBRARY/LIB.BENCH/SRC/vectors/
# usable_serial.json now hold both (test/check-usable-serial.py). Widen the root
# contract first, never this copy. The fallback is the same rule, for a process
# that cannot see contracts/python.
def _load_placeholder_rule():
    if _contracts_on_path():
        try:
            from apkaudio_contracts.identity import is_placeholder_serial
            return is_placeholder_serial
        except ImportError:
            pass

    def vendored_rule(serial: str) -> bool:
        t = serial.strip()
        return all(c == "0" for c in t) or t.lower() in ("none", "n/a", "na", "unknown")
    return vendored_rule


def _contracts_on_path() -> bool:
    try:
        import node_paths
        return node_paths.contracts_on_path()
    except Exception:  # noqa: BLE001 — a worker container has no node_paths
        return False


is_placeholder_serial = _load_placeholder_rule()


def usable_serial(serial: Any) -> str:
    """The serial as an identity (upper-cased), or "" when it identifies nothing.

    Upper-cased because every caller here compares identities across sources
    that disagree on case; the contract rule itself preserves case.
    """
    text = _text(serial)
    return "" if is_placeholder_serial(text) else text.upper()


def arp_mac(ip: str, arp_path: str = PROC_NET_ARP) -> Optional[str]:
    """The MAC of a COMPLETE neighbour entry for this IP, else None.

    FAILED/INCOMPLETE entries read flags 0x0 and an all-zero MAC.
    """
    try:
        with open(arp_path, "r", encoding="utf-8") as f:
            next(f, None)
            for line in f:
                cols = line.split()
                if len(cols) >= 4 and cols[0] == ip:
                    try:
                        flags = int(cols[2], 16)
                    except ValueError:
                        continue
                    if flags & ATF_COM and cols[3] != "00:00:00:00:00:00":
                        return cols[3].lower()
    except OSError:
        pass
    return None


def arp_resolved(ip: str, arp_path: str = PROC_NET_ARP) -> bool:
    """True when the kernel holds a COMPLETE neighbour entry for this IP.

    The fallback for a host that silently drops every TCP knock: it still has
    to answer ARP to be on the wire at all.
    """
    return arp_mac(ip, arp_path) is not None


def host_reachable(ip: str, timeout: float = LIVENESS_TIMEOUT_SECS) -> bool:
    """Is anything answering at this address? Accepted or refused both say yes."""
    for port in LIVENESS_PORTS:
        try:
            with socket.create_connection((ip, port), timeout=timeout):
                return True
        except ConnectionRefusedError:
            return True
        except OSError:
            continue
    return arp_resolved(ip)


# Family/model words that say which listener heard a device, not what it is.
GENERIC_IDENTITY_WORDS = frozenset({"dnssd", "mdns", "instrument", "visa", "device", "generic", "unknown"})


def identity_improves(current: str, candidate: str) -> bool:
    """True when `candidate` is a better family/model than `current`: it fills
    a blank or replaces a generic word. Specific never yields to specific."""
    cand = _text(candidate)
    if not cand or _is_placeholder(cand) or cand.lower() in GENERIC_IDENTITY_WORDS or is_hostname(cand):
        return False
    cur = _text(current)
    return not cur or _is_placeholder(cur) or cur.lower() in GENERIC_IDENTITY_WORDS or is_hostname(cur)


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def sanitize_container_name(name: str, fallback: str = "device") -> str:
    """Sanitize arbitrary string into a valid docker container name.

    THE FALLBACK IS THE CALLER'S TO CHOOSE, and that is not a style point: this
    function returning the word "device" for an empty string is one of the two
    places `apk-inst-generic-device-…` came from. A caller building a NAME
    SEGMENT passes "" and drops the segment; a caller that needs a device id at
    any cost keeps the old default.
    """
    clean = NAME_SANITIZE_RE.sub("-", name).strip("-.")
    return clean[:63] if clean else fallback


def _text(value: Any) -> str:
    """A trimmed string from anything, including None."""
    return (value or "").strip() if isinstance(value, (str, type(None))) else str(value).strip()


def _is_placeholder(value: str) -> bool:
    return _text(value).lower() in PLACEHOLDER_SEGMENTS


class UnixHTTPConnection(http.client.HTTPConnection):
    """HTTPConnection over a local UNIX domain socket."""

    def __init__(self, socket_path: str, timeout: float = 10.0):
        super().__init__("localhost", timeout=timeout)
        self.socket_path = socket_path

    def connect(self):
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(self.timeout)
        sock.connect(self.socket_path)
        self.sock = sock


class DockerEngineClient:
    """Direct client to Docker Engine API over Unix socket, with CLI fallback."""

    def __init__(self, socket_path: str = DOCKER_SOCKET_PATH):
        self.socket_path = socket_path
        self.use_socket = os.path.exists(socket_path)
        self._cli_path = shutil.which("docker")

    def _socket_request(
        self, method: str, path: str, body: Optional[dict] = None
    ) -> Tuple[int, Any]:
        """Perform raw HTTP request against the docker daemon unix socket."""
        conn = UnixHTTPConnection(self.socket_path, timeout=15.0)
        try:
            payload = json.dumps(body) if body is not None else None
            headers = {"Host": "localhost"}
            if payload is not None:
                headers["Content-Type"] = "application/json"
                headers["Content-Length"] = str(len(payload.encode("utf-8")))

            conn.request(method, path, body=payload, headers=headers)
            resp = conn.getresponse()
            raw = resp.read().decode("utf-8", "replace")
            try:
                data = json.loads(raw) if raw else {}
            except json.JSONDecodeError:
                data = {"raw": raw}
            return resp.status, data
        finally:
            conn.close()

    def ping(self) -> bool:
        """Check if Docker daemon is accessible."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request("GET", "/_ping")
                return status in (200, 204)
            except Exception:
                pass
        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "info"],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    timeout=5,
                )
                return res.returncode == 0
            except Exception:
                return False
        return False

    def list_containers(
        self, all_containers: bool = True, label_filter: Optional[str] = None
    ) -> List[dict]:
        """List containers on the system."""
        import urllib.parse
        params = []
        if all_containers:
            params.append("all=1")
        if label_filter:
            params.append(f"filters={urllib.parse.quote(json.dumps({'label': [label_filter]}))}")
        query = "/v1.45/containers/json"
        if params:
            query += "?" + "&".join(params)

        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request("GET", query)
                if status == 200 and isinstance(data, list):
                    return data
            except Exception as exc:
                logger.debug("Socket list_containers failed: %s", exc)

        if self._cli_path:
            try:
                cmd = [self._cli_path, "ps", "--format", "{{json .}}"]
                if all_containers:
                    cmd.append("-a")
                if label_filter:
                    cmd.extend(["--filter", f"label={label_filter}"])
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
                if res.returncode == 0:
                    containers = []
                    for line in res.stdout.strip().splitlines():
                        if line.strip():
                            try:
                                parsed = json.loads(line)
                                containers.append({
                                    "Id": parsed.get("ID", ""),
                                    "Names": ["/" + parsed.get("Names", "")],
                                    "State": parsed.get("State", "").lower(),
                                    "Status": parsed.get("Status", ""),
                                    "Image": parsed.get("Image", ""),
                                    "Labels": {},
                                })
                            except Exception:
                                continue
                    return containers
            except Exception as exc:
                logger.debug("CLI list_containers failed: %s", exc)

        return []

    def get_container(self, name_or_id: str) -> Optional[dict]:
        """Inspect a specific container."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request("GET", f"/v1.45/containers/{name_or_id}/json")
                if status == 200 and isinstance(data, dict):
                    return data
            except Exception:
                pass

        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "inspect", name_or_id],
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                if res.returncode == 0:
                    parsed = json.loads(res.stdout)
                    if parsed and isinstance(parsed, list):
                        return parsed[0]
            except Exception:
                pass
        return None

    def image_id(self, image: str) -> str:
        """The id (`sha256:…`) the tag `image` names right now ("" if unknown)."""
        import urllib.parse
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request(
                    "GET", f"/v1.45/images/{urllib.parse.quote(image, safe='')}/json")
                if status == 200 and isinstance(data, dict):
                    return str(data.get("Id") or "")
            except Exception:
                pass
        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "image", "inspect", "-f", "{{.Id}}", image],
                    capture_output=True, text=True, timeout=5,
                )
                if res.returncode == 0:
                    return res.stdout.strip()
            except Exception:
                pass
        return ""

    def image_labels(self, image: str) -> Dict[str, str]:
        """The labels `image` hands every container made from it ({} if unknown)."""
        import urllib.parse
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request(
                    "GET", f"/v1.45/images/{urllib.parse.quote(image, safe='')}/json")
                if status == 200 and isinstance(data, dict):
                    return dict((data.get("Config") or {}).get("Labels") or {})
            except Exception:
                pass
        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "image", "inspect", "-f", "{{json .Config.Labels}}", image],
                    capture_output=True, text=True, timeout=5,
                )
                if res.returncode == 0:
                    return dict(json.loads(res.stdout or "null") or {})
            except Exception:
                pass
        return {}

    def create_container(
        self,
        name: str,
        image: str,
        env: Optional[Dict[str, str]] = None,
        labels: Optional[Dict[str, str]] = None,
        network_mode: str = "host",
        command: Optional[List[str]] = None,
        binds: Optional[List[str]] = None,
        mounts: Optional[List[Dict[str, Any]]] = None,
    ) -> Optional[str]:
        """Create a new container. Returns container ID or None."""
        env_list = [f"{k}={v}" for k, v in (env or {}).items()]
        host_config: Dict[str, Any] = {
            "NetworkMode": network_mode,
            "RestartPolicy": {"Name": "unless-stopped"},
            "MemoryReservation": 6 * 1024 * 1024,
        }
        if binds:
            host_config["Binds"] = binds
        if mounts:
            host_config["Mounts"] = mounts

        body = {
            "Image": image,
            "Env": env_list,
            "Labels": labels or {},
            "HostConfig": host_config,
        }
        if command:
            body["Cmd"] = command

        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request(
                    "POST", f"/v1.45/containers/create?name={name}", body
                )
                if status in (201, 200) and isinstance(data, dict) and "Id" in data:
                    return data["Id"]
            except Exception as exc:
                logger.warning("Socket create_container failed for %s: %s", name, exc)

        if self._cli_path:
            try:
                cmd = [self._cli_path, "create", "--name", name, "--net", network_mode, "--restart", "unless-stopped", "--memory-reservation", "6M"]
                for k, v in (labels or {}).items():
                    cmd.extend(["--label", f"{k}={v}"])
                for e in env_list:
                    cmd.extend(["-e", e])
                for b in (binds or []):
                    cmd.extend(["-v", b])
                for m in (mounts or []):
                    m_type = m.get("Type", "bind")
                    m_src = m.get("Source", "")
                    m_tgt = m.get("Target", "")
                    ro_flag = ",readonly" if m.get("ReadOnly") else ""
                    cmd.extend(["--mount", f"type={m_type},source={m_src},target={m_tgt}{ro_flag}"])
                cmd.append(image)
                if command:
                    cmd.extend(command)
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=15)
                if res.returncode == 0:
                    return res.stdout.strip()
            except Exception as exc:
                logger.warning("CLI create_container failed for %s: %s", name, exc)
        return None

    def start_container(self, name_or_id: str) -> bool:
        """Start a container by name or ID."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request("POST", f"/v1.45/containers/{name_or_id}/start")
                return status in (204, 304, 200)
            except Exception:
                pass

        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "start", name_or_id],
                    capture_output=True,
                    timeout=10,
                )
                return res.returncode == 0
            except Exception:
                pass
        return False

    def stop_container(self, name_or_id: str, timeout_seconds: int = 5) -> bool:
        """Stop a container gracefully."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request(
                    "POST", f"/v1.45/containers/{name_or_id}/stop?t={timeout_seconds}"
                )
                return status in (204, 304, 200)
            except Exception:
                pass

        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "stop", "-t", str(timeout_seconds), name_or_id],
                    capture_output=True,
                    timeout=timeout_seconds + 5,
                )
                return res.returncode == 0
            except Exception:
                pass
        return False

    def remove_container(self, name_or_id: str, force: bool = True) -> bool:
        """Remove a container."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request(
                    "DELETE", f"/v1.45/containers/{name_or_id}?force={'1' if force else '0'}"
                )
                return status in (204, 200, 404)
            except Exception:
                pass

        if self._cli_path:
            try:
                cmd = [self._cli_path, "rm"]
                if force:
                    cmd.append("-f")
                cmd.append(name_or_id)
                res = subprocess.run(cmd, capture_output=True, timeout=10)
                return res.returncode == 0
            except Exception:
                pass
        return False


# ── Device identity (guidelines D2) ──────────────────────────────────────────
#
# THE ID IS NOT THE CONTAINER NAME. `visa-33210a-my48000299` is a good name for
# a container — it reads, it sorts, and Docker will take it. The bus identity is
# `visa:MY48000299`, because the serial is the one thing that makes an
# instrument one of one and two agents deriving different ids for one box is the
# duplicate-34401A bug the contract exists to prevent.
#
# Reached from `contracts/python` when the tree is there; the fallback below is
# a vendored copy of the same rule, pinned by `test_launcher_ids_match_d2`
# against the same golden vectors the TS and Rust twins use, so a divergence
# fails a test rather than quietly minting a second row for a live instrument.
def _load_device_id_for():
    here = pathlib.Path(__file__).resolve()
    for parent in here.parents:
        candidate = parent / "contracts" / "python"
        if (candidate / "apkaudio_contracts" / "identity.py").is_file():
            if str(candidate) not in sys.path:
                sys.path.insert(0, str(candidate))
            try:
                from apkaudio_contracts.identity import device_id_for as contract_rule
                return contract_rule
            except ImportError:
                break

    def vendored_rule(protocol, serial=None, address=None, make=None, model=None):
        def sanitize(value):
            return "".join(
                c if (c.isascii() and c.isalnum()) or c in "._:-" else "-" for c in value
            )

        for candidate in (serial, address):
            if candidate is not None and candidate.strip():
                return f"{protocol}:{sanitize(candidate.strip())}"
        digest = 0xCBF29CE484222325
        for byte in f"{make or ''}|{model or ''}|{address or ''}".encode("utf-8"):
            digest = ((digest ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
        return f"{protocol}:{digest:016x}"

    return vendored_rule


device_id_for = _load_device_id_for()


@dataclasses.dataclass
class InstrumentRecord:
    """One discovered instrument and its container state."""

    device_id: str
    family: str
    model: str
    make: str
    resource: str
    serial: str = ""
    # WHICH PROTOCOL FOUND IT, kept because it is the TYPE of last resort: a
    # Chromecast is not a bench instrument and will never answer *IDN?, but
    # `chromecast` is a true thing to call it and "Generic" never was.
    protocol: str = ""
    status: str = "discovered"  # discovered, online, offline, unresponsive
    write_topic: str = ""
    read_topic: str = ""
    first_seen: str = dataclasses.field(default_factory=now_iso)
    last_seen: str = dataclasses.field(default_factory=now_iso)
    container_name: str = ""
    container_id: str = ""
    container_status: str = "unlaunched"  # unlaunched, running, stopped, error
    last_error: str = ""
    mounts: List[str] = dataclasses.field(default_factory=list)
    # WHAT IT WAS VERIFIED AS. The MAC is only ever recorded from a verifying
    # sighting (the device said so, or ARP at its IP while it was proven
    # present) — never from a retained replay — so an ARP match later is a
    # re-verification rather than a tautology.
    mac: str = ""
    uuid: str = ""

    def as_dict(self) -> dict:
        return dataclasses.asdict(self)


class InstrumentPodManager:
    """Supervisor component managing dynamic instrument containers in POD:APK_THICK."""

    def __init__(
        self,
        docker_client: Optional[DockerEngineClient] = None,
        broker_host: str = "127.0.0.1",
        broker_port: int = 1883,
        auto_launch: bool = True,
        preferred_image: str = DEFAULT_INSTRUMENT_IMAGE,
        instruments_dir: Optional[str] = None,
        plugins_dir: Optional[str] = None,
    ):
        # DOCKER IS DOCKTOR'S (BM-11, owner decision 2026-10-30): this node
        # holds no socket, so every container call is a bus request to DockTor
        # (docktor_client.py). DockerEngineClient stays for the tests that
        # drive the socket/CLI fallbacks directly; nothing defaults to it.
        if docker_client is None:
            import docktor_client
            docker_client = docktor_client.DockTorBusClient(broker_host, broker_port)
        self.docker = docker_client
        self.broker_host = broker_host
        self.broker_port = broker_port
        self.auto_launch = auto_launch
        self.preferred_image = preferred_image
        self.lock = threading.RLock()
        self.instruments: Dict[str, InstrumentRecord] = {}
        self.devices_by_topic: Dict[str, str] = {}
        # presence topic -> the device_id the PROTOCOL layer knows it by.
        self.presence_aliases: Dict[str, str] = {}
        # THE ONE JOIN of presence and identity (discovered.py). A presence
        # document says only lastOnline/lastOffline/lastDiscovered; what the
        # device IS arrives on its hunter's Protocols topics through the link.
        self.joined = Discovered()
        # Multi-attribute hardware & network correlation indices
        self.by_ip: Dict[str, str] = {}
        self.by_mac: Dict[str, str] = {}
        self.by_host: Dict[str, str] = {}
        self.by_uuid: Dict[str, str] = {}
        self._chosen_image: Optional[str] = None
        self._catalog_cache: Optional[Dict[str, Tuple[str, str]]] = None
        # device_id -> consecutive failed reachability probes
        self.liveness_misses: Dict[str, int] = {}
        self.reachable: Callable[[str], bool] = host_reachable
        self.arp_mac: Callable[[str], Optional[str]] = arp_mac
        # Monotonic clock for the trust TTL, wall clock for document stamps.
        self.clock: Callable[[], float] = time.monotonic
        self.wall_clock: Callable[[], float] = time.time
        self.started_at = self.clock()
        # device_id -> when its identity was last PROVEN present.
        self.verified_at: Dict[str, float] = {}
        # device_id -> when this record came to exist (adopted or discovered).
        self.tracked_since: Dict[str, float] = {}
        # protocol token -> when its hunter's telemetry last arrived LIVE.
        self.hunter_beat: Dict[str, float] = {}
        self._patrol_thread: Optional[threading.Thread] = None

        # Resolve host directories for INSTRUMENTS and plugin to mount into containers
        try:
            import node_paths
            default_inst = getattr(node_paths, "INSTRUMENTS_DIRECTORY", "")
            default_plug = getattr(node_paths, "PLUGINS_DIRECTORY", "")
        except Exception:
            default_inst = ""
            default_plug = ""

        self.host_instruments_dir = (
            instruments_dir
            or os.environ.get("APK_HOST_INSTRUMENTS_DIR")
            or "/home/anthony/Documents/GitProjects/APK.audio/PODS/POD.THICK/INSTRUMENTS"
        )
        self.instruments_dir = self.host_instruments_dir

        self.local_instruments_dir = None
        for candidate in [
            "/app/Instruments",
            instruments_dir,
            self.host_instruments_dir,
            "/home/anthony/Documents/GitProjects/APK.audio/PODS/POD.THICK/INSTRUMENTS",
            "/instruments",
        ]:
            if candidate and os.path.isdir(candidate):
                self.local_instruments_dir = candidate
                break

        self.host_plugins_dir = (
            plugins_dir
            or os.environ.get("APK_HOST_PLUGINS_DIR")
            or "/home/anthony/Documents/GitProjects/APK.audio/PODS/POD.THICK/PLUGINS"
        )
        self.plugins_dir = self.host_plugins_dir

        self.local_plugins_dir = None
        for candidate in [
            "/plugins",
            plugins_dir,
            self.host_plugins_dir,
            "/home/anthony/Documents/GitProjects/APK.audio/PODS/POD.THICK/PLUGINS",
        ]:
            if candidate and os.path.isdir(candidate):
                self.local_plugins_dir = candidate
                break

    def _resolve_image(self) -> str:
        """Choose best available image for instrument containers."""
        if self._chosen_image:
            return self._chosen_image
        # Check candidate images
        candidates = [self.preferred_image] + list(FALLBACK_IMAGES)
        existing = set()
        containers = self.docker.list_containers(all_containers=True)
        for c in containers:
            img = c.get("Image", "")
            if img:
                existing.add(img)

        # Fallback to preferred or first candidate
        for cand in candidates:
            if cand in existing or ":" in cand:
                self._chosen_image = cand
                return cand
        self._chosen_image = candidates[0]
        return self._chosen_image

    def _current_image_id(self, image: str) -> str:
        """The image id `image` names now; "" when Docker cannot say."""
        try:
            found = self.docker.image_id(image)
        except Exception:
            return ""
        return found if isinstance(found, str) else ""

    def _catalog(self) -> Dict[str, Tuple[str, str]]:
        """model -> (TYPE, MODEL), read off APK:INSTRUMENTS.

        THE BENCH ALREADY ANSWERS "what type is this". APK:INSTRUMENTS is a
        <TYPE>/<MODEL> tree — Generator/33210A, LCR/4263A, Load/6060B,
        Oscilloscope/54641D — so a discovery that knew the model number and
        called the type "Generic" was standing next to the answer. 181 pairs,
        read once and cached: the tree only changes when a model is added.
        """
        if self._catalog_cache is not None:
            return self._catalog_cache
        index: Dict[str, Tuple[str, str]] = {}
        root = self.local_instruments_dir or self.instruments_dir
        if root and os.path.isdir(root):
            try:
                for type_name in sorted(os.listdir(root)):
                    # `_datasets`, `_komand`, `src`, `SRC` — the tree's own
                    # furniture, never an instrument class. manifest.json says
                    # the same rule: "Keys beginning with _ are notes."
                    if type_name.startswith(("_", ".")) or type_name in ("src", "SRC"):
                        continue
                    type_path = os.path.join(root, type_name)
                    if not os.path.isdir(type_path):
                        continue
                    # `INSTRUMENT.Generator/` is the folder; `Generator` is the
                    # type. The prefix never leaves the directory name.
                    type_name = family_name(type_name)
                    for model_name in sorted(os.listdir(type_path)):
                        if model_name.startswith(("_", ".")) or model_name.lower() == "gui":
                            continue
                        if not os.path.isdir(os.path.join(type_path, model_name)):
                            continue
                        # A model holds its own <Model>.gui; a family repo's
                        # Documentation/ (its wiki and SDK) does not.
                        if not os.path.isfile(os.path.join(type_path, model_name, f"{model_name}.gui")):
                            continue
                        entry = (type_name, model_name)
                        index.setdefault(model_name.lower(), entry)
                        # A MAKE-PREFIXED FOLDER ANSWERS TO THE BARE MODEL TOO:
                        # the bench reports `8903B`, the catalogue files it as
                        # `HP_8903B`. setdefault and second, so a folder whose
                        # whole name is that model always wins the key.
                        if "_" in model_name:
                            index.setdefault(model_name.split("_", 1)[1].lower(), entry)
            except OSError:
                pass
        self._catalog_cache = index
        return index

    def resolve_identity(self, family: str, model: str, protocol: str = "") -> Tuple[str, str]:
        """Turn what discovery said into a TYPE and a model number.

        NOTHING IS GENERIC. "Generic" and "Device" are treated as ABSENT, and
        what is absent is then looked for in three places, in this order:
          1. a real model finds its TYPE in APK:INSTRUMENTS, and is spelled the
             way the catalogue spells it (so `8903B` becomes `HP_8903B` and the
             per-instrument bind mount resolves for the first time too);
          2. with no model, the PROTOCOL that found the device is the type it is
             known by — chromecast, appletv, dante, nmos, printers;
          3. nothing. The model segment is then simply missing from the name,
             and arrives on a later sweep once the device has been identified.
        Returns (family, model), either of which may be "".
        """
        fam = "" if _is_placeholder(family) else _text(family)
        if fam.lower() in {
            "all_discovered", "alldiscovered", "all-discovered",
            "connectionmap", "dante_channels", "cast_speaker",
            "cast_speaker_group", "cast_video_cast", "channels",
            "visa", "protocol",
        }:
            fam = ""
        mod = "" if _is_placeholder(model) else _text(model)
        # A host name is where the device answers, not what it is.
        if is_hostname(mod):
            mod = ""

        if mod:
            hit = self._catalog().get(mod.lower())
            if hit:
                catalog_family, catalog_model = hit
                fam = fam or catalog_family
                if mod.lower() != catalog_model.lower():
                    mod = catalog_model
        if not fam:
            fam = "" if _is_placeholder(protocol) else _text(protocol)
        return fam, mod

    def make_container_name(self, family: str, model: str, device_id: str,
                            serial: Any = "", mac: Any = "", uuid: Any = "") -> str:
        """Deterministic container name: apk-<TYPE>-<MODEL>-<id>.

        THE ID SEGMENT IS AN IDENTITY, NOT A HOST NAME. A device filed under
        its mDNS name (`appletv:Living-Room.local`) is named by its serial,
        MAC or uuid when the record has one, else by the id with the `.local`
        host taken out — the name a DHCP lease or a rename does not move.
        """
        if HOST_IN_ID_RE.search(_text(device_id)):
            raw = _text(device_id)
            device_id = (usable_serial(serial) or _text(mac).replace(":", "-") or _text(uuid)
                         or extract_uuid(raw) or (extract_mac(raw) or "").replace(":", "-")
                         # Nothing but the host to go on: its words, not its domain.
                         or re.sub(r"[._]local(?=$|[-_:.])", "", raw, flags=re.IGNORECASE))
        parts = [CONTAINER_PREFIX]
        for raw in (family, model):
            if _is_placeholder(raw) or is_hostname(raw):
                continue
            slug = sanitize_container_name(_text(raw), fallback="").lower()
            if slug and slug not in PLACEHOLDER_SEGMENTS:
                parts.append(slug)

        id_slug = sanitize_container_name(_text(device_id), fallback="").lower()
        for pfx in ("apk-inst-", "inst-", "apk-"):
            if id_slug.startswith(pfx):
                id_slug = id_slug[len(pfx):]
        for said in parts[1:]:
            if id_slug.startswith(said + "-"):
                id_slug = id_slug[len(said) + 1:]
        if id_slug and id_slug not in PLACEHOLDER_SEGMENTS:
            parts.append(id_slug)
        return "-".join(parts)

    def _rename_to_current_identity(self, inst: InstrumentRecord) -> bool:
        """Move an instrument to the name its identity now earns."""
        desired = self.make_container_name(inst.family, inst.model, inst.device_id,
                                           inst.serial, inst.mac, inst.uuid)
        previous = inst.container_name
        if desired == previous:
            return False
        inst.container_name = desired
        if previous:
            try:
                if self.docker.get_container(previous):
                    self.docker.remove_container(previous, force=True)
            except Exception as err:
                inst.last_error = f"rename from {previous}: {err}"
        # Clean up legacy apk-inst-* container if present
        legacy_name = f"apk-inst-{previous.removeprefix('apk-').removeprefix('inst-')}"
        if legacy_name != previous and legacy_name != desired:
            try:
                if self.docker.get_container(legacy_name):
                    self.docker.remove_container(legacy_name, force=True)
            except Exception:
                pass
        inst.container_id = ""
        inst.container_status = "unlaunched"
        return True

    def _absorb_presence_alias(self, presence_topic: str, canonical_id: str) -> None:
        """One instrument, one record, when the bus says two names are one device."""
        presence_topic = _text(presence_topic)
        canonical_id = _text(canonical_id)
        if not presence_topic or not canonical_id:
            return
        self.presence_aliases[presence_topic] = canonical_id
        # The id the Discovery path derives from that topic is its last segment.
        shadow_id = sanitize_container_name(presence_topic.rsplit("/", 1)[-1], fallback="")
        for pfx in ("apk-inst-", "inst-", "apk-"):
            if shadow_id.startswith(pfx):
                shadow_id = shadow_id[len(pfx):]
        if not shadow_id or shadow_id == canonical_id:
            return
        shadow = self.instruments.pop(shadow_id, None)
        if shadow is None:
            return
        if shadow.container_name:
            try:
                if self.docker.get_container(shadow.container_name):
                    self.docker.remove_container(shadow.container_name, force=True)
            except Exception:
                pass

    @staticmethod
    def _record_ip(inst: InstrumentRecord) -> Optional[str]:
        return extract_ip(inst.resource) or extract_ip(inst.device_id)

    @staticmethod
    def _contradiction(inst: InstrumentRecord, serial: Any, mac: Optional[str],
                       uuid: Optional[str], protocol: str = "") -> str:
        """Why this sighting cannot be that record ("" when nothing says so).

        Only real identities count, and only when BOTH sides have one: a
        serial of "0" or "n/a", a missing MAC or uuid, contradicts nothing.

        A SERIAL IS ITS PROTOCOL'S. Dante files the Metro16 by its MAC, PTP
        files the same box's clock by its clock identity; both are "serial",
        neither is the other's. Compared across protocols they always differ,
        which buried the Dante record as `superseded` the moment its own PTP
        clock was matched to it by MAC. MAC and uuid are hardware-wide and
        still contradict across protocols.
        """
        mine, theirs = usable_serial(inst.serial), usable_serial(serial)
        same_namespace = not protocol or not inst.protocol or protocol == inst.protocol
        if same_namespace and mine and theirs and mine != theirs:
            return f"serial {theirs} is not {mine}"
        if mac and inst.mac and mac.lower() != inst.mac.lower():
            return f"MAC {mac} is not {inst.mac}"
        if uuid and inst.uuid and uuid != inst.uuid:
            return f"uuid {uuid} is not {inst.uuid}"
        return ""

    def _is_trusted(self, dev_id: Optional[str], now: Optional[float] = None) -> bool:
        """Verified present within VERIFIED_TTL_SECS."""
        stamp = self.verified_at.get(dev_id or "")
        if stamp is None:
            return False
        return (self.clock() if now is None else now) - stamp < VERIFIED_TTL_SECS

    def on_sighting(self, seen: Optional[dict], verified: bool = True) -> Optional[InstrumentRecord]:
        """Register one device as the join (`discovered.Discovered.sighting`) sees it.

        IDENTITY FROM THE LINK, LIVENESS FROM PRESENCE. A sighting that is not
        registerable — a link with nothing beside it, or a presence document
        nothing links to — creates nothing: that is the identity-less
        container (`APK_INSTRUMENT_MODEL=` empty) this replaces. The one
        mapping from a sighting to a record, used by the PID-1 stream and by
        `Manager.py discover` alike.
        """
        if seen is None or not seen.get("registerable"):
            return None
        presence_topic, proto, dev_id = seen["presence_topic"], seen["protocol"], seen["device_id"]
        if proto.startswith("_") or is_ignored_device(dev_id, proto):
            return None
        who = seen["identity"]
        info = {
            # The name the protocol layer already filed this device under, if
            # it did (a VISA object), so the two roads land on one record.
            "id": self.presence_aliases.get(presence_topic, dev_id),
            "protocol": proto,
            "presence_topic": presence_topic,
            "make": who["make"],
            "model": who["model"],
            "class": who["class"],
            "name": who["name"],
            "serial": who["serial"],
            "resource": who["address"],
            "status": "online" if seen["online"] else "offline",
        }
        info = {k: v for k, v in info.items() if v}
        info["_verified"] = bool(verified)
        return self.on_device_discovered(info)

    def on_join_message(self, topic: str, payload: str, verified: bool = True) -> List[InstrumentRecord]:
        """STREAMING: fold one bus message into the join and register whatever
        it made (or kept) registerable. Either half may arrive first — a
        presence document before its link, or the identity before the presence
        — and the device registers on whichever message completes it."""
        found: List[InstrumentRecord] = []
        with self.lock:
            for presence_topic in self.joined.ingest(topic, payload):
                inst = self.on_sighting(self.joined.sighting(presence_topic), verified=verified)
                if inst is not None:
                    found.append(inst)
        return found

    def on_device_discovered(self, info: dict, allow_create: bool = True) -> Optional[InstrumentRecord]:
        """Handle a device discovery event from MQTT or active sweep."""
        with self.lock:
            protocol = _text(info.get("protocol"))
            raw_id = (
                info.get("id")
                or info.get("device_id")
                or info.get("device")
                or info.get("name")
                or info.get("friendly_name")
                or ""
            )
            resource = (
                info.get("resource")
                or info.get("address")
                or info.get("addresses")
                or info.get("ip")
                or ""
            )
            presence_topic = _text(info.get("presence_topic"))

            # 1. Discard meta-topics (event, status, etc.) and numeric channel numbers
            if is_ignored_device(raw_id, protocol):
                return None

            # 2. Discard loopback, Docker bridge, link-local, and host machine's own local IPs
            found_ip = (
                extract_ip(resource)
                or extract_ip(info.get("ip") or "")
                or extract_ip(info.get("addresses") or "")
                or extract_ip(raw_id)
                or extract_ip(presence_topic)
                or extract_ip(info.get("admin_url") or "")
            )
            if found_ip and is_ignored_ip(found_ip):
                return None

            found_mac = (
                extract_mac(info.get("mac") or info.get("mac_address") or "")
                or extract_mac(raw_id)
                or extract_mac(resource)
            )
            given_mac = found_mac
            # What answers ARP at that address NOW — the only MAC a bare IP
            # sighting can be checked against.
            if not found_mac and found_ip:
                found_mac = self.arp_mac(found_ip)
            found_uuid = extract_uuid(info.get("uuid") or "") or extract_uuid(raw_id) or extract_uuid(presence_topic)
            found_host = (
                extract_hostname(info.get("hostname") or info.get("host") or "", protocol)
                or extract_hostname(raw_id, protocol)
            )

            # WHAT IT IS, not what discovery had not got round to asking yet.
            family, model = self.resolve_identity(
                info.get("class") or info.get("family") or info.get("type") or "",
                info.get("model") or "",
                protocol,
            )
            make = info.get("make") or info.get("manufacturer") or ""
            serial = info.get("serial") or ""
            # DOES THIS MESSAGE PROVE THE DEVICE IS THERE NOW? Only an
            # announcing message that does not say absent, and — for callers
            # that know — was live or freshly stamped (info["_verified"]).
            absent = _text(info.get("status")).lower() in ABSENT_STATUSES
            verifying = bool(allow_create and not absent and info.get("_verified", True))
            now = self.clock()

            # 3. Protocol presence topic alias
            if presence_topic:
                if model:
                    self._absorb_presence_alias(presence_topic, sanitize_container_name(raw_id))
                elif presence_topic in self.presence_aliases:
                    raw_id = self.presence_aliases[presence_topic]

            is_gw = is_gateway_entity(family, model, resource)

            # 4. Correlate and group duplicates by hardware/network identity.
            # AN ADDRESS IS NOT AN IDENTITY. Every index is a hint: a match
            # folds only when the record still exists, no identity contradicts
            # (serial, MAC, uuid), and — for the weak keys, IP and hostname,
            # which DHCP and mDNS hand to whoever asks next — only onto a
            # record verified within the TTL. Otherwise the sighting is a
            # device of its own.
            candidates: List[Tuple[str, Optional[str]]] = []
            if presence_topic and presence_topic in self.presence_aliases:
                candidates.append(("presence", self.presence_aliases[presence_topic]))
            if found_ip and found_ip in self.by_ip and not is_gw:
                candidates.append(("ip", self.by_ip[found_ip]))
            if given_mac and given_mac in self.by_mac and not is_gw:
                candidates.append(("mac", self.by_mac[given_mac]))
            if found_uuid and found_uuid in self.by_uuid:
                candidates.append(("uuid", self.by_uuid[found_uuid]))
            if found_host and found_host in self.by_host and not is_gw:
                candidates.append(("host", self.by_host[found_host]))
            canonical_id = None
            for route, candidate in candidates:
                rec = self.instruments.get(candidate or "")
                if rec is None:
                    # A presence alias may name the id the protocol layer is
                    # about to file the device under (_absorb_presence_alias);
                    # burial clears aliases, so this one is a name, not stale.
                    if route == "presence" and candidate:
                        canonical_id = candidate
                        break
                    continue  # stale index entry: it names nothing any more
                if self._contradiction(rec, serial, found_mac, found_uuid, protocol):
                    continue
                if route in ("ip", "host") and not self._is_trusted(candidate, now):
                    continue
                canonical_id = candidate
                break

            orig_raw_id = raw_id
            if raw_id.lower().startswith("dev") and model:
                raw_id = f"{model.lower()}-{raw_id.lower()}"
            elif raw_id.lower().startswith("dev") and not model:
                for k in self.instruments:
                    if k.lower() == raw_id.lower() or k.lower().endswith(f"-{raw_id.lower()}"):
                        raw_id = k
                        break

            # Standardize unique device ID
            if not raw_id:
                if resource:
                    raw_id = sanitize_container_name(resource)
                elif serial and serial != "0":
                    raw_id = sanitize_container_name(f"{model}-{serial}")
                else:
                    raw_id = sanitize_container_name(f"{family}-{model}")

            device_id = sanitize_container_name(raw_id)
            for pfx in ("apk-inst-", "inst-", "apk-"):
                if device_id.startswith(pfx):
                    device_id = device_id[len(pfx):]

            if not canonical_id and device_id in self.instruments:
                canonical_id = device_id

            target_id = canonical_id or device_id

            # SAME NAME, DIFFERENT DEVICE — or the same device somewhere else.
            # Either way the running container is aimed at the wrong thing
            # (its resource is baked into its env), so the old record goes and
            # a fresh one is made from this sighting. An unverified message
            # (a retained replay) may not overrule a trusted record.
            existing = self.instruments.get(target_id)
            if existing is not None:
                why = self._contradiction(existing, serial, found_mac, found_uuid, protocol)
                old_ip = self._record_ip(existing)
                if not why and found_ip and old_ip and found_ip != old_ip:
                    why = f"moved {old_ip} -> {found_ip}"
                if why:
                    if not allow_create or (self._is_trusted(target_id, now) and not verifying):
                        return None
                    self._bury_locked(target_id, f"superseded: {why}")

            # Topics keep their fixed depth — see TOPIC_FAMILY_FALLBACK.
            topic_family = family or TOPIC_FAMILY_FALLBACK
            topic_model = model or TOPIC_MODEL_FALLBACK
            raw_dev = info.get("raw_dev") or (orig_raw_id if orig_raw_id.lower().startswith("dev") else target_id)
            write_topic = info.get("write_topic") or (
                bus_client.visa_device_topic(topic_family, topic_model, raw_dev, "Write")
            )
            read_topic = info.get("read_topic") or (
                bus_client.visa_device_topic(topic_family, topic_model, raw_dev, "Read")
            )

            inst = self.instruments.get(target_id)
            if inst is None and not allow_create:
                return None
            # A SIGHTING THAT SAYS "NOT HERE" MINTS NOTHING. Measured
            # 2026-10-25: the VISA hunter re-publishes its /dev/ttyS0 object
            # (`connected: 0`, `reachable: 0` — nothing on the port) on every
            # sweep; each one made a fresh record that could never launch, the
            # patrol buried it three strikes later ("bus says offline for 3
            # probes — removing apk-serial_port-ttys0-devttys0", a container
            # that never existed), and the next sweep made it again: 148 of
            # 3000 log lines. An absent status still updates — and so buries —
            # a record that exists; it never makes one.
            if inst is None and absent:
                return None

            if inst is None:
                c_name = self.make_container_name(family, model, target_id, serial,
                                                  found_mac if given_mac or verifying else "", found_uuid or "")
                inst = InstrumentRecord(
                    device_id=target_id,
                    family=family,
                    model=model,
                    make=make,
                    resource=resource,
                    serial=serial,
                    protocol=protocol,
                    status=info.get("status", "discovered"),
                    write_topic=write_topic,
                    read_topic=read_topic,
                    container_name=c_name,
                )
                self.instruments[target_id] = inst
                self.tracked_since[target_id] = now
                canonical_id = target_id
            else:
                inst.last_seen = now_iso()
                if resource and not inst.resource:
                    inst.resource = resource
                if make and not inst.make:
                    inst.make = make
                if serial and not inst.serial:
                    inst.serial = serial
                if protocol and (not inst.protocol or inst.protocol == "dnssd"):
                    inst.protocol = protocol
                if info.get("status"):
                    inst.status = info["status"]
                # IDENTITY ONLY EVER IMPROVES — and "different" is not
                # "better". Two announcers spell one box differently (the Cast
                # plugin says `chromecast`/"Chromecast Audio", DNS-SD says
                # `dnssd`/"Google Cast Group"), and taking whichever spoke last
                # renamed the container on every message: destroy + create,
                # several times a second, so the device never stayed up long
                # enough to be trusted. A name is replaced only when it was
                # generic; once specific, it stays.
                if identity_improves(inst.family, family):
                    inst.family = family
                if identity_improves(inst.model, model):
                    inst.model = model
                self._rename_to_current_identity(inst)

            # STORE WHAT WAS FOUND — as a hint to try next time. The MAC is
            # kept only from a verifying sighting, so a later ARP match at
            # this IP re-proves THIS device rather than whatever answered.
            if found_uuid and not inst.uuid:
                inst.uuid = found_uuid
            if found_mac and not inst.mac and (given_mac or verifying):
                inst.mac = found_mac
            if verifying:
                self.verified_at[target_id] = now

            # Register/update correlation indices for canonical_id
            if found_ip and not is_gw:
                self.by_ip[found_ip] = canonical_id
            if given_mac and not is_gw:
                self.by_mac[given_mac] = canonical_id
            if found_uuid:
                self.by_uuid[found_uuid] = canonical_id
            if found_host and not is_gw:
                self.by_host[found_host] = canonical_id
            if presence_topic:
                self.presence_aliases[presence_topic] = canonical_id

            # Map topics for incoming command correlations
            self.devices_by_topic[write_topic] = target_id
            prefix = write_topic.rsplit("/Write", 1)[0]
            self.devices_by_topic[prefix] = target_id

            # A device the protocol layer has just called offline gets no
            # container — the patrol would only have to take it away again.
            # And none for one that is not verified present right now.
            #
            # AND NONE FOR A DEVICE WITHOUT A MODEL. The record is inventory
            # (a NMOS node known by its service name alone is still a node);
            # a container is a driver for a model, and one launched without
            # it carries APK_INSTRUMENT_MODEL= empty and an api_spec of
            # `/api/instrument/nmos//.api.json` that resolves to nothing. It
            # launches on the sighting that names the model.
            if (self.auto_launch and inst.container_status != "running"
                    and _text(inst.model)
                    and inst.status.lower() not in ABSENT_STATUSES
                    and self._is_trusted(target_id, now)):
                self._launch_container_locked(inst)

            return inst

    def _find_specific_instrument_dir(self, family: str, model: str) -> Optional[str]:
        """Locate specific instrument directory in APK:INSTRUMENTS (e.g. DMM/34401A)."""
        search_root = self.local_instruments_dir or self.instruments_dir
        if not search_root or not os.path.isdir(search_root):
            return None
        fam_norm = family.strip().lower()
        mod_norm = model.strip().lower()
        try:
            for fam_name in os.listdir(search_root):
                if family_name(fam_name).lower() == fam_norm:
                    fam_path = os.path.join(search_root, fam_name)
                    if os.path.isdir(fam_path):
                        for mod_name in os.listdir(fam_path):
                            if mod_name.lower() == mod_norm:
                                mod_path = os.path.join(fam_path, mod_name)
                                if os.path.isdir(mod_path):
                                    return os.path.join(self.host_instruments_dir, fam_name, mod_name)
                        return os.path.join(self.host_instruments_dir, fam_name)
        except OSError:
            pass
        return None

    def _build_mounts(self, inst: InstrumentRecord) -> List[Dict[str, Any]]:
        """Build bind mount specifications for discovered instrument container."""
        mounts: List[Dict[str, Any]] = []

        # 1. Main INSTRUMENTS directory (/instruments and repository relative path)
        inst_dir = self.host_instruments_dir or self.instruments_dir
        if inst_dir:
            mounts.append({
                "Type": "bind",
                "Source": inst_dir,
                "Target": "/instruments",
                "ReadOnly": False,
            })
            mounts.append({
                "Type": "bind",
                "Source": inst_dir,
                "Target": "/APK:PODS/POD:APK_THICK/APK:INSTRUMENTS",
                "ReadOnly": False,
            })

        # 2. Main plugin directory (/plugins and repository relative path)
        plug_dir = self.host_plugins_dir or self.plugins_dir
        if plug_dir:
            mounts.append({
                "Type": "bind",
                "Source": plug_dir,
                "Target": "/plugins",
                "ReadOnly": False,
            })
            mounts.append({
                "Type": "bind",
                "Source": plug_dir,
                "Target": "/APK:PODS/POD:APK_THICK/APK:plugin",
                "ReadOnly": False,
            })

        # 3. Specific instrument directory (e.g. DMM/34401A holding GUI, cad, _komand)
        spec_dir = self._find_specific_instrument_dir(inst.family, inst.model)
        if spec_dir:
            mounts.append({
                "Type": "bind",
                "Source": spec_dir,
                "Target": "/instrument",
                "ReadOnly": False,
            })

        return mounts

    def _launch_container_locked(self, inst: InstrumentRecord) -> bool:
        """Launch or adopt container for this instrument record."""
        c_name = inst.container_name or self.make_container_name(
            inst.family, inst.model, inst.device_id, inst.serial, inst.mac, inst.uuid)
        inst.container_name = c_name

        image = self._resolve_image()
        mounts = self._build_mounts(inst)
        spec_dir = self._find_specific_instrument_dir(inst.family, inst.model)

        # Check existing container
        existing = self.docker.get_container(c_name)
        if existing:
            # Check whether existing container already has /instruments mounted
            existing_mounts = [
                m.get("Destination") or m.get("Target")
                for m in existing.get("Mounts", [])
                if isinstance(m, dict)
            ]
            has_mounts = "/instruments" in existing_mounts or "/plugins" in existing_mounts
            # One made before compose labels were blanked is remade, once —
            # adopting it would keep it in a compose project it is not part of.
            if carries_compose_labels((existing.get("Config") or {}).get("Labels")):
                has_mounts = False
            # One on an image the tag has moved off (a rebuild since) is
            # remade too — adopting it would run the superseded image forever.
            if image_superseded(existing.get("Image"), self._current_image_id(image)):
                has_mounts = False
            state = existing.get("State", {})
            is_running = state.get("Running", False) if isinstance(state, dict) else (state == "running")

            if has_mounts:
                if is_running:
                    inst.container_id = existing.get("Id", "")[:12]
                    inst.container_status = "running"
                    inst.mounts = [f"{m['Source']} -> {m['Target']}" for m in mounts]
                    return True
                # Stopped container with proper mounts, try starting
                inst.container_id = existing.get("Id", "")[:12]
                if self.docker.start_container(c_name):
                    inst.container_status = "running"
                    inst.mounts = [f"{m['Source']} -> {m['Target']}" for m in mounts]
                    return True
            else:
                # Existing container is missing the mounts; remove it so fresh container gets mounts
                self.docker.remove_container(c_name, force=True)

        found_ip = extract_ip(inst.resource) or extract_ip(inst.device_id) or ""
        # Environment configuration
        env = {
            "APK_POD": POD_NAME,
            "APK_ROLE": "instrument",
            "APK_INSTRUMENT_ID": inst.device_id,
            # The BUS identity, derived by the D2 contract rather than by the
            # container name. The worker used to publish its presence under
            # APK_INSTRUMENT_ID (`{model}-{serial}`), which is the container's
            # name and not the instrument's id — so the same box appeared once
            # under that spelling and again under `visa:{serial}` where the VISA
            # hunter had already filed it.
            "APK_INSTRUMENT_DEVICE_ID": device_id_for(
                inst.protocol or "visa",
                inst.serial,
                inst.resource or found_ip,
                inst.make,
                inst.model,
            ),
            "APK_INSTRUMENT_SERIAL": inst.serial,
            "APK_INSTRUMENT_FAMILY": inst.family,
            "APK_INSTRUMENT_MODEL": inst.model,
            "APK_INSTRUMENT_MAKE": inst.make,
            "APK_INSTRUMENT_RESOURCE": inst.resource or found_ip,
            "APK_INSTRUMENT_WRITE_TOPIC": inst.write_topic,
            "APK_INSTRUMENT_READ_TOPIC": inst.read_topic,
            "APK_INSTRUMENTS_DIR": "/instruments",
            "APK_PLUGINS_DIR": "/plugins",
            "MQTT_HOST": self.broker_host,
            "MQTT_PORT": str(self.broker_port),
        }
        if spec_dir:
            env["APK_INSTRUMENT_DIR"] = "/instrument"
            if os.path.isdir(os.path.join(spec_dir, "GUI")):
                env["APK_INSTRUMENT_GUI_DIR"] = "/instrument/GUI"
            if os.path.isdir(os.path.join(spec_dir, "cad")):
                env["APK_INSTRUMENT_CAD_DIR"] = "/instrument/cad"
            if os.path.isdir(os.path.join(spec_dir, "_komand")):
                env["APK_INSTRUMENT_KOMAND_DIR"] = "/instrument/_komand"

        labels = {
            "apk.audio.pod": POD_NAME,
            "apk.audio.role": "instrument",
            "apk.audio.family": inst.family,
            "apk.audio.model": inst.model,
            # CARRIED SO A RESTART CAN RE-DERIVE THE TYPE. reconcile() rebuilds
            # records from labels alone; without this the protocol — the type of
            # last resort for everything that will never answer *IDN? — is lost
            # the moment the manager restarts, and the name would decay back.
            "apk.audio.protocol": inst.protocol,
            "apk.audio.resource": inst.resource or found_ip,
            "apk.audio.ip": found_ip,
            "apk.audio.device_id": inst.device_id,
            "apk.audio.managed_by": "BareMetal-Manager",
            "apk.audio.instruments_mounted": "true",
            "apk.audio.plugins_mounted": "true",
            "apk.audio.api_url": f"/api/instrument/api?model={urllib.parse.quote(inst.model)}&family={urllib.parse.quote(inst.family)}",
            "apk.audio.api_spec": f"/api/instrument/{inst.family}/{inst.model}/{inst.model}.api.json",
            "apk.audio.socket_ws": f"/ws/instrument/{inst.family}/{inst.model}",
        }
        # Not compose's: overwrite what the image would copy in. Our own keys
        # win any clash, and none of ours starts with the compose prefix.
        try:
            image_labels = self.docker.image_labels(image)
        except Exception:
            image_labels = {}
        labels = {**compose_labels_blanked(image_labels if isinstance(image_labels, dict) else {}), **labels}

        # The worker command executed inside container
        # POSIX sh, not python: the plugin image carries no interpreter. The
        # sleep runs in the background and is `wait`ed on so the TERM trap
        # fires at once — a foreground sleep as PID 1 would sit out `docker
        # stop`'s whole grace period.
        worker_cmd = [
            "sh", "-c",
            'echo "[INSTRUMENT-CONTAINER] Started for ${APK_INSTRUMENT_ID:-dev} '
            'on ${APK_INSTRUMENT_RESOURCE} (dir: ${APK_INSTRUMENT_DIR:-all})"; '
            "trap 'exit 0' TERM INT; "
            "while :; do sleep 10 & wait $!; done",
        ]

        cid = self.docker.create_container(
            name=c_name,
            image=image,
            env=env,
            labels=labels,
            network_mode="host",
            command=worker_cmd,
            mounts=mounts,
        )

        if not cid:
            inst.container_status = "error"
            inst.last_error = f"Failed to create docker container {c_name}"
            return False

        inst.container_id = cid[:12]
        started = self.docker.start_container(cid)
        if started:
            inst.container_status = "running"
            inst.mounts = [f"{m['Source']} -> {m['Target']}" for m in mounts]
            inst.last_error = ""
            return True
        else:
            inst.container_status = "error"
            inst.last_error = f"Failed to start container {c_name}"
            return False

    def reconcile(self) -> None:
        """Reconcile tracked instruments with actual Docker container states."""
        with self.lock:
            live_containers = self.docker.list_containers(all_containers=True, label_filter="apk.audio.role=instrument")
            by_name = {}
            image_of: Dict[str, str] = {}
            for c in live_containers:
                names = [n.lstrip("/") for n in c.get("Names", [])]
                state = c.get("State", "")
                if isinstance(state, dict):
                    status = "running" if state.get("Running") else "stopped"
                else:
                    status = "running" if state.lower() == "running" else "stopped"
                cid = c.get("Id", "")[:12]
                c_name = names[0] if names else ""
                for n in names:
                    by_name[n] = (cid, status)
                    image_of[n] = c.get("ImageID") or ""

                labels = c.get("Labels") or {}
                dev_id = labels.get("apk.audio.device_id") or ""
                protocol = labels.get("apk.audio.protocol", "")
                clean_name = c_name.removeprefix("apk-").removeprefix("inst-")
                if is_ignored_device(dev_id, protocol) or is_ignored_device(clean_name, protocol) or is_ignored_device(c_name, protocol):
                    try:
                        self.docker.remove_container(c_name, force=True)
                    except Exception:
                        pass
                    continue
                res = labels.get("apk.audio.resource") or labels.get("apk.audio.ip") or ""
                lbl_family = labels.get("apk.audio.family", "")
                lbl_model = labels.get("apk.audio.model", "")
                is_gw = is_gateway_entity(lbl_family, lbl_model, res)
                c_ip = extract_ip(res) or extract_ip(dev_id) or extract_ip(clean_name)
                if c_ip and is_ignored_ip(c_ip):
                    try:
                        self.docker.remove_container(c_name, force=True)
                    except Exception:
                        pass
                    continue
                # ANOTHER RECORD CLAIMING THIS IP IS NOT A REASON TO DELETE: DHCP
                # hands addresses on, so it may be a different device entirely.
                # The container is adopted as what its labels say it is, and
                # like every adopted container it is STALE until verified — the
                # patrol buries it once VERIFIED_TTL_SECS pass without proof.
                # THE SAME BOX UNDER ANOTHER PROTOCOL'S SPELLING, adopted from
                # a container with no address on it: by host, as discovery
                # groups it. Without this a restart re-adopted every duplicate.
                c_host = None if is_gw else extract_hostname(dev_id, protocol)
                if c_host and c_host in self.by_host:
                    existing_rec = self.instruments.get(self.by_host[c_host])
                    if existing_rec and existing_rec.container_name and existing_rec.container_name != c_name:
                        try:
                            self.docker.remove_container(c_name, force=True)
                        except Exception:
                            pass
                        continue
                if dev_id.lower().startswith("dev") and lbl_model:
                    dev_id = f"{lbl_model.lower()}-{dev_id.lower()}"
                if dev_id and dev_id not in self.instruments:
                    # THE DEFAULTS HERE USED TO BE THE PLACEHOLDERS THEMSELVES,
                    # so every adopted container re-acquired the name the rest
                    # of this file exists to prevent. Resolve instead, from the
                    # same three sources a fresh discovery uses.
                    protocol = labels.get("apk.audio.protocol", "")
                    family, model = self.resolve_identity(
                        lbl_family,
                        lbl_model,
                        protocol,
                    )
                    rec = InstrumentRecord(
                        device_id=dev_id,
                        family=family,
                        model=model,
                        make="",
                        resource=res,
                        protocol=protocol,
                        container_name=c_name,
                        container_id=cid,
                        container_status=status,
                    )
                    rec.mounts = [f"{m['Source']} -> {m['Target']}" for m in self._build_mounts(rec)]
                    self.instruments[dev_id] = rec
                    self.tracked_since[dev_id] = self.clock()
                    # An unverified adoption never takes an address from a
                    # record that still exists.
                    if not is_gw and c_ip and self.by_ip.get(c_ip) not in self.instruments:
                        self.by_ip[c_ip] = dev_id
                    if c_host:
                        self.by_host[c_host] = dev_id
                    self._rename_to_current_identity(rec)

            for inst in self.instruments.values():
                if inst.container_name in by_name:
                    inst.container_id, inst.container_status = by_name[inst.container_name]
                elif inst.container_status == "running":
                    inst.container_status = "stopped"

            # A REBUILD MOVES THE TAG, NOT OUR CONTAINERS. up-stack recreates
            # compose services only; every container this launcher made kept
            # the superseded image (measured 2026-10-30: apk-media-player-*
            # still on 4040f3715582 after up-stack DISCOVERY.Engine). Each
            # running one is remade on the image its tag names now — once,
            # since the remade one carries the current id. Only a VERIFIED
            # record is remade: one adopted from labels alone lacks the serial
            # and make the env is built from, and is remade after its sighting.
            if self.auto_launch:
                current = self._current_image_id(self._resolve_image())
                for dev_id, inst in list(self.instruments.items()):
                    if (inst.container_status == "running"
                            and self._is_trusted(dev_id)
                            and image_superseded(image_of.get(inst.container_name), current)):
                        logger.info("Remaking %s: image superseded by %s",
                                    inst.container_name, current[:19])
                        self._launch_container_locked(inst)

    def patrol_liveness(self) -> List[str]:
        """One pass: re-verify every instrument, bury the ones that are not there.

        A record lives only while its device is verified present as ITSELF:
          * STALE — not verified within VERIFIED_TTL_SECS (adopted records
            start stale; see VERIFIED_TTL_SECS) — is buried at once;
          * unreachable, a different (or no) MAC answering ARP at its IP, or
            the bus calling it offline/unreachable/wiped, is a strike, and
            LIVENESS_STRIKES in a row bury it;
          * reachable with its own MAC at its IP re-verifies it.
        Probes run OUTSIDE the lock (a dead host costs seconds of timeout) and
        once per IP — every instrument behind one GPIB gateway shares its
        gateway's address. No IP (USB, serial) skips the network checks only.
        Returns the buried ids.
        """
        with self.lock:
            snapshot = {dev_id: (inst, self._record_ip(inst), inst.mac)
                        for dev_id, inst in self.instruments.items()}
        verdicts = {ip: self.reachable(ip)
                    for ip in {ip for _, ip, _ in snapshot.values() if ip}}
        # Read ARP AFTER the knock: the knock is what fills the neighbour table.
        at_ip = {ip: self.arp_mac(ip)
                 for ip in {ip for _, ip, mac in snapshot.values() if ip and mac}}

        buried: List[str] = []
        with self.lock:
            now = self.clock()
            for dev_id, (inst, ip, mac) in snapshot.items():
                if self.instruments.get(dev_id) is not inst:
                    continue  # buried or superseded while we probed
                strike = ""
                if ip and not verdicts[ip]:
                    strike = f"{ip} unreachable"
                elif ip and mac:
                    seen = at_ip.get(ip)
                    if seen is None:
                        strike = f"{ip} has no complete ARP entry"
                    elif seen != mac.lower():
                        strike = f"{ip} answers as {seen}, not {mac}"
                    else:
                        self.verified_at[dev_id] = now  # its own MAC, at its IP
                if not strike and inst.status.lower() in ABSENT_STATUSES:
                    strike = f"bus says {inst.status}"
                # Nothing against it, and a LIVE hunter's join says online:
                # that is the device verified now (see HUNTER_FRESH_SECS).
                if not strike and self._vouched_by_live_hunter(dev_id, now):
                    self.verified_at[dev_id] = now

                anchor = self.verified_at.get(dev_id)
                if anchor is None:
                    anchor = self.tracked_since.get(dev_id, self.started_at)
                if now - anchor >= VERIFIED_TTL_SECS:
                    what = "last verified" if dev_id in self.verified_at else "never verified"
                    self._bury_locked(dev_id, f"stale: {what} {now - anchor:.0f}s ago"
                                      + (f"; {strike}" if strike else ""))
                    buried.append(dev_id)
                    continue

                if not strike:
                    self.liveness_misses.pop(dev_id, None)
                    continue
                misses = self.liveness_misses.get(dev_id, 0) + 1
                self.liveness_misses[dev_id] = misses
                if misses >= LIVENESS_STRIKES:
                    self._bury_locked(dev_id, f"{strike} for {misses} probes")
                    buried.append(dev_id)
        return buried

    def on_hunter_message(self, topic: str, retained: bool) -> None:
        """Stamp a hunter alive on its LIVE telemetry tick; anything else is ignored."""
        if retained or not topic.startswith(PROTOCOLS_ROOT) or not topic.endswith("/" + HUNTER_TELEMETRY_LEAF):
            return
        proto = topic[len(PROTOCOLS_ROOT):-len("/" + HUNTER_TELEMETRY_LEAF)]
        if proto and "/" not in proto:
            with self.lock:
                self.hunter_beat[proto] = self.clock()

    def hunter_alive(self, proto: str, now: Optional[float] = None) -> bool:
        """Its telemetry arrived live within HUNTER_FRESH_SECS."""
        beat = self.hunter_beat.get(proto)
        if beat is None:
            return False
        return (self.clock() if now is None else now) - beat < HUNTER_FRESH_SECS

    def _vouched_by_live_hunter(self, dev_id: str, now: float) -> bool:
        """The join holds one of this record's presence documents as online,
        and a hunter that linked that document is alive right now.

        The hunter is the `{proto}` of the `System/Protocols/{proto}/Device/…`
        prefix that wrote the link — the plugin that would have written
        `lastOffline` had the device gone — not the Discovery topic's protocol
        word, which is the device's and not necessarily its hunter's.
        """
        for topic, owner in self.presence_aliases.items():
            if owner != dev_id or self.joined.presence.get(topic) is not True:
                continue
            for prefix, target in self.joined.links.items():
                if target != topic:
                    continue
                proto = prefix[len(PROTOCOLS_ROOT):].split("/", 1)[0]
                if self.hunter_alive(proto, now):
                    return True
        return False

    def _bury_locked(self, dev_id: str, reason: str) -> None:
        """Remove the container and forget the instrument entirely.

        Forgetting is the point: a record left behind is adopted, relaunched
        and shown green again. If it comes back, discovery announces it anew.
        """
        inst = self.instruments.pop(dev_id, None)
        self.liveness_misses.pop(dev_id, None)
        self.verified_at.pop(dev_id, None)
        self.tracked_since.pop(dev_id, None)
        if inst is None:
            return
        # ONLY A CONTAINER THAT EXISTS IS REMOVED. A record that never
        # launched (no model yet, never trusted) has a NAME and no container;
        # "removing" it was a DELETE answered 404 and a log line that lied.
        # Docker is asked, not the record: an adopted record's state is a guess.
        launched = False
        if inst.container_name:
            try:
                launched = bool(self.docker.get_container(inst.container_name))
            except Exception:
                launched = True  # cannot tell: try the removal, it is idempotent
        if not launched:
            logger.info("instrument %s forgotten (%s) — no container to remove", dev_id, reason)
        else:
            logger.warning("instrument %s is DEAD (%s) — removing %s", dev_id, reason, inst.container_name)
            print(f"💀 [INSTRUMENTS] {dev_id} DEAD ({reason}) — removing {inst.container_name}", flush=True)
        if launched:
            try:
                self.docker.remove_container(inst.container_name, force=True)
            except Exception:
                pass
        for index in (self.by_ip, self.by_mac, self.by_host, self.by_uuid,
                      self.presence_aliases, self.devices_by_topic):
            for key in [k for k, v in index.items() if v == dev_id]:
                del index[key]

    def start_liveness_patrol(self, interval: float = LIVENESS_INTERVAL_SECS) -> None:
        """Run patrol_liveness() on a daemon thread, once."""
        if self._patrol_thread and self._patrol_thread.is_alive():
            return

        def loop() -> None:
            while True:
                try:
                    self.patrol_liveness()
                except Exception:
                    logger.exception("liveness patrol pass failed")
                time.sleep(interval)

        self._patrol_thread = threading.Thread(target=loop, name="instrument-liveness", daemon=True)
        self._patrol_thread.start()

    def stop_instrument(self, device_id: str) -> bool:
        """Stop container for specified instrument."""
        with self.lock:
            inst = self.instruments.get(device_id)
            if not inst:
                return False
            success = self.docker.stop_container(inst.container_name)
            if success:
                inst.container_status = "stopped"
            return success

    def start_instrument(self, device_id: str) -> bool:
        """Start container for specified instrument."""
        with self.lock:
            inst = self.instruments.get(device_id)
            if not inst:
                return False
            return self._launch_container_locked(inst)

    def stop_all(self) -> None:
        """Stop all managed instrument containers."""
        with self.lock:
            for inst in self.instruments.values():
                if inst.container_status == "running":
                    try:
                        self.docker.stop_container(inst.container_name, timeout_seconds=2)
                        inst.container_status = "stopped"
                    except Exception:
                        pass

    def report(self) -> dict:
        """Produce structured instrument status dictionary."""
        with self.lock:
            self.reconcile()
            records = [inst.as_dict() for inst in self.instruments.values()]
            running = sum(1 for r in records if r["container_status"] == "running")
            return {
                "count": len(records),
                "running": running,
                "dockerConnected": self.docker.ping(),
                "defaultImage": self._resolve_image(),
                "instrumentsDirectory": self.instruments_dir,
                "pluginsDirectory": self.plugins_dir,
                "instruments": records,
            }


# Singleton manager instance
_POD_MANAGER: Optional[InstrumentPodManager] = None


def get_pod_manager(
    broker_host: str = "127.0.0.1",
    broker_port: int = 1883,
    auto_launch: bool = True,
) -> InstrumentPodManager:
    global _POD_MANAGER
    if _POD_MANAGER is None:
        _POD_MANAGER = InstrumentPodManager(
            broker_host=broker_host,
            broker_port=broker_port,
            auto_launch=auto_launch,
        )
        _POD_MANAGER.start_liveness_patrol()
    return _POD_MANAGER
