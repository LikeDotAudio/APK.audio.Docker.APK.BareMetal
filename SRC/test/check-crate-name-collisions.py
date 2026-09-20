#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Two directories holding one crate must not be able to drift in silence.

Owns the decision in `crate_tests.crate_name_collisions()` — which
`test_rust.py --verify` calls on every run — and exercises it against FIXTURES
rather than against this tree, because the only way to test it on disk is to
invent a fourth duplicated crate in a checkout other sessions share.

WHY THE DECISION EXISTS. `cargo` reports a duplicate package name only for two
crates in the SAME workspace. This node has three workspaces and crates that
belong to none of them: `AUDIO/Audio:AVB` is a member of nothing, so two folders
declaring `apkaudio-avb-milan` produce no error anywhere. Measured 2026-09-05,
the pair was kept in step by a policy written in one changelog sentence; four
days later seven files had forked and nothing had failed. PLAN-1107.01.

WHY THE THREE KNOWN ONES DO NOT FAIL, AND WHY THAT IS NOT A BASELINE. They are
three names in a dict in `crate_tests.py` with the reason beside each, because
the deduplication is reserved to the author (PLAN-340.01) and is what
PLAN-1014.01 is blocked on. A fourth collision fails. A declared collision that
has GONE also fails — so the allowance cannot outlive the duplication, and
whoever settles the naming deletes a line in the same act.

    python3 "APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/test/check-crate-name-collisions.py"
"""

import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "Baremetal:Manager"))

import crate_tests

failures = 0


def ok(name, cond, why=""):
    global failures
    print(f"  {'ok  ' if cond else 'FAIL'}  {name}")
    if not cond:
        failures += 1
        if why:
            print(f"        {why}")


PKG = '[package]\nname = "%s"\nversion = "0.1.0"\n'
BIN = '\n[[bin]]\nname = "%s"\npath = "src/bin/x.rs"\n'
DEP = '\n[dependencies]\nname = "not-a-package-name"\n'

# ── the reader ──────────────────────────────────────────────────────────────
pkg, bins = crate_tests.declared_crate_names(PKG % "alpha" + BIN % "alpha-tool" + DEP)
ok("the package name and the bin names come out, and a `[dependencies]` key does not",
   pkg == "alpha" and bins == ["alpha-tool"], f"got {pkg!r}, {bins!r}")

ok("a manifest with no `[package]` section answers None rather than guessing",
   crate_tests.declared_crate_names(BIN % "orphan")[0] is None)

# ── the decision ────────────────────────────────────────────────────────────
known = dict(crate_tests.KNOWN_CRATE_COLLISIONS)


def verdict(manifests, allow=None):
    """Run the decision with a chosen allowance, restoring the real one after."""
    crate_tests.KNOWN_CRATE_COLLISIONS = known if allow is None else allow
    try:
        return crate_tests.crate_name_collisions(manifests)
    finally:
        crate_tests.KNOWN_CRATE_COLLISIONS = known


problems, allowed = verdict({"a/Cargo.toml": PKG % "alpha",
                             "b/Cargo.toml": PKG % "beta"}, allow={})
ok("two crates with different names are not a collision", not problems, str(problems))

problems, allowed = verdict({"a/Cargo.toml": PKG % "same",
                             "b/Cargo.toml": PKG % "same"}, allow={})
ok("THE DEFECT: one name in two manifests fails, and both paths are named",
   len(problems) == 1 and "a/Cargo.toml" in problems[0] and "b/Cargo.toml" in problems[0],
   str(problems))

problems, allowed = verdict({"a/Cargo.toml": PKG % "alpha" + BIN % "shared",
                             "b/Cargo.toml": PKG % "beta" + BIN % "shared"}, allow={})
ok("...and a shared [[bin]] name fails the same way — two binaries, one file name",
   len(problems) == 1 and "shared" in problems[0], str(problems))

problems, allowed = verdict({"a/Cargo.toml": PKG % "solo" + BIN % "solo"}, allow={})
ok("a crate whose binary is named after itself is NOT a collision with itself",
   not problems, str(problems))

problems, allowed = verdict({"a/Cargo.toml": PKG % "same", "b/Cargo.toml": PKG % "same"},
                            allow={"same": "declared, on purpose"})
ok("a DECLARED collision passes and is reported by name",
   not problems and allowed == ["same"], f"{problems} / {allowed}")

problems, allowed = verdict({"a/Cargo.toml": PKG % "alpha"},
                            allow={"gone": "settled long ago"})
ok("an allowance that no longer collides FAILS — it cannot outlive its duplication",
   len(problems) == 1 and "gone" in problems[0], str(problems))

# ── and the real tree, through the same door `--verify` uses ────────────────
real = crate_tests.read_manifests(crate_tests.SCRIPT_DIR)
problems, allowed = crate_tests.crate_name_collisions(real)
ok(f"this node's {len(real)} manifests carry no undeclared collision", not problems,
   "; ".join(problems))
ok("...and all three declared ones are still real duplications",
   sorted(allowed) == sorted(crate_tests.KNOWN_CRATE_COLLISIONS),
   f"declared {sorted(crate_tests.KNOWN_CRATE_COLLISIONS)}, colliding {sorted(allowed)}")

print()
if failures:
    print(f"crate name collisions: {failures} assertion(s) failed")
    sys.exit(1)
print("crate name collisions: 10 of 10 — a fourth would fail, and so would an allowance")
print(f"  that outlived its duplication. Declared today: {', '.join(sorted(allowed))}")
