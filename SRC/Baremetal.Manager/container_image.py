#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The terminal node's container contract — the ONE copy of it. See `build_container.py`.

Owns: the `docker build` / `compose up` invocations for this node, the PREFLIGHT
that resolves every Dockerfile `COPY` source against the build context, and
`drift()`. `../build_container.py` is the command line over this module and holds
argv and printing only. The rules below live HERE and are cited from there: they
were written out twice, almost sentence for sentence, and an edit to one of them
landed in one copy. PLAN-473.01.

Must not: repair the Dockerfile. Preflight NAMES a source that has moved and
stops; choosing the new path is a decision — `backend/Core` became `Core/`,
`MQTT Data base` became `Storage:MQTT`, and `backend/Reporters/` became nothing
at all — and a tool that guessed would hide the drift it exists to find.

Must not: offer a compose bind mount for a path in this repository. Compose
re-serialises even the long `type: bind` form into `source:target:mode` and every
path here crosses `APK:PODS`. Measured 2026-09-07: `compose config` echoes the
long form back unchanged and `up` dies with `invalid volume specification`. A host
path that must reach docker goes through `mount_arguments()`, never `-v`.

Every `up` is `--build --force-recreate`, because nothing is mounted and files
reach the image only by `COPY`: without the first it runs the last image rather
than your edit, and without the second it leaves the OLD container running the
freshly built one. `drift()` catches it when that happens anyway. PLAN-856.01.

THE BUILD CONTEXT IS THE REPOSITORY ROOT, not this directory — the image also
stages from `APK:PODS/APK:audio:WebPortal/`, so every COPY source is written
repo-root-relative and preflight resolves it the way the daemon will.

WHY PREFLIGHT EXISTS: on 2026-09-04 the nested `APK:BareMetal/` level dissolved,
6,505 files rose one directory, and nine COPY sources still named the old path.
`docker build` fails on the first after minutes of cargo, and four lanes of the
shell gate runner naming those paths reported nothing, because a lane whose
declared path is missing was skipped rather than failed. This runs in a second
with no daemon. That runner was deleted on purpose in `2240c51e5`, so what runs
this now is `build_container.py preflight`, whose exit status is the verdict.
"""
from __future__ import annotations

import datetime
import hashlib
import os
import re
import shlex
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import node_paths

DOCKERFILE = os.path.join(node_paths.DOCKER_DIRECTORY, "Dockerfile")
COMPOSE_FILE = os.path.join(node_paths.DOCKER_DIRECTORY, "docker-compose.yml")
BROKER_OVERLAY = os.path.join(node_paths.DOCKER_DIRECTORY, "docker-compose.broker.yml")
HARDWARE_OVERLAY = os.path.join(node_paths.DOCKER_DIRECTORY, "docker-compose.hardware.yml")
BUILD_CONTEXT = node_paths.REPOSITORY_ROOT
IMAGE_NAME = os.environ.get("APK_IMAGE", "node-baremetal:local")
CONTAINER_NAME = os.environ.get("APK_CONTAINER", "Node-BareMetal")

# THE PYTHON THAT IS COPIED INTO THE RUNTIME IMAGE, as `(host, container)`.
#
# This table mirrors the runtime `COPY` block of the Dockerfile and exists for
# one reason: to be COMPARED against a running container. Everything here
# arrives by COPY and nothing is mounted, so the files under `/app/BareMetal`
# are a photograph of the tree at build time and go stale silently — the whole
# of PLAN-856.01. `drift()` diffs the two.
#
# Only the Python is listed. The Rust is compiled into four binaries whose
# sources are not in the runtime image at all, so there is nothing there to
# compare; a binary's provenance is `APK_IMAGE_REV`, which the Dockerfile stamps.
#
# IF A `COPY` IS ADDED TO THE DOCKERFILE AND NOT HERE, drift goes unreported for
# it. That is why `drift()` also walks the container for `.py` files it has no
# host counterpart for and names them, rather than only checking what it knows.
STAGED_PYTHON = (
    ("Baremetal.Manager", "/app/BareMetal/Baremetal.Manager"),
    # RESOLVED, NOT SPELLED: both trees left the node for repositories of their
    # own (`POD.databus/DATABUS.agent.MQTT`, `APK:plugin:DESKTOP_MONITOR/SRC`),
    # and `PLUGINS/<name>` under the node named nothing. `node_paths` finds them
    # in a checkout and in the image; an absolute path survives the join below.
    (node_paths.MQTT_DIRECTORY, "/app/BareMetal/Storage:MQTT"),
    (os.path.join(node_paths.CONTRACTS_PYTHON_DIRECTORY, "apkaudio_contracts"),
     "/app/BareMetal/contracts/python/apkaudio_contracts"),
    ("Manager.py", "/app/BareMetal/Manager.py"),
    ("test_rust.py", "/app/BareMetal/test_rust.py"),
    ("build_container.py", "/app/BareMetal/build_container.py"),
)


def stamp_environment():
    """`APK_IMAGE_REV` / `APK_IMAGE_BUILT` for a build of THIS working tree.

    The rev carries a `-dirty` suffix when the tree has uncommitted changes,
    because an image built from a dirty tree is reproducible from no commit and
    a stamp that hid that would be worse than no stamp. `unstamped` is the
    honest answer when git cannot be reached at all — never a guess.
    """
    rev = "unstamped"
    try:
        head = subprocess.run(["git", "-C", BUILD_CONTEXT, "rev-parse", "--short", "HEAD"],
                              capture_output=True, text=True, timeout=10)
        if head.returncode == 0 and head.stdout.strip():
            rev = head.stdout.strip()
            dirty = subprocess.run(["git", "-C", BUILD_CONTEXT, "status", "--porcelain"],
                                   capture_output=True, text=True, timeout=30)
            if dirty.returncode == 0 and dirty.stdout.strip():
                rev += "-dirty"
    except (OSError, subprocess.SubprocessError):
        pass
    built = datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat()
    return {"APK_IMAGE_REV": rev, "APK_IMAGE_BUILT": built}


def _digest(path):
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()[:12]


def _host_python():
    """`{container path: digest}` for every `.py` this tree would stage."""
    found = {}
    for relative, target in STAGED_PYTHON:
        source = os.path.join(node_paths.NODE_ROOT, relative)
        if os.path.isfile(source):
            if source.endswith(".py"):
                found[target] = _digest(source)
            continue
        if not os.path.isdir(source):
            # A declared source that is not on disk is a fault in THIS table,
            # not an absence to skip past — the same argument preflight makes.
            found[target] = "MISSING-IN-TREE"
            continue
        for root, _dirs, files in os.walk(source):
            for name in files:
                if not name.endswith(".py"):
                    continue
                absolute = os.path.join(root, name)
                inside = os.path.relpath(absolute, source)
                found[target + "/" + inside.replace(os.sep, "/")] = _digest(absolute)
    return found


def _container_python(container=CONTAINER_NAME):
    """`(running, {container path: digest})` for the live node.

    The digest is computed INSIDE the container by the same hashlib, so the two
    sides cannot disagree about how bytes are read — and each staged root is
    passed as its own argv element rather than through a shell, because
    `Monitor Probes` has a space in it and `Storage:MQTT` has a colon.
    """
    script = (
        "import hashlib,os,sys\n"
        "for base in sys.argv[1:]:\n"
        "    if os.path.isfile(base):\n"
        "        paths=[base]\n"
        "    else:\n"
        "        paths=[os.path.join(r,n) for r,_,fs in os.walk(base) for n in fs if n.endswith('.py')]\n"
        "    for p in paths:\n"
        "        if not p.endswith('.py'): continue\n"
        "        print(p+'\\t'+hashlib.sha256(open(p,'rb').read()).hexdigest()[:12])\n"
    )
    argv = ["docker", "exec", container, "python3", "-c", script]
    argv += [target for _relative, target in STAGED_PYTHON]
    try:
        result = subprocess.run(argv, capture_output=True, text=True, timeout=120)
    except (OSError, subprocess.SubprocessError) as exc:
        return False, {"error": str(exc)}
    if result.returncode != 0:
        return False, {"error": (result.stderr or result.stdout).strip()}
    seen = {}
    for line in result.stdout.splitlines():
        if "\t" in line:
            path, digest = line.rsplit("\t", 1)
            seen[path] = digest
    return True, seen


def drift(container=CONTAINER_NAME):
    """`(verdict, rows)` — is the running node running THIS tree's Python?

    `verdict` is `"agree"`, `"drift"`, or `"unreachable"`. A row is
    `(container path, host digest, container digest, state)` where state is one
    of `changed`, `only-in-tree`, `only-in-image`.

    `unreachable` is NOT `agree`. A node that is not running cannot be compared
    and saying so is the whole point: PLAN-856.01 happened because the drift was
    invisible, and a checker that answered "fine" when it could not look would
    reproduce it exactly.
    """
    host = _host_python()
    running, image = _container_python(container)
    if not running:
        return "unreachable", [("", "", image.get("error", ""), "unreachable")]
    rows = []
    for path in sorted(set(host) | set(image)):
        mine, theirs = host.get(path), image.get(path)
        if mine == theirs:
            continue
        if theirs is None:
            rows.append((path, mine, "", "only-in-tree"))
        elif mine is None:
            rows.append((path, "", theirs, "only-in-image"))
        else:
            rows.append((path, mine, theirs, "changed"))
    return ("drift" if rows else "agree"), rows

# `COPY --from=<stage>` names a path inside a previous build stage, which is not
# on this filesystem and cannot be preflighted.
_COPY = re.compile(r"^\s*COPY\s+(.*)$", re.IGNORECASE)
_FLAG = re.compile(r"^--\w[\w-]*(=|$)")


def copy_sources(dockerfile: str = DOCKERFILE):
    """Every host path a COPY reads, as `(line number, source)`.

    Handles both spellings: the shell form `COPY a b`, and the JSON-array form
    `COPY ["a b", "dst"]` — which is the ONLY form that works when a source
    contains a space, and this tree has `Monitor Probes` and `Simulation:SPICE`.
    A source is dropped when the instruction carries `--from=`, because that
    path lives in an earlier stage rather than on disk.
    """
    found = []
    with open(dockerfile, encoding="utf-8") as handle:
        pending = ""
        for number, raw in enumerate(handle, start=1):
            line = raw.rstrip("\n")
            if pending:
                line, pending = pending + " " + line.strip(), ""
            if line.rstrip().endswith("\\"):
                pending = line.rstrip()[:-1]
                continue
            match = _COPY.match(line)
            if not match:
                continue
            body = match.group(1).strip()
            if body.startswith("["):
                try:
                    parts = [p.strip().strip('"') for p in
                             body.strip("[]").split('",')]
                    parts = [p.strip().strip('"').strip() for p in parts if p.strip()]
                except ValueError:
                    continue
            else:
                try:
                    parts = shlex.split(body)
                except ValueError:
                    continue
            parts = [p for p in parts if not _FLAG.match(p)]
            if "--from" in body.lower():
                continue
            for source in parts[:-1]:          # the last argument is the destination
                found.append((number, source))
    return found


def preflight(dockerfile: str = DOCKERFILE, context: str = BUILD_CONTEXT):
    """`(ok, rows)` where a row is `(line, source, resolved, exists)`.

    Resolution is context-relative, exactly as the daemon does it, so a source
    that only exists relative to the Dockerfile's own directory is correctly
    reported missing.
    """
    rows = []
    for number, source in copy_sources(dockerfile):
        resolved = os.path.normpath(os.path.join(context, source))
        rows.append((number, source, resolved, os.path.exists(resolved)))
    return all(row[3] for row in rows), rows


def mount_arguments(pairs):
    """`--mount type=bind,...` for each `(host, container)`.

    NEVER `-v`. `docker run -v` splits its argument on `:` and every path in
    this repository carries at least one, so `-v "APK:PODS/x:/app"` is read
    as four fields and refused with `too many colons` — or worse, accepted as
    the wrong three.
    """
    arguments = []
    for host, container in pairs:
        arguments += ["--mount",
                      f"type=bind,source={os.path.abspath(host)},target={container}"]
    return arguments


def _run(argv, dry_run=False, environment=None):
    print("  $ " + " ".join(shlex.quote(a) for a in argv))
    if dry_run:
        return 0
    if environment:
        merged = dict(os.environ)
        merged.update(environment)
        return subprocess.call(argv, env=merged)
    return subprocess.call(argv)


def build(no_cache=False, dry_run=False):
    argv = ["docker", "build", "-f", DOCKERFILE, "-t", IMAGE_NAME]
    # The image signs itself. See `stamp_environment` and the ARG pair at the
    # foot of the Dockerfile — it is the last layer, so this costs a rebuild of
    # nothing but the metadata.
    for key, value in stamp_environment().items():
        argv += ["--build-arg", f"{key}={value}"]
    if no_cache:
        argv.append("--no-cache")
    argv.append(BUILD_CONTEXT)
    return _run(argv, dry_run)


def compose(action="up", broker=False, hardware=False, dry_run=False):
    argv = ["docker", "compose", "-f", COMPOSE_FILE]
    if broker and os.path.exists(BROKER_OVERLAY):
        argv += ["-f", BROKER_OVERLAY]
    if hardware and os.path.exists(HARDWARE_OVERLAY):
        argv += ["-f", HARDWARE_OVERLAY]
    if action == "up":
        # `--build` is not an optimisation. Nothing is bind-mounted in (see the
        # contract), so an `up` without it runs whatever the last image held.
        #
        # `--force-recreate` for the same reason one level up: compose leaves a
        # container alone when only its IMAGE changed and its config did not, so
        # a rebuilt image can sit in the daemon while the old container goes on
        # running. That is precisely how the bench spent 2026-09-07 publishing a
        # pre-PLAN-781 client id. PLAN-856.01.
        argv += ["up", "-d", "--build", "--force-recreate"]
    elif action == "down":
        argv += ["down"]
    else:
        argv += [action]
    # Compose interpolates the stamp out of the environment (see `build.args` in
    # docker-compose.yml); a bare `docker compose up` gets `unstamped`.
    return _run(argv, dry_run, environment=stamp_environment() if action == "up" else None)
