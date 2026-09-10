#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Everything that must pass before this node is built into an image.

Owns: the pre-build gate for the terminal node — the structural checks, the
Rust workspaces, and the per-component standalone modes — in the order that
fails cheapest first.

    test_rust.py                 the default gate: --verify then --cargo check
    test_rust.py --verify        structural only. No cargo, no broker, no network
    test_rust.py --cargo         cargo check on every workspace
    test_rust.py --cargo-test    cargo test on every workspace (slow)
    test_rust.py --list          every standalone target this node offers
    test_rust.py --protocol NAME one crate's standalone mode
    test_rust.py --instrument T  one instrument class's SCPI schema
    test_rust.py --all           every standalone mode. Slow, opt-in

Must not: be mistaken for the repository gate. THERE IS NO REPOSITORY GATE. The
lane runner that used to re-run these suites was deleted on 2026-09-10 and
nothing replaced it: no CI job runs this file, no hook runs it, and the report
it once wrote — `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/system/validated.json`,
moved out of a top-level `APK:OS/` on 2026-09-03 — is now a dated artefact of
the last run there will ever be, read by nothing. Passing the whole of this file
proves the suites below ran on this node, and that is the ONLY place they are
proved: an operator running it is the enforcement. Which is exactly what you
want to know before spending ten minutes in `docker build`, and is why this
exists beside `build_container.py`.

That makes the modes below operator modes, all of them, rather than the two
tiers this header used to describe. `--verify` is the cheap structural pass and
`--cargo` / `--cargo-test` the expensive ones; nothing outside this file decides
which of them runs, so "run by nothing" is not a thing to guess at any more — it
is the standing condition, and the reason to run the whole gate before a build
rather than trusting that something upstream already did.

Must not: keep a list of crates. `standalone_test.py` held one, `091bcc9f`
renamed all 23 crates underneath it, and every protocol target then answered
"directory not found" while the lane went on passing — because it ran `--list`,
which prints a literal, and threw the output away. Targets come off disk
through `node_paths`, and an EMPTY walk is a failure here rather than a pass.

Non-obvious constraints:

  · THE WORKSPACES ARE THREE, NOT ONE. `Core/` builds the orchestrator and the
    heartbeat; the protocol crates form their own workspace at the node root
    because Cargo requires members to live below their root; komand is a third
    because it is the definition plane rather than a wire protocol. A `cargo`
    invocation naming one of them says nothing about the other two.

  · `--all-features` IS NOT OPTIONAL for the protocol workspace. `Protocol-visa`
    keeps 7 tests behind its `python` feature and without the flag they compile
    nowhere — a green run that never built them.
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys

MODULES_DIRECTORY = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                 "Baremetal:Manager")
if MODULES_DIRECTORY not in sys.path:
    sys.path.insert(0, MODULES_DIRECTORY)

import node_paths
import crate_tests


def workspaces():
    """`(label, manifest)` for each of the three, skipping any not on disk.

    A terminal node's image carries a subset of this tree, so a missing
    workspace is reported by the caller rather than raised here.
    """
    found = []
    for label, root in (("Core", node_paths.CORE_WORKSPACE),
                        ("protocols", node_paths.PROTOCOL_WORKSPACE),
                        ("komand", node_paths.KOMAND_WORKSPACE)):
        manifest = os.path.join(root, "Cargo.toml")
        if os.path.isfile(manifest):
            found.append((label, manifest))
    return found


def cargo(subcommand="check") -> int:
    """`cargo <subcommand>` over every workspace. Returns the count that failed."""
    if not shutil_which("cargo"):
        print("  cargo is not on PATH -- skipping the Rust half", file=sys.stderr)
        return 1
    failures = 0
    for label, manifest in workspaces():
        argv = ["cargo", subcommand, "--manifest-path", manifest, "--all-features"]
        print(f"\n  🦀 {label}: {' '.join(argv[:2])} --all-features")
        if subprocess.call(argv) != 0:
            failures += 1
            print(f"  ❌ {label} failed")
        else:
            print(f"  ✅ {label}")
    if not workspaces():
        print("  no Cargo.toml on this node -- a walk that finds nothing is not a pass")
        return 1
    return failures


def shutil_which(name):
    from shutil import which
    return which(name)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        prog="test_rust.py", description=__doc__.split("\n")[0],
        formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--verify", action="store_true",
                        help="structural only: every target resolves, every schema parses")
    parser.add_argument("--cargo", action="store_true", help="cargo check on every workspace")
    parser.add_argument("--cargo-test", action="store_true", help="cargo test on every workspace")
    parser.add_argument("--list", action="store_true", help="every standalone target")
    parser.add_argument("--protocol", help="one crate's standalone mode")
    parser.add_argument("--instrument", help="one instrument class")
    parser.add_argument("--all", action="store_true", help="every standalone mode; slow")
    args = parser.parse_args(argv)

    if args.list:
        crate_tests.list_all()
        return 0
    if args.protocol:
        return 0 if crate_tests.test_protocol(args.protocol) else 1
    if args.instrument:
        return 0 if crate_tests.test_instrument(args.instrument) else 1
    if args.all:
        return crate_tests.main(["--all"])
    if args.verify:
        return crate_tests.verify()
    if args.cargo_test:
        return 1 if cargo("test") else 0
    if args.cargo:
        return 1 if cargo("check") else 0

    # The default gate, cheapest first: nothing spends a minute in cargo if a
    # path does not even resolve.
    print("🔎 structural")
    problems = crate_tests.verify()
    if problems:
        print("\n  structural check failed -- not running cargo")
        return 1
    print("\n🦀 cargo check")
    return 1 if cargo("check") else 0


if __name__ == "__main__":
    sys.exit(main())
