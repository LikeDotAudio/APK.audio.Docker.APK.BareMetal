#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
📐 SPICE <-> DXF drawing bridge (dxf_io.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

`netlist_to_dxf.py` draws a Plant. It draws it well, and it draws it one way:
out. This module completes the arrow and widens it to any deck.

    Deck --> DXF    every card as a symbol, ranked left to right, net-labelled
    DXF  --> Deck   the same drawing read back as a runnable netlist

The honest problem with reading a DXF
-------------------------------------
A DXF is lines, circles and text. A resistor in a drawing is a zigzag; a
zigzag is six line segments; six line segments are also a lightning bolt, a
mountain range, and the letter W at the wrong scale. Shape recognition on CAD
geometry is guesswork, and a netlist assembled from guesses is worse than no
netlist because it runs.

So the drawing carries the circuit explicitly. Every DXF written here has an
`APK_SPICE` layer holding the deck as TEXT entities, one card per line. The
geometry is for people; the manifest layer is for machines; they are written
from the same Deck in the same call and cannot disagree. Read-back is exact,
survives a round trip through LibreCAD or AutoCAD, and the layer can be frozen
so nobody has to look at it.

A DXF from anywhere else has no manifest, and `dxf_to_deck` says so and stops
rather than inventing components. That is the whole design: recover what was
recorded, refuse to hallucinate what was not.

Encoding note: DXF group code 1 cannot contain a newline, and `%%` is a control
sequence in TEXT (`%%c` is a diameter sign). Any line carrying one, or a
non-ASCII character, is stored base64 with a `!B64!` prefix instead of
verbatim. Most decks never trigger it; the ones that do still round-trip.
"""

from __future__ import annotations

import base64
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

from netlist_to_dxf import (BOX_H, BOX_W, COL_W, LAYERS, ROW_H, _box, _cap_symbol,
                            _circle, _header, _line, _switch_symbol, _text, _zigzag)
from spice_io import Card, Deck, is_ground, parse_netlist

MANIFEST_LAYER = "APK_SPICE"
MANIFEST_BEGIN = "APK-SPICE-DECK-BEGIN"
MANIFEST_END = "APK-SPICE-DECK-END"
B64 = "!B64!"
# DXF group code 1 has no representation for an empty string -- a TEXT entity
# with no value is not reliably preserved -- so a blank netlist line is written
# as a sentinel and restored on the way back. Substituting a space instead is
# what turns a byte-exact round trip into a one-space-per-blank-line diff.
EMPTY = "!EMPTY!"

# The manifest layer is registered with the rest so `_line`/`_text` can address
# it and CAD can freeze it like any other layer. Colour 8 is dark grey: present,
# and obviously not part of the drawing.
LAYERS.setdefault(MANIFEST_LAYER, 8)

MANIFEST_LINE_H = 2.0


# =============================================================================
# 1. MANIFEST -- the machine-readable half of the drawing
# =============================================================================

def _encode(line: str) -> str:
    if not line:
        return EMPTY
    if "%%" in line or "\n" in line or not line.isascii():
        return B64 + base64.b64encode(line.encode("utf-8")).decode("ascii")
    return line


def _decode(line: str) -> str:
    if line == EMPTY:
        return ""
    if line.startswith(B64):
        return base64.b64decode(line[len(B64):]).decode("utf-8")
    return line


def manifest_entities(netlist: str, x: float, y: float) -> str:
    """The deck, as TEXT entities on the manifest layer, top-down from (x, y)."""
    out = [_text(MANIFEST_BEGIN, x, y, MANIFEST_LINE_H, MANIFEST_LAYER)]
    for index, line in enumerate(netlist.splitlines(), start=1):
        out.append(_text(_encode(line), x,
                         y - index * MANIFEST_LINE_H * 1.6,
                         MANIFEST_LINE_H, MANIFEST_LAYER))
    out.append(_text(MANIFEST_END, x,
                     y - (len(netlist.splitlines()) + 1) * MANIFEST_LINE_H * 1.6,
                     MANIFEST_LINE_H, MANIFEST_LAYER))
    return "".join(out)


def extract_netlist(dxf_text: str) -> Optional[str]:
    """
    Pull the embedded deck back out of a DXF.

    TEXT entities are read in the order they appear in the ENTITIES section,
    which is the order they were written -- DXF preserves it, and CAD editors
    that reorder entities keep TEXT runs together. Returns None when the
    drawing carries no manifest.
    """
    lines = dxf_text.splitlines()
    collected: List[str] = []
    inside = False
    index = 0
    while index < len(lines) - 1:
        if lines[index].strip() == "1":            # group code 1: the text value
            value = lines[index + 1]
            if value.strip() == MANIFEST_BEGIN:
                inside, collected = True, []
            elif value.strip() == MANIFEST_END:
                if inside:
                    return "\n".join(collected) + "\n"
            elif inside:
                collected.append(_decode(value))
            index += 2
            continue
        index += 1
    return None


# =============================================================================
# 2. EXPORT: Deck -> DXF
# =============================================================================

_SYMBOL_FOR_LETTER = {
    "R": "resistor", "C": "capacitor", "L": "inductor", "D": "diode",
    "S": "switch", "T": "tline", "V": "source", "I": "source",
}


def _draw_symbol(letter: str, x: float, y: float, layer: str,
                 closed: bool = True) -> str:
    """The element's own glyph, inside its box. Unknown letters get a plain box."""
    mid_y = y + BOX_H / 2
    inner_x, inner_w = x + 8, BOX_W - 16
    kind = _SYMBOL_FOR_LETTER.get(letter, "generic")

    if kind == "resistor":
        return (_line(inner_x, mid_y, inner_x + 6, mid_y, layer)
                + _zigzag(inner_x + 6, mid_y, inner_w - 12, 4, 6, layer)
                + _line(inner_x + inner_w - 6, mid_y, inner_x + inner_w, mid_y, layer))
    if kind == "capacitor":
        return (_line(inner_x, mid_y, inner_x + inner_w / 2 - 1.5, mid_y, layer)
                + _cap_symbol(inner_x + inner_w / 2 - 1.5, mid_y, 9, layer)
                + _line(inner_x + inner_w / 2 + 1.5, mid_y, inner_x + inner_w, mid_y, layer))
    if kind == "inductor":
        out = _line(inner_x, mid_y, inner_x + 6, mid_y, layer)
        for coil in range(4):                      # four half-circles: a coil
            out += _circle(inner_x + 8 + coil * 5, mid_y + 2.5, 2.5, layer)
        out += _line(inner_x + inner_w - 6, mid_y, inner_x + inner_w, mid_y, layer)
        return out
    if kind == "switch":
        return _switch_symbol(inner_x, mid_y, inner_w, closed, layer)
    if kind == "tline":
        # Two rails and a slash: the conventional "this has length" marking.
        return (_line(inner_x, mid_y + 3, inner_x + inner_w, mid_y + 3, layer)
                + _line(inner_x, mid_y - 3, inner_x + inner_w, mid_y - 3, layer)
                + _line(inner_x + inner_w / 2 - 3, mid_y - 5,
                        inner_x + inner_w / 2 + 3, mid_y + 5, layer))
    if kind == "source":
        out = _circle(inner_x + inner_w / 2, mid_y, 7, layer)
        out += _line(inner_x, mid_y, inner_x + inner_w / 2 - 7, mid_y, layer)
        out += _line(inner_x + inner_w / 2 + 7, mid_y, inner_x + inner_w, mid_y, layer)
        out += _line(inner_x + inner_w / 2 - 3, mid_y, inner_x + inner_w / 2 + 3, mid_y, layer)
        return out
    if kind == "diode":
        out = _line(inner_x, mid_y, inner_x + inner_w / 2 - 4, mid_y, layer)
        out += _line(inner_x + inner_w / 2 - 4, mid_y + 4, inner_x + inner_w / 2 - 4, mid_y - 4, layer)
        out += _line(inner_x + inner_w / 2 - 4, mid_y + 4, inner_x + inner_w / 2 + 4, mid_y, layer)
        out += _line(inner_x + inner_w / 2 - 4, mid_y - 4, inner_x + inner_w / 2 + 4, mid_y, layer)
        out += _line(inner_x + inner_w / 2 + 4, mid_y + 4, inner_x + inner_w / 2 + 4, mid_y - 4, layer)
        out += _line(inner_x + inner_w / 2 + 4, mid_y, inner_x + inner_w, mid_y, layer)
        return out
    return _line(inner_x, mid_y, inner_x + inner_w, mid_y, layer)


def _ranks(deck: Deck) -> Dict[str, int]:
    """Column per card: breadth-first from the sources, same rule as the KiCad export."""
    nets = deck.nets()
    rank: Dict[str, int] = {}
    frontier = [c for c in deck.cards if c.letter == "V"] or deck.cards[:1]
    for card in frontier:
        rank[card.ref] = 0
    visited = {c.ref for c in frontier}
    while frontier:
        following = []
        for card in frontier:
            for node in card.nodes:
                if is_ground(node):
                    continue
                for other, _ in nets.get(node, []):
                    if other.ref not in visited:
                        visited.add(other.ref)
                        rank[other.ref] = rank[card.ref] + 1
                        following.append(other)
        frontier = following
    for card in deck.cards:
        rank.setdefault(card.ref, max(rank.values(), default=0) + 1)
    return rank


def deck_to_dxf(deck: Deck, open_switch_controls: Optional[Dict[str, float]] = None,
                flatten: bool = True, embed: bool = True) -> str:
    """
    Draw any deck: one box per card, columns by signal rank, nets as labels.

    `open_switch_controls` is node -> volts. When given, a switch whose control
    is below threshold is drawn on SIG_OPEN in red with its knife blade lifted,
    so a drawing of a routing plant shows what is actually routed rather than
    what could be. Without it every switch is drawn closed, which is a drawing
    of the wiring, not of the state.
    """
    if flatten and deck.subckts:
        deck = deck.flatten()

    controls = open_switch_controls or {}
    rank = _ranks(deck)
    by_column: Dict[int, List[Card]] = {}
    for card in deck.cards:
        by_column.setdefault(rank[card.ref], []).append(card)

    body: List[str] = []
    lowest_y = 0.0
    widest_x = 0.0

    for column in sorted(by_column):
        for row, card in enumerate(by_column[column]):
            x = column * COL_W
            y = -row * ROW_H
            closed = True
            if card.letter == "S" and len(card.nodes) >= 3:
                closed = controls.get(card.nodes[2], 0.0) > 2.5
            layer = "SIG_ACTIVE" if closed else "SIG_OPEN"

            body.append(_box(x, y, BOX_W, BOX_H, layer))
            body.append(_draw_symbol(card.letter, x, y, layer, closed))
            body.append(_text(card.emit_ref(), x + 1, y + BOX_H + 2, 3.2, "LABELS"))
            body.append(_text(card.value[:34], x + 1, y - 5, 2.4, "LABELS"))

            # Terminals: a stub with the net name, ground drawn as a ground bar.
            mid_y = y + BOX_H / 2
            for index, node in enumerate(card.nodes[:2]):
                left = index == 0
                sx = x if left else x + BOX_W
                ex = sx - 14 if left else sx + 14
                body.append(_line(sx, mid_y, ex, mid_y, layer))
                if is_ground(node):
                    body.append(_line(ex, mid_y, ex, mid_y - 6, layer))
                    body.append(_line(ex - 4, mid_y - 6, ex + 4, mid_y - 6, layer))
                    body.append(_line(ex - 2, mid_y - 8, ex + 2, mid_y - 8, layer))
                else:
                    body.append(_text(node, ex - (len(node) * 1.6 if left else 0),
                                      mid_y + 1.5, 2.6, "NODES"))
            for index, node in enumerate(card.nodes[2:], start=2):
                # Control and far-port terminals hang below the box.
                cx = x + BOX_W * (0.3 if index == 2 else 0.7)
                body.append(_line(cx, y, cx, y - 10, layer))
                if is_ground(node):
                    body.append(_line(cx - 4, y - 10, cx + 4, y - 10, layer))
                else:
                    body.append(_text(node, cx - 4, y - 14, 2.4, "NODES"))

            lowest_y = min(lowest_y, y - 20)
            widest_x = max(widest_x, x + BOX_W)

    body.append(_text(deck.title, 0, ROW_H * 0.7, 6.0, "LABELS"))
    if embed:
        body.append(manifest_entities(deck.to_spice(), widest_x + COL_W, 0.0))

    return ("0\nSECTION\n2\nHEADER\n0\nENDSEC\n" + _header()
            + "0\nSECTION\n2\nENTITIES\n" + "".join(body) + "0\nENDSEC\n0\nEOF\n")


def write_dxf(deck: Deck, path: str, **kwargs) -> str:
    with open(path, "w") as fh:
        fh.write(deck_to_dxf(deck, **kwargs))
    return path


# =============================================================================
# 3. IMPORT: DXF -> Deck
# =============================================================================

class NoManifestError(ValueError):
    """Raised for a DXF with no embedded deck. See the module docstring for why."""


def dxf_to_deck(dxf_text: str, source_file: str = "") -> Deck:
    """
    Read a drawing back as a netlist.

    Only a drawing this module wrote carries a deck. For anything else this
    raises rather than reconstructing a circuit from geometry -- see the module
    docstring. If you have a foreign DXF, the netlist has to come from
    somewhere the geometry is not: a KiCad schematic, or a hand-written deck.
    """
    netlist = extract_netlist(dxf_text)
    if netlist is None:
        raise NoManifestError(
            f"{source_file or 'this DXF'} has no {MANIFEST_LAYER} manifest. "
            "A DXF written by dxf_io/netlist_to_dxf embeds its own netlist; "
            "geometry alone does not describe a circuit and will not be guessed at.")
    return parse_netlist(netlist, source_file=source_file)


def read_dxf(path: str) -> Deck:
    with open(path) as fh:
        return dxf_to_deck(fh.read(), source_file=path)


if __name__ == "__main__":  # pragma: no cover
    import sys
    for arg in sys.argv[1:]:
        if arg.lower().endswith(".dxf"):
            print(f"{arg}: {read_dxf(arg).summary()}")
        else:
            deck = parse_netlist(open(arg).read(), source_file=arg)
            out = arg.rsplit(".", 1)[0] + ".dxf"
            print(write_dxf(deck, out), "<-", deck.summary())
