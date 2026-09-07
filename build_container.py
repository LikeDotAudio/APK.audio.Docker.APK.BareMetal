#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Build the terminal-node image and bring the node up.

Owns: the docker invocations for this node, and the preflight in front of them
that resolves every `COPY` source in the Dockerfile before a layer is built.

    build_container.py preflight     every COPY source, resolved. Builds nothing
    build_container.py drift         is the RUNNING node running this tree's Python?
    build_container.py build         preflight, then docker build
    build_container.py up            preflight, then compose up -d --build
    build_container.py up --broker   ... with the mosquitto overlay
    build_container.py down          compose down
    build_container.py --dry-run …   print the docker command, run nothing

Must not: repair the Dockerfile. Preflight NAMES a source that has moved and
stops; choosing the new path is a decision — `backend/Core` became `Core/`,
`MQTT Data base` became `Storage:MQTT`, and `backend/Reporters/` became
nothing at all — and a tool that guessed would hide the drift it exists to
find.

Must not: offer a bind mount for a path in this repository. Compose
re-serialises even the long `type: bind` form and refuses every path crossing
`APK:DOCKERS`, because the colon is read as the `source:target:mode`
separator in every form. Measured 2026-09-07: `docker compose config` echoes
the long form back unchanged and `up` then dies at create with `invalid volume
specification: '<path>:<target>:rw'`. Files reach the image through `COPY`,
which is why `up` is always `--build --force-recreate` here: an `up` without
the first runs the last image rather than your edit, and an `up` without the
second leaves the OLD CONTAINER running a freshly built image, which is a
quieter way to make the same mistake.

Which is why `drift` exists. The image is the deployment — a terminal machine
has no checkout to mount — so the Python under `/app/BareMetal` is a photograph
of this tree taken at build time, and it goes stale in silence. On 2026-09-07
the node was still presenting a client id that a landed fix had removed hours
earlier, and nothing anywhere said so. `drift` diffs the running container's
staged Python against the tree, file by file, and answers `unreachable` rather
than `agree` when the node is not up. PLAN-856.01.

Non-obvious constraints:

  · WHY PREFLIGHT EXISTS AT ALL. On 2026-09-04 the nested `APK:BareMetal/`
    level dissolved and 6,505 files rose one directory. Nine of the
    Dockerfile's COPY sources still named the old path, and nothing said so:
    `docker build` fails on the first of them after minutes of cargo, and the
    four `check.sh` lanes naming those same paths reported nothing, because a
    lane whose declared path is missing is skipped rather than failed. This
    runs in a second and names all of them at once.

  · THE BUILD CONTEXT IS THE REPOSITORY ROOT. The image stages from
    `APK:DOCKERS/APK:audio:WebPortal/` as well as this node, so every COPY
    source is repo-root-relative and preflight resolves them the same way the
    daemon will. `.dockerignore` at that root is what keeps the 281 MB of
    `contracts/node_modules` out of the context.
"""
from __future__ import annotations

import argparse
import os
import sys

MODULES_DIRECTORY = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                 "Baremetal:Manager")
if MODULES_DIRECTORY not in sys.path:
    sys.path.insert(0, MODULES_DIRECTORY)

import container_image


def run_preflight(args) -> int:
    ok, rows = container_image.preflight()
    missing = [row for row in rows if not row[3]]
    print(f"{len(rows)} COPY source(s) in {container_image.DOCKERFILE}")
    print(f"context {container_image.BUILD_CONTEXT}\n")
    for number, source, resolved, exists in rows:
        print(("  OK   " if exists else "  MISS ") + f"L{number:<4} {source}")
    if missing:
        print(f"\n{len(missing)} source(s) do not resolve. The image cannot build.")
        print("Each is a path that moved; `Manager.py where` shows the current layout.")
    return 0 if ok else 1


def run_drift(args) -> int:
    verdict, rows = container_image.drift(container=args.container)
    if verdict == "unreachable":
        print(f"⚠️  {args.container} is not reachable — nothing to compare.")
        print(f"   {rows[0][2]}")
        # NOT exit 0. "I could not look" is a different answer from "they agree",
        # and conflating them is how the drift stayed invisible in the first place.
        return 2
    if verdict == "agree":
        print(f"✅ {args.container} is running this tree's Python.")
        return 0
    print(f"❌ {args.container} has drifted from this tree — {len(rows)} file(s):\n")
    for path, mine, theirs, state in rows:
        print(f"  {state:14s} {path}")
        if state == "changed":
            print(f"                 tree {mine}   image {theirs}")
    print("\n  The image is the deployment; nothing here is mounted. Rebuild:")
    print("      python3 'APK:DOCKERS/APK:BareMetal/build_container.py' up")
    return 1


def run_build(args) -> int:
    if run_preflight(args) and not args.force:
        return 1
    return container_image.build(no_cache=args.no_cache, dry_run=args.dry_run)


def run_up(args) -> int:
    if run_preflight(args) and not args.force:
        return 1
    return container_image.compose("up", broker=args.broker, hardware=args.hardware,
                                   dry_run=args.dry_run)


def run_down(args) -> int:
    return container_image.compose("down", dry_run=args.dry_run)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        prog="build_container.py", description=__doc__.split("\n")[0],
        formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dry-run", action="store_true",
                        help="print the docker command, run nothing")
    parser.add_argument("--force", action="store_true",
                        help="build even though a COPY source is missing. It will fail")
    sub = parser.add_subparsers(dest="command")

    # `--dry-run` and `--force` are declared on the top-level parser AND on every
    # subparser. argparse otherwise accepts them only BEFORE the subcommand, and
    # `build_container.py build --dry-run` — the order anyone actually types —
    # exits with "unrecognized arguments". For a flag whose whole purpose is to
    # not run docker, being silently rejected is the wrong way to be wrong.
    def shared(target):
        target.add_argument("--dry-run", action="store_true", dest="dry_run",
                            help="print the docker command, run nothing")
        target.add_argument("--force", action="store_true",
                            help="build even though a COPY source is missing. It will fail")

    preflight = sub.add_parser("preflight", help="resolve every COPY source; build nothing")
    shared(preflight)
    drift = sub.add_parser("drift", help="diff the running node's staged Python against this tree")
    drift.add_argument("--container", default=container_image.CONTAINER_NAME,
                       help=f"container to inspect (default: {container_image.CONTAINER_NAME})")
    shared(drift)
    build = sub.add_parser("build", help="preflight, then docker build")
    build.add_argument("--no-cache", action="store_true")
    shared(build)
    up = sub.add_parser("up", help="preflight, then compose up -d --build")
    up.add_argument("--broker", action="store_true", help="add the mosquitto overlay")
    up.add_argument("--hardware", action="store_true", help="add the hardware overlay")
    shared(up)
    down = sub.add_parser("down", help="compose down")
    shared(down)

    # Parse twice: once to see the top-level flags, once for the subcommand. A
    # subparser's `False` default would otherwise overwrite `--dry-run` given
    # ahead of the subcommand, so the two positions are OR'd rather than the
    # later one winning.
    leading, _ = parser.parse_known_args(argv)
    args = parser.parse_args(argv)
    args.dry_run = bool(getattr(args, "dry_run", False)) or bool(leading.dry_run)
    args.force = bool(getattr(args, "force", False)) or bool(leading.force)
    if args.command is None:
        parser.print_help()
        return 0
    for attribute, default in (("no_cache", False), ("broker", False), ("hardware", False)):
        if not hasattr(args, attribute):
            setattr(args, attribute, default)
    if not hasattr(args, "container"):
        args.container = container_image.CONTAINER_NAME
    return {"preflight": run_preflight, "drift": run_drift, "build": run_build,
            "up": run_up, "down": run_down}[args.command](args)


if __name__ == "__main__":
    sys.exit(main())
