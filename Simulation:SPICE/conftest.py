#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🔖 What a test in this folder needs before it can run.

Thirty-five tests prove the strongest claims this engine makes -- byte-identical
`.cir` round trips, 21 cards surviving KiCad, both decks solving to identical
peaks on ngspice -- and none of them ran unless somebody remembered to. Work
that is verified only by hand is verified once, so they are registered in
`.apk.scripts/check.sh`.

Registering them needed a split. Two thirds of the suite is pure Python and the
pure-Python geometric reader; the rest wants a real `ngspice` or a real
`kicad-cli` on PATH, and a contributor without those still has to be able to
commit. `sql-connection` set the precedent -- a check needing an external thing
is advisory, its sibling that needs nothing is blocking -- and the same split
applies here:

    check.sh spice-io        blocking   -m "not needs_kicad and not needs_ngspice"
    check.sh spice-kicad     advisory   -m needs_kicad
    check.sh spice-ngspice   advisory   -m needs_ngspice

The trap that was worth avoiding is a single `spice` project that skips whole
when one binary is missing: that turns the pure-Python two thirds into a check
that never runs on CI either.

The marks are applied from each test class's own `REQUIRES` tuple rather than
written on the classes as decorators, so the files stay runnable under plain
`python3 test_io_roundtrip.py` with no pytest installed -- the `skipUnless`
decorators are what does the work there, and they stay.
"""

import shutil
import os

_BINARY = {
    "kicad-cli": ("needs_kicad", os.environ.get("KICAD_CLI", "kicad-cli")),
    "ngspice": ("needs_ngspice", "ngspice"),
}


def pytest_configure(config):
    config.addinivalue_line("markers", "needs_kicad: needs a real kicad-cli on PATH")
    config.addinivalue_line("markers", "needs_ngspice: needs a real ngspice on PATH")


def pytest_collection_modifyitems(items):
    """Mark every test by what its class says it requires.

    `REQUIRES` on the class is the declaration; a class with none is pure Python
    and therefore blocking. A test module that imports ngspice_run at the top is
    NOT thereby a needs_ngspice test -- importing the runner is free, running it
    is not.
    """
    import pytest
    for item in items:
        cls = getattr(item, "cls", None)
        for binary in getattr(cls, "REQUIRES", ()):
            mark, _ = _BINARY[binary]
            item.add_marker(getattr(pytest.mark, mark))


def missing_binaries():
    """Which of the two are not on PATH. Used by check.sh to say why it skipped."""
    return [name for name, (_, exe) in _BINARY.items() if shutil.which(exe) is None]


if __name__ == "__main__":
    missing = missing_binaries()
    print(" ".join(missing) if missing else "")
