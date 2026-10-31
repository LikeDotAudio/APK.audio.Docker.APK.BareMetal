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

# Where the crate folders are, in the order they are tried. FOUR ENTRIES AND
# NOT ONE, because this tree moves: `ComProtocols/` was under `backend/` until
# 2026-09-04, then beside it, and then dissolved entirely with its crates
# lifted to the top of `APK:BareMetal/`. Each of those was a silent
# breakage for something -- see `broker::protocol_token`, which still names
# three prefixes and loses a folder the moment one is renamed out of the set.
# A path here that no longer exists costs one `isdir` and is skipped; a path
# missing from here costs the whole plane, so the list is long on purpose and
# `APK_COMPROTOCOLS` overrides all of it.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import node_paths

TREE_PATHS = [
    os.environ.get("APK_COMPROTOCOLS", ""),
    # The pod every plugin and library stack is its own repository in, on a
    # checkout. `None` in the image, where it would otherwise be `/`.
    node_paths.POD_DIRECTORY or "",
    node_paths.PLUGINS_WORKSPACE if hasattr(node_paths, "PLUGINS_WORKSPACE") else os.path.join(node_paths.PROTOCOL_WORKSPACE, "PLUGINS"),
    node_paths.PROTOCOL_WORKSPACE,
    "/app/APK:DOCKERS/APK:BareMetal/PLUGINS",
    "/app/APK:DOCKERS/APK:BareMetal",
    "/app/BareMetal/PLUGINS",
    "/app/BareMetal",
]

# The root every protocol topic hangs from. One copy, and the same string
# `Core/ORCHESTRATOR.hunter.VISA/src/mqtt.rs` defaults to.
PROTOCOL_ROOT = bus_client.PROTOCOL_ROOT  # from apkaudio_contracts (BM-06)

# THE TAXONOMY, and the one copy of it in this file. A module is a directory
# whose name is `<prefix><separator><token>`, and the prefix says what kind of
# module it is: `Discovery:mdns` is a discovery mechanism, `Audio:Dante` is a
# transport, `CLOCK:PTP` is a clock, `Protocol-snmp` is a control protocol.
#
# CLOSED, and that is a decision rather than an oversight -- the folder prefix
# is the only thing in the tree that distinguishes a protocol crate from
# `contracts/`, `Core/`, `Vendors/` or `Storage:MQTT/`, all of which sit
# beside them and two of which carry a `config.ini` of their own.
#
# AN UNKNOWN PREFIX IS REPORTED, NEVER DROPPED. A directory carrying both a
# `config.ini` and a `Cargo.toml` under a prefix not named here is a crate this
# taxonomy does not cover, and it is listed in the document as `unclassified`.
# That is the whole difference between this and `protocol_token`: adding a
# prefix there and forgetting to add it somewhere else makes a module vanish,
# and the vanishing is what nobody sees.
KIND_PREFIXES = {
    "protocol": "protocol",
    "discovery": "discovery",
    "audio": "audio",
    "clock": "clock",
    # The two spellings `broker::protocol_token` still accepts. Kept so a
    # bench that has not taken the rename reads the same as one that has.
    "apkaudio": "protocol",
    "oacom": "protocol",
}

# THE STACK PLANES, the second half of the taxonomy. Every plugin and library is
# its own repository now, named `APK:<plane>:<NAME>` with its crate in `SRC/`, and
# that name has no `<Kind><sep>` prefix at all -- split at the first colon it is
# `APK` and a token of `PLUGIN.DANTE`, which no kind names. So the plane is the
# kind and the token follows the SECOND colon. `broker::STACK_PLANES` is the
# set of record; `module_walk_rules` reads it and the difference is reported.
STACK_PLANES = {
    "plugin": "plugin",
    "lib": "library",
}

# The half of a stack its sources are in. A module folder named this is known by
# its stack's name, as `broker::module_name` has it.
STACK_SOURCE = "SRC"

# The three the config publisher writes about every folder it can read. Named
# here once; see the contract above for why they are not evidence.
PUBLISHER_TOPICS = ("config", "status", "host")

# THE WALK RULES ARE READ OUT OF `broker/modules/rules.rs`, NOT COPIED INTO THIS FILE.
#
# `Vendors` used to be named here, and the walk was `the node root, plus the one
# folder called Vendors`. `broker::module_dirs` stopped being that on
# 2026-09-07 -- it became a descent through GROUP folders to `MAX_MODULE_DEPTH`
# -- and this file did not move with it, so the 15 crates under `Protocol/`, the
# 3 under `AUDIO/` and the 1 under `CLOCK/` became invisible here. Not reported
# missing: INVISIBLE. A directory whose modules went one level down reads
# exactly like a directory that never had any, which is the silence PLAN-403.01
# was carved from and PLAN-951.01 found a second time. Measured 2026-09-10:
# `--summary` said 11 modules and the tree held 29, and six of the eighteen
# turned up on the other side of the document as `on-the-bus-not-in-the-tree`.
#
# A named tree is what broke, so there is no named tree any more, and the depth
# and the taxonomy are read from the Rust at run time rather than kept a third
# time here.
#
# TWO SPELLINGS OF THE CRATE. It is `Core/ORCHESTRATOR.hunter.VISA/`, and the
# one-name constant here still said `Core/orchestrator/` -- which found no
# `broker.rs`, returned `from: None`, and walked UNBOUNDED without a word. Current
# name first.
#
# AND THE FILE MOVED TOO (PLAN-3347.01): `broker.rs` became the `broker/` module
# and the three constants read here live in `broker/modules/rules.rs`. That path
# is first; the two `broker.rs` spellings stay as fallbacks for an older checkout.
BROKER_RS_CANDIDATES = (
    os.path.join("Core", "ORCHESTRATOR.hunter.VISA", "src", "broker", "modules", "rules.rs"),
    os.path.join("Core", "ORCHESTRATOR.hunter.VISA", "src", "broker.rs"),
    os.path.join("Core", "orchestrator", "src", "broker.rs"),
)
BROKER_RS = BROKER_RS_CANDIDATES[0]

# Never descended into. None of these can be a module folder -- a module needs a
# kind prefix and a `config.ini` -- and none can contain one, so skipping them
# cannot change the answer, only the time it takes to reach it.
NEVER_A_GROUP = ("target", "node_modules", "__pycache__")


def broker_rs_paths(root: str = ""):
    """Where the walk rules' Rust file might be (`broker/modules/rules.rs`, or
    `broker.rs` in an older checkout), nearest first.

    Beside this file in a checkout; under the tree being scanned otherwise. The
    census is run from both.
    """
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    for relative in BROKER_RS_CANDIDATES:
        yield os.path.join(here, relative)
    if root:
        for relative in BROKER_RS_CANDIDATES:
            yield os.path.join(root, relative)


def module_walk_rules(root: str = ""):
    """The Rust walk constants (`broker/modules/rules.rs`), read from the Rust.

    HARD-FAILS ON A SHAPE THAT NO LONGER PARSES rather than defaulting. A
    default here would be this file quietly walking by its own rules again,
    which is the whole defect: the two instruments are read against each other,
    so a difference between them has to be loud or it is worthless.

    Returns `from: None` when no rules file can be found at all -- an image
    that ships no Rust sources -- and the walk is then UNBOUNDED. That errs
    towards a superset on purpose: a folder this file reports and the
    orchestrator does not is a visible disagreement, and a folder it silently
    drops is the thing nobody sees.
    """
    for path in broker_rs_paths(root):
        if not os.path.isfile(path):
            continue
        with open(path, encoding="utf-8") as handle:
            text = handle.read()
        depth = re.search(r"const\s+MAX_MODULE_DEPTH\s*:\s*usize\s*=\s*(\d+)\s*;", text)
        block = re.search(r"const\s+KIND_PREFIXES\s*:\s*\[&str;\s*\d+\]\s*=\s*\[([^\]]*)\]", text)
        names = re.findall(r'"([^"]+)"', block.group(1)) if block else []
        planes_block = re.search(r"const\s+STACK_PLANES\s*:\s*\[&str;\s*\d+\]\s*=\s*\[([^\]]*)\]", text)
        planes = re.findall(r'"([^"]+)"', planes_block.group(1)) if planes_block else []
        if not depth or not names or not planes:
            raise SystemExit(
                "protocol_census: %s no longer declares the walk rules in the shape "
                "this file reads -- expected `const MAX_MODULE_DEPTH: usize = N;` and "
                "`const KIND_PREFIXES: [&str; N] = [..];` and `const STACK_PLANES: [&str; N] = [..];`. "
                "Fix the reader rather than "
                "copying the values back into the census: two walks that disagree "
                "silently is the defect both files exist to prevent." % path)
        return {"from": path, "maxModuleDepth": int(depth.group(1)), "kindPrefixes": names,
                "stackPlanes": planes}
    return {"from": None, "maxModuleDepth": None,
            "kindPrefixes": sorted(set(KIND_PREFIXES)), "stackPlanes": sorted(STACK_PLANES)}

# How long to hold the subscription open. Retained messages are delivered at
# once on SUBACK, so this is a settle time and not a sample window; it is long
# enough that a slow broker is not read as an empty one.
OBSERVE_SECONDS = float(os.environ.get("APK_CENSUS_OBSERVE", "3.0"))


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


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


# -- the join ------------------------------------------------------------------

# The vocabulary of a verdict. Closed, and every member is a statement about
# EVIDENCE rather than about health, because "healthy" is the word that let
# `status = online` be published for a crate that does not run.
VERDICTS = {
    "live": "the module itself published under its own topic",
    "announced-only": "only the three topics the config publisher writes exist",
    "absent": "nothing retained under this module's topic at all",
    "disabled": "config.ini turns this module off",
    "unknown": "the broker did not answer, so runtime cannot be read",
}


def merge_spellings(entry):
    """One module's bus presence, however many spellings carry it.

    Kept as a merge rather than a choice: the status lives under one spelling
    and the devices under another, and a reader that picked either would be
    reporting half a module as if it were the whole.
    """
    merged = {"publisherTopics": {}, "agent": {}, "devices": {},
              "otherTopics": {}, "deviceTopicCount": 0}
    for record in entry["spellings"].values():
        merged["publisherTopics"].update(record["publisherTopics"])
        merged["agent"].update(record["agent"])
        merged["devices"].update(record["devices"])
        merged["otherTopics"].update(record["otherTopics"])
        merged["deviceTopicCount"] += record["deviceTopicCount"]
    return merged


def bus_keys(module):
    """The case-folded bus spellings this module could be publishing under.

    TWO, not one, and they are not interchangeable. The folder token is where
    the config publisher put `/status`; the section token is what the crate
    calls itself and therefore where a running agent puts its devices. Looking
    up only one is how a reader ends up believing `AVB-Milan` is a silent
    module and `avb` is an unexplained stranger on the bus, when they are one
    module seen through two names.
    """
    keys = [module["token"].lower()]
    section = (module.get("sectionToken") or "").lower()
    # A section name that is ANOTHER MODULE'S folder token is not this module's
    # second name — it is a copy-pasted header, and following it would make this
    # module absorb that module's devices. `Protocol-RS232` opens with `[mqtt]`;
    # without this guard RS232 reports Protocol-mqtt's bus presence as its own,
    # which is the exact class of falsehood the file exists to catch. Flagged in
    # `census()` and reported separately.
    if section and section not in keys and not module.get("sectionCollides"):
        keys.append(section)
    return keys


def assess(module, grouped, bus_reachable, host_process):
    """Fill in a module's `observed`, `discovery`, `verdict` and `because`.

    The order of the branches is the argument: what is DECLARED off needs no
    runtime evidence, what cannot be read is unknown rather than absent, and
    positive evidence is only ever the module's OWN traffic.
    """
    entries = [(key, grouped[key]) for key in bus_keys(module) if key in grouped]
    spellings = sorted({s for _, e in entries for s in e["spellings"]})
    merged = None
    if entries:
        merged = {"publisherTopics": {}, "agent": {}, "devices": {},
                  "otherTopics": {}, "deviceTopicCount": 0}
        for _, entry in entries:
            part = merge_spellings(entry)
            merged["publisherTopics"].update(part["publisherTopics"])
            merged["agent"].update(part["agent"])
            merged["devices"].update(part["devices"])
            merged["otherTopics"].update(part["otherTopics"])
            merged["deviceTopicCount"] += part["deviceTopicCount"]

    own_topics = 0
    observed = {
        "spellings": spellings,
        "retainedStatus": None, "retainedHost": None,
        "agent": {}, "devices": 0, "deviceTopics": 0,
        "ownTopics": 0, "ownTopicNames": [], "deviceNames": [],
    }
    if merged is not None:
        observed["retainedStatus"] = merged["publisherTopics"].get("status")
        observed["retainedHost"] = merged["publisherTopics"].get("host")
        observed["agent"] = merged["agent"]
        observed["devices"] = len(merged["devices"])
        observed["deviceTopics"] = merged["deviceTopicCount"]
        observed["deviceNames"] = sorted(merged["devices"])[:12]
        own_topics = merged["deviceTopicCount"] + len(merged["agent"]) + len(merged["otherTopics"])
        observed["ownTopics"] = own_topics
        observed["ownTopicNames"] = sorted(
            ["Agent/%s" % k for k in merged["agent"]] + list(merged["otherTopics"])
        )[:12]
    module["observed"] = observed

    # The discovery mechanism, as the module itself reports it. `Agent/detail`
    # is a free-text sentence the crate writes about what it is doing right now
    # -- "browsing _services._dns-sd._udp.local.", "2 UDP port(s), L2 yes" --
    # and it is the only measured account of a mechanism anywhere in the tree.
    # Three of the running agents publish it; the rest get `reported: false`,
    # which is a fact about those agents and not a gap in this report.
    agent = observed["agent"]
    module["discovery"] = {
        "reported": bool(agent),
        "state": agent.get("state"),
        "detail": agent.get("detail"),
        "interfaces": [i for i in (agent.get("interface") or "").split(",") if i],
        # What the config FILE says the mechanism looks for, which is a
        # declaration and not an observation -- kept apart from the three
        # fields above for that reason.
        "declaredParameters": {k: v for k, v in module["declared"]["keys"].items()
                               if k not in ("enabled", "topic")},
    }

    if module["declared"].get("enabled") is False:
        module["verdict"] = "disabled"
        module["because"] = "%s sets enabled = false" % module["declared"]["configPath"]
    elif not bus_reachable:
        module["verdict"] = "unknown"
        module["because"] = "the broker did not answer; nothing about runtime was measured"
    elif own_topics > 0:
        module["verdict"] = "live"
        parts = []
        if observed["devices"]:
            parts.append("%d device%s" % (observed["devices"], "" if observed["devices"] == 1 else "s"))
        if agent.get("state"):
            parts.append("Agent/state = %s" % agent["state"])
        if not parts:
            parts.append("%d topic%s" % (own_topics, "" if own_topics == 1 else "s"))
        module["because"] = "the module published %s under %s" % (
            " and ".join(parts), "/".join(spellings) or module["declared"]["topic"])
    elif merged is not None:
        module["verdict"] = "announced-only"
        claim = observed["retainedStatus"]
        module["because"] = (
            "the config publisher wrote %s about this module and the module wrote"
            " nothing; %s" % (
                ", ".join("/" + t for t in sorted(merged["publisherTopics"])) or "nothing",
                "its retained status says %r, which mqtt.rs assigns from a list rather"
                " than measuring" % claim if claim else "there is no retained status",
            )
        )
    else:
        module["verdict"] = "absent"
        if module["declared"].get("published", True):
            module["because"] = "no retained topic under %s" % module["declared"]["topic"]
        else:
            # ABSENT FOR A DIFFERENT REASON, AND THE REASON IS THE FINDING. The
            # module is not quiet -- it was never published about. Reporting it
            # as "nothing under <topic>" would send a reader to look at a bus
            # that was never asked to carry it.
            path = module["declared"]["configPath"]
            module["because"] = (
                "the config publisher skips this folder: %s, so nothing describes it"
                " and nothing is retained under %s either"
                % ("%s names no section for it" % path if path else "it has no config.ini",
                   module["declared"]["topic"]))

    # `hosted` is deliberately separate from the verdict. Every protocol crate
    # runs as a THREAD inside the orchestrator, so a stopped orchestrator makes
    # every module's live evidence stale at once -- but retained topics survive
    # the process that wrote them, so a module can read `live` off a bus that is
    # remembering a dead agent. Naming the host lets a reader see that.
    module["hosted"] = host_process
    return module


def find_disagreements(modules, grouped, tree_readable=True):
    """Where two sources say different things about the same module.

    This is the output the report exists for. Each entry names the claim, the
    source that made it, and the observation that contradicts it. NONE of them
    is resolved here: resolving a disagreement by choosing a winner, without
    saying a choice was made, is precisely how `status = online` came to be
    published for crates that do not run.
    """
    found = []
    for module in modules:
        token, observed = module["token"], module.get("observed", {})
        claim = observed.get("retainedStatus")
        section = module.get("sectionToken")
        entries = {key: grouped[key] for key in bus_keys(module) if key in grouped}

        # 1. The module answers to two names. MQTT TOPICS ARE CASE-SENSITIVE,
        #    so `AppleTV/status` and `appletv/Device/…` are two unrelated
        #    topics to every subscriber on the bus even though the two words
        #    differ only in shift. The trigger is therefore the EXACT strings —
        #    an earlier version of this check compared them case-folded, agreed
        #    with itself, and reported one split where there were four.
        if section and section != token and module.get("sectionCollides"):
            found.append({
                "module": token, "kind": "section-names-another-module",
                "claim": "the [%s] section in this file configures %s" % (section, token),
                "source": module["declared"]["configPath"],
                "contradictedBy": "[%s] is the folder token of a different module"
                                  " in the same tree" % section,
                "detail": "mqtt.rs looks the section up by folder name, so nothing in"
                          " this file is read: no enabled flag, no topic, no parameters."
                          " The folder is skipped rather than published from defaults --"
                          " it published `status = online` under a name nothing else used"
                          " until 2026-09-05 -- so this module has no bus presence at all"
                          " and every key in the file is dead. Which of the two folders"
                          " survives is a naming decision plus a deletion; see PLAN-340.01.",
            })
        elif not module["declared"].get("published", True) and module["declared"].get("configPath"):
            found.append({
                "module": token, "kind": "folder-named-by-no-section",
                "claim": "this folder's config.ini configures %s" % token,
                "source": module["declared"]["configPath"],
                "contradictedBy": "it holds [%s] and no [%s]"
                                  % ("] [".join(module["sections"]) or "nothing", token),
                "detail": "mqtt.rs looks the section up by folder name, so nothing in this"
                          " file is read: no enabled flag, no topic, no parameters. The"
                          " folder is skipped rather than published from defaults, so it"
                          " has no bus presence at all and nothing said so until now.",
            })
        elif module["declared"].get("published"):
            # THE SPLIT, MEASURED RATHER THAN MODELLED.
            #
            # This used to ask whether the folder token and the section token
            # were the same STRING, because the publisher spelled the topic like
            # the folder and the agent spelled it like the section -- so a
            # difference of one shift key put the status at one address and the
            # devices at another. mqtt.rs takes the spelling from the section as
            # of 2026-09-05, so the two agree by construction and asking that
            # question again would report four splits that no longer exist.
            #
            # What the fix cannot rule out is a crate that hardcodes a topic
            # matching neither its folder nor its section, and that is what is
            # asked instead: is the module's OWN traffic landing anywhere other
            # than where the publisher writes about it. Measured on the bus, so
            # it stays true whatever the derivation becomes next.
            published_spelling = module["declared"]["topic"].rsplit("/", 1)[-1]
            stray = set()
            for entry in entries.values():
                for spelling, record in entry["spellings"].items():
                    if (record["deviceTopicCount"] or record["agent"]) and spelling != published_spelling:
                        stray.add(spelling)
            if stray:
                found.append({
                    "module": token,
                    "kind": "token-split",
                    "claim": "one module publishes under one topic",
                    "source": "%s: the publisher writes about %s"
                              % (module["declared"]["configPath"], module["declared"]["topic"]),
                    "contradictedBy": "the module itself publishes under %s"
                                      % ", ".join(sorted(stray)),
                    "detail": "MQTT topics are case-sensitive, so these are unrelated"
                              " addresses. The publisher's `/config` and `/status` describe a"
                              " topic no device is under, and a reader keyed on either sees"
                              " half the module.",
                })

        if claim == "online" and module["verdict"] == "announced-only":
            found.append({
                "module": token, "kind": "status-claims-more-than-it-can-show",
                "claim": "%s/status = online" % module["declared"]["topic"],
                "source": "ORCHESTRATOR.hunter.VISA/src/mqtt.rs — a literal assigned to every folder"
                          " not on its four-name STUB_PROTOCOLS list",
                "contradictedBy": "zero topics published by the module itself",
                "detail": "the config publisher wrote this while walking the folder;"
                          " it is not a report from anything that runs",
            })

        if claim == "stub" and module["verdict"] == "live":
            found.append({
                "module": token, "kind": "status-claims-less-than-it-can-show",
                "claim": "%s/status = stub" % module["declared"]["topic"],
                "source": "ORCHESTRATOR.hunter.VISA/src/mqtt.rs STUB_PROTOCOLS",
                "contradictedBy": "%d device(s) and %d topic(s) from the module itself"
                                  % (observed.get("devices", 0), observed.get("ownTopics", 0)),
                "detail": "the crate outgrew the list and the list was not moved with it",
            })

        if module["declared"].get("enabled") is False and observed.get("ownTopics"):
            found.append({
                "module": token, "kind": "disabled-but-talking",
                "claim": "config.ini sets enabled = false",
                "source": module["declared"]["configPath"],
                "contradictedBy": "%d topic(s) published by the module" % observed["ownTopics"],
                "detail": "either the flag is not read or something else publishes here",
            })

    # A spelling on the bus that no module accounts for under EITHER of its two
    # names. Left until last because it is the one finding about the tree being
    # incomplete rather than a module being misdescribed -- and after the dual
    # lookup above, a token-split twin is no longer mistaken for one of these.
    if not tree_readable:
        # WITHOUT A TREE EVERY TOKEN ON THE BUS IS AN ORPHAN, and printing
        # twenty-four of them would bury the one fact that matters: the tree
        # was not read. A finding that fires for a reason unrelated to the
        # thing it names is a false positive however true its wording.
        found.append({
            "module": "-", "kind": "tree-unreadable",
            "claim": "this node has a crate tree to compare the bus against",
            "source": "protocol_census.TREE_PATHS",
            "contradictedBy": "no candidate path held any `<Kind><sep><token>/config.ini`"
                              " module",
            "detail": "every module verdict below is bus-only; nothing was checked"
                      " against what this node actually carries on disk",
        })
        return found

    known = set()
    for module in modules:
        known.update(bus_keys(module))
    for folded, entry in sorted(grouped.items()):
        if folded in known:
            continue
        merged = merge_spellings(entry)
        if not (merged["deviceTopicCount"] or merged["agent"] or merged["publisherTopics"]):
            continue
        found.append({
            "module": sorted(entry["spellings"])[0], "kind": "on-the-bus-not-in-the-tree",
            "claim": "every module on this bus is a folder this node carries",
            "source": "this node's module tree, at both depths",
            "contradictedBy": "%d retained topic(s) under %s/%s with no folder behind it"
                              % (merged["deviceTopicCount"] + len(merged["agent"])
                                 + len(merged["otherTopics"]) + len(merged["publisherTopics"]),
                                 PROTOCOL_ROOT, sorted(entry["spellings"])[0]),
            "detail": "either a module was removed while its retained topics stayed,"
                      " or something outside this node publishes here",
        })
    return found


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
