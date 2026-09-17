#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Where everything on this node is, resolved once.

Owns: the layout of `APK:BareMetal/` — the crate roots, the Rust
workspaces, the instrument vendor tree, the roster — for the three tools at
the directory above and every module beside this one.

Must not: hard-code a depth anywhere but `NODE_ROOT`. Every other constant is
built from it, so this file moving is one edit rather than nine.

Must not: fail on a missing path. A terminal node's image carries a subset of
this tree (no `contracts/`, no `Vendors/`), and a checkout carries all of it.
Callers ask `exists()` and say what they could not find; a constant that
raised on import would make the container's PID 1 unstartable because a
development directory was absent.

Non-obvious constraints:

  · THE DEPTH IS TWO, AND IT WAS ONE THREE TIMES THIS WEEK. `backend/` held
    `Core` and `ComProtocols` until 2026-09-04, when the whole nested
    `APK:BareMetal/` level dissolved and its 6,505 files rose one directory.
    Nine `COPY` lines, four `check.sh` lanes and `crate_tests.py`'s
    `SCRIPT_DIR / "backend"` were all still pointing at the old shape when
    this file was written — none of them failed loudly, they just found
    nothing. That is the argument for one resolver: a layout change breaks the
    import here, where it is read, instead of silently returning an empty list
    in eight places.

  · CRATES ARE FOUND BY PREFIX, NEVER BY NAME. A module is a directory holding
    both `config.ini` and `Cargo.toml` whose name is `<Kind><sep><token>`.
    `protocol_census.KIND_PREFIXES` is the taxonomy of record and this file
    does not keep a second copy — `crate_directories()` returns every
    candidate and lets the census classify. A list of crate names here is what
    made `crate_tests.py` answer "Protocol directory not found" for all 22 of
    them after the `apkaudio-*` -> `Protocol-*` rename.

  · IN THE CONTAINER THE NODE ROOT IS `/app`, not this file's grandparent.
    The image stages a flattened subset, so `APK_NODE_ROOT` overrides the
    walk and the Dockerfile sets it. Without that override every path below
    resolves against a source layout that is not in the image.
"""
from __future__ import annotations

import os

# This file is `<node>/Baremetal:Manager/node_paths.py`, so the node root is two
# directories up. `APK_NODE_ROOT` wins: see the container note in the contract.
MODULES_DIRECTORY = os.path.dirname(os.path.abspath(__file__))
NODE_ROOT = os.environ.get("APK_NODE_ROOT") or os.path.dirname(MODULES_DIRECTORY)

# The repository root, for the tools that write into other top-level trees
# (`interfaces_report` writes APK:OS frames). Four levels up from this file:
# Baremetal:Manager -> APK:BareMetal -> APK:PODS -> repo. In the
# container this resolves to nonsense and nothing asks for it; the reporter
# takes `--out` there, which is what `agents.json` passes.
REPOSITORY_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(MODULES_DIRECTORY))))

# The Rust workspaces. Three, not one: the protocol crates form their own
# workspace at the node root because Cargo requires members to live below their
# root, and komand is the definition plane rather than a wire protocol.
# The stack's docker files are the SIBLING of the source tree, not part of
# it: APK:PODS/<project>/ holds SRC/ and Docker/ side by side. Derived off
# NODE_ROOT so no depth is spelled twice -- this module's contract forbids it.
DOCKER_DIRECTORY = os.path.join(os.path.dirname(NODE_ROOT), "Docker")

CORE_WORKSPACE = os.path.join(NODE_ROOT, "Core")
# THE PLUGIN TREE IS A SIBLING OF THE NODE ROOT, not a child, since
# PLAN-3316.01: `APK:BareMetal/PLUGINS/` beside `SRC/`, carrying the workspace
# manifest that used to be `SRC/Cargo.toml`. Both spellings are tried, sibling
# first, so an older checkout (or an image staging a `PLUGINS/` under the node
# root) still answers; the first is returned when neither exists so a caller has
# a path to name in its error.
PLUGINS_WORKSPACE = next(
    (candidate for candidate in (os.path.join(os.path.dirname(NODE_ROOT), "PLUGINS"),
                                 os.path.join(NODE_ROOT, "PLUGINS"))
     if os.path.isdir(candidate)),
    os.path.join(os.path.dirname(NODE_ROOT), "PLUGINS"),
)
PROTOCOL_WORKSPACE = PLUGINS_WORKSPACE
CONTRACTS_DIRECTORY = os.path.join(NODE_ROOT, "contracts")


def _first_directory(*names):
    """The first of `names` that is a directory at the node root or under PLUGINS, else the first.

    NAMES IN THIS TREE MOVE, AND THEY MOVE WHILE YOU ARE READING THEM.
    `MQTT Data base` became `Storage:MQTT` on 2026-09-04 between two runs of
    this very file, an hour after `backend/` dissolved and `Discovery-dnssd`
    became `Discovery:dnssd`. A single spelling here is a constant that goes
    quietly wrong; a list costs one `isdir` per alias and survives the rename.

    Returning the FIRST name when none exists is deliberate — the caller gets a
    path to name in its error rather than `None` to crash on, and `describe()`
    shows it as missing.
    """
    for name in names:
        candidate = os.path.join(NODE_ROOT, name)
        if os.path.isdir(candidate):
            return candidate
        candidate_plugin = os.path.join(NODE_ROOT, "PLUGINS", name)
        if os.path.isdir(candidate_plugin):
            return candidate_plugin
    return os.path.join(NODE_ROOT, names[0])


KOMAND_WORKSPACE = _first_directory("PLUGINS/APK:audio:komand", "APK:audio:komand")


# The bus-to-SQLite agent's tree. Both spellings, newest first.
MQTT_DIRECTORY = _first_directory("Storage:MQTT", "MQTT Data base")

# The instrument catalogue. Both spellings, newest first.
#
# It was a single `os.path.join(NODE_ROOT, "Vendors", "Visa Instruments")` up
# here with the constants until 2026-09-05 -- exactly the "constant that goes
# quietly wrong" `_first_directory` was written to end, and it duly did: the
# folder left `Vendors/` under PLAN-336.01 and this went on naming a path that
# was not there. Declared down here because the helper has to exist first.
INSTRUMENTS_DIRECTORY = _first_directory("Instruments:VISA", "Vendors/Visa Instruments")

# The telemetry probes the supervisor starts as agents.
PROBES_DIRECTORY = _first_directory("Monitor Probes", "Monitor")
ROSTER_PATH = os.environ.get("APK_ROSTER") or os.path.join(NODE_ROOT, "agents.json")

# WHERE THE INTERFACE FRAMES GO, and the one copy of it. `interfaces_report`
# WRITES this tree and `.apk.scripts/build_interfaces_drawing.py` READS it, and
# until this constant existed the two disagreed: the writer resolved
# `<repo>/APK:OS/Interfaces` — a path that has not existed since `APK:OS`
# stopped being top-level — while the reader looked under
# `APK:PODS/APK:audio:WebPortal/`. A hand-run report therefore landed
# somewhere the drawing tool never looked, and neither side errored.
APK_OS_DIRECTORY = os.path.join(
    REPOSITORY_ROOT, "APK:PODS", "APK:audio:WebPortal", "SRC", "APK:OS")
INTERFACES_DIRECTORY = os.path.join(APK_OS_DIRECTORY, "Interfaces")
STATE_DIRECTORY = os.environ.get("APK_STATE_DIRECTORY", "/var/lib/apkaudio")


def crate_directories():
    """Every directory under node root or PLUGINS that looks like a protocol crate.

    A candidate carries both `config.ini` and `Cargo.toml`. Classification —
    which of these is a protocol, a discovery mechanism, a transport or a
    clock — belongs to `protocol_census.KIND_PREFIXES` and is deliberately not
    repeated here; this returns the candidates and the census names them.
    """
    found = []
    search_dirs = [NODE_ROOT, PLUGINS_WORKSPACE]
    for search_root in search_dirs:
        if not os.path.isdir(search_root):
            continue
        for root, dirs, files in os.walk(search_root):
            if "config.ini" in files and "Cargo.toml" in files:
                if root not in found:
                    found.append(root)
    return sorted(found)


def crate_named(token: str):
    """One crate directory, matched case-folded on the full folder name or its
    token half. `Protocol-midi`, `protocol-midi` and `midi` all resolve, because
    the folder prefix is a taxonomy a caller should not have to spell."""
    wanted = token.strip().casefold()
    for folder in crate_directories():
        name = os.path.basename(folder)
        if name.casefold() == wanted:
            return folder
        for separator in ("-", ":"):
            if separator in name and name.split(separator, 1)[1].casefold() == wanted:
                return folder
    return None


def config_files():
    """`(crate_directory, config.ini path)` for every crate, sorted by folder.

    This is the set `Manager.py config` reports on and the set
    `orchestrator/src/mqtt.rs` serialises onto the bus retained — so a key
    added to any of these files becomes a public claim about this node.
    """
    return [(folder, os.path.join(folder, "config.ini")) for folder in crate_directories()]


def exists(path) -> bool:
    return path is not None and os.path.exists(path)


def describe():
    """Every path above with whether it is actually here. The thing a tool
    prints when it cannot find something, so the answer is the layout rather
    than one missing name."""
    rows = [
        ("node root", NODE_ROOT),
        ("Core workspace", CORE_WORKSPACE),
        ("protocol workspace", PROTOCOL_WORKSPACE),
        ("komand workspace", KOMAND_WORKSPACE),
        ("contracts", CONTRACTS_DIRECTORY),
        ("instruments", INSTRUMENTS_DIRECTORY),
        ("MQTT database", MQTT_DIRECTORY),
        ("monitor probes", PROBES_DIRECTORY),
        ("roster", ROSTER_PATH),
        ("interface frames", INTERFACES_DIRECTORY),
    ]
    return [(label, path, exists(path)) for label, path in rows]
