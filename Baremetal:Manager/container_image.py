#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Build the terminal-node image, and refuse to start a build that cannot work.

Owns: the `docker build` / `compose up` invocations for this node, and the
PREFLIGHT in front of them — every `COPY` source in the Dockerfile resolved
against the build context before a layer is built.

Must not: edit the Dockerfile. Preflight REPORTS a source that has moved; a
tool that silently repointed a COPY would hide exactly the drift it exists to
find, and the correct new path is a decision (`backend/Core` became `Core/`,
but `backend/Reporters/` became nothing at all).

Must not: use a compose bind mount for anything in this repository. Compose
re-serialises even the long `type: bind` form and refuses every path crossing
`APK:DOCKERS` — the colon is read as the `source:target:mode` separator no
matter which form is written. Files reach the image through `COPY`, which is
why every `up` here is a `--build`.

Non-obvious constraints:

  · THE BUILD CONTEXT IS THE REPOSITORY ROOT, not this directory. The image
    stages files from `APK:DOCKERS/APK:audio:WebPortal/` as well as this node,
    so every COPY source is written repo-root-relative and preflight resolves
    them the same way.

  · WHY PREFLIGHT EXISTS. On 2026-09-04 the nested `APK:BareMetal/` level was
    dissolved and 6,505 files rose one directory. Nine of the Dockerfile's
    COPY sources still named the old path. `docker build` reports that as a
    failure on one line, mid-build, after minutes of cargo — and the four
    `check.sh` lanes naming the same paths reported nothing at all, because a
    lane whose declared path is missing was skipped rather than failed. This
    check is cheap, runs first, and names every broken source at once.

  · `docker -v` AND COMPOSE SHORT MOUNTS SPLIT ON THE COLON. Any host path
    handed to docker here is passed as `--mount type=bind,source=,target=`,
    never `-v`. `mount_arguments()` is the one place that is spelled.
"""
from __future__ import annotations

import os
import re
import shlex
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import node_paths

DOCKERFILE = os.path.join(node_paths.NODE_ROOT, "Dockerfile")
COMPOSE_FILE = os.path.join(node_paths.NODE_ROOT, "docker-compose.yml")
BROKER_OVERLAY = os.path.join(node_paths.NODE_ROOT, "docker-compose.broker.yml")
HARDWARE_OVERLAY = os.path.join(node_paths.NODE_ROOT, "docker-compose.hardware.yml")
BUILD_CONTEXT = node_paths.REPOSITORY_ROOT
IMAGE_NAME = os.environ.get("APK_IMAGE", "node-baremetal:local")

# `COPY --from=<stage>` names a path inside a previous build stage, which is not
# on this filesystem and cannot be preflighted.
_COPY = re.compile(r"^\s*COPY\s+(.*)$", re.IGNORECASE)
_FLAG = re.compile(r"^--\w[\w-]*(=|$)")


def copy_sources(dockerfile: str = DOCKERFILE):
    """Every host path a COPY reads, as `(line number, source)`.

    Handles both spellings: the shell form `COPY a b`, and the JSON-array form
    `COPY ["a b", "dst"]` — which is the ONLY form that works when a source
    contains a space, and this tree has `MQTT Data base` and `Monitor Probes`.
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
    this repository carries at least one, so `-v "APK:DOCKERS/x:/app"` is read
    as four fields and refused with `too many colons` — or worse, accepted as
    the wrong three.
    """
    arguments = []
    for host, container in pairs:
        arguments += ["--mount",
                      f"type=bind,source={os.path.abspath(host)},target={container}"]
    return arguments


def _run(argv, dry_run=False):
    print("  $ " + " ".join(shlex.quote(a) for a in argv))
    if dry_run:
        return 0
    return subprocess.call(argv)


def build(no_cache=False, dry_run=False):
    argv = ["docker", "build", "-f", DOCKERFILE, "-t", IMAGE_NAME]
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
        argv += ["up", "-d", "--build"]
    elif action == "down":
        argv += ["down"]
    else:
        argv += [action]
    return _run(argv, dry_run)
