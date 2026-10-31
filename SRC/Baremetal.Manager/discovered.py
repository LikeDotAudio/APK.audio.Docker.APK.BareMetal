# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""A discovered device, read from the TWO documents that now describe it.

Owns: the join between a hunter's identity and its presence. Since
PLAN-3318.01 the retained `APK.audio/Discovery/{protocol}/{deviceId}` holds
exactly `lastOnline`, `lastOffline` and `lastDiscovered` — no make, no model,
no address. Identity lives on the hunter's own
`APK.audio/System/Protocols/{proto}/Device/…` topics, tied back by one link the
plugin runner writes: `{device prefix}/presence_topic` = the Discovery topic.

    System/Protocols/dante/Device/Metro16-DANTE2AVB/manufacturer   PreSonus
    System/Protocols/dante/Device/Metro16-DANTE2AVB/presence_topic APK.audio/Discovery/dante/dante:00:0a:…
    Discovery/dante/dante:00:0a:…    {"lastOnline":…,"lastOffline":…,"lastDiscovered":…}

Must not: name a device, a make or a model. The field names below are the
wire's, not a device list. Twin of
`PROTOCOL.discovery.NMOS/SRC/bridge/src/discovered.rs` and
`PLUGIN.NETBOX/SRC/apkaudio-netbox/src/discovered.rs`; when they change, this
changes with them.

Non-obvious constraints:

  · TWO SHAPES OF IDENTITY. Most hunters write one scalar LEAF per field under
    the device prefix. VISA writes ONE JSON DOCUMENT at the prefix with
    `presence_topic` as a key inside it. Both are read.

  · IDENTITY IS KNOWN, OR THE DEVICE IS NOT REGISTERABLE. A link with nothing
    beside it says a device exists and nothing about what it is. A make, a
    model, a class or a name — and a presence document — or "not yet".

  · ONLINE IS THE PRESENCE RULE, NOT A TIMER. `lastOnline` later than
    `lastOffline`; the document is written only on a transition, so it is
    never aged here. Twin of `apkaudio_contracts.discovery_presence.is_active`,
    restated because that package is not on this process's path.
"""
from __future__ import annotations

import json
from datetime import datetime
from typing import Dict, List, Optional

import bus_client

# From apkaudio_contracts, through bus_client (the node's one copy).
DISCOVERY_ROOT = bus_client.DISCOVERY_ROOT + "/"
PROTOCOLS_ROOT = bus_client.PROTOCOL_ROOT + "/"
LINK_LEAF = "presence_topic"

# Which wire leaves say which field, most specific first; the first one present wins.
FIELDS = (
    ("make", ("make", "manufacturer", "vendor")),
    ("model", ("model",)),
    ("class", ("deviceClass", "device_class", "device_type", "host_type")),
    ("name", ("name", "device", "service")),
    ("serial", ("serial",)),
    ("address", ("address", "addresses", "resource", "hostname", "host")),
    ("notes", ("notes",)),
)
IDENTITY_LEAVES = frozenset(leaf for _, leaves in FIELDS for leaf in leaves)
# Serial and address locate a thing without describing it.
DESCRIBING = ("make", "model", "class", "name")


def scalar(raw) -> str:
    """A leaf value as text; a JSON string unwrapped; `-`, `?`, `null` are not said."""
    if not isinstance(raw, str):
        raw = json.dumps(raw)
    text = raw.strip()
    try:
        value = json.loads(text)
        if isinstance(value, str):
            text = value
    except ValueError:
        pass
    text = text.strip()
    return "" if text in ("-", "?", "null") else text


def _instant(stamp) -> Optional[datetime]:
    if not isinstance(stamp, str):
        return None
    try:
        return datetime.fromisoformat(stamp.strip().replace("Z", "+00:00"))
    except ValueError:
        return None


def presence_online(payload: str) -> Optional[bool]:
    """True/False for a presence document, None for anything that is not one."""
    try:
        doc = json.loads(payload)
    except ValueError:
        return None
    if not isinstance(doc, dict) or "lastOnline" not in doc or "lastOffline" not in doc:
        return None
    online, offline = _instant(doc.get("lastOnline")), _instant(doc.get("lastOffline"))
    if online is None:
        return False
    return offline is None or online > offline


def split_presence(topic: str):
    """`APK.audio/Discovery/{protocol}/{deviceId}` → (protocol, deviceId), else None."""
    if not topic.startswith(DISCOVERY_ROOT):
        return None
    parts = topic[len(DISCOVERY_ROOT):].split("/")
    if len(parts) != 2 or not parts[0] or not parts[1]:
        return None
    return parts[0], parts[1]


def device_prefix_ok(path: str) -> bool:
    """`System/Protocols/{proto}/Device/{at least one more}` — never `{proto}/config`."""
    if not path.startswith(PROTOCOLS_ROOT):
        return False
    parts = path[len(PROTOCOLS_ROOT):].split("/", 2)
    return len(parts) == 3 and bool(parts[0]) and parts[1] == "Device" and bool(parts[2])


class Discovered:
    """The join's whole state: links, identity fields per prefix, presence per topic."""

    def __init__(self) -> None:
        self.links: Dict[str, str] = {}               # prefix → presence topic
        self.fields: Dict[str, Dict[str, str]] = {}   # prefix → leaf → value
        self.presence: Dict[str, bool] = {}           # presence topic → online

    def ingest(self, topic: str, payload: str) -> List[str]:
        """Fold one message in. Anything the join does not read is ignored.

        Returns the presence topics whose `sighting` this message may have
        changed — the link before and after, or the presence topic itself — so
        a STREAMING reader (the PID-1 launcher) re-reads just those instead of
        the whole join on every message. A batch reader ignores it.
        """
        if topic.startswith(DISCOVERY_ROOT):
            if split_presence(topic) is None:
                return []
            online = presence_online(payload) if payload else None
            if online is None:
                self.presence.pop(topic, None)
            else:
                self.presence[topic] = online
            return [topic]
        if not device_prefix_ok(topic):
            return []
        # SHAPE TWO: one JSON document at the prefix, the link inside it.
        if payload.lstrip().startswith("{"):
            try:
                doc = json.loads(payload)
            except ValueError:
                doc = None
            if isinstance(doc, dict):
                link = scalar(doc.get(LINK_LEAF) or "")
                if link or topic in self.links:
                    before = self.links.get(topic, "")
                    self.fields[topic] = {k: scalar(v) for k, v in doc.items()
                                          if k in IDENTITY_LEAVES and scalar(v)}
                    self._relink(topic, link)
                    return self._touched(before, topic)
        touched: List[str] = []
        prefix, _, leaf = topic.rpartition("/")
        # An empty payload at a known document's topic retracts the document.
        if not payload and topic in self.links:
            before = self.links.get(topic, "")
            self.fields.pop(topic, None)
            self._relink(topic, "")
            touched = self._touched(before, topic)
        if not device_prefix_ok(prefix):
            return touched
        value = scalar(payload) if payload else ""
        before = self.links.get(prefix, "")
        if leaf == LINK_LEAF:
            self._relink(prefix, value)
        elif leaf in IDENTITY_LEAVES:
            held = self.fields.setdefault(prefix, {})
            if value:
                held[leaf] = value
            else:
                held.pop(leaf, None)
            if not held:
                self.fields.pop(prefix, None)
        else:
            return touched
        return touched + [t for t in self._touched(before, prefix) if t not in touched]

    def _touched(self, before: str, prefix: str) -> List[str]:
        after = self.links.get(prefix, "")
        return [t for t in dict.fromkeys((before, after)) if t]

    def _relink(self, prefix: str, link: str) -> None:
        if link:
            self.links[prefix] = link
        else:
            self.links.pop(prefix, None)

    def presence_topics(self) -> List[str]:
        """Every presence topic either document has named, sorted."""
        return sorted(set(self.presence) | set(self.links.values()))

    def sighting(self, presence_topic: str) -> Optional[dict]:
        """The device at a presence topic, as both documents currently say."""
        split = split_presence(presence_topic)
        if split is None:
            return None
        prefixes = sorted(p for p, target in self.links.items() if target == presence_topic)
        identity = {field: "" for field, _ in FIELDS}
        for prefix in prefixes:
            held = self.fields.get(prefix, {})
            for field, leaves in FIELDS:
                if not identity[field]:
                    identity[field] = next((held[k] for k in leaves if held.get(k)), "")
        online = self.presence.get(presence_topic)
        known = any(identity[field] for field in DESCRIBING)
        return {
            "presence_topic": presence_topic,
            "protocol": split[0],
            "device_id": split[1],
            "identity": identity,
            "prefixes": prefixes,
            "online": online,
            "registerable": bool(known and online is not None and prefixes),
        }
