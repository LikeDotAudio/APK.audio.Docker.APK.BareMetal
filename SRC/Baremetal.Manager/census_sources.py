# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The census's sources: the crate tree on disk and what the bus carries.

Split out of protocol_census.py (ROAD-3756), which re-exports every name
here, so `protocol_census.<name>` answers as before.
"""
from __future__ import annotations

import os
import time

import bus_client
from bus_client import MQTT_AVAILABLE
from census_layout import (
    KIND_PREFIXES,
    NEVER_A_GROUP,
    OBSERVE_SECONDS,
    PROTOCOL_ROOT,
    PUBLISHER_TOPICS,
    STACK_PLANES,
    STACK_SOURCE,
    TREE_PATHS,
    module_walk_rules,
)



# -- source 1: the tree --------------------------------------------------------

def split_folder(name: str):
    """`Discovery:mdns` -> ('discovery', 'mdns'). The prefix decides the KIND.

    BOTH SEPARATORS, and the rightmost split wins nothing -- the FIRST is
    taken, because `Protocol-AVB-Milan` is one module named `AVB-Milan` and not
    a module named `Milan` under a prefix of `Protocol-AVB`. A colon is as
    valid a separator as a hyphen here: the 2026-09-04 rename moved four
    prefixes onto `:` while leaving the rest on `-`, so a reader that knew only
    one of them would see half the tree.

    Returns (kind, token, prefix) with kind None when the prefix is not in the
    taxonomy -- the caller decides what to do about that, and it is not
    "pretend the folder is not there".

    A STACK NAME FIRST: `PLUGIN.DANTE` -> ('plugin', 'DANTE', 'PLUGIN'); the older
    `PLUGIN:DANTE` and `APK:plugin:DANTE` spellings read the same way.
    Its token follows the plane, not the first colon; see `STACK_PLANES`.
    """
    head, _, token = name.removeprefix("APK:").replace(":", ".").partition(".")
    if token.strip():
        plane = STACK_PLANES.get(head.strip().lower())
        if plane is not None:
            return plane, token.strip(), head
    best = None
    for separator in ("-", ":"):
        index = name.find(separator)
        if index > 0 and index < len(name) - 1:
            if best is None or index < best[0]:
                best = (index, separator)
    if best is None:
        return None, name, ""
    prefix, token = name.split(best[1], 1)
    return KIND_PREFIXES.get(prefix.strip().lower()), token.strip(), prefix.strip()


def read_ini(path: str):
    """config.ini as (title, [(section, {key: value}), ...]) — not configparser.

    Hand-parsed because two things configparser throws away are wanted here.
    The FIRST COMMENT LINE is the module's title, and it is the best short
    description of most of these crates that exists in the repository. And the
    SECTION ORDER matters: the first section is what the crate calls itself,
    which is not always what its folder is called, and the gap between those
    two names is the defect this file was written to find.
    """
    title, sections, current = None, [], None
    try:
        with open(path, encoding="utf8") as handle:
            for line in handle:
                line = line.strip()
                if not line:
                    continue
                if line.startswith("#"):
                    if title is None:
                        title = line.lstrip("# ").strip() or None
                    continue
                if line.startswith("[") and line.endswith("]"):
                    current = (line[1:-1].strip(), {})
                    sections.append(current)
                    continue
                if "=" in line and current is not None:
                    key, value = line.split("=", 1)
                    current[1][key.strip()] = value.strip()
    except OSError:
        return None, []
    return title, sections


def publisher_topic(folder_token: str, sections):
    """The topic `ORCHESTRATOR.hunter.VISA/src/mqtt.rs` DERIVES for this folder.

    Modelled line for line rather than guessed, because the derivation is the
    finding. Since 2026-09-05 mqtt.rs does:

        let token = conf.sections().find(|s| s.eq_ignore_ascii_case(proto))?;
        let topic = conf.section(token).get("topic")
                        .unwrap_or(default APK.audio/System/Protocols/<token>);

    THE FOLDER GIVES THE TOKEN AND THE SECTION GIVES ITS SPELLING. `Audio:AES70`
    holds `[aes70]` and its agent publishes to `.../aes70`. The publisher used to
    look the section up under the FOLDER's own casing, miss, and take the same
    branch a section carrying no `topic` key takes -- so the default supplied
    `.../AES70` beside the agent's own topics, and MQTT topics are case-sensitive.
    Four modules were split in two that way and nothing errored.

    A folder that NO section names is not published from defaults any more. Such
    a file describes some other module -- `Audio:MILAN` carries `[avb]`, verbatim,
    because it is a copy of `Audio:AVB` -- so its `enabled` flag is not this
    module's, and inventing `.../MILAN` for it put a retained `status = online` on
    the bus under a name nothing else used.

    FAILING A NAMED SECTION, THE ONE SECTION THAT DECLARES ITS OWN `topic`
    describes the folder (NODE.BareMetal 5229192, mqtt.rs `module_topic`).
    LIB.SNMP is `[lib_snmp]` with `topic = .../lib_snmp`, so its disabled status
    stays off PLUGIN.SNMP's `snmp` root, and the orchestrator publishes
    `Protocols/lib_snmp` for it; a census without the fallback skipped it. Two
    such sections, or none, still describe nothing.

    Returns (topic, section_name), with `section_name` None when the publisher
    skips the folder. The topic is still returned in that case, because it is the
    address a reader would look under and saying "nothing is there" needs a name.
    """
    for name, keys in sections:
        if name.lower() == folder_token.lower():
            return (keys.get("topic") or "%s/%s" % (PROTOCOL_ROOT, name)), name
    declared = [(name, keys) for name, keys in sections if "topic" in keys]
    if len(declared) == 1:
        name, keys = declared[0]
        return (keys["topic"] or "%s/%s" % (PROTOCOL_ROOT, name)), name
    return ("%s/%s" % (PROTOCOL_ROOT, folder_token)), None


def read_tree():
    """Every module the node has on disk, from the first root that holds any.

    "Holds any" rather than "exists": after the 2026-09-04 flattening, several
    of the candidate roots still exist as directories and hold no modules at
    all. Choosing the first that EXISTS would have picked an empty one and
    reported a bench with no protocols on it, which is the failure mode this
    file was written to end rather than to join.
    """
    searched, chosen, modules, unclassified = [], None, [], []
    for root in [p for p in TREE_PATHS if p]:
        if root in searched:
            continue
        searched.append(root)
        if not os.path.isdir(root):
            continue
        rules = module_walk_rules(root)
        found, strays = scan_root(root, rules)
        if found:
            chosen, modules, unclassified = root, found, strays
            break

    if chosen is None:
        return {"path": None, "readable": False, "searched": searched,
                "error": "no directory holding `<Kind><sep><token>/config.ini` modules"}, []

    # `modules` is every crate this walk found; `modulesPublishable` is the
    # subset with a `config.ini`, which is what `broker::module_dirs` counts
    # and therefore the number the two instruments must agree on. The difference
    # is the kind-prefixed folders that have fallen out of the publish set --
    # reported here on purpose, and invisible to the orchestrator by definition.
    publishable = sum(1 for m in modules if m["declared"]["configPath"])
    source = {"path": chosen, "readable": True, "modules": len(modules),
              "modulesPublishable": publishable,
              "searched": searched, "kindPrefixes": sorted(set(KIND_PREFIXES)),
              # Where the walk came from, so a reader of the document can tell a
              # census that followed the Rust walk rules from one that could not find it.
              "walkRules": rules}
    # THE PREFIX SETS ARE READ AGAINST EACH OTHER, which is the claim both files'
    # headers make about each other in as many words. A prefix in one and not the
    # other is a module one of them can see and the other reports as missing, so
    # the difference is written into the document rather than left to be noticed.
    if rules.get("from"):
        mine = set(KIND_PREFIXES)
        theirs = {name.lower() for name in rules["kindPrefixes"]}
        if mine != theirs:
            source["kindPrefixDrift"] = {
                "onlyInCensus": sorted(mine - theirs),
                "onlyInBrokerRs": sorted(theirs - mine),
                "brokerRs": rules["from"],
            }
        mine_planes = set(STACK_PLANES)
        theirs_planes = {name.lower() for name in rules.get("stackPlanes", [])}
        if mine_planes != theirs_planes:
            source["stackPlaneDrift"] = {
                "onlyInCensus": sorted(mine_planes - theirs_planes),
                "onlyInBrokerRs": sorted(theirs_planes - mine_planes),
                "brokerRs": rules["from"],
            }
    if unclassified:
        # Surfaced rather than counted: a crate carrying a config under a
        # prefix the taxonomy does not name is either a new kind that belongs
        # here or a folder that should not look like one, and both are things
        # a person decides. Reporting it is how the decision gets made at all.
        source["unclassified"] = unclassified
    return source, modules


def scan_root(root: str, rules: dict = None):
    """Every module `root` carries, at every depth `broker::module_dirs` walks.

    A DEPTH, NOT A LIST OF NAMED TREES -- the rule `broker::module_dirs`
    holds, taken from that file at run time by `module_walk_rules` rather than
    written out again here. A directory with a recognised kind prefix AND a
    `config.ini` is a module; every other directory is a GROUP and is descended
    into until the depth limit. Sorted at every level, modules ahead of the
    groups beside them, so this file and the orchestrator list the same crates
    in the same order.

    It walked exactly two named depths -- the node root and `Vendors/<v>/` --
    until PLAN-951.01. That was true of `module_dirs` when it was written and
    stopped being true on 2026-09-07, and the sentence claiming they agreed
    outlived the agreement by three days.
    """
    if rules is None:
        rules = module_walk_rules(root)
    limit = rules.get("maxModuleDepth")
    modules, unclassified = [], []

    def descend(directory: str, depth: int):
        groups = scan_directory(directory, modules, unclassified)
        if limit is not None and depth + 1 >= limit:
            return
        for group in groups:
            descend(group, depth + 1)

    descend(root, 0)
    return modules, unclassified


def scan_directory(root: str, modules: list, unclassified: list):
    """The modules directly under `root`, appended to the two lists given.

    Returns the GROUPS beside them, in sorted order, for the caller to descend
    into: everything that is not a module, which is the same partition
    `broker::module_dirs` makes. A kind-prefixed folder with no `config.ini`
    is both -- reported here as a module that fell out of the publish set, and
    handed back as a group, because that is what `is_module` calls it.
    """
    groups = []
    # A POD IS READ ONLY THROUGH ITS MODULE STACKS -- the filter
    # `broker::module_dirs` applies. The pod also holds the static site, whose
    # `APK:OS/Footer/clock-faces` is a kind-prefixed name inside the depth bound,
    # and `APK:audio:komand` / `APK:YoControl`, which are not modules by plane.
    in_pod = os.path.basename(root).startswith(("POD.", "POD:"))
    for listed in sorted(os.listdir(root)):
        folder = os.path.join(root, listed)
        if not os.path.isdir(folder):
            continue
        if in_pod and split_folder(listed)[2] not in ["APK:" + plane for plane in STACK_PLANES]:
            continue
        # A stack's `SRC/` is known by the stack's name -- `APK:plugin:DANTE/SRC`
        # is the module `APK:plugin:DANTE` -- which is `broker::module_name`.
        name = os.path.basename(root) if listed == STACK_SOURCE else listed
        if not (listed.startswith(".") or listed in NEVER_A_GROUP):
            ini = os.path.join(folder, "config.ini")
            kind_of, _, _ = split_folder(name)
            if not (kind_of is not None and os.path.isfile(ini)):
                groups.append(folder)
        ini_path = os.path.join(folder, "config.ini")
        kind, folder_token, prefix = split_folder(name)

        # THE STACK FOLDER ITSELF IS A GROUP ON A CHECKOUT. Its crate is its
        # `SRC/`, reached on the next level down; reporting the stack as a module
        # with no config.ini would name every plugin twice, once as missing. The
        # image is the exception: it stages `APK:plugin:DANTE/config.ini` with no
        # `SRC/` between, and that folder is the module.
        if listed != STACK_SOURCE and prefix.startswith("APK:") and not os.path.isfile(ini_path):
            continue
        # And a stack `SRC/` that is not a crate is a group of vendor crates
        # (`APK:plugin:APPLETV/SRC/Discovery.AppleTV`), not a module without a
        # config: the missing-config report is for a crate, so it needs a manifest.
        if (listed == STACK_SOURCE and not os.path.isfile(ini_path)
                and not os.path.isfile(os.path.join(folder, "Cargo.toml"))):
            continue

        if kind is None:
            if os.path.isfile(ini_path) and os.path.isfile(os.path.join(folder, "Cargo.toml")):
                unclassified.append({
                    "folder": name, "prefix": prefix or None,
                    "why": "a crate with a config.ini under a prefix the taxonomy"
                           " does not name; it is published by nothing and reported"
                           " by nothing else",
                })
            continue

        if not os.path.isfile(ini_path):
            # A module folder with no config.ini is skipped by the config
            # publisher entirely, so it has no bus presence by construction.
            # Reported rather than dropped: a crate that fell out of the
            # publish set is the exact silence this file exists to break.
            modules.append({
                "token": folder_token, "folder": name, "kind": kind,
                "title": None, "sectionToken": None, "sections": [],
                "declared": {"configPath": None, "enabled": None,
                             "topic": "%s/%s" % (PROTOCOL_ROOT, folder_token),
                             "topicDeclared": False, "sectionFound": False,
                             "published": False, "keys": {},
                             "note": "no config.ini; the config publisher skips this folder"},
            })
            continue

        title, sections = read_ini(ini_path)
        topic, publisher_section = publisher_topic(folder_token, sections)
        section_found = publisher_section is not None

        # WHICH SECTION IS THE CRATE'S OWN, and it is not simply the first.
        # `Protocol-RS232/config.ini` opens with `[mqtt]` -- a broker overlay
        # that the file's own header explains -- and carries `[rs232]` further
        # down, which is the section naming this module. Taking the first made
        # RS232 the mqtt crate's twin and reported one module's devices under
        # another's name. So the section whose name matches the folder token
        # case-insensitively wins, and the first is only the fallback.
        section_token, keys = None, {}
        for section_name, section_keys in sections:
            if section_name.lower() == folder_token.lower():
                section_token, keys = section_name, dict(section_keys)
                break
        else:
            if sections:
                section_token, keys = sections[0][0], dict(sections[0][1])
        if section_found:
            # The section the publisher reads is the crate's own -- the named
            # one, or the one that declares a topic (`publisher_topic`).
            section_token = publisher_section
            keys = dict(next(k for n, k in sections if n == publisher_section))

        enabled = keys.get("enabled")
        modules.append({
            "token": folder_token,
            "folder": name,
            "kind": kind,
            "title": title,
            # What the crate calls itself. Carried beside the folder token
            # because where they differ, the bus is split in two.
            "sectionToken": section_token,
            "sections": [name for name, _ in sections],
            "declared": {
                "configPath": ini_path,
                "enabled": None if enabled is None else enabled.lower() == "true",
                "topic": topic,
                "topicDeclared": section_found and "topic" in keys,
                "sectionFound": section_found,
                # Whether the config publisher writes anything AT ALL about this
                # folder. False is not a degraded True: mqtt.rs skips a folder no
                # section names rather than publishing it from defaults, so
                # `topic` below is an address to look under, not one anything
                # wrote to.
                "published": section_found,
                "keys": keys,
            },
        })
    return groups


# -- source 2: the bus ---------------------------------------------------------

def read_bus(host: str, port: int, observe: float = OBSERVE_SECONDS, watch=None):
    """Every retained topic under the protocol root, as {topic: payload}.

    Retained delivery is the whole mechanism: the broker replays the retained
    set on subscribe, so what comes back is the standing state of the tree and
    not a sample of live chatter. Live chatter arriving during the settle is
    kept too — it is the same evidence, more recent.

    TWO WAYS IN, and the difference is who holds the connection. Given a
    `bus_watch.BusWatch` this reads its map and returns AT ONCE: the
    subscription is already open and has been since the node booted, so there
    is nothing to settle and the answer is as current as the last delivery.
    Given nothing it does what it always did — connect, settle, disconnect —
    because this file must still run standalone against a bench with no
    supervisor in the way, and that is stated in `main()`.

    The standing path is strictly better evidence and it is still optional:
    a watch that cannot reach the broker reports `reachable: false` through
    the same key, so a caller cannot tell the two failures apart and does not
    have to.
    """
    if watch is not None:
        return watch.bus_source(), watch.protocol_topics()

    document = {"broker": "%s:%d" % (host, port), "reachable": False,
                "mode": "settle", "observedSeconds": observe, "topics": 0}
    if not MQTT_AVAILABLE:
        document["error"] = "paho-mqtt is not installed in this image"
        return document, {}

    seen = {}
    try:
        client = bus_client.new_client()
    except Exception as failure:                      # noqa: BLE001
        document["error"] = "mqtt client: %s" % failure
        return document, {}

    def on_message(_client, _userdata, message):
        seen[message.topic] = message.payload.decode("utf8", "replace")

    client.on_message = on_message
    try:
        client.connect(host, port, keepalive=30)
    except OSError as failure:
        document["error"] = "no answer from broker: %s" % failure
        return document, {}

    client.subscribe("%s/#" % PROTOCOL_ROOT, qos=0)
    client.loop_start()
    time.sleep(observe)
    client.loop_stop()
    try:
        client.disconnect()
    except OSError:
        pass

    document["reachable"] = True
    document["topics"] = len(seen)
    return document, seen


def index_bus(seen: dict):
    """Group retained topics by case-folded token, keeping every spelling.

    Returns {folded: {"spellings": {spelling: {...}}}} so the AppleTV/appletv
    split survives into the report instead of being flattened away here.
    """
    grouped = {}
    prefix = PROTOCOL_ROOT + "/"
    for topic, payload in seen.items():
        if not topic.startswith(prefix):
            continue
        rest = topic[len(prefix):].split("/")
        if not rest or not rest[0]:
            continue
        spelling, tail = rest[0], rest[1:]
        entry = grouped.setdefault(spelling.lower(), {"spellings": {}})
        record = entry["spellings"].setdefault(spelling, {
            "publisherTopics": {}, "agent": {}, "devices": {},
            "otherTopics": {}, "deviceTopicCount": 0,
        })
        if len(tail) == 1 and tail[0] in PUBLISHER_TOPICS:
            record["publisherTopics"][tail[0]] = payload
        elif tail and tail[0] == "Agent":
            record["agent"]["/".join(tail[1:]) or "state"] = payload
        elif tail and tail[0] == "Device" and len(tail) >= 2:
            # Everything between `Device/` and the leaf field IS the device;
            # see the contract on non-uniform depth.
            device = "/".join(tail[1:-1]) if len(tail) >= 3 else tail[1]
            field = tail[-1] if len(tail) >= 3 else ""
            fields = record["devices"].setdefault(device, {})
            if field:
                fields[field] = payload
            record["deviceTopicCount"] += 1
        else:
            record["otherTopics"]["/".join(tail)] = payload
    return grouped
