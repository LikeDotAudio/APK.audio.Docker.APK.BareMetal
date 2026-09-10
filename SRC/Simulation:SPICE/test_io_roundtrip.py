#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
✅ Round-trip tests for the import/export layer (test_io_roundtrip.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

An exporter is easy to test and easy to fool: it either wrote a file or it did
not. What matters is whether the circuit that comes back is the circuit that
went out, so almost every test here is a loop -- build, write, read, compare --
and the comparisons are on cards and nodes, not on bytes of container format.

    python3 test_io_roundtrip.py

Runs against a real kicad-cli and a real ngspice where they are installed, and
skips those cases with a named reason where they are not. Several tests pin a
specific defect found while building this; each says which.
"""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from dxf_io import (MANIFEST_LAYER, NoManifestError, deck_to_dxf,  # noqa: E402
                    dxf_to_deck, extract_netlist)
from signal_path import (A, B, Meta, Path, Plant, Sink, Source, coax,  # noqa: E402
                         crosspoint, patch_point, rc_lowpass)
from spice_io import (Card, Deck, _to_float, deck_to_plant,  # noqa: E402
                      parse_netlist, plant_to_deck)

HAVE_KICAD = shutil.which(os.environ.get("KICAD_CLI", "kicad-cli")) is not None
HAVE_NGSPICE = shutil.which("ngspice") is not None
RESEARCH = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                        "Node rendering - ki cad")


def sample_plant(title="io test"):
    """Two paths, one routed and one not, with meta, controls and a capture point."""
    plant = Plant(title=title, tstep="2n", tstop="500n")
    plant.meta = Meta(work_order="WO-2026-0418", dut="30x30 video matrix",
                      dut_serial="MTX-30-0007", operator="A. Kuzub")
    plant.add(Path("cam1_to_mon2",
                   Source("CAM1", "cam1_out", "SINE(0 0.7 6Meg)", z_out=75),
                   Sink("MON2", "mon2_in", z_in=75, c_in=15e-12), [
                       coax("run_truck", A, B, 40.0, z0=75),
                       patch_point("pp_in_07", A, B, normalled=True),
                       crosspoint("xpt_s1_1_1", A, B, "v1_ctrl"),
                       rc_lowpass("dut_aa", A, B, 5e6),
                   ]))
    plant.add(Path("cam2_to_mon1",
                   Source("CAM2", "cam2_out", "SINE(0 0.7 6Meg)", z_out=75),
                   Sink("MON1", "mon1_in", z_in=75, c_in=15e-12), [
                       coax("run_b", A, B, 20.0, z0=75),
                       crosspoint("xpt_s1_2_2", A, B, "v2_ctrl", closed=False),
                   ]))
    plant.set_control("v1_ctrl", 5.0)
    plant.set_control("v2_ctrl", 0.0)
    plant.capture("CP-140", "mon2_in", "monitor input")
    return plant


def card_signature(deck):
    """Refs, nodes and values -- what makes it the same circuit. Order-independent."""
    return sorted((c.emit_ref(), tuple(n.lstrip("/") for n in c.nodes),
                   c.value.strip()) for c in deck.cards)


# =============================================================================

class TestParser(unittest.TestCase):
    def test_line_one_is_the_title_not_a_card(self):
        """REGRESSION: line 1 of a SPICE deck is the title in every dialect."""
        deck = parse_netlist("R1 a b 100\nR2 b 0 200\n.end\n")
        self.assertEqual(deck.title, "R1 a b 100")
        self.assertEqual([c.ref for c in deck.cards], ["R2"])

    def test_continuation_lines_join(self):
        deck = parse_netlist("t\nX1 a b c\n+ d e SUB\n.end\n")
        self.assertEqual(deck.cards[0].nodes, ("a", "b", "c", "d", "e"))
        self.assertEqual(deck.cards[0].value, "SUB")

    def test_inline_semicolon_comment_is_not_a_parameter(self):
        """
        REGRESSION: ngspice honours '*' only at the start of a line. A trailing
        '* comment' is read as a parameter and aborts the run, which is what
        stops 'Install Spice/first.cir' dead under ngspice-42.
        """
        deck = parse_netlist("t\nR1 a b 100 ; the run\n.end\n")
        self.assertEqual(deck.cards[0].value, "100")
        self.assertEqual(deck.cards[0].comment, "the run")

    def test_node_counts_follow_the_element_letter(self):
        deck = parse_netlist("t\nS1 a b c 0 SWMOD\nT1 p 0 q 0 Z0=75 TD=1n\n"
                             "R1 a b 50\n.end\n")
        self.assertEqual(deck.find("S1").nodes, ("a", "b", "c", "0"))
        self.assertEqual(deck.find("S1").value, "SWMOD")
        self.assertEqual(deck.find("T1").nodes, ("p", "0", "q", "0"))
        self.assertEqual(deck.find("R1").nodes, ("a", "b"))

    def test_meg_parses_before_m(self):
        """A billion-fold error that produces a plausible simulation, not an error."""
        self.assertEqual(_to_float("6Meg"), 6e6)
        self.assertEqual(_to_float("6m"), 6e-3)
        self.assertEqual(_to_float("1Gig", 0.0), 1e9)

    def test_title_falls_through_a_rule_of_hyphens(self):
        deck = parse_netlist("* ------------\n* Real Title\nR1 a 0 1\n.end\n")
        self.assertEqual(deck.title, "Real Title")


class TestSubckts(unittest.TestCase):
    """
    REGRESSION: subckt bodies parsed as top-level cards. The 30x30 matrix then
    reports 10,903 components and 23,254 nodes -- a definition counted once per
    line instead of once per call.
    """

    DECK = ("t\n.subckt CROSSPOINT in out ctrl\nS1 in out ctrl 0 MatrixSW\n.ends\n"
            ".subckt STAGE i1 o1 c1\nX_SW i1 o1 c1 CROSSPOINT\n.ends\n"
            "X_S1 a b ctl STAGE\nV1 a 0 DC 1\nR1 b 0 75\n.end\n")

    def test_bodies_are_not_top_level_cards(self):
        deck = parse_netlist(self.DECK)
        self.assertEqual(sorted(c.ref for c in deck.cards), ["R1", "V1", "X_S1"])
        self.assertEqual(sorted(deck.subckts), ["CROSSPOINT", "STAGE"])

    def test_flatten_expands_recursively_and_mangles_nodes(self):
        flat = parse_netlist(self.DECK).flatten()
        self.assertEqual(sorted(c.ref for c in flat.cards),
                         ["R1", "V1", "X_S1.X_SW.S1"])
        switch = flat.find("X_S1.X_SW.S1")
        self.assertEqual(switch.nodes, ("a", "b", "ctl", "0"))

    def test_flatten_keeps_the_element_letter(self):
        """
        REGRESSION: a flattened refdes is hierarchical, so its first character
        is the instance's letter. Reading the type off ref[0] turns every
        expanded switch back into a subcircuit call and the graph walk stops.
        """
        flat = parse_netlist(self.DECK).flatten()
        self.assertEqual(flat.find("X_S1.X_SW.S1").letter, "S")
        self.assertEqual(flat.find("X_S1.X_SW.S1").kind, "switch")
        self.assertEqual(flat.find("X_S1.X_SW.S1").emit_ref(), "S_X_S1_X_SW_S1")

    def test_ground_is_never_mangled(self):
        """A prefixed ground is a floating circuit, and it still simulates."""
        flat = parse_netlist(self.DECK).flatten()
        self.assertIn("0", flat.find("X_S1.X_SW.S1").nodes)


class TestSpiceRoundTrip(unittest.TestCase):
    def test_plant_survives_deck_and_comes_back_identical(self):
        plant = sample_plant()
        original = plant.to_netlist()
        result = deck_to_plant(parse_netlist(original))
        self.assertTrue(result.exact)
        self.assertEqual(result.plant.to_netlist(), original)

    def test_recovered_plant_keeps_blocks_meta_and_captures(self):
        result = deck_to_plant(plant_to_deck(sample_plant()))
        plant = result.plant
        self.assertEqual([p.name for p in plant.paths],
                         ["cam1_to_mon2", "cam2_to_mon1"])
        self.assertEqual([b.kind for b in plant.paths[0].blocks],
                         ["cable", "patch", "crosspoint", "filter"])
        self.assertEqual(plant.meta.dut_serial, "MTX-30-0007")
        self.assertEqual(plant.capture_map()["CP-140"], "v(mon2_in)")
        self.assertEqual(plant.controls, {"v1_ctrl": 5.0, "v2_ctrl": 0.0})

    def test_control_rails_do_not_join_the_last_block(self):
        """
        REGRESSION: control sources are emitted after the last path but land
        inside its card slice, so the final block adopted every V_CTRL.
        """
        result = deck_to_plant(plant_to_deck(sample_plant()))
        for path in result.plant.paths:
            for block in path.blocks:
                self.assertFalse(any(e.ref.startswith("V_CTRL")
                                     for e in block.elements),
                                 f"{block.name} adopted a control rail")

    def test_emit_parse_is_a_fixpoint(self):
        once = parse_netlist(sample_plant().to_netlist()).to_spice()
        twice = parse_netlist(once).to_spice()
        self.assertEqual(once, twice)

    def test_unknown_cards_survive(self):
        deck = parse_netlist("t\nQ1 c b e 0 NPNMOD\nR1 a 0 1\n.end\n")
        self.assertIn("Q1 c b e 0 NPNMOD", deck.to_spice())


class TestPathTracing(unittest.TestCase):
    """The foreign-deck route: no structure comments, topology from the graph."""

    def test_open_crosspoints_are_never_traversed(self):
        """
        REGRESSION: filtering open switches only on fan-out walked the route
        out the far side of its own destination through a switch the deck
        plainly says is off.
        """
        deck = parse_netlist(
            "t\nV1 in 0 SINE(0 1 1k)\nS1 in mid c1 0 SW\nS2 mid far c2 0 SW\n"
            "R1 mid 0 75\nV_C1 c1 0 DC 5\nV_C2 c2 0 DC 0\n.end\n")
        result = deck_to_plant(deck)
        self.assertFalse(result.exact)
        self.assertEqual(len(result.plant.paths), 1)
        self.assertEqual(result.plant.paths[0].sink.node, "mid")

    def test_a_terminated_node_ends_the_walk(self):
        deck = parse_netlist("t\nV1 in 0 SINE(0 1 1k)\nR1 in out 50\n"
                             "R2 out 0 75\nC1 out 0 10p\n.end\n")
        path = deck_to_plant(deck).plant.paths[0]
        self.assertEqual(path.sink.node, "out")
        self.assertEqual(path.sink.z_in, 75.0)

    @unittest.skipUnless(os.path.isdir(RESEARCH), "research netlists not present")
    def test_the_30x30_matrix_reduces_to_the_routes_actually_patched(self):
        """
        11,800 crosspoints, two control rails at 5 V. The interesting answer is
        not the netlist, it is the two paths that are carrying anything.
        """
        from spice_io import read_netlist
        deck = read_netlist(os.path.join(RESEARCH, "full_matrix_sim.cir")).flatten()
        self.assertGreater(len(deck.cards), 10_000)
        paths = deck_to_plant(deck).plant.paths
        self.assertEqual([(p.source.node, p.sink.node) for p in paths],
                         [("vid_in_1", "vid_final_2"), ("aud_in_1", "A_PATCH_1")])


class TestDxf(unittest.TestCase):
    def test_drawing_carries_its_own_netlist(self):
        deck = plant_to_deck(sample_plant())
        dxf = deck_to_dxf(deck)
        self.assertIn(f"8\n{MANIFEST_LAYER}", dxf)
        self.assertTrue(dxf.endswith("0\nEOF\n"))
        self.assertEqual(extract_netlist(dxf), deck.to_spice())

    def test_round_trip_is_byte_identical(self):
        deck = plant_to_deck(sample_plant())
        self.assertEqual(dxf_to_deck(deck_to_dxf(deck)).to_spice(), deck.to_spice())

    def test_plant_structure_survives_the_drawing(self):
        """
        The drawing is the netlist, so the paths and blocks have to come back
        too -- not just a flat card list that traces to something similar.
        """
        deck = plant_to_deck(sample_plant())
        result = deck_to_plant(dxf_to_deck(deck_to_dxf(deck, flatten=False)))
        self.assertTrue(result.exact)
        self.assertEqual([p.name for p in result.plant.paths],
                         ["cam1_to_mon2", "cam2_to_mon1"])

    def test_plant_exporter_embeds_a_manifest_too(self):
        from netlist_to_dxf import plant_to_dxf
        plant = sample_plant()
        result = deck_to_plant(dxf_to_deck(plant_to_dxf(plant)))
        self.assertTrue(result.exact)
        self.assertEqual(result.plant.to_netlist(), plant.to_netlist())

    def test_dxf_control_codes_survive_as_base64(self):
        """'%%' is a TEXT control sequence in DXF; a card carrying one must not
        come back as a diameter sign."""
        deck = parse_netlist("t\nR1 a 0 100 ; 50%% tolerance\n.end\n")
        self.assertEqual(dxf_to_deck(deck_to_dxf(deck)).find("R1").comment,
                         "50%% tolerance")

    def test_open_crosspoint_draws_red(self):
        deck = plant_to_deck(sample_plant())
        controls = {"v1_ctrl": 5.0, "v2_ctrl": 0.0}
        dxf = deck_to_dxf(deck, open_switch_controls=controls)
        self.assertIn("8\nSIG_OPEN", dxf)
        self.assertIn("8\nSIG_ACTIVE", dxf)

    def test_a_foreign_drawing_is_refused_not_guessed_at(self):
        plain = ("0\nSECTION\n2\nENTITIES\n"
                 "0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n"
                 "11\n10.0\n21\n0.0\n31\n0.0\n0\nENDSEC\n0\nEOF\n")
        with self.assertRaises(NoManifestError):
            dxf_to_deck(plain)


@unittest.skipUnless(HAVE_KICAD, "kicad-cli not installed")
class TestKicad(unittest.TestCase):
    REQUIRES = ("kicad-cli",)
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="apk_kicad_test_")
        self.sch = os.path.join(self.tmp, "plant.kicad_sch")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _export(self, deck):
        from kicad_io import write_kicad_sch
        result = write_kicad_sch(deck, self.sch)
        self.assertEqual(result.skipped, [])
        return result

    def test_kicad_loads_what_we_wrote(self):
        """
        REGRESSION: renaming a symbol's child unit blocks ("R_0_1" ->
        "Device:R_0_1") makes KiCad reject the file with no diagnostic beyond
        "Failed to load schematic".
        """
        self._export(plant_to_deck(sample_plant()))
        proc = subprocess.run(
            [os.environ.get("KICAD_CLI", "kicad-cli"), "sch", "export", "netlist",
             "--format", "spice", "-o", os.path.join(self.tmp, "n.cir"), self.sch],
            capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr or proc.stdout)

    def test_every_card_survives_kicads_own_netlister(self):
        from kicad_io import kicad_sch_to_deck
        deck = plant_to_deck(sample_plant())
        self._export(deck)
        back = kicad_sch_to_deck(self.sch, prefer_cli=True)
        self.assertEqual(back.route, "kicad-cli")
        self.assertEqual([c.emit_ref() for c in sorted(deck.cards, key=lambda c: c.ref)],
                         [c.emit_ref() for c in sorted(back.deck.cards, key=lambda c: c.ref)])
        by_ref = {c.ref: c for c in back.deck.cards}
        for card in deck.cards:
            self.assertEqual(by_ref[card.ref].nodes, card.nodes, card.ref)

    def test_the_switch_keeps_its_model_name(self):
        """
        KiCad's SW template describes thr/ron. Our crosspoints name a .model
        with Roff, and Roff is the entire point -- it is what buys isolation.
        """
        from kicad_io import kicad_sch_to_deck
        self._export(plant_to_deck(sample_plant()))
        back = kicad_sch_to_deck(self.sch, prefer_cli=True).deck
        switch = next(c for c in back.cards if c.letter == "S")
        self.assertEqual(switch.value.strip(), "MatrixSW")
        self.assertTrue(any("MatrixSW" in m for m in back.models))

    def test_the_transmission_line_stays_a_transmission_line(self):
        """KiCad's TLINE device netlists as an LTRA 'O' card; ours must not."""
        from kicad_io import kicad_sch_to_deck
        self._export(plant_to_deck(sample_plant()))
        back = kicad_sch_to_deck(self.sch, prefer_cli=True).deck
        self.assertTrue(any(c.letter == "T" for c in back.cards))
        self.assertFalse(any(c.letter == "O" for c in back.cards))

    def test_analysis_and_models_ride_along(self):
        from kicad_io import kicad_sch_to_deck
        self._export(plant_to_deck(sample_plant()))
        back = kicad_sch_to_deck(self.sch, prefer_cli=True).deck
        self.assertTrue(any(d.startswith(".tran") for d in back.directives))
        self.assertIn("wrdata", " ".join(back.control))

    def test_the_geometric_reader_agrees_with_kicad_cli(self):
        """
        The no-KiCad-installed path has to produce the same circuit, or a build
        machine and a workstation disagree about what the schematic says.
        """
        from kicad_io import kicad_sch_to_deck
        self._export(plant_to_deck(sample_plant()))
        by_cli = kicad_sch_to_deck(self.sch, prefer_cli=True).deck
        by_geometry = kicad_sch_to_deck(self.sch, prefer_cli=False).deck
        self.assertEqual(
            sorted((c.emit_ref(), c.nodes) for c in by_cli.cards),
            sorted((c.emit_ref(), c.nodes) for c in by_geometry.cards))

    def test_ground_symbols_land_on_node_zero(self):
        from kicad_io import kicad_sch_to_deck
        self._export(plant_to_deck(sample_plant()))
        back = kicad_sch_to_deck(self.sch, prefer_cli=False).deck
        load = next(c for c in back.cards if c.ref == "R_MON2L")
        self.assertIn("0", load.nodes)

    def test_symbols_with_no_honest_rendering_are_reported_not_drawn(self):
        """
        An XSPICE `A` card's terminals are whatever its code model declares, so
        its shape cannot be known from the deck. It stays skipped, and named.
        """
        from kicad_io import write_kicad_sch
        deck = parse_netlist("t\nA1 %vd(in 0) %vd(out 0) blk\nR1 a 0 75\n.end\n")
        result = write_kicad_sch(deck, self.sch)
        self.assertEqual(result.placed, 1)
        self.assertEqual([ref for ref, _ in result.skipped], ["A1"])
        self.assertIn("code model", result.skipped[0][1])

    # -- Q, M and J ------------------------------------------------------
    # Eight element letters were drawn and four were not. Q (BJT), M (MOSFET)
    # and J (JFET) are ordinary analogue parts and a shop doing audio
    # electronics hits Q and M early, so they are drawn now. XSPICE A is not,
    # for the reason the test above states.

    TRANSISTORS = ("transistors\n"
                   "V1 in 0 SINE(0 1 1k)\n"
                   "V2 vcc 0 DC 12\n"
                   "R1 in b 10k\n"
                   "R2 vcc c 4.7k\n"
                   "Q1 c b 0 2N3904\n"
                   "Q2 c2 b2 e2 2N3906\n"
                   "M1 d g s 0 IRF540\n"
                   "J1 jd jg js J2N3819\n"
                   ".model 2N3904 NPN(Is=1e-14 Bf=200)\n"
                   ".model 2N3906 PNP(Is=1e-14 Bf=180)\n"
                   ".model IRF540 NMOS(Vto=3.0 Kp=20u)\n"
                   ".model J2N3819 NJF(Vto=-3 Beta=1.3m)\n"
                   ".tran 10u 5m\n.end\n")

    def test_q_m_and_j_round_trip_with_identical_refdes_nodes_and_values(self):
        """The claim this lane is measured on, extended to the three new letters."""
        from kicad_io import kicad_sch_to_deck
        deck = parse_netlist(self.TRANSISTORS)
        self._export(deck)
        for prefer_cli in (True, False):
            back = kicad_sch_to_deck(self.sch, prefer_cli=prefer_cli).deck
            by_ref = {c.ref: c for c in back.cards}
            for ref in ("Q1", "Q2", "M1", "J1"):
                want = next(c for c in deck.cards if c.ref == ref)
                got = by_ref[ref]
                self.assertEqual(got.letter, want.letter, (ref, prefer_cli))
                self.assertEqual(got.nodes, want.nodes, (ref, prefer_cli))
                self.assertEqual(got.value.split()[0].lower(),
                                 want.value.split()[0].lower(), (ref, prefer_cli))

    def test_polarity_is_read_from_the_model_not_guessed_from_the_letter(self):
        """
        `Q1 c b e 2N3904` names a model and nothing else -- the letter does not
        say which way round the part is. Drawing a PNP with an NPN body puts a
        circuit that would not work on the page, so the .model is what decides.
        """
        from kicad_io import device_for
        deck = parse_netlist(self.TRANSISTORS)
        picked = {c.ref: device_for(c, deck.models).lib_id for c in deck.cards
                  if c.letter in "QMJ"}
        self.assertEqual(picked["Q1"], "Simulation_SPICE:NPN")
        self.assertEqual(picked["Q2"], "Simulation_SPICE:PNP")
        self.assertEqual(picked["M1"], "Simulation_SPICE:NMOS_Substrate")
        self.assertEqual(picked["J1"], "Simulation_SPICE:NJFET")

    def test_an_m_card_gets_a_symbol_that_has_somewhere_to_put_the_bulk(self):
        """An M card carries four nodes. A three-pin symbol drops one silently."""
        from kicad_io import device_for
        deck = parse_netlist(self.TRANSISTORS)
        m1 = next(c for c in deck.cards if c.ref == "M1")
        self.assertEqual(len(m1.nodes), 4)
        self.assertEqual(device_for(m1, deck.models).n_pins, 4)

    def test_a_transistor_with_no_model_is_named_rather_than_guessed(self):
        from kicad_io import write_kicad_sch
        deck = parse_netlist("t\nQ1 c b e NPNMOD\nR1 a 0 75\n.end\n")
        result = write_kicad_sch(deck, self.sch)
        self.assertEqual(result.placed, 1)
        self.assertEqual([ref for ref, _ in result.skipped], ["Q1"])
        self.assertIn("NPNMOD", result.skipped[0][1])

    def test_a_letter_that_disagrees_with_its_model_is_refused(self):
        """`J1 d g s 2N3904` names a BJT model on a JFET card. That is a broken
        deck, and saying so beats drawing a JFET body around a BJT model."""
        from kicad_io import write_kicad_sch
        deck = parse_netlist("t\nJ1 d g s 2N3904\nR1 a 0 75\n"
                             ".model 2N3904 NPN(Bf=200)\n.end\n")
        result = write_kicad_sch(deck, self.sch)
        self.assertEqual([ref for ref, _ in result.skipped], ["J1"])
        self.assertIn("NPN", result.skipped[0][1])


@unittest.skipUnless(HAVE_KICAD and HAVE_NGSPICE,
                     "needs both kicad-cli and ngspice")
class TestSolverAgreement(unittest.TestCase):
    REQUIRES = ("kicad-cli", "ngspice")
    """
    The claim the whole module rests on: a deck that has been through KiCad
    solves to the same numbers. Cards matching is necessary; this is sufficient.
    """

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="apk_solve_test_")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _peak(self, deck, name):
        from ngspice_run import run_netlist
        deck.control = ["set wr_vecnames", "set wr_singlescale", "run",
                        f"wrdata {name}.csv v(mon2_in) v(cam1_out)", "quit"]
        result = run_netlist(deck.to_spice(), workdir=self.tmp, name=name)
        return result.gain_decibels("v(mon2_in)", "v(cam1_out)")

    def test_gain_is_unchanged_by_the_kicad_round_trip(self):
        from kicad_io import kicad_sch_to_deck, write_kicad_sch
        deck = plant_to_deck(sample_plant())
        before = self._peak(parse_netlist(deck.to_spice()), "before")
        sch = os.path.join(self.tmp, "p.kicad_sch")
        write_kicad_sch(deck, sch)
        after = self._peak(kicad_sch_to_deck(sch).deck, "after")
        self.assertAlmostEqual(before, after, places=3)

    def test_gain_is_unchanged_by_the_dxf_round_trip(self):
        deck = plant_to_deck(sample_plant())
        before = self._peak(parse_netlist(deck.to_spice()), "before")
        after = self._peak(dxf_to_deck(deck_to_dxf(deck, flatten=False)), "after")
        self.assertAlmostEqual(before, after, places=6)


if __name__ == "__main__":
    for tool, present in (("kicad-cli", HAVE_KICAD), ("ngspice", HAVE_NGSPICE)):
        if not present:
            print(f"WARNING: {tool} not on PATH; its tests will be skipped.")
    unittest.main(verbosity=2)
