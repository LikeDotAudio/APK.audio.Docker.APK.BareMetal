#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""instrument_launcher.usable_serial against the serial-validity vectors.

The rule is the root contract's (`apkaudio_contracts.identity.
is_placeholder_serial`); the vectors are LIB.BENCH's
`SRC/vectors/usable_serial.json`, which its Rust twin tests against too. Every
`placeholders[]` entry must give "", every `identities[].raw` its `usable`
(upper-cased: this node folds case at the call site's request).

A contract vector, read where it is published; skipped, not failed, in a
checkout without LIB.BENCH beside this node.

    python3 PODS/POD.THICK/NODE.BareMetal/SRC/test/check-usable-serial.py
"""
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "Baremetal:Manager"))

import instrument_launcher  # noqa: E402

VECTORS = os.path.normpath(os.path.join(
    HERE, "..", "..", "..", "LIBRARY", "LIB.BENCH", "SRC", "vectors", "usable_serial.json"))


@unittest.skipUnless(os.path.isfile(VECTORS), "LIB.BENCH vectors not in this checkout")
class UsableSerialVectors(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with open(VECTORS, encoding="utf-8") as handle:
            cls.vectors = json.load(handle)

    def test_every_placeholder_identifies_nothing(self):
        for raw in self.vectors["placeholders"]:
            self.assertEqual(instrument_launcher.usable_serial(raw), "", repr(raw))

    def test_every_identity_survives_trimmed_and_upper_cased(self):
        for case in self.vectors["identities"]:
            self.assertEqual(instrument_launcher.usable_serial(case["raw"]),
                             case["usable"].upper(), repr(case["raw"]))

    def test_the_rule_is_the_contracts_not_a_vendored_copy(self):
        from apkaudio_contracts.identity import is_placeholder_serial
        self.assertIs(instrument_launcher.is_placeholder_serial, is_placeholder_serial)


if __name__ == "__main__":
    unittest.main(verbosity=2)
