#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
📐 Signal-path -> DXF exporter (netlist_to_dxf.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Turns a Plant into a real, layered DXF that LibreCAD / AutoCAD / KiCad can open.

Two things it does that the browser prototypes in
../Node rendering - ki cad/Spice to dxf*.htm do not:

  1. It emits a TABLES section defining the layers. Prototypes wrote colour only
     as entity group-code 62 with every entity on layer "0", so the drawing
     opened as one flat monochrome layer and could not be turned on and off.
  2. It lays paths out on a rank grid -- signal flow left to right, one path per
     row -- instead of a circular graph. A circular layout of a routing plant is
     unreadable the moment there is more than one path: every run crosses every
     other run through the middle of the drawing.

Colour follows state, so an unpatched jack or an open crosspoint reads red on a
plot without anyone having to trace it:

    SIG_ACTIVE   cyan (4)    carrying signal
    SIG_OPEN     red  (1)    open crosspoint / pulled patch / dead run
    NODES        white(7)    node crosshairs
    LABELS       yellow(2)   refdes and values
    CAPTURE      green(3)    probe / capture points
"""

from __future__ import annotations

import math
from typing import Dict, List, Optional, Tuple

from signal_path import Block, Plant, Path

LAYERS: Dict[str, int] = {
    "SIG_ACTIVE": 4,
    "SIG_OPEN": 1,
    "NODES": 7,
    "LABELS": 2,
    "CAPTURE": 3,
}

# Drawing units are millimetres on a notional A1 sheet.
COL_W = 90.0      # horizontal pitch between blocks
ROW_H = 60.0      # vertical pitch between paths
BOX_W = 54.0
BOX_H = 20.0


# =============================================================================
# DXF primitives
# =============================================================================

def _line(x1: float, y1: float, x2: float, y2: float, layer: str) -> str:
    return (f"0\nLINE\n8\n{layer}\n62\n{LAYERS[layer]}\n"
            f"10\n{x1:.3f}\n20\n{y1:.3f}\n30\n0.0\n"
            f"11\n{x2:.3f}\n21\n{y2:.3f}\n31\n0.0\n")


def _text(s: str, x: float, y: float, h: float, layer: str) -> str:
    # Group 1 must not contain a newline; DXF has no escape for it.
    s = s.replace("\n", " ")
    return (f"0\nTEXT\n8\n{layer}\n62\n{LAYERS[layer]}\n"
            f"10\n{x:.3f}\n20\n{y:.3f}\n30\n0.0\n40\n{h:.3f}\n1\n{s}\n")


def _circle(x: float, y: float, r: float, layer: str) -> str:
    return (f"0\nCIRCLE\n8\n{layer}\n62\n{LAYERS[layer]}\n"
            f"10\n{x:.3f}\n20\n{y:.3f}\n30\n0.0\n40\n{r:.3f}\n")


def _box(x: float, y: float, w: float, h: float, layer: str) -> str:
    return (_line(x, y, x + w, y, layer) + _line(x + w, y, x + w, y + h, layer)
            + _line(x + w, y + h, x, y + h, layer) + _line(x, y + h, x, y, layer))


def _header() -> str:
    """TABLES section with real LAYER records, so layers are togglable in CAD."""
    out = ["0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n{}\n".format(len(LAYERS) + 1)]
    out.append("0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n")
    for name, colour in LAYERS.items():
        out.append(f"0\nLAYER\n2\n{name}\n70\n0\n62\n{colour}\n6\nCONTINUOUS\n")
    out.append("0\nENDTAB\n0\nENDSEC\n")
    return "".join(out)


# =============================================================================
# Symbols -- drawn inside the block box so a run is readable, not just labelled
# =============================================================================

def _zigzag(x: float, y: float, w: float, amp: float, teeth: int, layer: str) -> str:
    """North-American resistor zigzag, centred on the y midline."""
    seg = w / teeth
    out = []
    px, py = x, y
    for i in range(teeth):
        nx = x + seg * (i + 1)
        ny = y + (amp if i % 2 == 0 else -amp)
        if i == teeth - 1:
            ny = y
        out.append(_line(px, py, nx, ny, layer))
        px, py = nx, ny
    return "".join(out)


def _cap_symbol(x: float, y: float, h: float, layer: str) -> str:
    return _line(x, y - h / 2, x, y + h / 2, layer) + _line(x + 3, y - h / 2, x + 3, y + h / 2, layer)


def _switch_symbol(x: float, y: float, width: float, closed: bool, layer: str) -> str:
    """A knife switch: horizontal when closed, hinged up 30 degrees when open."""
    ang = 0.0 if closed else math.radians(30)
    out = _circle(x, y, 1.2, layer) + _circle(x + width, y, 1.2, layer)
    out += _line(x, y, x + width * math.cos(ang), y + width * math.sin(ang), layer)
    if not closed:
        out += _line(x + width * math.cos(ang), y + width * math.sin(ang), x + width, y, "SIG_OPEN")
    return out


_SYMBOL_FOR = {
    "cable": "cable",
    "patch": "patch",
    "crosspoint": "switch",
    "pad": "resistor",
    "filter": "filter",
}


def _draw_block(block: Block, x: float, y: float, live: bool) -> str:
    """One block box with a state-coloured symbol and its refdes/kind label."""
    layer = "SIG_ACTIVE" if (block.active and live) else "SIG_OPEN"
    mid_y = y + BOX_H / 2
    out = _box(x, y, BOX_W, BOX_H, layer)
    kind = _SYMBOL_FOR.get(block.kind, "generic")
    ix, iw = x + 8, BOX_W - 16

    if kind == "switch":
        out += _switch_symbol(ix, mid_y, iw, block.active, layer)
    elif kind == "patch":
        # Two jack circles; the through-link only drawn when normalled.
        out += _circle(ix + 4, mid_y, 3, layer) + _circle(ix + iw - 4, mid_y, 3, layer)
        if block.active:
            out += _line(ix + 7, mid_y, ix + iw - 7, mid_y, layer)
    elif kind == "resistor":
        out += _line(ix, mid_y, ix + 6, mid_y, layer)
        out += _zigzag(ix + 6, mid_y, iw - 12, 4, 6, layer)
        out += _line(ix + iw - 6, mid_y, ix + iw, mid_y, layer)
    elif kind == "filter":
        out += _line(ix, mid_y, ix + 6, mid_y, layer)
        out += _zigzag(ix + 6, mid_y, (iw - 12) * 0.6, 3.5, 6, layer)
        out += _cap_symbol(ix + iw - 10, mid_y - 2, 8, layer)
        out += _line(ix + iw - 4, mid_y, ix + iw, mid_y, layer)
    else:  # cable / generic: a straight run with a slack loop tick
        out += _line(ix, mid_y, ix + iw, mid_y, layer)
        out += _line(ix + iw / 2 - 3, mid_y + 3, ix + iw / 2 + 3, mid_y - 3, layer)

    out += _text(block.name, x + 1, y + BOX_H + 2, 3.2, "LABELS")
    out += _text(block.kind.upper(), x + 1, y - 5, 2.4, "LABELS")
    return out


# =============================================================================
# Public API
# =============================================================================

def plant_to_dxf(plant: Plant, capture_points: Optional[List[str]] = None) -> str:
    """
    Render every Path in the plant as one rank row: source -> blocks -> sink.

    `capture_points` are node names to ring in green -- the drawing's link back
    to the EXECUTION: CAPTURE POINTS lane, so the wiring doc and the probe list
    can never drift apart.
    """
    plant.solve_states()
    capture = set(capture_points or plant.probes)
    body: List[str] = []

    for row, path in enumerate(plant.paths):
        live = plant.path_is_live(path)
        y = -row * ROW_H
        mid_y = y + BOX_H / 2
        layer = "SIG_ACTIVE" if live else "SIG_OPEN"

        # Source terminal
        body.append(_circle(0, mid_y, 3, layer))
        body.append(_text(f"{path.source.name} [{path.source.node}]", -4, y + BOX_H + 6, 3.6, "LABELS"))
        body.append(_text(path.source.waveform, -4, y - 10, 2.6, "LABELS"))

        x = COL_W * 0.5
        previous_x = 3.0
        for block in path.blocks:
            body.append(_line(previous_x, mid_y, x, mid_y, layer))
            body.append(_draw_block(block, x, y, live))
            if block.input_node in capture:
                body.append(_circle(x, mid_y, 5, "CAPTURE"))
            previous_x = x + BOX_W
            x += COL_W

        # Sink terminal, drawn with its termination value: the number that makes
        # the isolation figures mean anything.
        body.append(_line(previous_x, mid_y, x, mid_y, layer))
        body.append(_circle(x, mid_y, 3, layer))
        body.append(_line(x, mid_y - 3, x, mid_y - 12, layer))
        body.append(_line(x - 5, mid_y - 12, x + 5, mid_y - 12, layer))   # ground bar
        body.append(_line(x - 3, mid_y - 14, x + 3, mid_y - 14, layer))
        body.append(_text(f"{path.sink.name} [{path.sink.node}] {path.sink.z_in:g}R",
                          x - 4, y + BOX_H + 6, 3.6, "LABELS"))
        if path.sink.node in capture:
            body.append(_circle(x, mid_y, 5, "CAPTURE"))

        body.append(_text("ROUTED" if live else "NOT ROUTED",
                          x + 14, mid_y - 1.5, 4.0, layer))

    body.append(_text(plant.title, 0, ROW_H * 0.6, 6.0, "LABELS"))

    # Embed the deck so the drawing can be read back as a netlist. Imported
    # here rather than at module scope because dxf_io imports this module's
    # drawing primitives -- top-level either way would be a cycle.
    from dxf_io import manifest_entities                                # noqa: PLC0415
    width = COL_W * (max((len(p.blocks) for p in plant.paths), default=0) + 2)
    body.append(manifest_entities(plant.to_netlist(), width + COL_W, ROW_H))

    return ("0\nSECTION\n2\nHEADER\n0\nENDSEC\n"
            + _header()
            + "0\nSECTION\n2\nENTITIES\n" + "".join(body) + "0\nENDSEC\n0\nEOF\n")


def write_dxf(plant: Plant, path: str, capture_points: Optional[List[str]] = None) -> str:
    dxf = plant_to_dxf(plant, capture_points)
    with open(path, "w") as fh:
        fh.write(dxf)
    return path


if __name__ == "__main__":  # pragma: no cover
    from signal_path import A, B, Sink, Source, cable, crosspoint, patch_point

    p = Plant(title="DXF demo")
    p.add(Path("cam1_to_mon", Source("CAM1", "cam1", "SINE(0 0.7 6Meg)", 75),
               Sink("MON1", "mon1", 75), [
                   cable("run_a", A, B, 40.0),
                   patch_point("pp_a", A, B, normalled=True),
                   crosspoint("xpt_1_1", A, B, "c_1_1"),
               ]))
    p.add(Path("cam2_to_mon", Source("CAM2", "cam2", "SINE(0 0.7 6Meg)", 75),
               Sink("MON2", "mon2", 75), [
                   cable("run_b", A, B, 40.0),
                   patch_point("pp_b", A, B, normalled=False),
                   crosspoint("xpt_2_2", A, B, "c_2_2"),
               ]))
    p.set_control("c_1_1", 5.0)
    p.set_control("c_2_2", 0.0)
    p.probe("cam1", "mon1", "mon2")
    print(write_dxf(p, "out/demo.dxf"))
