# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""UNREACHABLE IS DEAD, AND TRUST DECAYS — the launcher's liveness rules, whole.

Split out of instrument_launcher.py (ROAD-3756): the constants (VERIFIED_TTL_SECS,
LIVENESS_*, HUNTER_*), the wire probes (ARP, the knock), and the manager's
verify / vouch / decay methods as TrustDecayMixin, which InstrumentPodManager
inherits. Every name is re-exported from instrument_launcher.
"""
from __future__ import annotations

import logging
import socket
import threading
import time
from datetime import datetime
from typing import Any, Dict, List, Optional

from discovered import PROTOCOLS_ROOT
from instrument_identity import _text, usable_serial
from instrument_record import InstrumentRecord

logger = logging.getLogger("instrument_launcher")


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


class TrustDecayMixin:
    """InstrumentPodManager's verify / vouch / decay half: a record lives only
    while its device is verified present as itself (see VERIFIED_TTL_SECS)."""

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
