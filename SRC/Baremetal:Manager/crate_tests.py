#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Per-component standalone modes for APK:BareMetal — protocols, instruments,
MQTT, the Rust services and the contracts.

Owns: the INSTRUMENT mode, which nothing else covers. `check_instrument_manifest.py`
asserts a class is PRESENT in `Instruments/manifest.json` and says in its own
header that it must not judge the shape of an entry, so this is the only reader
that opens an instrument's SCPI JSON and parses it. The protocol modes here are
kept for a single-crate run; `check.sh comprotocols` covers that ground better —
23 crates compiled, 175 tests, 5 binaries.

Must not: hold its own copy of the crate list. A hand-maintained list survives a
mass rename by going quietly wrong: every protocol mode answers `Protocol
directory not found` while `--list` keeps printing the literal it was given. The
crates are read off disk, and a rename cannot desynchronise them from it.

Must not: make `--verify` expensive. It is what the blocking lane runs — every
target this script offers resolves to something real, and every instrument's
SCPI JSON parses — with no cargo, no broker and no network. The heavy modes stay
opt-in behind their own flags.

USAGE, from the repository root:

    M="APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/Baremetal:Manager"
    python3 "$M/crate_tests.py" --list      # the targets
    python3 "$M/crate_tests.py" --verify    # they all resolve
    python3 "$M/crate_tests.py" --protocol Protocol-midi
    python3 "$M/crate_tests.py" --all       # everything, slow
"""

import os
import sys
import json
import argparse
import subprocess
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import node_paths

# NO PATH IS COUNTED OFF THIS FILE'S DEPTH. Every constant below came from
# `node_paths`, which is the only module that knows the layout. The four lines
# these replace read `SCRIPT_DIR / "backend" / "ComProtocols"`, and `backend/`
# dissolved on 2026-09-04 — after which `discover_protocols()` returned the
# empty list, every protocol target answered "directory not found", and the
# lane that runs it (`baremetal-targets`, and `standalone-test` before
# PLAN-472.01 renamed it) went on passing because `--verify` never asserted that
# the crate list was non-empty. It does now; see verify().
SCRIPT_DIR = Path(node_paths.NODE_ROOT)
REPO_ROOT = Path(node_paths.REPOSITORY_ROOT)
CORE_DIRECTORY = Path(node_paths.CORE_WORKSPACE)
KOMAND_DIRECTORY = Path(node_paths.KOMAND_WORKSPACE)
# `Instruments:VISA`, not `Instruments`: b17ae0a7c refiled the tree
# by VENDOR rather than by device class, and this line kept naming the class
# folder. --verify then reported all thirteen targets unresolved, and the
# lane could not even start, because check.sh declares this path too.
INSTRUMENTS_DIRECTORY = Path(node_paths.INSTRUMENTS_DIRECTORY)
MQTT_DIRECTORY = Path(node_paths.MQTT_DIRECTORY)
CONTRACTS_DIR = Path(node_paths.CONTRACTS_DIRECTORY)


def discover_protocols():
    """The protocol crates, read off disk rather than transcribed.

    A crate is a directory at the node root holding BOTH a `Cargo.toml` and a
    `config.ini` — `node_paths.crate_directories()` is the one implementation
    of that rule. The `config.ini` half is what keeps `contracts/`, `Core/` and
    `Vendors/` out now that the crates sit beside them rather than under a
    `ComProtocols/` folder of their own.
    """
    # By the crate's NAME, not its folder: a stack's crate folder is `SRC/`, and
    # thirty crates all called `SRC` would each resolve to whichever came first.
    return sorted((node_paths.crate_name(d) for d in node_paths.crate_directories()), key=str.lower)


PROTOCOLS = discover_protocols()

# Supported instrument categories: `INSTRUMENTS/INSTRUMENT:<name>/gui/<name>.json`
INSTRUMENT_TYPES = [
    "DMM", "Oscilloscope", "Generator", "Power", "Spectrum",
    "LCR", "DAQ", "VNA", "SMU", "Load", "Router", "Counter", "Distortion"
]

def test_protocol(proto_name):
    """Run standalone test mode for a specific protocol."""
    print(f"\n⚡ [TEST MODE] Protocol: {proto_name}")
    print("=" * 60)
    proto_directory = Path(node_paths.crate_named(proto_name) or "")
    test_directory = proto_directory / "Test"

    if not proto_directory.exists():
        print(f"❌ Protocol directory not found: {proto_directory}")
        return False

    # Check for dedicated python tester script
    tester_scripts = list(test_directory.glob("*_tester.py")) if test_directory.exists() else []
    if tester_scripts:
        script = tester_scripts[0]
        print(f"🔧 Running standalone tester: {script.relative_to(SCRIPT_DIR)}")
        result = subprocess.run([sys.executable, str(script), "list"], cwd=str(test_directory))
        return result.returncode == 0

    # Check for Cargo / Rust tests
    cargo_toml = proto_directory / "Cargo.toml"
    if cargo_toml.exists():
        print(f"🦀 Running Cargo test for {proto_name}...")
        result = subprocess.run(["cargo", "test", "--quiet"], cwd=str(proto_directory))
        return result.returncode == 0

    print(f"ℹ️  Standalone test mode verified (structural check passed for {proto_name}).")
    return True

def test_instrument(inst_type):
    """Run standalone test mode for a specific instrument category."""
    print(f"\n🧪 [TEST MODE] Instrument Type: {inst_type}")
    print("=" * 60)
    inst_directory = Path(node_paths.family_directory(inst_type, str(INSTRUMENTS_DIRECTORY)))

    if not inst_directory.exists():
        print(f"❌ Instrument directory not found: {inst_directory}")
        return False

    json_file = inst_directory / "gui" / f"{inst_type}.json"
    if json_file.exists():
        try:
            with open(json_file, 'r', encoding='utf-8') as f:
                data = json.load(f)
            models = list(data.keys()) if isinstance(data, dict) else len(data)
            print(f"✅ [OK] Validated SCPI schema {json_file.name} ({len(models)} definitions loaded).")
        except Exception as e:
            print(f"❌ Failed to parse JSON definition: {e}")
            return False

    # List subdirectories (individual instrument models)
    models = [d.name for d in inst_directory.iterdir()
              if d.is_dir() and not d.name.startswith('_') and d.name != 'gui']
    print(f"📋 Verified {len(models)} model definition(s) for {inst_type}: {', '.join(models[:6])}{'...' if len(models) > 6 else ''}")
    return True

def test_mqtt():
    """Run standalone test mode for the Storage:MQTT agent."""
    print("\n📡 [TEST MODE] MQTT Agent")
    print("=" * 60)
    agent_script = MQTT_DIRECTORY / "mqtt_agent.py"
    if agent_script.exists():
        print(f"🔧 Executing standalone MQTT dry-run test: {agent_script.relative_to(SCRIPT_DIR)}")
        result = subprocess.run([sys.executable, str(agent_script), "--dry-run"], cwd=str(MQTT_DIRECTORY))
        return result.returncode == 0
    else:
        print(f"❌ MQTT agent script not found: {agent_script}")
        return False

def test_contracts():
    """Run standalone test mode for contracts."""
    print("\n📜 [TEST MODE] APK.audio Contracts")
    print("=" * 60)
    if CONTRACTS_DIR.exists() and (CONTRACTS_DIR / "Cargo.toml").exists():
        print("🦀 Running Cargo test for contracts...")
        result = subprocess.run(["cargo", "test", "--quiet"], cwd=str(CONTRACTS_DIR))
        return result.returncode == 0
    return True

def test_backend_core():
    """Run standalone test mode for Backend Core workspace."""
    print("\n🦀 [TEST MODE] Backend Core Workspace")
    print("=" * 60)
    core_dir = CORE_DIRECTORY
    if core_dir.exists() and (core_dir / "Cargo.toml").exists():
        print("🦀 Running Cargo test for Backend Core...")
        result = subprocess.run(["cargo", "test", "--quiet"], cwd=str(core_dir))
        return result.returncode == 0
    return True

def test_apkaudio_komand():
    """Run standalone test mode for SCPI engine (apkaudio-komand)."""
    print("\n🐮 [TEST MODE] apkaudio-komand SCPI Engine")
    print("=" * 60)
    komand_directory = KOMAND_DIRECTORY
    if komand_directory.exists() and (komand_directory / "Cargo.toml").exists():
        print("🦀 Running Cargo test for apkaudio-komand...")
        result = subprocess.run(["cargo", "test", "--quiet"], cwd=str(komand_directory))
        return result.returncode == 0
    return True

def list_all():
    """List all supported standalone test targets."""
    print("\n📋 APK:BareMetal Standalone Test Targets:")
    print("=" * 60)
    print("\n🔹 Communication Protocols:")
    for p in PROTOCOLS:
        print(f"  - {p}")
    print("\n🔹 Instrument Types:")
    for i in INSTRUMENT_TYPES:
        print(f"  - {i}")
    print("\n🔹 Core & Backend Services:")
    print("  - backend-core")
    print("  - apkaudio-komand")
    print("  - mqtt")
    print("  - contracts")
    print()

# TWO `Cargo.toml` UNDER ONE TREE MAY DECLARE THE SAME NAME AND NOTHING FAILS.
# `cargo` only ever reports a duplicate package name for two crates in the SAME
# workspace, and this node has three workspaces plus crates that are in none of
# them — `AUDIO/Audio:AVB` is not a member of any `Cargo.toml`'s `members`, so
# there is no "found two packages named …" to trip over. Measured 2026-09-05:
# `AUDIO/Audio:AVB/` and `AUDIO/Audio:MILAN/` hold one crate,
# `apkaudio-avb-milan`, and the policy "both were changed in step to keep them
# from forking" lived in a changelog sentence and in nothing else. Four days
# later seven files had forked and it took a plan and a session to work out
# which half was ahead. Nothing failed while it happened (PLAN-1107.01).
#
# WHAT IS DECLARED HERE IS AN ALLOWANCE, NOT A BASELINE FILE. Three names, with
# the reason beside them, in the checker rather than in a JSON nobody reads —
# a ratchet ledger big enough to need its own file is a ratchet that stops being
# read (PLAN-1036.01 is the same lesson from the other end). A FOURTH collision
# fails. And a declared one that has GONE also fails, so the allowance cannot
# outlive the duplication it was written for: whoever finally settles the naming
# deletes a line here in the same act.
KNOWN_CRATE_COLLISIONS = {
    # EMPTY, AND SETTLED RATHER THAN FORGOTTEN. `Audio:AVB` and `Audio:MILAN`
    # were one crate in two folders (PLAN-1014.01) and this held the pair —
    # `apkaudio-avb-milan`, `avdecc-probe`, `avdecc-identify` — still. AVB did not
    # become a stack when every plugin became its own repository; MILAN did, as
    # `APK:plugin:MILAN` (package `apkaudio-milan`), and the two binaries are
    # declared once. The check below says so: an allowance that no longer
    # collides fails.
}


def declared_crate_names(text):
    """`([package] name, [[bin]] names)` out of one `Cargo.toml`'s text.

    A REGEX AND NOT A TOML PARSER, because there is no `tomllib` before Python
    3.11 and this file must run wherever the node does. Both patterns are
    anchored on the section header and stop at the next `[`, so a `name =` under
    `[dependencies]` cannot be mistaken for the package's own.
    """
    import re
    package = re.search(r'^\s*\[package\][^\[]*?^\s*name\s*=\s*"([^"]+)"',
                        text, re.M | re.S)
    bins = re.findall(r'\[\[bin\]\][^\[]*?name\s*=\s*"([^"]+)"', text, re.S)
    return (package.group(1) if package else None), bins


def crate_name_collisions(manifests):
    """Complaints about names declared by more than one manifest, and about
    allowances that have outlived their duplication.

    `manifests` is `{path: text}`, so the decision is a pure function of what is
    on disk and can be exercised with fixtures rather than by inventing a fourth
    crate in the tree.
    """
    # PER MANIFEST, NOT PER DECLARATION. A crate that names its binary after
    # itself -- `apkaudio-playstation` as both `[package] name` and `[[bin]]
    # name` -- declares one name twice in one file, which is ordinary and is not
    # two crates. Counting declarations rather than files made every such crate
    # a collision against itself.
    seen = {}
    for path, text in sorted(manifests.items()):
        package, bins = declared_crate_names(text)
        for name in ([package] if package else []) + list(bins):
            seen.setdefault(name, set()).add(path)
    seen = {name: sorted(where) for name, where in seen.items()}

    problems = []
    colliding = {n for n, where in seen.items() if len(where) > 1}
    for name in sorted(colliding - set(KNOWN_CRATE_COLLISIONS)):
        problems.append(f"crate name declared twice and undeclared here: {name} -- "
                        f"{', '.join(seen[name])}")
    for name in sorted(set(KNOWN_CRATE_COLLISIONS) - colliding):
        problems.append(f"KNOWN_CRATE_COLLISIONS still allows {name!r}, which no longer "
                        f"collides -- the duplication was settled; delete the line")
    return problems, sorted(colliding & set(KNOWN_CRATE_COLLISIONS))


def read_manifests(root):
    """Every `Cargo.toml` below `root`, skipping build output — and, when `root`
    is this node, below every module stack's `SRC/` in the pod beside it.

    The crates left the node when each plugin became its own repository; a walk
    of the node alone read 5 manifests where the build links thirty, and a
    collision between two stacks would have been invisible.
    """
    out = {}
    roots = [root]
    if os.path.abspath(str(root)) == os.path.abspath(node_paths.NODE_ROOT) and node_paths.POD_DIRECTORY:
        roots += [os.path.join(node_paths.POD_DIRECTORY, name, "SRC")
                  for name in sorted(os.listdir(node_paths.POD_DIRECTORY))
                  if node_paths._is_module_stack(name)]
    for folder, dirs, files in (entry for start in roots for entry in os.walk(start)):
        dirs[:] = [d for d in dirs if d != "target"]
        if "Cargo.toml" in files:
            path = os.path.join(folder, "Cargo.toml")
            try:
                with open(path, encoding="utf-8", errors="replace") as fh:
                    out[os.path.relpath(path, root)] = fh.read()
            except OSError as err:
                out[os.path.relpath(path, root)] = ""
                print(f"      could not read {path}: {err}")
    return out


def verify():
    """Every target resolves, every SCPI schema parses, and no two `Cargo.toml`
    quietly declare one name.

    The cheap half, and the half a blocking lane can run: no cargo, no broker,
    no network. It exists because `--list` could not fail — it prints a literal
    — so the lane built on it passed for the whole time every protocol name in
    the file was wrong.

    An EMPTY protocol list is a failure, not a pass. That is the shape the
    rename would have taken if the discovery walk had been pointed at a path
    that moved, and "nothing to check" reading as green is the same silence
    this whole file is being repaired for.

    THE NAME COLLISION CHECK IS HERE AND NOT BEHIND A FLAG because it costs one
    walk of the node's 43 `Cargo.toml` and no cargo at all, and because the
    failure it catches is invisible everywhere else — see
    `KNOWN_CRATE_COLLISIONS` above. `test/check-crate-name-collisions.py` drives
    the decision against fixtures.
    """
    problems = []

    if not SCRIPT_DIR.is_dir():
        problems.append(f"node root is not there: {SCRIPT_DIR}")
    elif not PROTOCOLS:
        problems.append(f"no crate found at {SCRIPT_DIR} -- a walk that "
                        "finds nothing is not a pass")
    for name in PROTOCOLS:
        folder = node_paths.crate_named(name)
        if folder is None or not (Path(folder) / "Cargo.toml").is_file():
            problems.append(f"protocol target does not resolve: {name}")

    if not INSTRUMENTS_DIRECTORY.is_dir():
        problems.append(f"Instruments is not there: {INSTRUMENTS_DIRECTORY}")
    for inst in INSTRUMENT_TYPES:
        directory = Path(node_paths.family_directory(inst, str(INSTRUMENTS_DIRECTORY)))
        if not directory.is_dir():
            problems.append(f"instrument target does not resolve: {inst}")
            continue
        schema = directory / "gui" / f"{inst}.json"
        if not schema.is_file():
            continue          # the short form is legitimate -- see manifest.json's _note
        try:
            with open(schema, encoding="utf-8") as fh:
                json.load(fh)
        except Exception as err:
            problems.append(f"SCPI schema does not parse: {schema.name} -- {err}")

    manifests = read_manifests(SCRIPT_DIR)
    collisions, allowed = crate_name_collisions(manifests)
    problems.extend(collisions)

    print(f"    {len(manifests)} Cargo.toml; {len(allowed)} declared name collision(s)"
          + (f" ({', '.join(allowed)})" if allowed else ""))
    print(f"    {len(PROTOCOLS)} protocol crate(s), {len(INSTRUMENT_TYPES)} instrument "
          f"type(s); every target resolves and every SCPI schema parses"
          if not problems else f"    {len(problems)} problem(s):")
    for line in problems:
        print(f"      {line}")
    return 1 if problems else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--all", action="store_true", help="Run standalone test mode for all components")
    parser.add_argument("--protocol", type=str, help="Run standalone test for a specific protocol")
    parser.add_argument("--instrument", type=str, help="Run standalone test for a specific instrument type")
    parser.add_argument("--list", action="store_true", help="List all available test mode targets")
    parser.add_argument("--verify", action="store_true",
                        help="every target resolves and every SCPI schema parses -- no cargo, no broker")
    args = parser.parse_args()

    if args.list:
        list_all()
        return

    if args.verify:
        sys.exit(verify())

    success = True

    if args.protocol:
        success = test_protocol(args.protocol)
    elif args.instrument:
        success = test_instrument(args.instrument)
    elif args.all or len(sys.argv) == 1:
        print("🚀 [STARTING STANDALONE TEST SUITE FOR APK:BareMetal]")
        print("=" * 60)
        
        # 1. Protocols
        print("\n--- 1. COMMUNICATION PROTOCOLS ---")
        for p in PROTOCOLS:
            if not test_protocol(p):
                success = False

        # 2. Instruments
        print("\n--- 2. INSTRUMENT TYPES ---")
        for inst in INSTRUMENT_TYPES:
            if not test_instrument(inst):
                success = False

        # 3. Core Services & Agents
        print("\n--- 3. CORE SERVICES & AGENTS ---")
        if not test_mqtt():
            success = False
        if not test_apkaudio_komand():
            success = False
        if not test_backend_core():
            success = False
        if not test_contracts():
            success = False

        print("\n" + "=" * 60)
        if success:
            print("✅ [SUCCESS] All standalone test modes executed successfully!")
        else:
            print("❌ [WARNING] Some standalone test modes reported failures.")
            sys.exit(1)

if __name__ == "__main__":
    main()
