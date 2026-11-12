# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""ProtocolPlane: the census served by this process, and the plugin documents
read off the bus (plugin_documents_from).

Split out of agent_supervision.py (ROAD-3756), which re-exports every name
here, so `agent_supervision.<name>` answers as before.
"""
from __future__ import annotations

import atexit
import json
import threading
import time
from datetime import datetime

import bus_client
import instrument_launcher
from supervisor_config import (
    CENSUS_AVAILABLE,
    BEAT_INTERVAL_SECONDS,
    BROKER_HOST,
    BROKER_PORT,
    supervisor_agent_name,
)

# The census modules, when supervisor_config could import them (its try is
# the one optional import; this reads its flag rather than trying again).
if CENSUS_AVAILABLE:
    import protocol_census
    import bus_watch
    import census_ledger


# Where this node SAYS what it found. Not under the protocol root: publishing a
# verdict of `live` beneath the topics the verdict is drawn from would make the
# census evidence for itself. `bus_watch.CENSUS_ROOT` holds the one copy.
CENSUS_ROOT = bus_client.CENSUS_ROOT


# ── IS A DESCRIBED PLUGIN STILL THERE? (PLAN-3431.01) ─────────────────────────
#
# `incoming/api` is RETAINED, so it outlives the process that wrote it: on
# 2026-10-31 the gateway listed Plugin-AES70 and Plugin-PLAYSTATION, both
# exited 143, as if they ran. The document cannot say whether its author is
# alive; the bus around it can.
#
# THE PULSE IS `incoming/telemetry`. Both runners (RUNNER/src/lib.rs,
# apk_plugin_runner.py) publish it UN-retained every `liveness.tick_s` while the
# process lives, so a delivery is proof of life at that moment and nothing on
# the broker can replay it after a death. Missing three ticks is dead
# (unreachable is dead). A plugin never seen ticking since this node started
# watching is not live either: nothing unverified is trusted.
#
# `incoming/state` IS JOINED, NOT TRUSTED. Its retained value is often the
# Last Will of an EARLIER death (`unavailable`) left standing under a process
# that restarted and only republishes state un-retained, and a running plugin
# that sees nothing says `unavailable` too (lib.rs's own word for it). So the
# state is reported beside the verdict, and an api grain cleared off the broker
# (departed) is dead outright.
PLUGIN_TICK_DEFAULT_S = 15      # both runners' TICK, when a document omits liveness.tick_s
PLUGIN_TICKS_MISSED = 3         # ticks a live plugin may miss before it reads dead
PLUGIN_TELEMETRY_LEAF = "telemetry"
PLUGIN_STATE_LEAF = "state"


def _iso_seconds(stamp):
    """Seconds since the epoch for a BusWatch `lastSeen`, or None."""
    if not stamp:
        return None
    try:
        return datetime.fromisoformat(str(stamp).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def _tick_fields(payload):
    """(`counters`, `state`, `reason`) of an `incoming/telemetry` payload.

    `state`/`reason` are present only when the runner says something the
    counters cannot -- today `stub` / "disabled in config" (`enabled = false`).
    """
    try:
        tick = json.loads(payload or "")
    except (ValueError, TypeError):
        tick = None
    if not isinstance(tick, dict):
        return None, None, None
    counters = tick.get("counters")
    state, reason = tick.get("state"), tick.get("reason")
    return (counters if isinstance(counters, dict) else None,
            state if isinstance(state, str) else None,
            reason if isinstance(reason, str) else None)


def plugin_documents_from(grains: dict, root: str, api_suffix: str, now: float = None) -> dict:
    """{token: document + `live` + `liveEvidence`} from BusWatch.protocol_grains().

    `root` is `APK.audio/System/Protocols/` and `api_suffix` `/incoming/api`.
    Every document carries `live` (bool); `liveEvidence` says what it was read
    from, so "dead" is never a bare word. Departed api grains are kept and
    marked dead rather than dropped: a stale document is shown and said to be
    stale, never hidden.
    """
    now = time.time() if now is None else now
    incoming = api_suffix.rsplit("/", 1)[0]          # `/incoming`
    found = {}
    for topic, grain in grains.items():
        if not topic.startswith(root) or not topic.endswith(api_suffix):
            continue
        token = topic[len(root):-len(api_suffix)]
        payload = grain.get("payload") or ""
        try:
            document = json.loads(payload)
            if not isinstance(document, dict):
                raise TypeError("not an object")
        except (ValueError, TypeError):
            # A payload that is not a JSON object is a plugin that published
            # something else to this leaf. Said, not swallowed -- silence here
            # would read as "that plugin has no API".
            document = {"token": token, "error": "payload is not a JSON object",
                        "raw": payload[:400]}

        liveness = document.get("liveness") if isinstance(document.get("liveness"), dict) else {}
        tick = liveness.get("tick_s")
        if not isinstance(tick, (int, float)) or isinstance(tick, bool) or tick <= 0:
            tick = PLUGIN_TICK_DEFAULT_S
        window = tick * PLUGIN_TICKS_MISSED

        base = root + token + incoming + "/"
        telemetry = grains.get(base + PLUGIN_TELEMETRY_LEAF) or {}
        state = grains.get(base + PLUGIN_STATE_LEAF) or {}
        seen = _iso_seconds(telemetry.get("lastSeen")) if telemetry else None
        age = None if seen is None else round(max(0.0, now - seen), 1)

        tick_counters, tick_state, tick_reason = _tick_fields(telemetry.get("payload"))

        if grain.get("departed"):
            live, reason = False, "incoming/api was cleared from the broker"
        elif seen is None:
            live, reason = False, "no incoming/telemetry since this node began watching"
        elif age > window:
            live, reason = False, "last incoming/telemetry %ss ago, past %d missed ticks (%ss)" % (
                age, PLUGIN_TICKS_MISSED, window)
        else:
            live, reason = True, "incoming/telemetry %ss ago" % age

        document["live"] = live
        document["liveEvidence"] = {
            "reason": reason,
            "telemetryLastSeen": telemetry.get("lastSeen"),
            "telemetryAgeS": age,
            # The tick's `counters` (ROAD-3478): what `serving_from_tick` reads
            # when the plugin's loopback cannot be reached from this host.
            "telemetryCounters": tick_counters,
            "telemetryState": tick_state,
            "telemetryReason": tick_reason,
            "windowS": window,
            "state": state.get("payload") if state and not state.get("departed") else None,
            "stateLastSeen": state.get("lastSeen") if state else None,
            "apiDeparted": bool(grain.get("departed")),
        }
        found[token] = document
    return found


class ProtocolPlane:
    """The census — standing, accumulating, and published back onto the bus.

    THE SUBSCRIPTION IS NEVER CLOSED. `bus_watch.BusWatch` connects once at boot
    and holds it for the life of the node, so the bus half of a census costs a
    dictionary copy rather than a three-second settle. That is what makes this
    plane continuous instead of a snapshot: the page can be read as fast as
    anyone cares to read it and every read is current.

    THE CACHE THAT REMAINS IS FOR THE TREE, NOT THE BUS. Twenty directories,
    twenty `config.ini` parses and a disagreement pass per request is real disk
    work that changes only when somebody edits a file, so it is held for a
    couple of seconds. `at` is still the moment of MEASUREMENT rather than of
    the request, so the age of what is on screen is always on screen.

    IT IS A PUBLISHER AS WELL AS A READER, and that is the point rather than a
    side effect: every census is published under `CENSUS_ROOT`, the watch is
    subscribed to `CENSUS_ROOT`, and the bus-to-SQLite agent is subscribed to
    everything. So a verdict taken here goes out, comes back, and lands in
    `mqtt_exchange.db` — the node reads its own voice and the record thickens
    every time it speaks. `bus_watch` keeps those deliveries in a separate
    table so the thickness rises and the VERDICTS do not.
    """

    def __init__(self, supervisor, ttl_seconds: float = 2.0):
        self.supervisor = supervisor
        self.ttl_seconds = ttl_seconds
        self.document = None
        self.taken_at = 0.0
        self.lock = threading.Lock()

        # The memory. Both are optional: a node whose state volume is read-only
        # still supervises, still censuses and still serves — it just forgets
        # when it restarts, and `sources.ledger` says so rather than pretending.
        # The same name the heartbeat reports under, so a subscriber joining
        # `System/Agents/baremetal-bench` and `System/Census/baremetal-bench`
        # is joining one node rather than correlating two spellings by hand.
        self.node = supervisor_agent_name()
        self.ledger = census_ledger.CensusLedger()
        self.verdicts = self.ledger.last_verdicts()

        # The will names this node's summary and says the census stopped. It
        # has to be built before the watch connects, which is why the node name
        # is resolved above rather than at the first publish.
        self.watch = bus_watch.BusWatch(
            BROKER_HOST, BROKER_PORT, ledger=self.ledger,
            will=("%s/%s/summary" % (CENSUS_ROOT, self.node),
                  {"schemaVersion": 1, "node": self.node, "stale": True,
                   "note": "the census that published the module topics under this"
                           " node is no longer connected; every verdict beside this"
                           " one is whatever it last said, not what is true now"}))
        # Resume the dough where the last run left it, BEFORE starting: a
        # thickness that resets to zero on every restart measures uptime, not
        # accumulation, and the whole point of the number is that it only rises.
        self.watch.thickness = self.ledger.resume_thickness()
        self.standing = self.watch.start()
        self.watch.add_listener(self.on_bus_message)

        # THE LAST THING WRITTEN, so the dough survives the gap between the
        # final rate sample and the stop. `atexit` rather than a signal handler
        # because the supervisor already owns SIGTERM and answers it by letting
        # `run()` return — which reaches here, and also covers the paths a
        # signal handler would not: an unhandled exception out of main, and a
        # `docker stop` that the shutdown loop completes normally.
        atexit.register(self.flush)

    def flush(self) -> None:
        """Persist the accumulator on the way out. Never raises: this runs
        during interpreter shutdown, where an exception is printed to a log
        nobody is reading and the exit code is already decided."""
        try:
            dough = self.watch.dough()
            self.ledger.flush_rate(dough["ratePerMinute"], dough["thickness"])
        except Exception:                             # noqa: BLE001
            pass

    def on_bus_message(self, topic: str, payload: str, retained: bool) -> None:
        """Observe discovery events and notify the instrument pod manager.

        A RETAINED MESSAGE IS HISTORY. It replays on subscribe at any age, so
        it may still create a record (a hint to try) but never verifies one;
        see instrument_launcher.VERIFIED_TTL_SECS.

        A PRESENCE DOCUMENT CARRIES NO IDENTITY (PLAN-3318.01): it is only
        lastOnline / lastOffline / lastDiscovered. Read as a device, it
        launched containers with no make, no model, no class
        (`apk-chromecast-44.44.44.156`, `APK_INSTRUMENT_MODEL=` empty). So
        every Discovery and Protocols message is folded into the manager's
        one join (discovered.py) and a device registers only once the join
        knows what it is — on whichever half arrives last. The join runs in
        `finally`, after the protocol-leaf path below, so a VISA object has
        already named its presence alias when its sighting registers.
        """
        if not hasattr(self.supervisor, "instrument_manager"):
            return
        mgr = self.supervisor.instrument_manager
        try:
            # 0. A hunter's LIVE telemetry tick is its proof of life, which is
            #    what lets the join's "online" re-verify a record that has no
            #    address to probe (instrument_launcher.HUNTER_FRESH_SECS).
            mgr.on_hunter_message(topic, bool(retained))
            # 1. Presence: APK.audio/Discovery/{proto}/{deviceId} — the join only.
            if topic.startswith(bus_client.DISCOVERY_ROOT + "/"):
                return

            # 2. Protocol device topics:
            if topic.startswith(bus_client.PROTOCOL_ROOT + "/") and "/Device/" in topic:
                parts = topic.split("/")
                # VISA device object: one retained JSON per device; empty = gone.
                visa = instrument_launcher.visa_device_object(parts, payload, retained=bool(retained))
                if visa is not None:
                    info, allow_create = visa
                    mgr.on_device_discovered(info, allow_create=allow_create)
                    return
                # Determine shape based on length:
                # 9 parts (legacy VISA leaves): .../Device/{family}/{model}/{dev_id}/{leaf}
                # 8 parts (Chromecast): .../Device/{type}/{dev_id}/{leaf}
                # 7 parts (Printers, Dante, AppleTV, etc.): .../Device/{dev_id}/{leaf}
                if len(parts) >= 9:
                    proto = parts[3]
                    family = parts[5]
                    model = parts[6]
                    dev_id = parts[7]
                    leaf = parts[8]
                elif len(parts) == 8:
                    proto = parts[3]
                    family = proto
                    model = ""
                    dev_id = parts[6]
                    leaf = parts[7]
                elif len(parts) == 7:
                    proto = parts[3]
                    family = proto
                    model = ""
                    dev_id = parts[5]
                    leaf = parts[6]
                else:
                    return

                if family.lower() in ("all_discovered", "alldiscovered", "all-discovered", "connectionmap"):
                    return
                if dev_id.lower() in {"event", "status", "lifecycle", "channels", "n-a", "state", "device", ""}:
                    return
                if dev_id.isdigit():
                    return
                if instrument_launcher.is_ignored_device(dev_id, proto):
                    return

                lookup_id = f"{model.lower()}-{dev_id.lower()}" if (dev_id.lower().startswith("dev") and model) else dev_id
                device_entry = mgr.instruments.get(lookup_id) or mgr.instruments.get(dev_id)
                info = device_entry.as_dict() if device_entry else {
                    "id": lookup_id, "family": family, "model": model, "protocol": proto, "raw_dev": dev_id
                }
                if leaf in ("resource", "addresses", "address", "ip"):
                    info["resource"] = payload.strip()
                    info["ip"] = payload.strip()
                elif leaf == "manufacturer":
                    info["make"] = payload.strip()
                elif leaf == "model":
                    info["model"] = payload.strip()
                elif leaf == "serial":
                    info["serial"] = payload.strip()
                elif leaf == "uuid":
                    info["uuid"] = payload.strip()
                elif leaf == "hostname":
                    info["hostname"] = payload.strip()
                elif leaf == "mac":
                    info["mac"] = payload.strip()
                elif leaf == "connected":
                    info["status"] = "online" if payload.strip() == "1" else "offline"
                elif leaf == "presence_topic":
                    info["presence_topic"] = payload.strip()
                elif leaf == "Write":
                    info["write_topic"] = topic
                elif leaf == "Read":
                    info["read_topic"] = topic

                info["_verified"] = not retained
                # ONLY AN ANNOUNCING LEAF MAY CREATE. Under Device/ the
                # depth is not fixed (the grammar's tail is a wildcard), so
                # parts[7] is a device id in the VISA shape and a LEAF in
                # every other — which is how one Chromecast became seven
                # containers. See DEVICE_ANNOUNCING_LEAVES.
                mgr.on_device_discovered(
                    info,
                    allow_create=instrument_launcher.leaf_may_create(leaf, model),
                )
                return
        except Exception:
            pass
        finally:
            # 3. The join: identity through the link, liveness from presence.
            if topic.startswith((bus_client.DISCOVERY_ROOT + "/", bus_client.PROTOCOL_ROOT + "/")):
                try:
                    mgr.on_join_message(topic, payload, verified=not retained)
                except Exception:
                    pass

    def host_process(self):
        """The agent whose process hosts every protocol thread.

        Every protocol crate is linked INTO the orchestrator and spawned as a
        thread by `workers/discovery.rs`; none is a process of its own. So the
        one row of the supervisor's roster that bears on protocol liveness is
        that agent's, and it is carried into the census rather than left for a
        reader to join by hand — the join is where a stopped orchestrator and a
        bus full of its retained topics get read as a healthy node.
        """
        agent = self.supervisor.by_identifier.get("orchestrator")
        if agent is None:
            return None
        report = agent.report()
        return {"id": report["id"], "running": report["running"], "pid": report["pid"],
                "startedAt": report["startedAt"], "restarts": report["restarts"],
                "note": "every protocol crate is a thread in this process, not a"
                        " process of its own"}

    def read(self, force: bool = False):
        with self.lock:
            fresh = self.document is not None and \
                (time.monotonic() - self.taken_at) < self.ttl_seconds
            if fresh and not force:
                return self.document
            document = protocol_census.census(
                BROKER_HOST, BROKER_PORT, host_process=self.host_process(),
                watch=self.watch if self.standing else None, ledger=self.ledger)
            self.document = document
            self.taken_at = time.monotonic()
        # OUTSIDE the lock. Recording writes SQLite and publishing writes the
        # socket; either one held here would make a slow disk or a slow broker
        # into a stalled `/protocols` for every other reader.
        self.record_flips(document)
        return document

    def record_flips(self, document) -> None:
        """Log every module that changed its mind, and say so on the bus.

        THE FIRST SIGHTING OF A MODULE IS A FLIP FROM `None`, and it is logged,
        because "AES70 was first seen announced-only at 07:14" is the row that
        makes the second one readable. What is NOT logged is a module whose
        verdict matches what the ledger already had — which is why the last
        verdicts are read back at boot: without that, every restart would write
        a flip for all twenty modules and the history would be a list of
        restarts wearing the costume of a list of changes.
        """
        # NOTHING IS LOGGED FROM AN UNSETTLED BUS. The retained set arrives
        # over the first seconds of a connection, so a census taken inside that
        # window sees `absent` for every module whose topics have not landed
        # yet — and the next one sees them appear. Logged, that is 38 rows
        # saying the bench changed its mind, written on every single restart.
        if not (self.standing and self.watch.settled()):
            return
        for module in document["modules"]:
            token = module["token"]
            verdict = module["verdict"]
            if self.verdicts.get(token) == verdict:
                continue
            was = self.verdicts.get(token)
            self.verdicts[token] = verdict
            self.ledger.record_flip(document["at"], token, was, verdict,
                                    module.get("because", ""))
            # An EVENT, so not retained: a retained flip would keep announcing
            # a change that happened once, long after the state it moved to has
            # been published as standing truth under `module/<token>`.
            self.watch.publish("%s/%s/flip" % (CENSUS_ROOT, self.node),
                               {"schemaVersion": 1, "at": document["at"],
                                "node": self.node, "module": token,
                                "from": was, "to": verdict,
                                "because": module.get("because", "")},
                               retain=False)

    def publish(self, document) -> None:
        """Put the census on the bus — the destination half of the plane.

        Retained, because these are standing facts about this node and a reader
        that connects after the census should get them at once rather than
        waiting for the next one. One topic per module rather than a single
        blob, so a subscriber can watch `…/module/AVB` alone; the summary
        carries the counts and the dough.
        """
        if not self.standing:
            return
        root = "%s/%s" % (CENSUS_ROOT, self.node)
        self.watch.publish("%s/summary" % root, {
            "schemaVersion": 1, "at": document["at"], "node": self.node,
            # Written every census so the key is always present: a reader that
            # had to treat "no `stale` key" as "not stale" would read a summary
            # from a version that never wrote one as live.
            "stale": False,
            "counts": document["counts"], "kinds": document["kinds"],
            "disagreements": len(document["disagreements"]),
            "modules": len(document["modules"]),
            "broker": document["sources"]["bus"].get("broker"),
            "tree": document["sources"]["tree"].get("path"),
            "dough": document.get("dough"),
        })
        for module in document["modules"]:
            self.watch.publish("%s/module/%s" % (root, module["token"]), {
                "schemaVersion": 1, "at": document["at"], "node": self.node,
                "module": module["token"], "kind": module["kind"],
                "verdict": module["verdict"], "because": module.get("because", ""),
                "evidence": module.get("evidence"),
                "disagreements": len(module.get("disagreements", [])),
            })
        self.watch.publish("%s/disagreements" % root, {
            "schemaVersion": 1, "at": document["at"], "node": self.node,
            "count": len(document["disagreements"]),
            "entries": document["disagreements"],
        })

    def run_forever(self) -> None:
        """The census loop — the thing that makes this never end.

        Taken on a beat whether or not anybody is looking, because the history
        and the dough are the reasons: a flip that happened while no browser
        was open is still a flip, and a plane that only measures when asked has
        a memory full of the times somebody happened to ask.
        """
        # Wait for the retained set before the FIRST census. Bounded, because a
        # broker that never comes up must not stop the loop from running: after
        # the grace the census is taken anyway and reports `settled: false`,
        # which is the honest answer and is visible on the page.
        deadline = time.monotonic() + 30.0
        while self.standing and not self.watch.settled() and time.monotonic() < deadline:
            time.sleep(0.5)

        while True:
            try:
                self.publish(self.read(force=True))
            except Exception as failure:              # noqa: BLE001
                self.supervisor.log("census", "census failed: %s" % failure)
            time.sleep(BEAT_INTERVAL_SECONDS)
