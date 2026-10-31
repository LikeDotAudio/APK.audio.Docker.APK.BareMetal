#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The standing subscription — one connection to the bus, held for the life of
the node, that never stops accumulating.

Owns: a single long-lived MQTT client, the map of every topic it has EVER seen
under the roots it watches, the message-rate it is seeing, and the counter of
what this node has published back. `protocol_census.read_bus` reads a snapshot
of it instead of paying its own three-second settle.

Must not: forget a topic. A topic whose retained payload is cleared is marked
DEPARTED with the moment it went, and stays in the map. This is the whole
difference between this file and the connect-settle-disconnect it replaces:
that one could only ever answer "is there a retained topic under mdns right
now", and so reported `absent` identically for a module that has never once
published and a module that published for six hours and stopped. Those are
different facts and only one of them is a fault.

Must not: let what this node PUBLISHES be read as what it MEASURED. The watch
subscribes to its own census root on purpose — the plane is a reader and a
writer of the same bus and should be able to see itself — but census topics are
counted in `self.own` and are never returned by `protocol_topics()`. Without
that split, publishing a verdict of `live` would be evidence that the module is
live, which is a machine for agreeing with itself.

Non-obvious constraints:
  · RECONNECTS FOREVER, and the accumulated map SURVIVES the reconnect. paho's
    `loop_forever` retries on its own; the map is this object's, not the
    client's, so a broker restart costs the retained set being re-delivered on
    top of what is already known and nothing else. A watch that rebuilt its map
    on connect would forget everything the broker forgot, which is exactly what
    a broker restart already did to the retained set.
  · THICKNESS IS AN INTEGRAL, and it is the one number here whose growth is the
    point. It accumulates at the current messages-per-minute rate, once a
    second — a quiet bus adds nothing, a busy bus thickens fast, and it never
    goes down. Units are rate-seconds and they mean nothing on their own; the
    number is only ever read against its own earlier value.
  · `messages` counts DELIVERIES, not distinct topics. A retained set replayed
    on every reconnect raises it without anything new having happened on the
    bus, which is why `grains` is reported beside it.
  · THE REPLAY IS NOT A RATE, and this cost a measurement before it was fixed:
    subscribing delivered 600 retained topics inside four seconds, which the
    rate read as 36,045 messages a minute and recorded as the peak — a peak the
    bench could never reach again, against which every real rate for the rest
    of the node's life renders as a bar at zero. So retained deliveries inside
    `RATE_SETTLE_SECONDS` of a connect are counted into `messages` and into the
    grains and deliberately NOT into the rate. After the settle they count
    normally: most publishers here retain, and dropping retained traffic
    outright would report a busy bus as a silent one.
"""
from __future__ import annotations

import collections
import json
import os
import threading
import time
from datetime import datetime, timezone

import bus_client
from bus_client import MQTT_AVAILABLE

# The two roots. The first is what is MEASURED; the second is what this node
# SAYS about the first. They are different strings on purpose — publishing the
# census under the protocol root would make every module `live` the moment the
# census described it. See the contract above.
# Built from apkaudio_contracts in bus_client, the node's one copy.
PROTOCOL_ROOT = bus_client.PROTOCOL_ROOT
CENSUS_ROOT = bus_client.CENSUS_ROOT
DISCOVERY_ROOT = bus_client.DISCOVERY_ROOT
GUI_DISCOVERED_ROOT = bus_client.GUI_DISCOVERED_ROOT

# The rate window. Sixty seconds because the number is reported per minute and
# a window shorter than its own unit reports a rate nobody can check against a
# count. Deliveries older than this fall out of the deque.
RATE_WINDOW_SECONDS = 60.0

# How often the accumulator ticks. One second: fine enough that the thickness
# curve follows a burst, coarse enough that the lock is uncontended.
TICK_SECONDS = 1.0

# How long after a connect the retained replay is expected to still be landing.
# Five seconds against a three-second census settle: the replay is one burst on
# SUBACK and this only has to outlast it. See the contract.
#
# IT IS ALSO WHEN A VERDICT BECOMES SAFE TO TAKE. `settled()` reads this, and
# the census loop waits for it: censusing a watch whose retained set is still
# arriving read 38 modules as `absent` and then `live` ten seconds later, and
# logged all 38 as changes of mind. Every restart would have written a fresh
# set of them, which is a history of reboots wearing the costume of a history
# of the bench.
RATE_SETTLE_SECONDS = 5.0

# How long before a rate is worth recording as a PEAK. The rate divides by how
# long the watch has been up, floored at a second, so the first publish burst
# after boot extrapolates to thousands a minute — a peak this bench will never
# see again, and the denominator of a bar that then reads zero forever.
PEAK_AFTER_SECONDS = 15.0


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


class Grain:
    """One topic, and everything this watch has ever learned about it.

    Named a grain because the collection of them is what gets thicker: a topic
    seen once and never again still counts, forever, which is the property the
    census needed and did not have.
    """

    __slots__ = ("topic", "payload", "first_seen", "last_seen", "messages",
                 "bytes", "retained", "departed", "departed_at")

    def __init__(self, topic: str):
        self.topic = topic
        self.payload = ""
        self.first_seen = now_iso()
        self.last_seen = self.first_seen
        self.messages = 0
        self.bytes = 0
        self.retained = False
        self.departed = False
        self.departed_at = None

    def absorb(self, payload: str, retained: bool) -> bool:
        """Record a delivery. Returns True when this is a state CHANGE.

        An empty payload on a retained topic is the broker being told to forget
        it — MQTT's only way of saying a topic is gone. The grain records that
        it went and keeps the payload it had, because "what it last said before
        it stopped" is the question an operator asks about a module that has
        gone quiet.
        """
        self.last_seen = now_iso()
        self.messages += 1
        self.bytes += len(payload)
        self.retained = retained
        if payload == "":
            if self.departed:
                return False
            self.departed = True
            self.departed_at = self.last_seen
            return True
        changed = self.departed or payload != self.payload
        self.departed = False
        self.departed_at = None
        self.payload = payload
        return changed

    def report_row(self) -> tuple:
        """The tuple the ledger inserts, taken at the moment of the change."""
        return (self.topic, self.payload, self.first_seen, self.last_seen,
                self.messages, self.bytes, int(self.retained),
                int(self.departed), self.departed_at)

    def report(self) -> dict:
        return {"topic": self.topic, "firstSeen": self.first_seen,
                "lastSeen": self.last_seen, "messages": self.messages,
                "bytes": self.bytes, "retained": self.retained,
                "departed": self.departed, "departedAt": self.departed_at}


class BusWatch:
    """One connection, held open, accumulating.

    Start it once at boot and read it from anywhere: every public method takes
    the lock, and `protocol_topics()` returns a plain dict copy so a caller
    iterating it cannot be tripped by a delivery arriving mid-census.
    """

    def __init__(self, host: str, port: int, ledger=None,
                 roots=(PROTOCOL_ROOT, CENSUS_ROOT, DISCOVERY_ROOT, GUI_DISCOVERED_ROOT), will=None):
        self.host = host
        self.port = port
        self.ledger = ledger
        self.roots = tuple(roots)
        self.listeners = []
        # (topic, payload) the broker publishes when this connection dies.
        # See `start()` — a census without one is a retained ghost.
        self.will = will
        self.lock = threading.RLock()

        self.grains = {}          # topic -> Grain, and NOTHING is ever removed
        self.own = {}             # census topics we published, kept apart
        self.messages = 0
        self.bytes = 0
        self.sends = 0
        self.send_bytes = 0
        self.connects = 0
        self.last_connect_at = None
        self.last_error = None
        self.connected = False
        self.started_at = now_iso()
        self.started_monotonic = time.monotonic()

        # Monotonic timestamps inside the rate window. A deque because the
        # window is trimmed from the left on every read and a list pops O(n).
        self.recent = collections.deque()
        self.settle_until = 0.0   # retained deliveries before this are replay

        # GRAIN WRITES ARE QUEUED, NEVER DONE ON THE NETWORK THREAD. The first
        # subscribe delivers the whole retained set — 634 topics on this bench —
        # and every one of them is a first sighting and therefore a write. Done
        # inline that is 634 sequential SQLite opens inside paho's read loop,
        # which stops the loop reading for as long as it takes and drops the
        # rate measurement of the very burst being recorded. The tick thread
        # drains this once a second, in one transaction.
        self.pending = collections.deque()
        self.thickness = 0.0
        self.peak_rate = 0.0
        self.client = None
        self.thread = None
        self.tick_thread = None

    # ── the bus ───────────────────────────────────────────────────────────────

    def start(self) -> bool:
        """Connect and hold. False when paho is absent — the caller falls back.

        `connect_async` rather than `connect`, so a node whose broker is not up
        yet still boots: `loop_forever` does the retrying, and the census reads
        an empty-but-honest watch (`reachable: false`) until it succeeds.
        """
        if not MQTT_AVAILABLE:
            self.last_error = "paho-mqtt is not installed in this image"
            return False
        try:
            self.client = bus_client.new_client()
        except Exception as failure:                  # noqa: BLE001
            self.last_error = "mqtt client: %s" % failure
            return False

        self.client.on_connect = self._on_connect
        self.client.on_disconnect = self._on_disconnect
        self.client.on_message = self._on_message
        self.client.reconnect_delay_set(min_delay=1, max_delay=30)

        # THE WILL, AND IT IS NOT OPTIONAL FOR A PUBLISHER OF RETAINED STATE.
        # Everything this plane says about a module is retained, so a node that
        # stops leaves a full set of verdicts standing on the bus with nothing
        # behind them — a reader connecting an hour later is told AVB is live
        # by a process that has not run since. That is the same defect the
        # heartbeat's will exists to prevent (contracts/src/heartbeat.ts), and
        # it is worse here because these topics read as measurements.
        #
        # One will per connection, so it goes on the summary: the per-module
        # topics stay as they were and the summary is what says they are stale.
        if self.will is not None:
            topic, payload = self.will
            self.client.will_set(
                topic, payload if isinstance(payload, str) else json.dumps(payload),
                qos=1, retain=True)
        try:
            self.client.connect_async(self.host, self.port, keepalive=30)
        except Exception as failure:                  # noqa: BLE001
            self.last_error = "connect: %s" % failure
            return False

        self.thread = threading.Thread(target=self._run, daemon=True,
                                       name="bus-watch")
        self.thread.start()
        self.tick_thread = threading.Thread(target=self._tick, daemon=True,
                                            name="bus-thickness")
        self.tick_thread.start()
        return True

    def _run(self) -> None:
        while True:
            try:
                self.client.loop_forever(retry_first_connection=True)
            except Exception as failure:              # noqa: BLE001
                # loop_forever should not return, but a client that raises must
                # not take the watch down with it: the map is the valuable part
                # and it lives out here.
                with self.lock:
                    self.connected = False
                    self.last_error = "loop: %s" % failure
                time.sleep(5)

    def _on_connect(self, _client, _userdata, _flags, reason_code, *_rest):
        with self.lock:
            self.connected = True
            self.connects += 1
            self.last_connect_at = now_iso()
            self.last_error = None
            # Every connect replays the retained set, not only the first one.
            self.settle_until = time.monotonic() + RATE_SETTLE_SECONDS
        for root in self.roots:
            self.client.subscribe("%s/#" % root, qos=0)

    def _on_disconnect(self, _client, _userdata, *arguments):
        with self.lock:
            self.connected = False

    def _on_message(self, _client, _userdata, message):
        payload = message.payload.decode("utf8", "replace")
        retained = bool(getattr(message, "retain", False))
        with self.lock:
            moment = time.monotonic()
            self.messages += 1
            self.bytes += len(payload)
            # The one exclusion, and the whole of it: a retained message during
            # the post-connect settle is the broker handing over standing state.
            if not (retained and moment < self.settle_until):
                self.recent.append(moment)
            table = self.own if message.topic.startswith(CENSUS_ROOT + "/") \
                else self.grains
            grain = table.get(message.topic)
            if grain is None:
                grain = table[message.topic] = Grain(message.topic)
            changed = grain.absorb(payload, retained)
            # QUEUED, not written — see `pending` above. The snapshot is taken
            # here rather than the grain being queued by reference, because the
            # grain keeps mutating and what belongs in the ledger is the state
            # that caused the change, not whatever it has become by the time
            # the drain gets to it.
            if changed and self.ledger is not None:
                self.pending.append(grain.report_row())
        for listener in list(self.listeners):
            try:
                listener(message.topic, payload, retained)
            except Exception:
                pass

    def add_listener(self, callback) -> None:
        """Register a callback for every received bus message: callback(topic, payload, retained)."""
        self.listeners.append(callback)

    # ── the accumulator ───────────────────────────────────────────────────────

    def _tick(self) -> None:
        """Thicken, once a second, at whatever rate the bus is running.

        This is the loop that makes the number mean what the name says: the
        DERIVATIVE of thickness is the message rate, so the dough grows faster
        the busier the bus gets and never shrinks when it goes quiet.
        """
        while True:
            time.sleep(TICK_SECONDS)
            with self.lock:
                rate = self._rate_locked()
                self.thickness += rate * TICK_SECONDS
                # Thickness accumulates from the first tick; the PEAK waits.
                # See PEAK_AFTER_SECONDS — the accumulator wants every message,
                # the bar's denominator wants only rates measured over enough
                # time to mean something.
                if rate > self.peak_rate and \
                        time.monotonic() - self.started_monotonic > PEAK_AFTER_SECONDS:
                    self.peak_rate = rate
                rows, self.pending = list(self.pending), collections.deque()
            if self.ledger is not None:
                if rows:
                    self.ledger.record_grains(rows)
                self.ledger.record_rate(rate, self.thickness)

    def _rate_locked(self) -> float:
        """Deliveries per minute over the trailing window. Call under the lock."""
        moment = time.monotonic()
        cutoff = moment - RATE_WINDOW_SECONDS
        while self.recent and self.recent[0] < cutoff:
            self.recent.popleft()
        # Divided by how long the watch has ACTUALLY been up, capped at the
        # window: without that a node ten seconds old reports a sixth of its
        # real rate, and the first minute of every boot reads as a quiet bus.
        elapsed = min(RATE_WINDOW_SECONDS,
                      max(1.0, moment - self.started_monotonic))
        return len(self.recent) * (60.0 / elapsed)

    # ── publishing: the other half of source-and-destination ──────────────────

    def publish(self, topic: str, payload, retain: bool = True) -> bool:
        """Say something on the bus, and count having said it.

        Every send is counted into `sends` AND comes back through `_on_message`
        as a delivery under the census root, so the plane observes its own
        voice. That is deliberate and it is why `own` is a separate table: the
        thickness rises when this node talks, the verdicts do not.
        """
        if self.client is None or not MQTT_AVAILABLE:
            return False
        body = payload if isinstance(payload, str) else json.dumps(payload)
        try:
            self.client.publish(topic, body, qos=0, retain=retain)
        except Exception as failure:                  # noqa: BLE001
            with self.lock:
                self.last_error = "publish: %s" % failure
            return False
        with self.lock:
            self.sends += 1
            self.send_bytes += len(body)
        return True

    # ── reading ───────────────────────────────────────────────────────────────

    def settled(self) -> bool:
        """Connected, and past the replay — is a verdict safe to take yet.

        FALSE IS NOT AN ERROR, it is "ask again in a moment". The census loop
        waits on this before its first pass and the HTTP document carries it,
        so a page loaded two seconds after boot says the bus is still arriving
        rather than showing a screenful of modules it has not heard from yet.
        """
        with self.lock:
            return self.connected and time.monotonic() >= self.settle_until

    def protocol_topics(self) -> dict:
        """{topic: payload} for every LIVE topic under the protocol root.

        Departed grains are withheld here and reported through `dough()`, so
        the census assesses what is standing on the bus now and the page can
        still show what used to be. A departed grain returned here would make
        a module that stopped publishing read as `live` forever.
        """
        with self.lock:
            return {topic: grain.payload
                    for topic, grain in self.grains.items()
                    if not grain.departed}

    def protocol_grains(self) -> dict:
        """{topic: grain report + `payload`} for EVERY grain under the protocol
        root, departed ones included.

        `protocol_topics()` withholds the departed so the census judges what
        stands now; the plugin gateway needs the opposite -- a plugin's last
        self-description stays readable, said to be stale -- and the moment
        each leaf was last delivered, which is how it tells a plugin still
        ticking from one whose retained documents outlived it.
        """
        with self.lock:
            out = {}
            for topic, grain in self.grains.items():
                row = grain.report()
                row["payload"] = grain.payload
                out[topic] = row
            return out

    def bus_source(self) -> dict:
        """The `sources.bus` block, in the shape `read_bus` returns it."""
        with self.lock:
            live = sum(1 for g in self.grains.values() if not g.departed)
            document = {
                "broker": "%s:%d" % (self.host, self.port),
                "reachable": self.connected,
                "mode": "standing",
                # See `settled()`. On the page and in the JSON because a census
                # taken before this is true is a census of a half-delivered bus.
                "settled": self.connected and time.monotonic() >= self.settle_until,
                "observedSeconds": round(time.monotonic() - self.started_monotonic, 1),
                "topics": live,
                "since": self.started_at,
                "connects": self.connects,
                "lastConnectAt": self.last_connect_at,
            }
            if self.last_error:
                document["error"] = self.last_error
            return document

    def dough(self) -> dict:
        """What has accumulated. Every count here only ever goes up."""
        with self.lock:
            rate = self._rate_locked()
            departed = [g.report() for g in self.grains.values() if g.departed]
            return {
                "grains": len(self.grains),
                "live": len(self.grains) - len(departed),
                "departed": len(departed),
                "departedTopics": sorted(departed, key=lambda g: g["departedAt"] or "",
                                         reverse=True)[:40],
                "messages": self.messages,
                "bytes": self.bytes,
                "sends": self.sends,
                "sendBytes": self.send_bytes,
                "ownTopics": len(self.own),
                "ratePerMinute": round(rate, 2),
                "peakRatePerMinute": round(self.peak_rate, 2),
                "thickness": round(self.thickness, 1),
                "since": self.started_at,
                "upSeconds": round(time.monotonic() - self.started_monotonic, 1),
                "connected": self.connected,
                "connects": self.connects,
            }
