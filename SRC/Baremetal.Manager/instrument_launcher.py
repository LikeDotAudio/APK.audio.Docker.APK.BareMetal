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

ONE MODULE, SEVERAL FILES (ROAD-3756). This file keeps InstrumentPodManager's
state (__init__), the catalogue and report(), and every name it ever had: the
rest lives beside it and is re-exported here, so `import instrument_launcher`
and `from instrument_launcher import X` read exactly as before.
  - instrument_identity.py  names, addresses, serials, device ids (pure rules)
  - trust_decay.py          unreachable-is-dead and the trust TTL, whole
                            (constants, probes, TrustDecayMixin)
  - visa_object.py          the VISA device object
  - docker_engine.py        DockerEngineClient (socket + CLI fallback)
  - instrument_record.py    InstrumentRecord
  - pod_identity.py         PodIdentityMixin: sighting -> one record
  - pod_containers.py       PodContainersMixin: launch, reconcile, stop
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

from instrument_identity import (  # noqa: F401 — re-exported: instrument_launcher.<name>
    COMPOSE_LABEL_PREFIX,
    DEVICE_ANNOUNCING_LEAVES,
    EUI64_RE,
    FAMILY_PREFIX,
    GENERIC_IDENTITY_WORDS,
    HOSTNAME_MODEL_RE,
    HOST_IN_ID_RE,
    IGNORED_DEVICE_TOKENS,
    IPV4_RE,
    LEGACY_FAMILY_PREFIX,
    MAC_HEX12_RE,
    MAC_RE,
    NAME_SANITIZE_RE,
    OCTETS8_RE,
    PLACEHOLDER_SEGMENTS,
    TOPIC_FAMILY_FALLBACK,
    TOPIC_MODEL_FALLBACK,
    UUID_RE,
    _contracts_on_path,
    _is_placeholder,
    _load_device_id_for,
    _load_placeholder_rule,
    _text,
    carries_compose_labels,
    compose_labels_blanked,
    device_id_for,
    extract_hostname,
    extract_ip,
    extract_mac,
    extract_uuid,
    family_name,
    get_host_ips,
    identity_improves,
    image_superseded,
    is_gateway_entity,
    is_gateway_resource,
    is_hostname,
    is_ignored_device,
    is_ignored_ip,
    is_placeholder_serial,
    leaf_may_create,
    now_iso,
    sanitize_container_name,
    usable_serial,
)
from trust_decay import (  # noqa: F401 — re-exported: instrument_launcher.<name>
    ABSENT_STATUSES,
    ATF_COM,
    HUNTER_FRESH_SECS,
    HUNTER_TELEMETRY_LEAF,
    HUNTER_TICK_SECS,
    LIVENESS_INTERVAL_SECS,
    LIVENESS_PORTS,
    LIVENESS_STRIKES,
    LIVENESS_TIMEOUT_SECS,
    PROC_NET_ARP,
    VERIFIED_TTL_SECS,
    _epoch,
    arp_mac,
    arp_resolved,
    document_is_fresh,
    host_reachable,
)
from visa_object import (  # noqa: F401 — re-exported: instrument_launcher.<name>
    _META_DEV_IDS,
    _NOT_FAMILIES,
    visa_device_object,
)
from docker_engine import (  # noqa: F401 — re-exported: instrument_launcher.<name>
    DOCKER_SOCKET_PATH,
    DockerEngineClient,
    UnixHTTPConnection,
)
from instrument_record import (  # noqa: F401 — re-exported: instrument_launcher.<name>
    InstrumentRecord,
)
from pod_containers import (  # noqa: F401 — re-exported: instrument_launcher.<name>
    CONTAINER_PREFIX,
    DEFAULT_INSTRUMENT_IMAGE,
    FALLBACK_IMAGES,
    POD_NAME,
)
from pod_containers import PodContainersMixin
from pod_identity import PodIdentityMixin
from trust_decay import TrustDecayMixin

logger = logging.getLogger("instrument_launcher")


class InstrumentPodManager(PodIdentityMixin, PodContainersMixin, TrustDecayMixin):
    """Supervisor component managing dynamic instrument containers in POD:APK_THICK.

    Its methods live in three mixins (pod_identity, pod_containers,
    trust_decay); this class holds the state they share."""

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
