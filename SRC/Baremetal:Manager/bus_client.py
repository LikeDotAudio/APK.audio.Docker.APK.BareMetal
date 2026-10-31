#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The node's one MQTT client adapter and its topic roots (2026-10-30 audit).

Owns: building a paho client the way every Python agent on this node needs it —
the callback API version paho 2 wants (and paho 1 does not have), and the
broker credentials from ``apkaudio_contracts.broker_auth`` (APK_MQTT_USERNAME /
APK_MQTT_PASSWORD), which the Rust side already applied and the Python side
did not: before this module five call sites each spelled
``mqtt.Client(mqtt.CallbackAPIVersion.VERSION2) if hasattr(...) else mqtt.Client()``
and none of them authenticated.

Owns too: the bus roots the supervisor, the census and ``Manager.py`` read,
built from ``apkaudio_contracts.families`` (the grammar-driven builders) rather
than typed again here. Two roots the grammar does not declare yet — the census
and the discovered-GUI mirror — are spelled once below from the contract's
``ROOT``; they move to ``families`` the day the grammar declares them.

Must not: connect. Connecting, looping and reconnect policy stay with each
caller, because they differ on purpose (a one-shot discover, a standing watch,
a beating heartbeat with a Last Will).

``apkaudio_contracts`` is required, not optional: the image stages it at
``/app/BareMetal/contracts/python`` and the Dockerfile imports this module at
build time, so an image without it does not build. In a checkout it is
``SRC/contracts/python`` (the link to the monorepo's ``contracts/``).
"""

from __future__ import annotations

import node_paths

node_paths.contracts_on_path()

from apkaudio_contracts import broker_auth  # noqa: E402
from apkaudio_contracts import families  # noqa: E402
from apkaudio_contracts import topics  # noqa: E402
from apkaudio_contracts.topics import ROOT  # noqa: E402

try:
    import paho.mqtt.client as mqtt
    MQTT_AVAILABLE = True
except ImportError:  # the census and `where` still run without paho
    mqtt = None
    MQTT_AVAILABLE = False


def _root(family: str) -> str:
    """`APK.audio/System/Protocols` from the family's `#` wildcard."""
    return families.wildcard(family)[: -len("/#")]


# What is MEASURED (the protocol tree) and what this node SAYS about it (the
# census) are different roots on purpose — see bus_watch.py.
PROTOCOL_ROOT = _root("protocols")          # APK.audio/System/Protocols
DISCOVERY_ROOT = _root("discovery")         # APK.audio/Discovery
AGENTS_ROOT = _root("agents")               # APK.audio/System/Agents
COUNTERS_ROOT = _root("agentCounters")      # APK.audio/System/Counters
# Not (yet) declared families in contracts' topic grammar.
CENSUS_ROOT = f"{ROOT}/System/Census"
GUI_DISCOVERED_ROOT = f"{ROOT}/System/Gui/Discovered"


def agent_topic(agent: str) -> str:
    """`APK.audio/System/Agents/<agent>` — the retained AgentHeartbeat.

    Joined, not ``families.topic``-checked: the supervisor's heartbeat thread
    must not die on a hostname the segment class refuses.
    """
    return f"{AGENTS_ROOT}/{agent}"


def counters_topic(agent: str) -> str:
    """`APK.audio/System/Counters/<agent>` — AgentCounters, not retained."""
    return f"{COUNTERS_ROOT}/{agent}"


def visa_device_topic(family: str, model: str, device: str, leaf: str) -> str:
    """`APK.audio/System/Protocols/visa/Device/<family>/<model>/<device>/<leaf>`.

    Built by the contract's ``protocols`` family (the Rust twin is
    ``topics::visa_write``). Family/model come off an instrument's *IDN? or a
    hand-kept bench.json, so a value the segment rule refuses is joined under
    the same contract root instead of raising: a worker must still start, at
    the address the VISA hunter already uses for it.
    """
    try:
        return families.topic("protocols", proto="visa",
                              path=["Device", family, model, device, leaf])
    except Exception:  # noqa: BLE001 — families.TopicError, or a non-str value
        return f"{PROTOCOL_ROOT}/visa/Device/{family}/{model}/{device}/{leaf}"


def discovery_topic(protocol: str, device_id: str) -> str:
    """`APK.audio/Discovery/<protocol>/<deviceId>` — the retained presence,
    from the contract's ``discovery`` family (joined if it refuses the id)."""
    try:
        return families.topic("discovery", protocol=protocol, deviceId=device_id)
    except Exception:  # noqa: BLE001
        return f"{DISCOVERY_ROOT}/{protocol}/{device_id}"


def new_client(client_id: str = ""):
    """A paho client with this node's callback API and broker credentials.

    Raises RuntimeError when paho is not installed — callers that can run
    without the bus check ``MQTT_AVAILABLE`` first.
    """
    if mqtt is None:
        raise RuntimeError("paho-mqtt is not installed in this image")
    if hasattr(mqtt, "CallbackAPIVersion"):
        client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id=client_id)
    else:
        client = mqtt.Client(client_id=client_id)
    broker_auth.apply(client)
    return client


def describe_auth() -> str:
    """One line for a banner: how this node's Python clients authenticate."""
    return broker_auth.describe()
