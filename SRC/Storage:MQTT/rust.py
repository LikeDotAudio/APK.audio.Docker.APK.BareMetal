#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""DEPRECATED - forwards to the Rust manager at the BareMetal root.

This file used to be a divergent FORK of that manager. The two copies resolved
RUST_CORE_DIR to OPPOSITE workspaces, so which Rust backend you built depended
on which copy you happened to run (see ../AUDIT.md, finding F6). They are now
merged, and this shim only preserves the default callers of THIS path expected:
it forwards with `--target baremetal` unless a --target is given explicitly.

The manager is `Baremetal:Manager/cargo_workspace.py`, and it has had three
names: `APK: Bare-Metal-rust.py`, then `rust.py` at the node root, then its
present one when the node's Python tools were gathered into `Baremetal:Manager/`
and the file was renamed for what it manages rather than what it is written in.
Resolving it by a single hard-coded string is what broke this shim in 2026-08:
the rename landed, this file was never told, and every invocation printed a
helpful deprecation notice and then died on Errno 2.

A TWO-NAME LIST THEN WENT DEAD THE SAME WAY. The tolerance covers a RENAME, and
the third change was a MOVE -- both names it knew sat at the node root, and
nothing here walks outward or downward from `_ROOT`. So a list is only as alive
as the lane that runs it: `mqttstore` asserts `canonical()` resolves, and that
assertion is the only reason this was found rather than discovered by a caller.

All three names are tried, newest first, and none matching is reported loudly
rather than handed to the interpreter as a path.

Use the manager directly. PLAN-144.01 settled the second name, PLAN-747.01 the
third; this shim stays only until the callers of THIS path are gone.
"""

import os
import sys

_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Most-recent name first. Every entry is a name the manager has actually held,
# and the list is not mirrored anywhere any more: it used to say it mirrored
# BACKEND_MANAGER_CANDIDATES in APK:DOCKERS/Manager:container_manager.py, and
# that symbol -- with the 2,850-line Tkinter manager it belonged to -- is gone.
# A comment naming a second list is a claim somebody has to maintain; this one
# outlived its subject silently. There is one list, and it is this one.
CANDIDATES = (
    os.path.join(_ROOT, "Baremetal:Manager", "cargo_workspace.py"),
    os.path.join(_ROOT, "rust.py"),
    os.path.join(_ROOT, "APK: Bare-Metal-rust.py"),
)


def canonical():
    """The first candidate that exists, or None -- never a path nobody checked."""
    for path in CANDIDATES:
        if os.path.exists(path):
            return path
    return None


if __name__ == "__main__":
    target = canonical()
    if target is None:
        print("[rust.py] the Rust manager is at none of the names it has had:",
              file=sys.stderr)
        for path in CANDIDATES:
            print(f"           {path}", file=sys.stderr)
        sys.exit(2)

    print(f"[rust.py] DEPRECATED: use {target} (forwarding with --target baremetal)",
          file=sys.stderr)

    argv = sys.argv[1:]
    if not any(a == "--target" or a.startswith("--target=") for a in argv):
        argv = ["--target", "baremetal"] + argv

    os.execv(sys.executable, [sys.executable, target] + argv)
