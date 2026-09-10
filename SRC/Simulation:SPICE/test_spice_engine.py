#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
✅ Regression tests for the signal-path engine (test_spice_engine.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Runs against a real ngspice. No mocks -- the whole point is that the numbers come
out of the same solver the bench work will use.

    python3 test_spice_engine.py

Several of these are regressions against defects found in the first research
prototype under ../Node rendering - ki cad/. Each one names the defect it pins.
"""

import math
import os
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from ngspice_run import (NGSPICE, NgspiceError, parse_print_stream,  # noqa: E402
                         run_netlist)
from signal_path import (A, B, Meta, Path, Plant, Sink, Source,  # noqa: E402
                         UnterminatedPath, cable,
                         coax, crosspoint, max_lumped_length_m, patch_point,
                         rc_lowpass)

HAVE_NGSPICE = shutil.which("ngspice") is not None


def _plant(blocks, controls=None, z_in=75.0, waveform="SINE(0 1 1k)",
           tstep="2u", tstop="4m", tmax=None, terminate=True):
    p = Plant(title="unit", tstep=tstep, tstop=tstop, tmax=tmax)
    source = Source("GEN", "gen", waveform, z_out=75)
    destination = Sink("LOAD", "load", z_in=z_in if terminate else 1e12, c_in=1e-15)
    p.add(Path("p", source, destination, blocks))
    for node, volts in (controls or {}).items():
        p.set_control(node, volts)
    p.probe("gen", "load")
    return p


@unittest.skipUnless(HAVE_NGSPICE, "ngspice not installed")
class TestTermination(unittest.TestCase):
    REQUIRES = ("ngspice",)
    """
    REGRESSION: 'Audio and Video Matrix.cir' reports full signal at the
    destination with every crosspoint OPEN, because no output node is
    terminated. Roff=1G into an open circuit divides by nothing.
    """

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="apk_spice_test_")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _iso(self, terminate):
        p = _plant([crosspoint("xpt", A, B, "c1", closed=False)],
                   controls={"c1": 0.0}, terminate=terminate)
        # allow_unterminated is the point of the terminate=False case: the open
        # destination IS what is being measured. Everywhere else F1 refuses.
        deck = p.to_netlist(csv_out="t.csv", allow_unterminated=not terminate)
        r = run_netlist(deck, workdir=self.tmp, name="t")
        return -r.gain_decibels("v(load)", "v(gen)")

    def test_unterminated_output_destroys_isolation(self):
        """Without a load, an open crosspoint leaks essentially all of the signal."""
        self.assertLess(self._iso(terminate=False), 6.0)

    def test_terminated_output_gives_real_isolation(self):
        """With a 75R load, the same open crosspoint gives >100 dB."""
        self.assertGreater(self._iso(terminate=True), 100.0)

    def test_closed_crosspoint_passes_signal(self):
        p = _plant([crosspoint("xpt", A, B, "c1", closed=True)], controls={"c1": 5.0})
        r = run_netlist(p.to_netlist(csv_out="t.csv"), workdir=self.tmp, name="t")
        self.assertGreater(r.gain_decibels("v(load)", "v(gen)"), -0.5)


class TestF1Enforced(unittest.TestCase):
    """
    F1 was fixed in the engine and enforced by nothing: `signal_path.py`
    contained no `raise` at all. An unterminated destination now refuses to
    become a deck, and it refuses without a solver -- these run in milliseconds
    and are in the blocking set, not behind `needs_ngspice`.
    """

    def test_unterminated_destination_refuses_to_emit(self):
        p = _plant([crosspoint("xpt", A, B, "c1", closed=False)],
                   controls={"c1": 0.0}, terminate=False)
        with self.assertRaises(UnterminatedPath) as caught:
            p.to_netlist(csv_out="t.csv")
        self.assertIn("not terminated", str(caught.exception))
        self.assertIn("LOAD", str(caught.exception))

    def test_terminated_destination_emits(self):
        p = _plant([crosspoint("xpt", A, B, "c1", closed=False)],
                   controls={"c1": 0.0}, terminate=True)
        self.assertIn("R_LOADL", p.to_netlist(csv_out="t.csv"))

    def test_the_open_circuit_can_be_asked_for_explicitly(self):
        p = _plant([crosspoint("xpt", A, B, "c1", closed=False)],
                   controls={"c1": 0.0}, terminate=False)
        self.assertIn("* unit", p.to_netlist(csv_out="t.csv", allow_unterminated=True))

    def test_a_scope_probe_is_not_a_termination(self):
        """1M is a probe bridging the node, not a load. F1 must still fire."""
        p = _plant([crosspoint("xpt", A, B, "c1", closed=False)],
                   controls={"c1": 0.0}, z_in=1e8)
        with self.assertRaises(UnterminatedPath):
            p.to_netlist(csv_out="t.csv")

    def test_a_bridging_monitor_input_is_a_termination(self):
        """20k across the node is a real load. F1 must not fire."""
        p = _plant([crosspoint("xpt", A, B, "c1", closed=False)],
                   controls={"c1": 0.0}, z_in=20_000.0)
        self.assertIn("R_LOADL", p.to_netlist(csv_out="t.csv"))


@unittest.skipUnless(HAVE_NGSPICE, "ngspice not installed")
class TestNetlistSyntax(unittest.TestCase):
    REQUIRES = ("ngspice",)
    """
    REGRESSION: 'Install Spice/first.cir' aborts under ngspice-42 with
    "unknown parameter (*)" because it uses a trailing '* comment'. ngspice
    honours '*' only at the start of a line; inline comments must use ';'.
    """

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="apk_spice_test_")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_emitted_comments_are_semicolons(self):
        net = _plant([rc_lowpass("lp", A, B, 1500.0)]).to_netlist()
        for line in net.splitlines():
            if line.startswith("*") or not line.strip():
                continue
            head = line.split(";", 1)[0]
            self.assertNotIn("*", head, f"trailing '*' comment in card: {line}")

    def test_trailing_star_comment_actually_fails(self):
        """Pin the ngspice behaviour itself, so this test explains the rule."""
        bad = ("* title\nV1 in 0 SINE(0 1 1k) * a comment\nR1 in 0 1k\n"
               ".tran 1u 1m\n.control\nrun\nquit\n.endc\n.end\n")
        with self.assertRaises(NgspiceError):
            run_netlist(bad, workdir=self.tmp, name="bad")

    def test_title_line_is_a_comment_not_a_card(self):
        net = _plant([rc_lowpass("lp", A, B, 1500.0)]).to_netlist()
        self.assertTrue(net.splitlines()[0].startswith("*"))


@unittest.skipUnless(HAVE_NGSPICE, "ngspice not installed")
class TestParsing(unittest.TestCase):
    REQUIRES = ("ngspice",)
    """
    REGRESSION: parseSpiceOutput() in Research.mD breaks out of its loop at the
    first blank line. ngspice paginates .print output, so on the research
    netlist it captured 55 of 100,014 rows and reported success.
    """

    PAGINATED = (
        "Index   time            v(a)            v(b)\n"
        "--------------------------------------------\n"
        "0\t0.000000e+00\t0.000000e+00\t0.000000e+00\n"
        "1\t1.000000e-05\t1.000000e-01\t5.000000e-02\n"
        "\n"
        "        my circuit\n"
        "        Transient Analysis\n"
        "--------------------------------------------\n"
        "Index   time            v(a)            v(b)\n"
        "--------------------------------------------\n"
        "2\t2.000000e-05\t2.000000e-01\t1.000000e-01\n"
        "3\t3.000000e-05\t3.000000e-01\t1.500000e-01\n"
    )

    def test_pagination_aware_parser_keeps_every_row(self):
        time, signals = parse_print_stream(self.PAGINATED)
        self.assertEqual(len(time), 4)
        self.assertEqual(signals["v(b)"], [0.0, 0.05, 0.10, 0.15])

    def test_naive_break_on_blank_line_truncates(self):
        """The behaviour this parser exists to avoid, spelled out."""
        rows, headers, in_data = 0, [], False
        for line in self.PAGINATED.split("\n"):
            line = line.strip()
            if line.startswith("Index") and "time" in line:
                headers, in_data = line.split(), True
                continue
            if in_data and line == "":
                break                      # <- the defect
            if in_data and len(line.split()) == len(headers):
                rows += 1
        self.assertEqual(rows, 2)          # 2 of 4

    def test_wrdata_roundtrip(self):
        tmp = tempfile.mkdtemp(prefix="apk_spice_test_")
        try:
            p = _plant([rc_lowpass("lp", A, B, 1500.0)])
            r = run_netlist(p.to_netlist(csv_out="rt.csv"), workdir=tmp, name="rt")
            self.assertIn("v(gen)", r.signals)
            self.assertIn("v(load)", r.signals)
            self.assertEqual(len(r.time), len(r.signals["v(load)"]))
            self.assertGreater(len(r.time), 100)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


@unittest.skipUnless(HAVE_NGSPICE, "ngspice not installed")
class TestPhysics(unittest.TestCase):
    REQUIRES = ("ngspice",)
    """The model has to agree with hand arithmetic, or the limits mean nothing."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="apk_spice_test_")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_rc_lowpass_is_3db_down_at_cutoff(self):
        fc = 1500.0
        p = _plant([rc_lowpass("lp", A, B, fc)],
                   z_in=1e9, waveform=f"SINE(0 1 {fc:g})",
                   tstep=f"{1 / (fc * 200):.4g}", tstop=f"{20 / fc:.4g}")
        # 1e9 is deliberately open: loading the filter would move the corner and
        # this measures the corner. F1 is right that the node is unterminated,
        # so the intent is stated rather than smuggled in as a large number --
        # which is the whole reason the flag exists.
        deck = p.to_netlist(csv_out="rc.csv", allow_unterminated=True)
        r = run_netlist(deck, workdir=self.tmp, name="rc")
        # Skip the first two cycles of settling before measuring the peak.
        n = len(r.time)
        tail = r.signals["v(load)"][n // 4:]
        gain = 20 * math.log10(max(abs(v) for v in tail) / 1.0)
        self.assertAlmostEqual(gain, -3.0, delta=0.6)

    def test_lumped_cable_misuse_is_documented(self):
        """A 40 m run at 6 MHz is out of range for one lumped section."""
        limit = max_lumped_length_m(6e6, vf=0.82)
        self.assertLess(limit, 5.0)
        block = cable("run", A, B, 40.0)
        self.assertIn("valid to", block.notes)

    def test_coax_delay_matches_length(self):
        """55 m at VF 0.82 is ~224 ns. The T element must carry that delay."""
        block = coax("run", A, B, 55.0, z0=75, vf=0.82)
        card = [e.to_spice() for e in block.elements if e.ref.startswith("T_")][0]
        td = float(card.split("TD=")[1].split()[0])
        self.assertAlmostEqual(td, 55.0 / (0.82 * 299_792_458.0), delta=1e-10)

    def test_coax_insertion_loss_is_small(self):
        """The whole point of the T model: 40 m of 1694A is ~0.8 dB, not ~28."""
        p = _plant([coax("run", A, B, 40.0, z0=75)],
                   z_in=75.0, waveform="SINE(0 1 6Meg)",
                   tstep="2n", tstop="500n", tmax="2n")
        r = run_netlist(p.to_netlist(csv_out="cx.csv"), workdir=self.tmp, name="cx")
        loss = r.gain_decibels("v(load)", "v(gen)")
        self.assertGreater(loss, -3.0)


@unittest.skipUnless(HAVE_NGSPICE, "ngspice not installed")
class TestPlantWiring(unittest.TestCase):
    REQUIRES = ("ngspice",)
    """Path.wire() has to chain blocks without leaving a node stranded."""

    def test_blocks_chain_end_to_end(self):
        p = _plant([
            coax("c1", A, B, 5.0),
            patch_point("pp", A, B, normalled=True),
            crosspoint("x", A, B, "c1_ctrl"),
        ], controls={"c1_ctrl": 5.0})
        blocks = p.paths[0].blocks
        self.assertEqual(blocks[0].input_node, "gen")
        for previous, nxt in zip(blocks, blocks[1:]):
            self.assertEqual(previous.output_node, nxt.input_node)
        self.assertEqual(blocks[-1].output_node, "load")

    def test_no_placeholder_nodes_survive_emission(self):
        net = _plant([coax("c1", A, B, 5.0), patch_point("pp", A, B)]).to_netlist()
        self.assertNotIn("__A__", net)
        self.assertNotIn("__B__", net)

    def test_undriven_control_nodes_are_forced_open(self):
        """An undriven SW control node leaves the switch state undefined."""
        p = _plant([crosspoint("x", A, B, "floating_ctrl")])   # no set_control
        net = p.to_netlist()
        self.assertIn("floating_ctrl 0 DC 0", net)

    def test_capture_points_join_ids_to_signals(self):
        p = _plant([coax("c1", A, B, 5.0)])
        p.capture("CP-001", "load", "monitor input")
        self.assertEqual(p.capture_map()["CP-001"], "v(load)")
        self.assertIn("CP-001", p.to_netlist())

    def test_meta_reaches_the_netlist_header(self):
        p = _plant([coax("c1", A, B, 5.0)])
        p.meta = Meta(work_order="WO-1", dut="matrix", dut_serial="SN9")
        net = p.to_netlist()
        self.assertIn("WO-1", net)
        self.assertIn("SN9", net)


class TestDxf(unittest.TestCase):
    def test_dxf_declares_layers_and_closes(self):
        from netlist_to_dxf import LAYERS, plant_to_dxf
        p = _plant([coax("c1", A, B, 5.0),
                    crosspoint("x", A, B, "c1_ctrl", closed=False)],
                   controls={"c1_ctrl": 0.0})
        p.capture("CP-001", "load")
        dxf = plant_to_dxf(p)
        self.assertTrue(dxf.endswith("0\nEOF\n"))
        self.assertIn("2\nTABLES", dxf)
        for name in LAYERS:
            self.assertIn(f"0\nLAYER\n2\n{name}\n", dxf)
        # An open crosspoint must colour the run as open, not active.
        self.assertIn("8\nSIG_OPEN", dxf)
        self.assertIn("NOT ROUTED", dxf)

    def test_routed_plant_draws_active(self):
        from netlist_to_dxf import plant_to_dxf
        p = _plant([crosspoint("x", A, B, "c1_ctrl", closed=True)],
                   controls={"c1_ctrl": 5.0})
        dxf = plant_to_dxf(p)
        self.assertIn("8\nSIG_ACTIVE", dxf)
        self.assertIn("ROUTED", dxf)


if __name__ == "__main__":
    if not HAVE_NGSPICE:
        print(f"WARNING: ngspice not found on PATH ({NGSPICE}); "
              "solver tests will be skipped.\n")
    unittest.main(verbosity=2)
