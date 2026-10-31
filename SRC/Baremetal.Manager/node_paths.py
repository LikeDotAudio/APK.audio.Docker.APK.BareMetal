#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Where everything on this node is, resolved once.

Owns: the layout of `NODE.BareMetal/SRC/` and the pod around it — the crate roots, the Rust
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

# This file is `<node>/Baremetal.Manager/node_paths.py`, so the node root is two
# directories up. `APK_NODE_ROOT` wins: see the container note in the contract.
MODULES_DIRECTORY = os.path.dirname(os.path.abspath(__file__))
NODE_ROOT = os.environ.get("APK_NODE_ROOT") or os.path.dirname(MODULES_DIRECTORY)

# The repository root, for the tools that write into other top-level trees
# (`interfaces_report` writes APK:OS frames). Five levels up from this file:
# Baremetal.Manager -> SRC -> APK:BareMetal -> POD:APK -> APK:PODS -> repo.
# It was four until every stack became its own repository under a pod folder,
# and four then named `APK:PODS/` — a root holding none of the trees asked for.
# In the container this resolves to nonsense and nothing asks for it; the
# reporter takes `--out` there, which is what `agents.json` passes.
REPOSITORY_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(MODULES_DIRECTORY)))))

# THE POD THIS NODE SITS IN, on a checkout: `PODS/POD.THICK/`, which holds
# every stack as its own repository, grouped — `PLUGINS/PLUGIN.DANTE/SRC`,
# `LIBRARY/LIB.MQTT/SRC`, `INSTRUMENTS`, `AUDIO.komand`, `DISCOVERY.Engine/SRC`.
# The node is `<pod>/NODE.BareMetal/SRC`, so the pod is two above NODE_ROOT.
# (It was `APK:PODS/POD:APK/` with the stacks directly in it until the POD.task
# rename; LOOSE-baremetal-manager-node-paths is this file catching up.)
#
# `None` WHEN IT IS NOT A POD, and that is a guard rather than a nicety. In the
# image NODE_ROOT is `/app/BareMetal` and two above it is `/`; the census walks
# every directory under the root it is handed, and handing it `/` would walk
# the container's whole filesystem. A pod is a directory holding a stack.
STACK_PLANES = ("plugin", "lib")
# The group folders a pod files its module stacks under. The same three
# `broker/modules/rules.rs` POD_GROUPS names for the orchestrator's walk.
POD_GROUPS = ("PLUGINS", "plugin", "LIBRARY")


def _is_module_stack(name: str) -> bool:
    """`PLUGIN.DANTE` / `LIB.MQTT` (or the older `APK:plugin:DANTE`) — a stack whose `SRC/` may hold a module."""
    plane, _, token = name.removeprefix("APK:").replace(":", ".").partition(".")
    return plane.lower() in STACK_PLANES and bool(token)


def _pod_directory():
    candidate = os.path.dirname(os.path.dirname(NODE_ROOT))
    try:
        names = os.listdir(candidate)
    except OSError:
        return None
    if os.path.basename(candidate).startswith(("POD.", "POD:")) or any(_is_module_stack(name) for name in names) or ("APK:BareMetal" in names):
        return candidate
    return None


POD_DIRECTORY = _pod_directory()


def module_stacks():
    """Every module stack directory in the pod: `<pod>/<stack>` and
    `<pod>/<group>/<stack>` for each group in POD_GROUPS. Empty off a checkout."""
    if not POD_DIRECTORY:
        return []
    found = []
    for parent in (POD_DIRECTORY, *(os.path.join(POD_DIRECTORY, g) for g in POD_GROUPS)):
        try:
            names = sorted(os.listdir(parent))
        except OSError:
            continue
        found += [os.path.join(parent, name) for name in names
                  if _is_module_stack(name) and os.path.isdir(os.path.join(parent, name))]
    return found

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
#
# AND THEN THE BUILDER. `PLUGINS/` dissolved when every plugin became its own
# repository: the workspace manifest, its lock and `apk-plugin-runner` are
# `<pod>/DISCOVERY.Engine/SRC` now (`APK:plugins:Build/SRC` before the POD.task
# rename), and the crates it names are the stacks beside it. Tried first; the
# older spellings stay behind it.
PLUGINS_WORKSPACE = next(
    (candidate for candidate in (
        *([os.path.join(POD_DIRECTORY, "DISCOVERY.Engine", "SRC"),
           os.path.join(POD_DIRECTORY, "APK:plugins:Build", "SRC")] if POD_DIRECTORY else []),
        os.path.join(os.path.dirname(NODE_ROOT), "PLUGINS"),
        os.path.join(NODE_ROOT, "PLUGINS"))
     if os.path.isdir(candidate)),
    os.path.join(os.path.dirname(NODE_ROOT), "PLUGINS"),
)
PROTOCOL_WORKSPACE = PLUGINS_WORKSPACE
CONTRACTS_DIRECTORY = os.path.join(NODE_ROOT, "contracts")
# The Python binding, `apkaudio_contracts`. In a checkout `SRC/contracts` is the
# link to the monorepo's `contracts/`; the image COPYs the package to the same
# relative place (Dockerfile), so one join answers both.
CONTRACTS_PYTHON_DIRECTORY = os.path.join(CONTRACTS_DIRECTORY, "python")


def contracts_on_path():
    """Put `apkaudio_contracts` on sys.path. True when it is importable from there.

    The one place the node's Python reaches the contract package; bus_client
    calls it. Never raises — a missing tree is reported by `where`, and the
    image's build-time import gate is what makes the container's copy certain.
    """
    import sys
    if not os.path.isdir(os.path.join(CONTRACTS_PYTHON_DIRECTORY, "apkaudio_contracts")):
        return False
    if CONTRACTS_PYTHON_DIRECTORY not in sys.path:
        sys.path.insert(0, CONTRACTS_PYTHON_DIRECTORY)
    return True


def _first_directory(*names):
    """The first of `names` that is a directory at the node root, under PLUGINS or in the pod, else the first.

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
        # A stack is its own repository in the pod beside the node, and a
        # checkout finds it there; the image stages it under the node instead.
        if POD_DIRECTORY:
            candidate_pod = os.path.join(POD_DIRECTORY, name)
            if os.path.isdir(candidate_pod):
                return candidate_pod
    return os.path.join(NODE_ROOT, names[0])


KOMAND_WORKSPACE = _first_directory("AUDIO.komand", "PLUGINS/APK:audio:komand", "APK:audio:komand")


# The bus-to-SQLite agent's tree. Both spellings, newest first — and then the
# checkout's, which is not in this pod at all: the image stages
# `APK:PODS/POD.databus/DATABUS.agent.MQTT` as `/app/BareMetal/Storage:MQTT`.
MQTT_DIRECTORY = _first_directory(
    "Storage:MQTT", "MQTT Data base",
    *([os.path.join(os.path.dirname(POD_DIRECTORY), "POD.databus", "DATABUS.agent.MQTT")]
      if POD_DIRECTORY else []))

# The instrument catalogue. Both spellings, newest first.
#
# It was a single `os.path.join(NODE_ROOT, "Vendors", "Visa Instruments")` up
# here with the constants until 2026-09-05 -- exactly the "constant that goes
# quietly wrong" `_first_directory` was written to end, and it duly did: the
# folder left `Vendors/` under PLAN-336.01 and this went on naming a path that
# was not there. Declared down here because the helper has to exist first.
#
# The checkout's spelling is `INSTRUMENTS`, a stack in the pod beside
# `BareMetal/` (PODS/POD.THICK/INSTRUMENTS); the image's is still
# `Instruments:VISA`. The older data-stack spellings are kept.
INSTRUMENTS_DIRECTORY = _first_directory(
    "INSTRUMENTS", "APK:INSTRUMENTS", "Instruments:VISA", "APK:data:INSTRUMENTS/SRC",
    "Vendors/Visa Instruments")

# A bench family's FOLDER is `INSTRUMENT.<Family>`; its NAME is `<Family>`, and
# the name is what everything else (type, topic, manifest key) uses.
FAMILY_PREFIX = "INSTRUMENT."
# The spelling before the 2026-10 dot rename, still read so an old tree resolves.
LEGACY_FAMILY_PREFIX = "INSTRUMENT:"


def family_name(directory_name):
    """`INSTRUMENT.DMM` -> `DMM`; a bare folder name comes back unchanged."""
    for prefix in (FAMILY_PREFIX, LEGACY_FAMILY_PREFIX):
        if directory_name.startswith(prefix):
            return directory_name[len(prefix):]
    return directory_name


def families_table(library=None):
    """`families` from `<library>/families.json` (INSTRUMENTS IMPROVEMENTS #4), or {}."""
    import json
    try:
        with open(os.path.join(library or INSTRUMENTS_DIRECTORY, "families.json"), encoding="utf-8") as fh:
            table = json.load(fh).get("families") or {}
        return {k: v for k, v in table.items() if isinstance(v, str)}
    except (OSError, ValueError, AttributeError):
        return {}


def family_directory(family, library=None):
    """The folder INSTRUMENTS' `families.json` names for `family`; without the
    table (or a family it does not list), `<library>/INSTRUMENT.<family>` if it
    exists, else `<library>/<family>`."""
    library = library or INSTRUMENTS_DIRECTORY
    listed = families_table(library).get(family)
    if listed and os.path.isdir(os.path.join(library, listed)):
        return os.path.join(library, listed)
    prefixed = os.path.join(library, FAMILY_PREFIX + family)
    return prefixed if os.path.isdir(prefixed) else os.path.join(library, family)

# The plugin tree in the pod holding protocol & discovery plugins.
PLUGINS_DIRECTORY = _first_directory(
    "APK:plugin", "PLUGINS",
    *([os.path.join(POD_DIRECTORY, "APK:plugin")] if POD_DIRECTORY else []))

ROSTER_PATH = os.environ.get("APK_ROSTER") or os.path.join(NODE_ROOT, "agents.json")

# WHERE THE INTERFACE FRAMES GO, and the one copy of it. `interfaces_report`
# WRITES this tree and `.apk.scripts/build_interfaces_drawing.py` READS it, and
# until this constant existed the two disagreed: the writer resolved
# `<repo>/APK:OS/Interfaces` — a path that has not existed since `APK:OS`
# stopped being top-level — while the reader looked under
# `APK:PODS/APK:audio:WebPortal/`. A hand-run report therefore landed
# somewhere the drawing tool never looked, and neither side errored.
# The shell's OS tree is `PODS/POD.THIN/OS` since the POD.task rename (it was
# `APK:PODS/POD:APK_THIN/APK:OS`); the older spelling is kept behind it.
APK_OS_DIRECTORY = next(
    (candidate for candidate in (
        os.path.join(REPOSITORY_ROOT, "PODS", "POD.THIN", "OS"),
        os.path.join(REPOSITORY_ROOT, "APK:PODS", "POD:APK_THIN", "APK:OS"))
     if os.path.isdir(candidate)),
    os.path.join(REPOSITORY_ROOT, "PODS", "POD.THIN", "OS"))
INTERFACES_DIRECTORY = os.path.join(APK_OS_DIRECTORY, "Interfaces")
STATE_DIRECTORY = os.environ.get("APK_STATE_DIRECTORY", "/var/lib/apkaudio")


def crate_directories():
    """Every directory under node root, PLUGINS or a pod stack that looks like a protocol crate.

    A candidate carries both `config.ini` and `Cargo.toml`. Classification —
    which of these is a protocol, a discovery mechanism, a transport or a
    clock — belongs to `protocol_census.KIND_PREFIXES` and is deliberately not
    repeated here; this returns the candidates and the census names them.

    THE STACKS ARE WALKED BY NAME, NOT THE POD. The pod also holds instrument
    data, the node and every stack's build output; a walk of all of it to find
    two dozen `config.ini`s is the cost of not knowing where the crates are, and
    here it is known: `module_stacks()` — `PLUGINS/PLUGIN.<NAME>/SRC`,
    `LIBRARY/LIB.<NAME>/SRC` — and a vendor crate one level down inside it.
    """
    found = []
    search_dirs = [NODE_ROOT, PLUGINS_WORKSPACE]
    search_dirs += [os.path.join(stack, "SRC") for stack in module_stacks()]
    for search_root in search_dirs:
        if not os.path.isdir(search_root):
            continue
        for root, dirs, files in os.walk(search_root):
            dirs[:] = [d for d in dirs
                       if not d.startswith(".") and d not in ("target", "node_modules", "__pycache__")]
            if "config.ini" in files and "Cargo.toml" in files:
                if root not in found:
                    found.append(root)
    return sorted(found)


def crate_name(folder: str) -> str:
    """The name a crate folder is known by: its own, or its stack's for a `SRC/`.

    `PLUGINS/PLUGIN.DANTE/SRC` is `PLUGIN.DANTE` — the same rule
    `broker::module_name` applies, so the two read one tree the same way.
    """
    name = os.path.basename(folder)
    if name == "SRC":
        return os.path.basename(os.path.dirname(folder))
    return name


def stack_token(name: str) -> str:
    """`PLUGIN.MIDI` / `APK:plugin:MIDI` -> `MIDI` — what follows the plane."""
    return name.removeprefix("APK:").replace(":", ".").partition(".")[2]


def crate_named(token: str):
    """One crate directory, matched case-folded on the full folder name or its
    token half. `Protocol-midi`, `protocol-midi` and `midi` all resolve, because
    the folder prefix is a taxonomy a caller should not have to spell — and so do
    `APK:plugin:MIDI` and `midi`, the stack spelling's token being what follows
    its plane."""
    wanted = token.strip().casefold()
    for folder in crate_directories():
        name = crate_name(folder)
        if name.casefold() == wanted:
            return folder
        if _is_module_stack(name) and stack_token(name).casefold() == wanted:
            return folder
        for separator in ("-", ":"):
            if separator in name and name.split(separator, 1)[1].casefold() == wanted:
                return folder
    return None


def config_files():
    """`(crate_directory, config.ini path)` for every crate, sorted by folder.

    This is the set `Manager.py config` reports on and the set
    `Core/ORCHESTRATOR.hunter.VISA/src/mqtt.rs` serialises onto the bus retained — so a key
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
        ("contracts (python)", CONTRACTS_PYTHON_DIRECTORY),
        ("roster", ROSTER_PATH),
        ("interface frames", INTERFACES_DIRECTORY),
    ]
    return [(label, path, exists(path)) for label, path in rows]
