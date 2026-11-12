# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Where the census looks: crate folders, kind prefixes, stack planes, the
broker's source, and how long it listens.

Split out of protocol_census.py (ROAD-3756), which re-exports every name
here, so `protocol_census.<name>` answers as before.
"""
from __future__ import annotations

import re
import os
from datetime import datetime, timezone

import bus_client
import node_paths


# Where the crate folders are, in the order they are tried. FOUR ENTRIES AND
# NOT ONE, because this tree moves: `ComProtocols/` was under `backend/` until
# 2026-09-04, then beside it, and then dissolved entirely with its crates
# lifted to the top of `APK:BareMetal/`. Each of those was a silent
# breakage for something -- see `broker::protocol_token`, which still names
# three prefixes and loses a folder the moment one is renamed out of the set.
# A path here that no longer exists costs one `isdir` and is skipped; a path
# missing from here costs the whole plane, so the list is long on purpose and
# `APK_COMPROTOCOLS` overrides all of it.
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
