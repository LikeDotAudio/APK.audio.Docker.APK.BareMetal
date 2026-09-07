#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🧩 KiCad schematic reader/writer (kicad_io.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Puts a KiCad schematic on both ends of the SPICE engine.

    .kicad_sch  --->  Deck  --->  ngspice / limits / DXF        "spice the KiCad"
    Deck        --->  .kicad_sch                                "draw the SPICE"

Why this is not just a file format exercise: a plant drawing and a plant
simulation that are maintained separately drift, and the drift is invisible
until someone builds the drawing and measures the simulation. One file, two
readers, and the drawing IS the netlist.

Export
------
Every card is placed as a real symbol from the stock KiCad libraries, with the
`Sim.*` properties KiCad's own ngspice integration reads -- so the exported
schematic simulates *inside KiCad* as well as through this engine. Connections
are made with local labels on pin stubs rather than routed wires. That is a
deliberate choice: label connectivity is exactly as valid as a drawn wire to
every KiCad tool, and auto-routing a matrix produces a drawing nobody can read
anyway.

Import
------
Two routes, in order:

  1. `kicad-cli sch export netlist --format spice`. KiCad's own exporter, so
     its answer is by definition the right one. Used when kicad-cli is on PATH.
  2. A pure-Python geometric reader. Parses the S-expression, then unions
     coincident points -- pin ends, wire ends, junctions, labels, power symbols
     -- into nets. No kicad-cli, no KiCad install.

Route 2 exists because a build machine with no KiCad on it should still be able
to read a schematic out of the repository. Its known gaps are named in
`KicadImport.warnings` rather than silently producing a smaller circuit:
buses, hierarchical sheets and no-connect flags are not resolved.

Geometry note that costs an afternoon if you get it wrong: symbol-space Y is UP,
schematic-space Y is DOWN. A pin at local (0, 3.81) on a symbol placed at
(x, y) lands at (x, y - 3.81). Get the sign backwards and every stub misses
every pin by 7.62 mm; KiCad then reports a circuit with no connections, which
looks like a netlist problem and is not one.
"""

from __future__ import annotations

import math
import os
import re
import shutil
import subprocess
import tempfile
import uuid as _uuid
from dataclasses import dataclass, field
from typing import Any, Dict, List, Mapping, Optional, Sequence, Tuple

from kicad_symbols import LIB_SYMBOLS, PIN_POSITIONS, SYMBOL_LIB_VERSION
from spice_io import Card, Deck, is_ground, parse_netlist

KICAD_CLI = os.environ.get("KICAD_CLI", "kicad-cli")
SCH_VERSION = "20250114"          # KiCad 9 schematic file format
GRID = 1.27                       # mm; everything must land on this or KiCad nudges it

# A stable namespace, so re-exporting the same deck yields the same UUIDs and the
# file does not churn in git on every run.
_NS = _uuid.UUID("6f1c0b2a-1d3e-4c5b-9a77-5f0e2d8b41c9")


def _uid(*parts: str) -> str:
    return str(_uuid.uuid5(_NS, "/".join(parts)))


def _snap(value: float) -> float:
    return round(value / GRID) * GRID


# =============================================================================
# 1. S-EXPRESSIONS
# =============================================================================
# KiCad files are S-expressions with quoted strings and no comments. That is a
# small enough grammar to read exactly rather than approximately, which matters:
# a regex over a schematic will eventually match a net named "wire".

_TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()]+')


def sexp_parse(text: str) -> List[Any]:
    """Parse an S-expression document into nested lists. Strings keep their quotes off."""
    stack: List[List[Any]] = [[]]
    for match in _TOKEN.finditer(text):
        token = match.group(0)
        if token == "(":
            node: List[Any] = []
            stack[-1].append(node)
            stack.append(node)
        elif token == ")":
            if len(stack) == 1:
                raise ValueError("unbalanced ')' in S-expression")
            stack.pop()
        elif token.startswith('"'):
            stack[-1].append(_unescape(token[1:-1]))
        else:
            stack[-1].append(token)
    if len(stack) != 1:
        raise ValueError("unbalanced '(' in S-expression")
    return stack[0]


def _unescape(text: str) -> str:
    return text.replace('\\"', '"').replace("\\n", "\n").replace("\\\\", "\\")


def _escape(text: str) -> str:
    return text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")


def q(text: str) -> str:
    """Quote a value for emission into a KiCad file."""
    return '"' + _escape(str(text)) + '"'


def sexp_find(node: Sequence[Any], head: str) -> List[List[Any]]:
    """Direct children whose first atom is `head`."""
    return [child for child in node
            if isinstance(child, list) and child and child[0] == head]


def sexp_first(node: Sequence[Any], head: str) -> Optional[List[Any]]:
    found = sexp_find(node, head)
    return found[0] if found else None


# =============================================================================
# 2. DEVICE MAPPING -- SPICE element letter <-> KiCad symbol
# =============================================================================

@dataclass
class Device:
    """
    How one SPICE element letter is drawn and simulated in KiCad.

    `sim` are the `Sim.*` properties KiCad's ngspice integration reads. The pin
    index IS the SPICE node index for every device here (pin 1 = nodes[0], and
    so on), which is why the mapping needs no per-device pin table -- both
    KiCad's `Sim.Pins` and the SPICE card list the same terminals in the same
    order for R, C, L, D, V, I, S, T, and for the transistor letters Q, M and J
    once their symbols are taken from Simulation_SPICE rather than Device. See
    the note at the top of kicad_symbols.py for why that library and not the
    other one.
    """

    lib_id: str
    n_pins: int
    reference_prefix: str
    sim: Dict[str, str] = field(default_factory=dict)
    # What goes in the symbol's Value property when the symbol name is not it.
    value_override: str = ""


def _sine_params(value: str) -> Dict[str, str]:
    """SINE(dc ampl freq [delay theta]) -> KiCad's VSIN parameter set."""
    inner = re.sub(r"(?i)^\s*(sine|sin)\s*\(|\)\s*$", "", value.strip())
    parts = re.split(r"[\s,]+", inner.strip())
    keys = ["dc", "ampl", "f", "td", "theta"]
    return {k: v for k, v in zip(keys, parts) if v}


def _pulse_params(value: str) -> Dict[str, str]:
    inner = re.sub(r"(?i)^\s*pulse\s*\(|\)\s*$", "", value.strip())
    parts = re.split(r"[\s,]+", inner.strip())
    keys = ["y1", "y2", "td", "tr", "tf", "pw", "per"]
    return {k: v for k, v in zip(keys, parts) if v}


# `.model NAME TYPE(params)` -- the type token is the only thing that says which
# way round a transistor is. It is NOT on the card: `Q1 c b e 2N3904` names a
# model and nothing else, so an exporter that does not read the models has no
# honest way to tell an NPN from a PNP.
_MODEL_LINE = re.compile(r"^\s*\.model\s+(\S+)\s+([A-Za-z]+)", re.I)


def model_types(models: Sequence[str]) -> Dict[str, str]:
    """`.model` lines -> {model name (lower): type token (upper)}."""
    out: Dict[str, str] = {}
    for line in models:
        match = _MODEL_LINE.match(line)
        if match:
            out[match.group(1).lower()] = match.group(2).upper()
    return out


# SPICE model type token -> the Simulation_SPICE symbol that draws it. ngspice
# spells the JFET types NJF/PJF and the MESFET NMF/PMF; the MOSFET and BJT
# tokens are the family names themselves.
_TRANSISTOR_SYMBOL = {
    "NPN": "NPN", "PNP": "PNP",
    "NMOS": "NMOS", "PMOS": "PMOS",
    "NJF": "NJFET", "PJF": "PJFET",
    "NJFET": "NJFET", "PJFET": "PJFET",
}

# Element letter -> which model types are legal for it. A `J1 d g s 2N3904`
# names a BJT model on a JFET card; that is a broken deck, and saying so beats
# drawing a JFET body around a BJT model.
_LETTER_TYPES = {
    "Q": ("NPN", "PNP"),
    "M": ("NMOS", "PMOS"),
    "J": ("NJF", "PJF", "NJFET", "PJFET"),
}


def _transistor(card: Card, types: Mapping[str, str]) -> Optional[Device]:
    """Q, M or J -> a symbol, or None with the reason left to the caller.

    Everything here turns on the `.model`. A three-terminal device drawn with
    the wrong polarity is not a cosmetic error -- the body diode, the arrow and
    the supply rail it implies are all backwards, and the schematic reads as a
    circuit that would not work. So an unresolved model is skipped and named,
    exactly as an XSPICE `A` card is: the deck still round-trips through the
    `.model` text, and nobody is shown a transistor that is not the one in the
    netlist.
    """
    letter = card.letter
    model = card.value.strip().split()[0] if card.value.strip() else ""
    kind = types.get(model.lower(), "")
    if not kind:
        return None
    if kind not in _LETTER_TYPES.get(letter, ()):
        return None
    name = _TRANSISTOR_SYMBOL[kind]

    # The 4th node is the substrate on a Q that carries one and the bulk on an
    # M, which always does. J has three and only three.
    if letter != "J" and len(card.nodes) >= 4:
        name += "_Substrate"
        n_pins = 4
    else:
        n_pins = 3

    # Sim.Device is the element letter itself and Sim.Model is the model name,
    # which is how KiCad's netlister re-emits `Q1 c b e 2N3904` unchanged. Pins
    # map 1:1 because these symbols number their pins in SPICE node order --
    # see the note at the top of kicad_symbols.py.
    sim = {"Sim.Device": letter,
           "Sim.Model": model,
           "Sim.Pins": " ".join(f"{i}={i}" for i in range(1, n_pins + 1))}
    return Device(f"Simulation_SPICE:{name}", n_pins, letter, sim,
                  value_override=model)


def _why_skipped(card: Card, models: Sequence[str]) -> str:
    """A skip is only useful if it says what to do about it.

    "no KiCad symbol for a 'Q' card" was true of every Q card before this
    engine drew them and is now true of almost none, so it would send a reader
    looking for the wrong thing. There are three distinct reasons a transistor
    does not draw, and each has a different fix.
    """
    letter = card.letter
    if letter not in _LETTER_TYPES:
        if letter == "A":
            # XSPICE. An A card's terminals are whatever its code model
            # declares, so its shape cannot be known from the deck alone -- the
            # .model names a code model whose port list lives in ngspice, not
            # in this file. It stays skipped on purpose.
            return "XSPICE 'A' cards have no fixed shape - the port list is the "\
                   "code model's, not the card's"
        return f"no KiCad symbol for a '{letter}' card"

    model = card.value.strip().split()[0] if card.value.strip() else ""
    if not model:
        return f"'{letter}' card names no model, so its polarity is unknown"
    kind = model_types(models).get(model.lower(), "")
    if not kind:
        return (f"no .model for '{model}' in this deck, so a '{letter}' card's "
                f"polarity is unknown")
    return (f".model {model} is {kind}, which is not a type a '{letter}' card "
            f"can name")


def device_for(card: Card, models: Sequence[str] = ()) -> Optional[Device]:
    """
    Pick the KiCad symbol for a card, or None if this engine will not draw it.

    Returning None is a real answer: an XSPICE block has no honest rendering
    here, and drawing it as a resistor would put a lie in the schematic.
    `deck_to_kicad_sch` reports the skipped cards instead, and `_why_skipped`
    turns the None into a sentence saying which of the reasons applied.

    `models` is the deck's `.model` lines. Q, M and J need them -- their
    polarity is in the model, not on the card -- and every other letter ignores
    the argument, which is why it defaults to empty.
    """
    letter, value = card.letter, card.value.strip()

    if letter in _LETTER_TYPES:
        return _transistor(card, model_types(models))

    if letter == "R":
        return Device("Device:R", 2, "R")
    if letter == "C":
        return Device("Device:C", 2, "C")
    if letter == "L":
        return Device("Device:L", 2, "L")
    if letter == "D":
        return Device("Device:D", 2, "D")

    if letter in "VI":
        prefix, family = ("V", "V") if letter == "V" else ("I", "I")
        upper = value.upper()
        if upper.startswith("SIN"):
            params = _sine_params(value)
            return Device(f"Simulation_SPICE:{family}SIN", 2, prefix,
                          {"Sim.Device": prefix, "Sim.Type": "SIN",
                           "Sim.Params": " ".join(f"{k}={v}" for k, v in params.items()),
                           "Sim.Pins": "1=+ 2=-"})
        if upper.startswith("PULSE"):
            params = _pulse_params(value)
            return Device(f"Simulation_SPICE:{family}PULSE", 2, prefix,
                          {"Sim.Device": prefix, "Sim.Type": "PULSE",
                           "Sim.Params": " ".join(f"{k}={v}" for k, v in params.items()),
                           "Sim.Pins": "1=+ 2=-"})
        if upper.startswith("PWL"):
            inner = re.sub(r"(?i)^\s*pwl\s*\(|\)\s*$", "", value).strip()
            return Device(f"Simulation_SPICE:{family}PWL", 2, prefix,
                          {"Sim.Device": prefix, "Sim.Type": "PWL",
                           "Sim.Params": f"pwl=\"{inner}\"", "Sim.Pins": "1=+ 2=-"})
        # KiCad's DC source takes its magnitude from the Value property, not
        # from Sim.Params -- leave Value as the symbol name and the netlist
        # says "DC VDC".
        return Device(f"Simulation_SPICE:{family}DC", 2, prefix,
                      {"Sim.Device": prefix, "Sim.Type": "DC", "Sim.Pins": "1=+ 2=-"},
                      value_override=re.sub(r"(?i)\bdc\b", "", value).strip() or "0")

    if letter == "S":
        # Raw SPICE rather than KiCad's SW template. The template describes a
        # switch with thr/ron parameters; our crosspoints name a .model
        # (MatrixSW) with Ron, Roff, Vt AND Vh, and Roff is the entire point --
        # it is what buys isolation. Raw passes the card through unchanged.
        #
        # `Sim.Device=SPICE` with NO `Sim.Type`: adding Sim.Type="RAWSPICE"
        # makes KiCad emit the card correctly but still report "no simulation
        # model definition found" and exit non-zero, which turns a good export
        # into a failing build step.
        return Device("Simulation_SPICE:SWITCH", 4, "S",
                      {"Sim.Device": "SPICE", "Sim.Pins": "1=1 2=2 3=3 4=4",
                       "Sim.Params": value})
    if letter == "T":
        # Also raw. KiCad's TLINE device is real, but its netlister rewrites T
        # into an LTRA `O` card with r/l/g/c derived from Z0 and TD. That is
        # the same physics -- l = Z0*TD, c = TD/Z0 -- and it round-trips as a
        # different element, so a deck that went out as T comes back as O and
        # no longer diffs against the file it came from.
        return Device("Simulation_SPICE:TLINE", 4, "T",
                      {"Sim.Device": "SPICE", "Sim.Pins": "1=1 2=2 3=3 4=4",
                       "Sim.Params": value})
    return None


# =============================================================================
# 3. EXPORT: Deck -> .kicad_sch
# =============================================================================

COL_PITCH = 38.1          # mm between element columns (30 grid units)
ROW_PITCH = 33.02         # mm between element rows   (26 grid units)
STUB = 3.81               # mm of wire between a pin and its label
MARGIN = 25.4


@dataclass
class KicadExport:
    text: str
    placed: int
    skipped: List[Tuple[str, str]] = field(default_factory=list)   # (ref, why)
    warnings: List[str] = field(default_factory=list)


def _ranks(deck: Deck) -> Dict[str, int]:
    """
    Column index per card: breadth-first distance from the sources.

    Signal flows left to right and a card sits one column right of whatever
    drives it. This is the same reasoning as the DXF rank layout -- a circular
    or purely sequential placement of a routing plant is unreadable the moment
    there is more than one path through it.
    """
    nets = deck.nets()
    rank: Dict[str, int] = {}
    frontier = [c for c in deck.cards if c.letter == "V"] or deck.cards[:1]
    for card in frontier:
        rank[card.ref] = 0
    visited = {c.ref for c in frontier}
    while frontier:
        following: List[Card] = []
        for card in frontier:
            for node in card.nodes:
                if is_ground(node):
                    continue
                for other, _ in nets.get(node, []):
                    if other.ref in visited:
                        continue
                    visited.add(other.ref)
                    rank[other.ref] = rank[card.ref] + 1
                    following.append(other)
        frontier = following
    for card in deck.cards:                      # anything unreachable, far right
        rank.setdefault(card.ref, max(rank.values(), default=0) + 1)
    return rank


def _pin_xy(origin: Tuple[float, float], local: Tuple[float, float, int],
            rotation: int) -> Tuple[float, float, int]:
    """
    Symbol-local pin (Y up) -> sheet coordinates (Y down), after rotation.

    The returned angle is the pin's OUTWARD direction -- the way a wire leaves
    it. In the library the stored angle points from the connection end back
    into the body, so the wire direction is that plus 180.
    """
    px, py, angle = local
    theta = math.radians(rotation)
    rx = px * math.cos(theta) - py * math.sin(theta)
    ry = px * math.sin(theta) + py * math.cos(theta)
    return (origin[0] + rx, origin[1] - ry, (angle + 180 + rotation) % 360)


def _step(angle: int, distance: float) -> Tuple[float, float]:
    """Move `distance` in schematic space along an outward pin angle."""
    theta = math.radians(angle)
    return (distance * math.cos(theta), -distance * math.sin(theta))


def deck_to_kicad_sch(deck: Deck, project: str = "apk_spice",
                      flatten: bool = True) -> KicadExport:
    """
    Render a Deck as a KiCad 9 schematic.

    `flatten=True` expands subcircuit calls first. A schematic cannot show the
    inside of an `X` card, so a 30x30 matrix drawn unflattened is three boxes
    and no information; flattened it is every crosspoint, which is large but
    true. Set False to keep the calls as unresolved placeholders.
    """
    if flatten and deck.subckts:
        deck = deck.flatten()

    rank = _ranks(deck)
    by_column: Dict[int, List[Card]] = {}
    for card in deck.cards:
        by_column.setdefault(rank[card.ref], []).append(card)

    body: List[str] = []
    used_lib_ids: List[str] = []
    skipped: List[Tuple[str, str]] = []
    warnings: List[str] = []
    ground_index = 0
    placed = 0
    max_x = max_y = 0.0

    for column in sorted(by_column):
        for row, card in enumerate(by_column[column]):
            device = device_for(card, deck.models)
            if device is None:
                skipped.append((card.ref, _why_skipped(card, deck.models)))
                continue
            if len(card.nodes) < device.n_pins:
                skipped.append((card.ref, f"expected {device.n_pins} nodes, "
                                          f"card has {len(card.nodes)}"))
                continue

            origin = (_snap(MARGIN + column * COL_PITCH),
                      _snap(MARGIN + row * ROW_PITCH))
            max_x, max_y = max(max_x, origin[0]), max(max_y, origin[1])
            if device.lib_id not in used_lib_ids:
                used_lib_ids.append(device.lib_id)

            ref = card.emit_ref()
            body.append(_symbol_block(card, device, ref, origin))
            placed += 1

            pins = PIN_POSITIONS[device.lib_id]
            for index in range(device.n_pins):
                number = str(index + 1)
                if number not in pins:
                    warnings.append(f"{ref}: symbol has no pin {number}")
                    continue
                node = card.nodes[index]
                px, py, angle = _pin_xy(origin, pins[number], 0)
                dx, dy = _step(angle, STUB)
                end = (_snap(px + dx), _snap(py + dy))
                body.append(_wire(( px, py), end, _uid("wire", ref, number)))
                if is_ground(node):
                    ground_index += 1
                    body.append(_ground_block(end, angle, ground_index))
                    if "Simulation_SPICE:0" not in used_lib_ids:
                        used_lib_ids.append("Simulation_SPICE:0")
                else:
                    body.append(_label(node, end, angle, _uid("label", ref, number)))
                max_x, max_y = max(max_x, end[0]), max(max_y, end[1])

    # Models, analyses and the .control block ride along as schematic text.
    # KiCad's simulator picks up text items that begin with a dot, so a deck
    # exported this way keeps its analysis when it is opened in KiCad.
    directives = list(deck.models) + list(deck.directives)
    if deck.control:
        directives.append(".control")
        directives += deck.control
        directives.append(".endc")
    if directives:
        text_y = _snap(MARGIN + (max(by_column) + 1) * COL_PITCH * 0 + max_y + ROW_PITCH)
        body.append(_text_block("\n".join(directives), (MARGIN, text_y),
                                _uid("directives", deck.title)))
        max_y = text_y + 6 * len(directives)

    header = _sheet_header(deck, used_lib_ids, project,
                           (max_x + MARGIN * 2, max_y + MARGIN * 2))
    footer = ("\t(sheet_instances\n\t\t(path \"/\"\n\t\t\t(page \"1\")\n\t\t)\n\t)\n)\n")
    return KicadExport(header + "".join(body) + footer, placed, skipped, warnings)


def _sheet_header(deck: Deck, lib_ids: Sequence[str], project: str,
                  extent: Tuple[float, float]) -> str:
    width, height = max(extent[0], 210.0), max(extent[1], 148.0)
    out = [f"(kicad_sch\n\t(version {SCH_VERSION})\n\t(generator \"apk_spice_engine\")\n"
           f"\t(generator_version \"9.0\")\n\t(uuid {q(_uid('sheet', deck.title))})\n"
           f"\t(paper \"User\" {width:.2f} {height:.2f})\n"]
    out.append("\t(title_block\n")
    out.append(f"\t\t(title {q(deck.title)})\n")
    if deck.source_file:
        out.append(f"\t\t(comment 1 {q('from ' + os.path.basename(deck.source_file))})\n")
    out.append(f"\t\t(comment 2 {q('generated by APK spice_engine kicad_io.py')})\n")
    out.append("\t)\n")
    out.append("\t(lib_symbols\n")
    for lib_id in lib_ids:
        indented = "\n".join("\t\t" + line for line in LIB_SYMBOLS[lib_id].splitlines())
        out.append(indented + "\n")
    out.append("\t)\n")
    return "".join(out)


def _symbol_block(card: Card, device: Device, ref: str,
                  origin: Tuple[float, float]) -> str:
    value = (device.value_override or
             (card.value if device.lib_id.startswith("Device:")
              else device.lib_id.split(":")[1]))
    uid = _uid("symbol", ref)
    out = [f"\t(symbol\n\t\t(lib_id {q(device.lib_id)})\n"
           f"\t\t(at {origin[0]:.2f} {origin[1]:.2f} 0)\n\t\t(unit 1)\n"
           f"\t\t(exclude_from_sim no)\n\t\t(in_bom yes)\n\t\t(on_board yes)\n"
           f"\t\t(dnp no)\n\t\t(uuid {q(uid)})\n"]
    props = [("Reference", ref, -7.62), ("Value", value, 7.62)]
    for name, text, offset in props:
        out.append(f"\t\t(property {q(name)} {q(text)}\n"
                   f"\t\t\t(at {origin[0] + offset:.2f} {origin[1]:.2f} 90)\n"
                   f"\t\t\t(effects\n\t\t\t\t(font\n\t\t\t\t\t(size 1.27 1.27)\n\t\t\t\t)\n"
                   f"\t\t\t)\n\t\t)\n")
    # Hidden bookkeeping: the exact SPICE card, so an importer that cannot read
    # the Sim.* properties can still recover the element verbatim.
    hidden = dict(device.sim)
    hidden["APK.Card"] = card.to_spice()
    if card.comment:
        hidden["APK.Comment"] = card.comment
    for name, text in hidden.items():
        out.append(f"\t\t(property {q(name)} {q(text)}\n"
                   f"\t\t\t(at {origin[0]:.2f} {origin[1]:.2f} 0)\n"
                   f"\t\t\t(effects\n\t\t\t\t(font\n\t\t\t\t\t(size 1.27 1.27)\n\t\t\t\t)\n"
                   f"\t\t\t\t(hide yes)\n\t\t\t)\n\t\t)\n")
    out.append(f"\t\t(instances\n\t\t\t(project \"\"\n\t\t\t\t(path \"/\"\n"
               f"\t\t\t\t\t(reference {q(ref)})\n\t\t\t\t\t(unit 1)\n"
               f"\t\t\t\t)\n\t\t\t)\n\t\t)\n\t)\n")
    return "".join(out)


def _wire(start: Tuple[float, float], end: Tuple[float, float], uid: str) -> str:
    return (f"\t(wire\n\t\t(pts\n\t\t\t(xy {start[0]:.2f} {start[1]:.2f}) "
            f"(xy {end[0]:.2f} {end[1]:.2f})\n\t\t)\n"
            f"\t\t(stroke\n\t\t\t(width 0)\n\t\t\t(type default)\n\t\t)\n"
            f"\t\t(uuid {q(uid)})\n\t)\n")


def _label(name: str, at: Tuple[float, float], angle: int, uid: str) -> str:
    # A label's own rotation is the direction it reads; 0 and 180 both read
    # left-to-right, so only the justification differs.
    rotation = 0 if angle in (0, 180) else 90
    justify = "right" if angle == 180 else "left"
    return (f"\t(label {q(name)}\n\t\t(at {at[0]:.2f} {at[1]:.2f} {rotation})\n"
            f"\t\t(effects\n\t\t\t(font\n\t\t\t\t(size 1.27 1.27)\n\t\t\t)\n"
            f"\t\t\t(justify {justify} bottom)\n\t\t)\n\t\t(uuid {q(uid)})\n\t)\n")


def _ground_block(at: Tuple[float, float], angle: int, index: int) -> str:
    uid = _uid("gnd", str(index))
    rotation = {0: 270, 90: 180, 180: 90, 270: 0}.get(angle % 360, 0)
    return (f"\t(symbol\n\t\t(lib_id \"Simulation_SPICE:0\")\n"
            f"\t\t(at {at[0]:.2f} {at[1]:.2f} {rotation})\n\t\t(unit 1)\n"
            f"\t\t(exclude_from_sim no)\n\t\t(in_bom yes)\n\t\t(on_board yes)\n"
            f"\t\t(dnp no)\n\t\t(uuid {q(uid)})\n"
            f"\t\t(property \"Reference\" {q('#GND' + str(index).zfill(3))}\n"
            f"\t\t\t(at {at[0]:.2f} {at[1]:.2f} 0)\n"
            f"\t\t\t(effects\n\t\t\t\t(font\n\t\t\t\t\t(size 1.27 1.27)\n\t\t\t\t)\n"
            f"\t\t\t\t(hide yes)\n\t\t\t)\n\t\t)\n"
            f"\t\t(property \"Value\" \"0\"\n"
            f"\t\t\t(at {at[0]:.2f} {at[1] + 2.54:.2f} 0)\n"
            f"\t\t\t(effects\n\t\t\t\t(font\n\t\t\t\t\t(size 1.27 1.27)\n\t\t\t\t)\n"
            f"\t\t\t)\n\t\t)\n"
            f"\t\t(instances\n\t\t\t(project \"\"\n\t\t\t\t(path \"/\"\n"
            f"\t\t\t\t\t(reference {q('#GND' + str(index).zfill(3))})\n\t\t\t\t\t(unit 1)\n"
            f"\t\t\t\t)\n\t\t\t)\n\t\t)\n\t)\n")


def _text_block(text: str, at: Tuple[float, float], uid: str) -> str:
    return (f"\t(text {q(text)}\n\t\t(exclude_from_sim no)\n"
            f"\t\t(at {at[0]:.2f} {at[1]:.2f} 0)\n"
            f"\t\t(effects\n\t\t\t(font\n\t\t\t\t(size 1.27 1.27)\n\t\t\t)\n"
            f"\t\t\t(justify left top)\n\t\t)\n\t\t(uuid {q(uid)})\n\t)\n")


def write_kicad_sch(deck: Deck, path: str, **kwargs) -> KicadExport:
    result = deck_to_kicad_sch(deck, **kwargs)
    with open(path, "w") as fh:
        fh.write(result.text)
    return result


# =============================================================================
# 4. IMPORT: .kicad_sch -> Deck
# =============================================================================

@dataclass
class KicadImport:
    deck: Deck
    route: str                                   # "kicad-cli" or "geometric"
    warnings: List[str] = field(default_factory=list)


def kicad_sch_to_deck(path: str, prefer_cli: bool = True) -> KicadImport:
    """
    Read a KiCad schematic as a Deck.

    kicad-cli first, because KiCad's own netlister is the definition of what a
    schematic means -- buses, hierarchical sheets, power symbols, the lot. The
    geometric reader is the fallback for a machine with no KiCad on it, and it
    says what it could not resolve rather than returning a smaller circuit and
    calling it the answer.
    """
    if prefer_cli and shutil.which(KICAD_CLI):
        try:
            return _import_via_cli(path)
        except Exception as exc:                 # noqa: BLE001 - fall back, don't fail
            result = _import_geometric(path)
            result.warnings.insert(0, f"kicad-cli failed ({exc}); used the geometric reader")
            return result
    result = _import_geometric(path)
    if prefer_cli:
        result.warnings.insert(0, f"{KICAD_CLI} not on PATH; used the geometric reader")
    return result


def _import_via_cli(path: str) -> KicadImport:
    with tempfile.TemporaryDirectory(prefix="apk_kicad_") as tmp:
        out = os.path.join(tmp, "netlist.cir")
        proc = subprocess.run(
            [KICAD_CLI, "sch", "export", "netlist", "--format", "spice", "-o", out, path],
            capture_output=True, text=True)
        if proc.returncode != 0 or not os.path.exists(out):
            raise RuntimeError((proc.stderr or proc.stdout).strip() or
                               f"exit {proc.returncode}")
        with open(out) as fh:
            text = fh.read()
    warnings = [line for line in (proc.stderr or "").splitlines() if line.strip()]
    deck = parse_netlist(text, source_file=path)
    _strip_sheet_paths(deck)
    # KiCad writes ".title <name>" as a directive; the Deck's title is line 1.
    for directive in list(deck.directives):
        if directive.lower().startswith(".title"):
            deck.directives.remove(directive)
            deck.title = directive.split(None, 1)[1] if " " in directive else deck.title
    return KicadImport(deck, "kicad-cli", warnings)


def _strip_sheet_paths(deck: Deck) -> None:
    """
    KiCad prefixes every net with its sheet path: `mon2_in` comes back as
    `/mon2_in`. Harmless to ngspice, fatal to a diff against the deck you
    exported, so it is normalised away on the way in.
    """
    for card in deck.cards:
        card.nodes = tuple(n[1:] if n.startswith("/") and len(n) > 1 else n
                           for n in card.nodes)


# ---- the geometric reader ----------------------------------------------------

class _Union:
    """Disjoint sets over hashable keys. Nets are equivalence classes of points."""

    def __init__(self) -> None:
        self.parent: Dict[Any, Any] = {}

    def find(self, key: Any) -> Any:
        self.parent.setdefault(key, key)
        while self.parent[key] != key:
            self.parent[key] = self.parent[self.parent[key]]
            key = self.parent[key]
        return key

    def union(self, a: Any, b: Any) -> None:
        ra, rb = self.find(a), self.find(b)
        if ra != rb:
            self.parent[rb] = ra


def _round_point(x: float, y: float) -> Tuple[float, float]:
    """Coordinates are compared after rounding: 50.8 and 50.800001 are one node."""
    return (round(float(x), 3), round(float(y), 3))


def _on_segment(point: Tuple[float, float], a: Tuple[float, float],
                b: Tuple[float, float], tol: float = 0.01) -> bool:
    """Does `point` lie on segment a-b? KiCad connects a pin anywhere along a wire."""
    (px, py), (ax, ay), (bx, by) = point, a, b
    cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax)
    if abs(cross) > tol:
        return False
    dot = (px - ax) * (bx - ax) + (py - ay) * (by - ay)
    length_sq = (bx - ax) ** 2 + (by - ay) ** 2
    return -tol <= dot <= length_sq + tol


def _lib_pins(root: Sequence[Any]) -> Dict[str, Dict[str, Tuple[float, float, int]]]:
    """
    Pin geometry for every symbol the schematic embeds.

    Read from the file rather than from the bundled table, so a schematic drawn
    with symbols this engine has never seen still imports.
    """
    out: Dict[str, Dict[str, Tuple[float, float, int]]] = {}
    lib = sexp_first(root, "lib_symbols")
    if lib is None:
        return out
    for symbol in sexp_find(lib, "symbol"):
        lib_id = symbol[1]
        pins: Dict[str, Tuple[float, float, int]] = {}
        for unit in sexp_find(symbol, "symbol"):
            for pin in sexp_find(unit, "pin"):
                at = sexp_first(pin, "at")
                number = sexp_first(pin, "number")
                if at and number:
                    pins[str(number[1])] = (float(at[1]), float(at[2]),
                                            int(float(at[3])) if len(at) > 3 else 0)
        out[lib_id] = pins
    return out


def _props(symbol: Sequence[Any]) -> Dict[str, str]:
    return {p[1]: p[2] for p in sexp_find(symbol, "property") if len(p) > 2}


def _place_pin(local: Tuple[float, float, int], origin: Tuple[float, float],
               rotation: float, mirror: str) -> Tuple[float, float]:
    """
    Symbol-local pin -> sheet coordinates.

    Order matters and is KiCad's: mirror in symbol space, then rotate, then
    translate with the Y flip into schematic space.
    """
    px, py, _ = local
    if mirror == "y":
        px = -px
    elif mirror == "x":
        py = -py
    theta = math.radians(rotation)
    rx = px * math.cos(theta) - py * math.sin(theta)
    ry = px * math.sin(theta) + py * math.cos(theta)
    return _round_point(origin[0] + rx, origin[1] - ry)


_POWER_GROUND_VALUES = {"0", "GND", "GNDA", "GNDD", "AGND", "DGND", "VSS", "EARTH"}


def _import_geometric(path: str) -> KicadImport:
    """
    Read a schematic without KiCad: parse it, then union coincident geometry.

    A net in KiCad is not a declared object -- it is whatever happens to touch.
    So the reader builds the same equivalence: pin ends, wire ends, points along
    a wire, junctions, labels and power symbols that share a coordinate are one
    net. Naming follows: a label on the net names it, a power symbol names it,
    otherwise it gets N$<n> and stays anonymous, exactly as KiCad would.
    """
    text = open(path).read()
    document = sexp_parse(text)
    if not document or document[0][0] != "kicad_sch":
        raise ValueError(f"{path} is not a KiCad schematic")
    root = document[0]

    warnings: List[str] = []
    if sexp_find(root, "sheet"):
        warnings.append("hierarchical sheets are not descended into; "
                        "only this sheet's circuit was read")
    if sexp_find(root, "bus") or sexp_find(root, "bus_entry"):
        warnings.append("buses are not expanded; nets carried on a bus are missing")

    union = _Union()
    wires: List[Tuple[Tuple[float, float], Tuple[float, float]]] = []
    for wire in sexp_find(root, "wire"):
        pts = sexp_first(wire, "pts")
        coords = [_round_point(p[1], p[2]) for p in sexp_find(pts or [], "xy")]
        for start, end in zip(coords, coords[1:]):
            wires.append((start, end))
            union.union(start, end)

    named: Dict[Tuple[float, float], str] = {}
    for head in ("label", "global_label", "hierarchical_label"):
        for item in sexp_find(root, head):
            at = sexp_first(item, "at")
            if at:
                named[_round_point(at[1], at[2])] = item[1]

    pins_by_lib = _lib_pins(root)
    symbols: List[Tuple[Dict[str, str], str, Dict[str, Tuple[float, float]]]] = []

    for symbol in sexp_find(root, "symbol"):
        lib_id_node = sexp_first(symbol, "lib_id")
        at = sexp_first(symbol, "at")
        if lib_id_node is None or at is None:
            continue
        lib_id = lib_id_node[1]
        origin = (float(at[1]), float(at[2]))
        rotation = float(at[3]) if len(at) > 3 else 0.0
        mirror_node = sexp_first(symbol, "mirror")
        mirror = mirror_node[1] if mirror_node else ""
        properties = _props(symbol)

        pins = pins_by_lib.get(lib_id)
        if pins is None:
            warnings.append(f"{properties.get('Reference', lib_id)}: "
                            f"symbol {lib_id} is not in this file's lib_symbols")
            continue

        placed = {number: _place_pin(local, origin, rotation, mirror)
                  for number, local in pins.items()}
        for point in placed.values():
            union.find(point)
        symbols.append((properties, lib_id, placed))

        # A power symbol both joins and names its net.
        reference = properties.get("Reference", "")
        if reference.startswith("#") and placed:
            value = properties.get("Value", "")
            point = next(iter(placed.values()))
            named.setdefault(point, "0" if value.upper() in _POWER_GROUND_VALUES else value)

    # Anything sitting on a wire joins that wire, not only at its endpoints.
    interesting = set(union.parent) | set(named)
    for point in list(interesting):
        for start, end in wires:
            if _on_segment(point, start, end):
                union.union(point, start)

    # Name every equivalence class.
    net_name: Dict[Any, str] = {}
    for point, label in named.items():
        net_name.setdefault(union.find(point), label)
    anonymous = 0
    for point in list(union.parent):
        root_key = union.find(point)
        if root_key not in net_name:
            anonymous += 1
            net_name[root_key] = f"N${anonymous:03d}"

    deck = Deck(title=_title_of(root) or os.path.basename(path), source_file=path)
    for properties, lib_id, placed in symbols:
        if properties.get("Reference", "").startswith("#"):
            continue                                     # power symbol, not an element
        card = _card_from_symbol(properties, lib_id, placed, net_name, union, warnings)
        if card is not None:
            deck.cards.append(card)

    # Text items beginning with a dot are SPICE directives -- that is the same
    # rule KiCad's own simulator uses, so a deck exported by this module comes
    # back with its models and analysis intact.
    for item in sexp_find(root, "text"):
        for line in str(item[1]).splitlines():
            line = line.strip()
            if not line.startswith("."):
                continue
            if line.lower().startswith(".model"):
                deck.models.append(line)
            elif line.lower().startswith(".control"):
                pass
            elif line.lower().startswith(".endc"):
                pass
            else:
                deck.directives.append(line)
        deck.control += _control_lines(str(item[1]))

    return KicadImport(deck, "geometric", warnings)


def _title_of(root: Sequence[Any]) -> str:
    block = sexp_first(root, "title_block")
    title = sexp_first(block or [], "title")
    return title[1] if title and len(title) > 1 else ""


def _control_lines(text: str) -> List[str]:
    inside, out = False, []
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.lower().startswith(".control"):
            inside = True
            continue
        if stripped.lower().startswith(".endc"):
            inside = False
            continue
        if inside and stripped:
            out.append(stripped)
    return out


def _card_from_symbol(properties: Dict[str, str], lib_id: str,
                      placed: Dict[str, Tuple[float, float]],
                      net_name: Dict[Any, str], union: _Union,
                      warnings: List[str]) -> Optional[Card]:
    """
    One placed symbol -> one SPICE card.

    Nodes come from the geometry, never from the stored `APK.Card` string: if
    someone moved a wire in KiCad, the geometry is right and the stored card is
    stale. The stored card is used only for the value when there is nothing
    else to go on.
    """
    reference = properties.get("Reference", "")
    if not reference:
        return None

    device = properties.get("Sim.Device", "").upper()
    letter = device[0] if device and device != "SPICE" else reference[0].upper()
    if device == "SPICE":
        letter = reference[0].upper()

    order = _pin_order(properties, placed)
    nodes = tuple(net_name.get(union.find(placed[number]), "?") for number in order)

    value = _value_from_properties(properties, lib_id)
    if not value:
        stored = properties.get("APK.Card", "")
        if stored:
            parts = stored.split(";")[0].split()
            value = " ".join(parts[1 + len(nodes):])
        if not value:
            warnings.append(f"{reference}: no value or simulation model found")

    return Card(ref=reference, nodes=nodes, value=value,
                comment=properties.get("APK.Comment", ""),
                letter_override=letter)


def _pin_order(properties: Dict[str, str],
               placed: Dict[str, Tuple[float, float]]) -> List[str]:
    """
    The order the symbol's pins appear on the SPICE card.

    `Sim.Pins` maps symbol pin number -> model terminal ("1=+ 2=-", or
    "1=1 2=2 3=3 4=4"). When the terminals are numeric they ARE the card's node
    positions and the mapping is authoritative -- a symbol drawn with its pins
    numbered the other way round is legal and common. When they are names (+/-,
    1+/1-) the declaration order is the terminal order, which is the convention
    the stock Simulation_SPICE symbols follow.

    With no Sim.Pins at all, fall back to pin number, sorted numerically so pin
    10 does not land between 1 and 2.
    """
    spec = properties.get("Sim.Pins", "").strip()
    if spec:
        pairs = [p.split("=", 1) for p in spec.split() if "=" in p]
        pairs = [(sym, term) for sym, term in pairs if sym in placed]
        if pairs:
            if all(term.isdigit() for _, term in pairs):
                return [sym for sym, _ in sorted(pairs, key=lambda p: int(p[1]))]
            return [sym for sym, _ in pairs]
    return sorted(placed, key=lambda n: (len(n), n))


def _value_from_properties(properties: Dict[str, str], lib_id: str) -> str:
    """Rebuild a card's value from the Sim.* properties KiCad stores."""
    device = properties.get("Sim.Device", "").upper()
    params = properties.get("Sim.Params", "").strip()
    sim_type = properties.get("Sim.Type", "").upper()
    value = properties.get("Value", "").strip()

    if device == "SPICE":
        return params or value
    if device in ("V", "I"):
        if sim_type == "DC" or not params:
            return f"DC {value}"
        fields = dict(re.findall(r"(\w+)\s*=\s*([^\s]+)", params))
        if sim_type == "SIN":
            ordered = [fields.get(k) for k in ("dc", "ampl", "f", "td", "theta")]
            return "SINE(" + " ".join(v for v in ordered if v) + ")"
        if sim_type == "PULSE":
            ordered = [fields.get(k) for k in ("y1", "y2", "td", "tr", "tf", "pw", "per")]
            return "PULSE(" + " ".join(v for v in ordered if v) + ")"
        if sim_type == "PWL":
            return "PWL(" + fields.get("pwl", "").strip('"') + ")"
        return params
    if device in ("Q", "M", "J"):
        # A transistor card's whole value is the model it names. KiCad stores
        # that in Sim.Model; Value carries the same string because it is what
        # the symbol shows, and either will do. Reading Sim.Model first matters
        # for a schematic edited in KiCad, where the model can be reassigned in
        # the simulation dialog without the Value field being touched.
        return (properties.get("Sim.Model", "").strip() or value)
    if lib_id.startswith("Device:"):
        return value
    return params or value


def read_kicad_sch(path: str, **kwargs) -> Deck:
    """Convenience: the Deck only, warnings discarded. Use kicad_sch_to_deck to see them."""
    return kicad_sch_to_deck(path, **kwargs).deck


if __name__ == "__main__":  # pragma: no cover
    import sys
    for arg in sys.argv[1:]:
        if arg.endswith(".kicad_sch"):
            result = kicad_sch_to_deck(arg)
            print(f"{arg} [{result.route}]")
            print("  " + result.deck.summary())
            for warning in result.warnings:
                print(f"  ! {warning}")
        else:
            deck = parse_netlist(open(arg).read(), source_file=arg)
            out = arg.rsplit(".", 1)[0] + ".kicad_sch"
            export = write_kicad_sch(deck, out)
            print(f"{out}: {export.placed} symbols placed, "
                  f"{len(export.skipped)} skipped")
