#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The census derives a folder's topic the way the orchestrator publishes it.

Owns `protocol_census.publisher_topic()`, the Python model of mqtt.rs
`module_topic` (NODE.BareMetal 5229192): the section named after the folder,
failing that the ONE section that declares its own `topic`, and two or none
describe nothing. LIB.SNMP is `[lib_snmp]`; the orchestrator publishes
`Protocols/lib_snmp` for it and the census used to skip it
(LOOSE-census-one-section-fallback). The cases are mqtt.rs's test
`a_folder_section_or_the_one_section_with_a_topic_describes_the_module`.

Run directly:
    python3 "PODS/POD.THICK/NODE.BareMetal/SRC/test/check-census-publisher-topic.py"
"""

import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "Baremetal.Manager"))

import protocol_census as C  # noqa: E402

ROOT = C.PROTOCOL_ROOT


def sections(text: str):
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "config.ini")
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(text)
        return C.read_ini(path)[1]


class PublisherTopic(unittest.TestCase):
    def test_the_one_section_with_a_topic_describes_the_folder(self):
        lib = sections("[lib_snmp]\nenabled = false\ntopic = APK.audio/System/Protocols/lib_snmp\n")
        self.assertEqual(C.publisher_topic("SNMP", lib),
                         ("APK.audio/System/Protocols/lib_snmp", "lib_snmp"))

    def test_the_named_section_wins_and_spells_the_default(self):
        named = sections("[snmp]\nenabled = true\n")
        self.assertEqual(C.publisher_topic("SNMP", named), (ROOT + "/snmp", "snmp"))
        both = sections("[other]\ntopic = APK.audio/x/other\n[snmp]\nenabled = true\n")
        self.assertEqual(C.publisher_topic("SNMP", both)[1], "snmp")

    def test_two_or_none_describe_nothing(self):
        two = sections("[a]\ntopic = APK.audio/x/a\n[b]\ntopic = APK.audio/x/b\n")
        self.assertEqual(C.publisher_topic("SNMP", two), (ROOT + "/SNMP", None))
        none = sections("[other]\nenabled = true\n")
        self.assertEqual(C.publisher_topic("SNMP", none), (ROOT + "/SNMP", None))

    def test_a_copied_header_without_a_topic_is_still_skipped(self):
        # `Audio:MILAN` carries `[avb]` verbatim and declares no topic: still
        # nothing, so its `enabled` is never read as MILAN's.
        milan = sections("[avb]\nenabled = true\n")
        self.assertIsNone(C.publisher_topic("MILAN", milan)[1])


if __name__ == "__main__":
    unittest.main(verbosity=2)
