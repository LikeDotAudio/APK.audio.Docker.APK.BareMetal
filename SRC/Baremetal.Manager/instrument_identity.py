# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""What a sighting says a device IS: names, addresses, serials, ids.

Split out of instrument_launcher.py (ROAD-3756) and re-exported from it, so
`instrument_launcher.<name>` still answers for every name here. Pure rules —
no Docker, no bus, no clock.
"""
from __future__ import annotations

import pathlib
import re
import subprocess
import sys
from datetime import datetime, timezone
from typing import Any, Dict, Optional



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
