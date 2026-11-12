# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""InstrumentPodManager's identity half: what a sighting is, and which record it is.

Split out of instrument_launcher.py (ROAD-3756) as PodIdentityMixin, which
InstrumentPodManager inherits; naming, the join, and on_device_discovered.
"""
from __future__ import annotations

import logging
import re
from typing import Any, List, Optional, Tuple

import bus_client
from instrument_identity import (
    HOST_IN_ID_RE,
    PLACEHOLDER_SEGMENTS,
    TOPIC_FAMILY_FALLBACK,
    TOPIC_MODEL_FALLBACK,
    _is_placeholder,
    _text,
    extract_hostname,
    extract_ip,
    extract_mac,
    extract_uuid,
    identity_improves,
    is_gateway_entity,
    is_hostname,
    is_ignored_device,
    is_ignored_ip,
    now_iso,
    sanitize_container_name,
    usable_serial,
)
from instrument_record import InstrumentRecord
from pod_containers import CONTAINER_PREFIX
from trust_decay import ABSENT_STATUSES

logger = logging.getLogger("instrument_launcher")


class PodIdentityMixin:
    """Resolve a sighting to a TYPE, a model and one record (see on_device_discovered)."""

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
