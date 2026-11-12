#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""What every protocol and discovery module in this node is ACTUALLY doing.

Owns: the join of four independent sources into one document per module —
the crate folder and its `config.ini`, the retained MQTT tree, the process
that would host the module's thread, and the disagreements between them.

Must not: state anything it did not measure. There is no literal in this file
that becomes a module's status. `agent_supervision.py` reports whether a
PROCESS is running; this reports whether a MODULE is doing its job, which is a
different question with a different answer — the orchestrator can be running
perfectly while sixteen of the protocol crates it links do nothing at all.

Must not: name a protocol. Every module here is found by walking the folder,
so a crate added, renamed or re-prefixed appears without an edit. The rename
of `Protocol-mdns` to `Discovery-mdns` is a taxonomy this file READS.

Non-obvious constraints:

  · THE THREE TOPICS THE PUBLISHER WRITES ARE NOT EVIDENCE. `orchestrator/
    src/mqtt.rs` walks this tree and publishes `<topic>/config`, `/status` and
    `/host`, retained, for every module folder — whether or not one line of
    that crate ever runs. They are the publisher talking ABOUT a module and
    are excluded from the traffic count; what is left -- a device, an agent
    state -- is the only positive evidence a module is alive.

  · `<topic>/status` IS A HARDCODED LITERAL AT SOURCE and is recorded as a
    claim, never adopted as a verdict. mqtt.rs publishes "stub" for a
    four-name list and "online" for the rest, so `aes70/status = online` goes
    up for a crate whose own config.ini says it "links no MQTT client".
    Where claim and traffic disagree both are reported; resolving it by
    picking one would recreate the defect one layer up.

  · TOKEN CASE IS LOAD-BEARING. `AppleTV` and `appletv` are two unrelated
    addresses to every subscriber on the bus. The publisher took its token
    from the FOLDER while the agent hardcoded its own, and four modules put
    their status under one spelling and their devices under another; mqtt.rs
    takes the spelling from the config.ini SECTION as of 2026-09-05. Tokens
    are grouped case-folded and every spelling kept, to catch it coming back.

  · A MODULE IS AT A DEPTH, NOT IN A NAMED TREE. `broker::module_dirs`
    descends through group folders to `MAX_MODULE_DEPTH` and this file reads
    that constant, and `KIND_PREFIXES` beside it, OUT OF THAT FILE. Naming the
    trees instead went wrong twice: one level found 20 of 22 and called
    `chromecast` -- 150 topics, the busiest here -- a folderless stranger, and
    then two named levels found 11 of 29 when the crates moved into `Protocol/`,
    `AUDIO/` and `CLOCK/`, reporting six of the eighteen it had lost as
    strangers on the bus. PLAN-951.01.

  · DEVICE TOPICS ARE NOT A FIXED DEPTH. `appletv` publishes
    `Device/<id>/<field>` and `chromecast` publishes
    `Device/<type>/<id>/<field>`. A device is therefore everything between
    `Device/` and the LAST segment; counting at a fixed depth undercounts one
    of them and there is no third source to catch it.

  · A BROKER THAT DID NOT ANSWER MEANS `unknown`, NEVER `offline`. Absence of
    evidence is recorded as absence of evidence; a census that painted a
    healthy bench red because it could not reach mosquitto would be the same
    class of falsehood it exists to find.

ONE MODULE, SEVERAL FILES (ROAD-3756). This file keeps census() and main()
and re-exports every name it had, so `protocol_census.<name>` reads as before:
  - census_layout.py    where it looks (TREE_PATHS, KIND_PREFIXES, ...)
  - census_sources.py   the tree on disk and the bus (read_tree, read_bus, ...)
  - census_verdicts.py  assess and find_disagreements
"""
from __future__ import annotations

import json
import re
import sys
import os
import time
from datetime import datetime, timezone

import bus_client
from bus_client import MQTT_AVAILABLE
# This directory, so the census_* modules below (and node_paths) import.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import node_paths
from census_layout import (  # noqa: F401 — re-exported: protocol_census.<name>
    BROKER_RS,
    BROKER_RS_CANDIDATES,
    KIND_PREFIXES,
    NEVER_A_GROUP,
    OBSERVE_SECONDS,
    PROTOCOL_ROOT,
    PUBLISHER_TOPICS,
    STACK_PLANES,
    STACK_SOURCE,
    TREE_PATHS,
    broker_rs_paths,
    module_walk_rules,
    now_iso,
)
from census_sources import (  # noqa: F401 — re-exported: protocol_census.<name>
    index_bus,
    publisher_topic,
    read_bus,
    read_ini,
    read_tree,
    scan_directory,
    scan_root,
    split_folder,
)
from census_verdicts import (  # noqa: F401 — re-exported: protocol_census.<name>
    VERDICTS,
    assess,
    bus_keys,
    find_disagreements,
    merge_spellings,
)


def census(broker_host: str, broker_port: int, host_process=None,
           observe: float = OBSERVE_SECONDS, watch=None, ledger=None):
    """The whole document: four sources, one module list, every disagreement.

    `watch` and `ledger` are both optional and neither changes a verdict. The
    watch changes only where the bus evidence comes from; the ledger adds what
    this node REMEMBERS — the dough that accumulated, the topics that have gone
    away, and when each module last changed its mind. A census without them is
    the same census, taken with a shorter memory.
    """
    tree_source, modules = read_tree()
    bus_source, seen = read_bus(broker_host, broker_port, observe, watch)
    grouped = index_bus(seen)

    # Marked before assessment, because `bus_keys` consults it: a section that
    # names a different folder must not widen this module's bus lookup.
    folder_tokens = {m["token"].lower(): m["token"] for m in modules}
    for module in modules:
        section = (module.get("sectionToken") or "").lower()
        owner = folder_tokens.get(section)
        module["sectionCollides"] = bool(section and owner and owner != module["token"])

    for module in modules:
        assess(module, grouped, bus_source.get("reachable", False), host_process)

    disagreements = find_disagreements(modules, grouped, tree_source.get("readable", False))
    by_module = {}
    for entry in disagreements:
        by_module.setdefault(entry["module"], []).append(entry)
    for module in modules:
        module["disagreements"] = by_module.get(module["token"], [])

    counts = {}
    for module in modules:
        counts[module["verdict"]] = counts.get(module["verdict"], 0) + 1
    kinds = {}
    for module in modules:
        kinds[module["kind"]] = kinds.get(module["kind"], 0) + 1

    return {
        "schemaVersion": 1,
        "at": now_iso(),
        "sources": {"tree": tree_source, "bus": bus_source, "host": host_process,
                    "ledger": ledger.report() if ledger is not None else None},
        # WHAT HAS ACCUMULATED. Absent when there is no standing watch, rather
        # than zeroed: a thickness of 0 and no thickness at all are different
        # claims, and only one of them means the node has been quiet.
        "dough": watch.dough() if watch is not None else None,
        "departed": watch.dough()["departedTopics"] if watch is not None else [],
        "flips": ledger.recent_flips() if ledger is not None else [],
        "tmog_log": ledger.tmog_log() if ledger is not None else [],
        "vocabulary": VERDICTS,
        "counts": counts,
        "kinds": kinds,
        "disagreements": disagreements,
        "modules": modules,
    }


def main() -> int:
    """Standalone: the same document `agent_supervision.py` serves, on stdout.

    Runnable on its own so the census can be checked against a bench without
    the supervisor in the way -- and so a failure here is attributable to this
    file rather than to the process that mounts it.
    """
    import argparse
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--host", default=os.environ.get("MQTT_HOST", "127.0.0.1"))
    parser.add_argument("--port", type=int, default=int(os.environ.get("MQTT_PORT", "1883")))
    parser.add_argument("--observe", type=float, default=OBSERVE_SECONDS)
    parser.add_argument("--summary", action="store_true", help="one line per module")
    arguments = parser.parse_args()

    document = census(arguments.host, arguments.port, observe=arguments.observe)
    if not arguments.summary:
        print(json.dumps(document, indent=2))
        return 0

    tree = document["sources"]["tree"]
    print("tree %s · %s module(s), %s with a config.ini · walk rules from %s" % (
        tree.get("path") or "UNREADABLE",
        tree.get("modules", "?"),
        tree.get("modulesPublishable", "?"),
        (tree.get("walkRules") or {}).get("from") or "NOWHERE — broker.rs not found, walk unbounded"))
    if tree.get("kindPrefixDrift"):
        print("  ⚠ kind prefixes differ from broker.rs: %s" % tree["kindPrefixDrift"])
    if tree.get("stackPlaneDrift"):
        print("  ⚠ stack planes differ from broker.rs: %s" % tree["stackPlaneDrift"])
    print("bus %s (%s topics) · %s" % (
        document["sources"]["bus"]["broker"],
        document["sources"]["bus"]["topics"],
        "reachable" if document["sources"]["bus"].get("reachable") else
        document["sources"]["bus"].get("error", "unreachable")))
    for module in document["modules"]:
        print("%-12s %-10s %-16s %s" % (
            module["kind"], module["verdict"], module["token"], module["because"][:96]))
    print("\n%d disagreement(s):" % len(document["disagreements"]))
    for entry in document["disagreements"]:
        print("  · [%s] %s — %s" % (entry["kind"], entry["module"], entry["contradictedBy"]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
