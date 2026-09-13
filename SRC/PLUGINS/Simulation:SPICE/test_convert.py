#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Tests for convert.py -- the only module with a CLI and, until 2026-08-29, the
only one with no test at all.

Everything here is pure Python: `--info` reaches its answer without a solver
(1.1 s on the research decks), and the SPICE reader and writer need no binaries.
So this file carries no `REQUIRES` and lands in the BLOCKING `spice-io` lane
rather than behind `needs_ngspice` or `needs_kicad`.

The load-bearing case is `test_describe_reports_an_unterminated_destination`: F1 is
the finding this whole engine exists around, and `--info` is the cheapest place
in the system that can see it.
"""
from __future__ import annotations

import io
import os
import shutil
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import convert                                                          # noqa: E402
from signal_path import (Meta, Path, Plant, Sink, Source, coax,         # noqa: E402
                         crosspoint)

TERMINATED = """\
* a terminated 75 ohm run
V_GEN gen 0 SINE(0 1 1k)
R_GENO gen a 75 ; source impedance
R_CABLE a load 1m
R_LOADL load 0 75 ; LOAD termination
C_LOADL load 0 10p
.tran 2u 4m
.end
"""

UNTERMINATED = """\
* the same run with the load card removed
V_GEN gen 0 SINE(0 1 1k)
R_GENO gen a 75 ; source impedance
R_CABLE a load 1m
.tran 2u 4m
.end
"""


class ConvertCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="apk_convert_test_")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def write(self, name, text):
        path = os.path.join(self.tmp, name)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(text)
        return path

    def run_cli(self, *argv):
        """Run convert.main and hand back (exit code, stdout, stderr)."""
        out, error = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(error):
            code = convert.main(list(argv))
        return code, out.getvalue(), error.getvalue()


class TestFormatDetection(ConvertCase):
    def test_every_spice_extension_is_recognised(self):
        for extension in convert.SPICE_EXT:
            self.assertEqual(convert._format_of(f"deck{extension}"), "spice", extension)

    def test_extension_matching_is_case_insensitive(self):
        self.assertEqual(convert._format_of("DECK.CIR"), "spice")

    def test_kicad_and_dxf_are_their_own_formats(self):
        self.assertEqual(convert._format_of("sheet.kicad_sch"), "kicad")
        self.assertEqual(convert._format_of("drawing.dxf"), "dxf")

    def test_an_unknown_extension_exits_rather_than_guessing(self):
        # SystemExit, not a silent fallback to SPICE: guessing the format of a
        # file that is not a netlist is how a deck gets written over a document.
        with self.assertRaises(SystemExit) as caught:
            convert._format_of("notes.txt")
        self.assertIn("unknown format", str(caught.exception))


class TestDescribeOnly(ConvertCase):
    def test_describes_a_deck_without_writing_anything(self):
        deck = self.write("t.cir", TERMINATED)
        before = sorted(os.listdir(self.tmp))
        code, out, _ = self.run_cli(deck, "--info")
        self.assertEqual(code, 0)
        self.assertIn("signal paths", out)
        self.assertEqual(sorted(os.listdir(self.tmp)), before)

    def test_describe_reports_a_real_termination(self):
        code, out, _ = self.run_cli(self.write("t.cir", TERMINATED), "--info")
        self.assertEqual(code, 0)
        self.assertIn("terminated in 75 ohm", out)

    def test_describe_reports_an_unterminated_destination(self):
        """F1, reached with no solver. This is the whole argument for --info."""
        code, out, _ = self.run_cli(self.write("u.cir", UNTERMINATED), "--info")
        self.assertEqual(code, 0)
        self.assertIn("terminated in 1e+12 ohm", out)

    def test_a_missing_output_implies_describe(self):
        code, out, _ = self.run_cli(self.write("t.cir", TERMINATED))
        self.assertEqual(code, 0)
        self.assertIn("signal paths", out)


class TestRoundTrip(ConvertCase):
    def test_spice_to_spice_preserves_the_cards(self):
        source = self.write("in.cir", TERMINATED)
        target = os.path.join(self.tmp, "out.cir")
        code, _, _ = self.run_cli(source, target)
        self.assertEqual(code, 0)
        written = open(target, encoding="utf-8").read()
        for reference in ("V_GEN", "R_GENO", "R_CABLE", "R_LOADL", "C_LOADL"):
            self.assertIn(reference, written, f"{reference} was lost in the round trip")

    def test_a_deck_this_engine_emitted_reads_back(self):
        plant = Plant(title="round trip", tstep="2u", tstop="4m")
        plant.meta = Meta()
        plant.add(Path("p", Source("GEN", "gen", "SINE(0 1 1k)", z_out=75),
                       Sink("LOAD", "load", z_in=75.0),
                       [coax("run", "a", "b", 10.0), crosspoint("xpt", "c", "d", "c1")]))
        plant.set_control("c1", 5.0)
        source = self.write("emitted.cir", plant.to_netlist(csv_out="x.csv"))
        code, out, _ = self.run_cli(source, "--info")
        self.assertEqual(code, 0)
        self.assertIn("terminated in 75 ohm", out)


if __name__ == "__main__":
    unittest.main()
