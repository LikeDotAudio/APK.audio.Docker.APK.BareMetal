#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""DEPRECATED - forwards to the Rust manager at the BareMetal root.

This file used to be a divergent FORK of that manager. The two copies resolved
RUST_CORE_DIR to OPPOSITE workspaces, so which Rust backend you built depended
on which copy you happened to run (see ../AUDIT.md, finding F6). They are now
merged, and this shim only preserves the default callers of THIS path expected:
it forwards with `--target baremetal` unless a --target is given explicitly.

The manager is `APK:BareMetal/rust.py` -- the name every caller, the README and
its own docstring always used. It spent a while on disk as
`APK: Bare-Metal-rust.py`, and resolving it by a single hard-coded string is
what broke this shim then: the rename landed and this file was never told, so
every invocation printed a helpful deprecation notice and then died on Errno 2.
Both names are still tried, newest first, and neither matching is reported
loudly rather than handed to the interpreter as a path.

Use the manager directly. PLAN-144.01 settled the name; this shim stays only
until the callers of THIS path are gone.
"""

import os
import sys

_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Most-recent name first, mirroring BACKEND_MANAGER_CANDIDATES in
# APK:DOCKERS/Manager:container_manager.py.
CANDIDATES = (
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
        print("[rust.py] the Rust manager is not at either name it has had:",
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
