#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🎛️  A/V matrix + patch bay, factored as a signal path (examples/av_matrix.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Rebuilds the two-stage video matrix from
    ../../Node rendering - ki cad/Audio and Video Matrix.cir
as a terminated signal path, and grades it with limits instead of eyeballing a
waveform.

Run it:
    python3 examples/av_matrix.py

What it demonstrates
    * CAM1 -> 40 m coax -> patch bay -> matrix stage 1 -> patch -> stage 2
      -> 75R monitor, all as Blocks on one Path.
    * The same plant re-run in four routing states, each with its own limits.
    * A DXF of whichever state you ask for, colour-coded by what is actually
      carrying signal.

The isolation cases are the point. The original netlist passes a visual check in
every state, including the state where nothing is routed at all.
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from netlist_to_dxf import write_dxf                                  # noqa: E402
from signal_path import (A, B, Meta, Path, Plant, Sink, Source,       # noqa: E402
                         coax, crosspoint, patch_point)
from test_the_test import Case, Limit, run_cases                      # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(HERE), "out")

# Node names for the two crosspoint control lines on the routed path.
CTRL_S1 = "v1_ctrl_1_1"     # stage 1: CAM1 -> patch
CTRL_S2 = "v2_ctrl_1_2"     # stage 2: patch -> monitor


def build_plant() -> Plant:
    plant = Plant(
        title="OB truck video path -- CAM1 to MON2 via 2-stage matrix",
        meta=Meta(
            work_order="WO-2026-0418",
            event="Studio B refit",
            dut="30x30 video matrix, stages 1 and 2",
            dut_serial="MTX-30-0007",
            operator="A. Kuzub",
            notes="Pre-service baseline: verify insertion loss and crosspoint isolation.",
        ),
        # 6 MHz composite: step fine enough to resolve the carrier, 3 cycles.
        tstep="2n", tstop="500n", tmax="2n",
    )

    cam1 = Source("CAM1", "cam1_out", "SINE(0 0.7 6Meg)", z_out=75)
    mon2 = Sink("MON2", "mon2_in", z_in=75, c_in=15e-12)

    plant.add(Path("cam1_to_mon2", cam1, mon2, [
        coax("run_truck", A, B, 40.0, z0=75),               # 40 m to the patch bay
        patch_point("pp_in_07", A, B, normalled=True),      # rack patch, normalled
        crosspoint("xpt_s1_1_1", A, B, CTRL_S1),            # matrix stage 1
        coax("run_tie", A, B, 3.0, z0=75),                  # tie line between stages
        patch_point("pp_tie_02", A, B, normalled=True),     # mid patch point
        crosspoint("xpt_s2_1_2", A, B, CTRL_S2),            # matrix stage 2
        coax("run_mon", A, B, 12.0, z0=75),                 # out to the monitor wall
    ]))

    # Capture points carry their plant IDs, so a simulated number and a bench
    # number can land in the same record for the same physical test point.
    plant.capture("CP-101", "cam1_out", "Camera 1 output, at the truck panel")
    plant.capture("CP-140", "mon2_in", "Monitor 2 input, 75R terminated")
    return plant


# =============================================================================
# Cases -- each one sets every control it depends on
# =============================================================================

def route_through(p: Plant) -> None:
    p.set_control(CTRL_S1, 5.0)
    p.set_control(CTRL_S2, 5.0)
    for block in p.paths[0].blocks:
        if block.kind == "patch":
            _set_patch(block, normalled=True)


def stage1_open(p: Plant) -> None:
    route_through(p)
    p.set_control(CTRL_S1, 0.0)


def both_open(p: Plant) -> None:
    route_through(p)
    p.set_control(CTRL_S1, 0.0)
    p.set_control(CTRL_S2, 0.0)


def patch_pulled(p: Plant) -> None:
    route_through(p)
    for block in p.paths[0].blocks:
        if block.name == "pp_tie_02":
            _set_patch(block, normalled=False)


def _set_patch(block, normalled: bool) -> None:
    """Flip a patch_point block between normalled-through and open."""
    block.active = normalled
    for el in block.elements:
        if el.ref.upper().startswith("R"):
            el.value = "30m" if normalled else "1G"
            el.comment = "normalled through" if normalled else "OPEN / not patched"


IN, OUT_N = "v(cam1_out)", "v(mon2_in)"

CASES = [
    Case("routed CAM1 -> MON2", route_through, [
        Limit("insertion loss", "gain_decibels", OUT_N, IN, lo=-3.0, hi=0.5, cp_id="CP-140"),
        Limit("level at monitor", "peak_v", OUT_N, lo=0.25, hi=0.40, cp_id="CP-140"),
    ]),
    Case("stage 1 crosspoint open", stage1_open, [
        Limit("stage 1 isolation", "isolation_db", OUT_N, IN, lo=60.0, cp_id="CP-140"),
    ]),
    Case("both crosspoints open", both_open, [
        Limit("end-to-end isolation", "isolation_db", OUT_N, IN, lo=60.0, cp_id="CP-140"),
    ]),
    Case("tie-line patch pulled", patch_pulled, [
        Limit("pulled-patch isolation", "isolation_db", OUT_N, IN, lo=20.0, cp_id="CP-140"),
    ]),
]


def main() -> int:
    os.makedirs(OUT, exist_ok=True)
    plant = build_plant()

    report = run_cases(plant, CASES, workdir=OUT)
    print(report.to_text())

    with open(os.path.join(OUT, "av_matrix_report.json"), "w") as fh:
        fh.write(report.to_json())

    # Drawing of the routed state, capture points ringed.
    route_through(plant)
    plant.solve_states()
    dxf = write_dxf(plant, os.path.join(OUT, "av_matrix_routed.dxf"))

    # ...and of the failed state, so the red run is what the drawing shows.
    both_open(plant)
    plant.solve_states()
    dxf_open = write_dxf(plant, os.path.join(OUT, "av_matrix_open.dxf"))

    print(f"\nnetlists + csv : {OUT}")
    print(f"drawings       : {os.path.basename(dxf)}, {os.path.basename(dxf_open)}")
    print(f"report         : av_matrix_report.json")
    return 0 if report.passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
