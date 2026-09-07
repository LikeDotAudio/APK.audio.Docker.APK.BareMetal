#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🔁 SPICE netlist reader/writer (spice_io.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

`signal_path.py` emits netlists. It cannot read one back. That makes every
arrow in the workflow point one way: you can build a Plant and get a deck, a
drawing and a simulation, but a deck that arrived from somewhere else -- KiCad,
a vendor, a colleague, last year's job -- cannot enter the system at all.

This module is the missing direction. It parses an ngspice deck into a `Deck`:
a flat, faithful, card-level model of the circuit that round-trips byte-for-byte
through `to_spice()`, and exposes the netlist as a graph so the DXF and KiCad
exporters have something to draw.

Two levels, deliberately:

    Deck    every card, every node, no interpretation. Works on ANY netlist.
    Plant   the signal-path view: Source -> Blocks -> Sink. Only reconstructible
            when the deck carries the structure, which ours do (see below).

`deck_to_plant()` prefers the `* -- kind: name [in -> out]` structure comments
that `Plant.to_netlist()` already writes, so our own decks round-trip exactly.
For a foreign deck it falls back to tracing the series chain from each source,
which recovers the topology but not the intent: every recovered block is
`kind="generic"`. That distinction is reported, not hidden -- see
`PlantImport.exact`.

Parsing notes that cost real debugging time:

  * Line 1 of a SPICE deck is ALWAYS the title, never a card. A parser that
    treats it as a card silently eats a component; an emitter that forgets it
    silently loses one.
  * `+` at column 0 continues the previous line. Continuations are joined
    before dispatch, so a wrapped card parses as one card.
  * `*` is a comment only at the start of a line. `;` is the inline form.
    Both are preserved so a re-emitted deck still reads like the original.
  * How many leading tokens are nodes depends on the element letter, and there
    is no way to guess it from the card alone. `NODE_COUNT` is that table.
    `X` subcircuit calls are the exception: every token but the last is a node.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Dict, Iterable, List, Optional, Sequence, Set, Tuple


# =============================================================================
# 1. THE ELEMENT TABLE
# =============================================================================
# Leading letter -> how many tokens after the refdes are nodes. This is the one
# piece of SPICE you cannot infer from the text; everything else in the parser
# follows from it.

NODE_COUNT: Dict[str, int] = {
    "R": 2,   # resistor
    "C": 2,   # capacitor
    "L": 2,   # inductor
    "V": 2,   # independent voltage source
    "I": 2,   # independent current source
    "D": 2,   # diode          (value is a model name)
    "S": 4,   # voltage-controlled switch:  n+ n- nc+ nc- MODEL
    "W": 2,   # current-controlled switch:  n+ n- VNAM MODEL
    "E": 4,   # VCVS
    "G": 4,   # VCCS
    "F": 2,   # CCCS           (value is VNAM gain)
    "H": 2,   # CCVS
    "T": 4,   # lossless transmission line: p1+ p1- p2+ p2-
    "O": 4,   # lossy  transmission line   (value is a model name)
    "U": 3,   # uniform distributed RC
    "Q": 3,   # BJT            (4th token may be substrate; handled below)
    "J": 3,   # JFET
    "M": 4,   # MOSFET
    "Z": 3,   # MESFET
    "B": 2,   # behavioural source
    "A": 0,   # XSPICE code model -- freeform, not decomposed
    "K": 0,   # mutual inductance -- names inductors, not nodes
}

# Element letters whose two ports are (nodes[0], nodes[1]) and which therefore
# sit in series or in shunt on a signal path. Everything the graph walker
# follows is one of these.
TWO_TERMINAL = frozenset("RCLVIDBFH")

DIRECTIVES_KEEP_VERBATIM = (".model", ".subckt", ".ends", ".include", ".lib",
                            ".param", ".func", ".global", ".ic", ".nodeset",
                            ".options", ".option", ".temp", ".save")

GROUND_ALIASES = frozenset({"0", "gnd", "GND", "gnd!", "AGND", "agnd", "vss", "VSS"})


def is_ground(node: str) -> bool:
    return node in GROUND_ALIASES


# =============================================================================
# 2. CARDS
# =============================================================================

@dataclass
class Card:
    """
    One element card, split into the three things every consumer needs: what it
    is called, what it touches, and what it is worth.

    `raw` is the joined source line with its comment stripped. It exists so a
    card this parser does not fully understand -- an XSPICE `A` line, a
    behavioural `B` expression -- still survives a round trip untouched.
    """

    ref: str
    nodes: Tuple[str, ...]
    value: str
    comment: str = ""
    raw: str = ""
    line_no: int = 0
    # Set only by Deck.flatten(). A flattened refdes is hierarchical
    # ("X_STAGE_1.X_SW11.S1"), so its first character is the instance's letter,
    # not the element's. Every consumer dispatches on `letter`, so losing it
    # turns a switch into a subcircuit call and the graph walk stops dead.
    letter_override: str = ""

    @property
    def letter(self) -> str:
        return (self.letter_override or self.ref[0]).upper()

    def emit_ref(self) -> str:
        """
        A refdes ngspice will accept. Hierarchical names carry dots, which are
        the subcircuit separator; flattened cards are renamed on the way out so
        the deck still runs. An unflattened card is returned untouched, which is
        what keeps a parse/emit round trip byte-exact.
        """
        if "." not in self.ref:
            return self.ref
        flat = self.ref.replace(".", "_")
        return flat if flat[0].upper() == self.letter else f"{self.letter}_{flat}"

    @property
    def kind(self) -> str:
        """A human word for the element letter, for labels and drawings."""
        return {
            "R": "resistor", "C": "capacitor", "L": "inductor",
            "V": "vsource", "I": "isource", "D": "diode",
            "S": "switch", "W": "iswitch", "E": "vcvs", "G": "vccs",
            "F": "cccs", "H": "ccvs", "T": "tline", "O": "ltra",
            "Q": "bjt", "J": "jfet", "M": "mosfet", "Z": "mesfet",
            "B": "bsource", "X": "subckt", "K": "coupling", "A": "xspice",
        }.get(self.letter, "element")

    @property
    def is_two_terminal(self) -> bool:
        return self.letter in TWO_TERMINAL and len(self.nodes) >= 2

    def ports(self) -> Tuple[str, str]:
        """The signal-carrying pair. Meaningful for two-terminal + S/T only."""
        return (self.nodes[0], self.nodes[1]) if len(self.nodes) >= 2 else ("", "")

    def to_spice(self) -> str:
        nodes = " ".join(n.replace(".", "_") for n in self.nodes)
        card = f"{self.emit_ref()} {nodes} {self.value}".rstrip()
        if not self.nodes and not self.value:
            card = self.raw or self.ref
        return f"{card} ; {self.comment}" if self.comment else card


# =============================================================================
# 3. DECKS
# =============================================================================

@dataclass
class Subckt:
    """
    A `.subckt` definition and its body.

    Body cards are NOT top-level cards. Parsing them as if they were is how a
    30x30 matrix reports 10,903 components and 23,254 nodes: those cards exist
    once as a definition, and however many times the definition is called.
    Keeping them here means `Deck.nets()` describes the circuit that is actually
    solved, and `Deck.flatten()` can produce the expanded form deliberately.
    """

    name: str
    ports: Tuple[str, ...]
    cards: List[Card] = field(default_factory=list)
    models: List[str] = field(default_factory=list)
    raw_header: str = ""


@dataclass
class Deck:
    """
    A whole netlist, in the order it was written.

    Everything that is not an element card keeps its place: header comments,
    models, directives and the `.control` block are separate lists so a
    consumer can rewrite the circuit without disturbing the analysis, and vice
    versa.
    """

    title: str = "untitled deck"
    header_comments: List[str] = field(default_factory=list)
    cards: List[Card] = field(default_factory=list)
    models: List[str] = field(default_factory=list)
    directives: List[str] = field(default_factory=list)
    control: List[str] = field(default_factory=list)
    subckts: Dict[str, Subckt] = field(default_factory=dict)
    # Structure comments of the form "* -- kind: name [a -> b]", kept in order,
    # so a deck we emitted can be folded back into Paths and Blocks exactly.
    structure: List[Tuple[int, str, str, str, str]] = field(default_factory=list)
    path_marks: List[Tuple[int, str, str, str]] = field(default_factory=list)
    source_file: str = ""

    # ---- graph ---------------------------------------------------------------

    def nets(self) -> Dict[str, List[Tuple[Card, int]]]:
        """node name -> [(card, pin index)], every connection in the circuit."""
        out: Dict[str, List[Tuple[Card, int]]] = {}
        for card in self.cards:
            for i, node in enumerate(card.nodes):
                out.setdefault(node, []).append((card, i))
        return out

    def node_names(self) -> List[str]:
        seen: List[str] = []
        for card in self.cards:
            for node in card.nodes:
                if node not in seen:
                    seen.append(node)
        return seen

    def sources(self) -> List[Card]:
        return [c for c in self.cards if c.letter == "V"]

    def control_nodes(self) -> Set[str]:
        """Switch control nodes -- the ones that must be driven or the state is undefined."""
        return {c.nodes[2] for c in self.cards if c.letter == "S" and len(c.nodes) >= 3}

    def find(self, ref: str) -> Optional[Card]:
        for card in self.cards:
            if card.ref.lower() == ref.lower():
                return card
        return None

    # ---- emission ------------------------------------------------------------

    def flatten(self, separator: str = ".") -> "Deck":
        """
        Expand every `X` call into real cards, recursively.

        A subckt call is a promise, not a circuit. Nothing downstream -- graph
        walking, drawing, KiCad export -- can see inside one. Flattening spends
        size to buy visibility: internal nodes are prefixed with the instance
        name (`X1.mid`), port nodes are substituted for the caller's, and
        ground stays ground because a mangled ground is a floating circuit.

        The returned Deck has no `subckts` and no `X` cards.
        """
        flat = Deck(title=self.title, header_comments=list(self.header_comments),
                    models=list(self.models), directives=list(self.directives),
                    control=list(self.control), source_file=self.source_file)

        def expand(cards: List[Card], prefix: str, mapping: Dict[str, str],
                   depth: int) -> None:
            if depth > 16:
                raise ValueError(f"subckt recursion too deep at {prefix!r} "
                                 "-- is a subckt calling itself?")
            for card in cards:
                def rename(node: str) -> str:
                    if is_ground(node):
                        return node
                    if node in mapping:
                        return mapping[node]
                    return f"{prefix}{node}" if prefix else node

                if card.letter == "X":
                    name = card.value.strip().split()[0] if card.value.strip() else ""
                    sub = self.subckts.get(name) or self.subckts.get(name.upper()) \
                        or self.subckts.get(name.lower())
                    if sub is None:
                        flat.cards.append(Card(f"{prefix}{card.ref}",
                                               tuple(rename(n) for n in card.nodes),
                                               card.value,
                                               (card.comment + " UNRESOLVED subckt").strip(),
                                               card.raw, card.line_no,
                                               letter_override=card.letter))
                        continue
                    inner_prefix = f"{prefix}{card.ref}{separator}"
                    inner_map = {port: rename(actual) for port, actual
                                 in zip(sub.ports, card.nodes)}
                    flat.models += [m for m in sub.models if m not in flat.models]
                    expand(sub.cards, inner_prefix, inner_map, depth + 1)
                else:
                    flat.cards.append(Card(f"{prefix}{card.ref}" if prefix else card.ref,
                                           tuple(rename(n) for n in card.nodes),
                                           card.value, card.comment, card.raw,
                                           card.line_no,
                                           letter_override=card.letter))

        expand(self.cards, "", {}, 0)
        return flat

    def to_spice(self) -> str:
        """
        Re-emit a runnable deck. Card order is preserved; the analysis block is
        rebuilt at the end where ngspice expects it.
        """
        out: List[str] = [f"* {self.title.lstrip('* ')}" if not self.title.startswith("*")
                          else self.title]
        out += self.header_comments
        if self.models:
            out.append("")
            out.append("* --- models ---")
            out += self.models
        for sub in self.subckts.values():
            out.append("")
            out.append(sub.raw_header or f".subckt {sub.name} {' '.join(sub.ports)}")
            out += sub.models
            out += [c.to_spice() for c in sub.cards]
            out.append(".ends")
        out.append("")
        # Structure markers go back exactly where they were. Without this a
        # deck that came in with paths and blocks emits as a flat card list,
        # and the next deck_to_plant() falls back to tracing -- so a plant
        # survives one round trip and quietly loses its shape on the second.
        paths_at: Dict[int, List[Tuple[str, str, str]]] = {}
        for index, name, source, sink in self.path_marks:
            paths_at.setdefault(index, []).append((name, source, sink))
        blocks_at: Dict[int, List[Tuple[str, str, str, str]]] = {}
        for index, kind, name, node_a, node_b in self.structure:
            blocks_at.setdefault(index, []).append((kind, name, node_a, node_b))

        for index, card in enumerate(self.cards):
            for name, source, sink in paths_at.get(index, []):
                out.append("")
                out.append(f"* === path: {name} ({source} -> {sink}) ===")
            for kind, name, node_a, node_b in blocks_at.get(index, []):
                out.append(f"* -- {kind}: {name} [{node_a} -> {node_b}]")
            out.append(card.to_spice())
        if self.directives:
            out.append("")
            out += self.directives
        if self.control:
            out.append("")
            out.append(".control")
            out += self.control
            out.append(".endc")
        out.append("")
        out.append(".end")
        return "\n".join(out) + "\n"

    def summary(self) -> str:
        by_kind: Dict[str, int] = {}
        for card in self.cards:
            by_kind[card.kind] = by_kind.get(card.kind, 0) + 1
        parts = ", ".join(f"{n} {k}" for k, n in sorted(by_kind.items()))
        return (f"{self.title}: {len(self.cards)} cards ({parts}), "
                f"{len(self.node_names())} nodes, {len(self.models)} models")


# =============================================================================
# 4. THE PARSER
# =============================================================================

_WS = re.compile(r"\s+")


def _split_comment(line: str) -> Tuple[str, str]:
    """
    Strip an inline comment. ngspice honours ';' anywhere and '$ ' with
    surrounding space; '*' only counts at the start of a line, which is exactly
    the rule the first research prototype broke.
    """
    for marker in (";", "$"):
        idx = line.find(marker)
        if idx >= 0:
            return line[:idx].rstrip(), line[idx + 1:].strip()
    return line.rstrip(), ""


# Section headers this toolchain's own emitters write. They are re-created on
# every emission, so a parser that also keeps them as comments grows one extra
# copy per round trip -- and a drawing exported, imported and exported again
# stops diffing clean against itself. Skipped on the way in, rewritten on the
# way out.
_EMITTED_MARKERS = frozenset({
    "* --- models ---",
    "* --- capture points ---",
    "* --- routing control voltages ---",
    "* --- undriven crosspoint controls, forced open ---",
})

_STRUCT_RE = re.compile(r"^\*\s*--\s*(?P<kind>[\w]+):\s*(?P<name>\S+)\s*"
                        r"\[(?P<a>\S+)\s*->\s*(?P<b>\S+)\]")
_PATH_RE = re.compile(r"^\*\s*===\s*path:\s*(?P<name>\S+)\s*"
                      r"\((?P<src>[^-]+?)\s*->\s*(?P<dst>[^)]+?)\)")


def _node_count(ref: str, tokens: Sequence[str]) -> int:
    """
    How many of `tokens` are nodes for this refdes.

    `X` is variable-length by design (a subckt call names its ports then the
    subckt), and `Q` may or may not carry a substrate node -- resolved by
    asking whether the 4th token looks like a node or like a model name.
    """
    letter = ref[0].upper()
    if letter == "X":
        return max(len(tokens) - 1, 0)
    count = NODE_COUNT.get(letter, 2)
    if letter == "Q" and len(tokens) >= 4:
        fourth = tokens[3]
        # A model name starts with a letter and is not a bare integer node.
        if fourth.isdigit() or fourth.startswith("n") and fourth[1:].isdigit():
            count = 4
    if letter == "A":
        return 0
    return min(count, len(tokens))


def parse_netlist(text: str, source_file: str = "") -> Deck:
    """
    Parse an ngspice deck into a `Deck`.

    Unknown cards are kept whole rather than dropped: an element this table
    does not decompose still re-emits verbatim, so a deck can pass through the
    toolchain without being quietly damaged.
    """
    lines = text.splitlines()
    deck = Deck(source_file=source_file)
    if not lines:
        return deck

    # Line 1 is the title. Always. No exceptions in any SPICE dialect -- but a
    # deck whose first line is a comment rule has a title made of hyphens, so
    # fall through to the first line with letters in it.
    deck.title = lines[0].lstrip("*").strip()
    if not re.search(r"[A-Za-z0-9]", deck.title):
        for candidate in lines[1:6]:
            text = candidate.lstrip("*").strip()
            if re.search(r"[A-Za-z]", text):
                deck.title = text
                break
    deck.title = deck.title or "untitled deck"

    # Join '+' continuations first so a wrapped card is one card.
    joined: List[Tuple[int, str]] = []
    for line_no, raw in enumerate(lines[1:], start=2):
        if raw.lstrip().startswith("+") and joined:
            prev_no, prev = joined[-1]
            joined[-1] = (prev_no, prev + " " + raw.lstrip()[1:].strip())
        else:
            joined.append((line_no, raw))

    in_control = False
    current_subckt: Optional[Subckt] = None
    current_path = ""

    for line_no, raw in joined:
        stripped = raw.strip()
        if not stripped:
            continue

        low = stripped.lower()

        if in_control:
            if low.startswith(".endc"):
                in_control = False
            else:
                deck.control.append(stripped)
            continue

        if stripped.startswith("*"):
            match = _PATH_RE.match(stripped)
            if match:
                current_path = match.group("name")
                deck.path_marks.append((len(deck.cards), match.group("name"),
                                        match.group("src").strip(),
                                        match.group("dst").strip()))
                continue
            match = _STRUCT_RE.match(stripped)
            if match:
                deck.structure.append((len(deck.cards), match.group("kind"),
                                       match.group("name"), match.group("a"),
                                       match.group("b")))
                continue
            if stripped not in _EMITTED_MARKERS:
                deck.header_comments.append(stripped)
            continue

        body, comment = _split_comment(stripped)
        if not body:
            if comment:
                deck.header_comments.append(f"* {comment}")
            continue

        if body.startswith("."):
            if low.startswith(".control"):
                in_control = True
                continue
            if low.startswith(".subckt"):
                parts = _WS.split(body)
                current_subckt = Subckt(name=parts[1] if len(parts) > 1 else "?",
                                        ports=tuple(parts[2:]), raw_header=body)
                deck.subckts[current_subckt.name] = current_subckt
                continue
            if low.startswith(".ends"):
                current_subckt = None
                continue
            if low.startswith(".end") and not low.startswith(".endc"):
                continue
            if low.startswith(".model"):
                (current_subckt.models if current_subckt else deck.models).append(body)
                continue
            if current_subckt is None:
                deck.directives.append(body)
            continue

        tokens = _WS.split(body)
        ref, rest = tokens[0], tokens[1:]
        n_nodes = _node_count(ref, rest)
        card = Card(ref=ref, nodes=tuple(rest[:n_nodes]),
                    value=" ".join(rest[n_nodes:]), comment=comment,
                    raw=body, line_no=line_no)
        # Cards between .subckt and .ends belong to the definition, not the deck.
        (current_subckt.cards if current_subckt else deck.cards).append(card)

    return deck


def read_netlist(path: str) -> Deck:
    with open(path) as fh:
        return parse_netlist(fh.read(), source_file=path)


def write_netlist(deck: Deck, path: str) -> str:
    with open(path, "w") as fh:
        fh.write(deck.to_spice())
    return path


# =============================================================================
# 5. PLANT <-> DECK
# =============================================================================

@dataclass
class PlantImport:
    """
    The result of folding a flat deck back into signal paths.

    `exact` says which of the two routes was taken. True means the deck carried
    our own structure comments and the Blocks came back with their real kinds
    and names. False means the topology was traced from the graph and the
    blocks are generic -- correct wiring, no intent. A caller that treats those
    two as the same thing will eventually claim a foreign netlist contains a
    crosspoint it never declared.
    """

    plant: "object"
    exact: bool
    notes: List[str] = field(default_factory=list)


def plant_to_deck(plant, csv_out: str = "sim.csv") -> Deck:
    """A Plant, through its own emitter, back in as a Deck. The identity route."""
    return parse_netlist(plant.to_netlist(csv_out=csv_out))


def deck_to_plant(deck: Deck) -> PlantImport:
    """
    Rebuild a `Plant` from a deck.

    Route 1 -- the deck has `* === path:` / `* -- kind:` markers (anything this
    toolchain wrote). Blocks are restored with their original kind and name.

    Route 2 -- no markers. Each V source is walked forward through series
    two-terminal elements to the first terminated node; the elements found on
    the way become one generic Block each. Shunt elements to ground are read as
    the sink's termination.
    """
    from signal_path import (Block, Meta, Path, Plant, Sink, Source)

    plant = Plant(title=deck.title)
    notes: List[str] = []

    # Recover meta and capture points from the header comments we wrote.
    # Longest label first: "DUT SERIAL   MTX-30-0007" also starts with "DUT ",
    # and matching the short one first sets dut="SERIAL MTX-30-0007".
    meta_fields = sorted(((f.replace("_", " ").upper(), f) for f in Meta().__dict__),
                         key=lambda pair: -len(pair[0]))
    for line in deck.header_comments:
        text = line.lstrip("* ").rstrip()
        for label, attr in meta_fields:
            if text.upper().startswith(label + " "):
                setattr(plant.meta, attr, text[len(label):].strip())
                break
        cp = re.match(r"^(CP-\S+)\s+v\((\S+)\)\s*(.*)$", text)
        if cp:
            plant.capture_points.append(
                __import__("signal_path").CapturePoint(cp.group(1), cp.group(2),
                                                       cp.group(3).strip()))

    plant.models = list(deck.models) or plant.models
    for directive in deck.directives:
        parts = _WS.split(directive)
        if parts[0].lower() == ".tran" and len(parts) >= 3:
            plant.tstep, plant.tstop = parts[1], parts[2]
            if len(parts) >= 5:
                plant.tmax = parts[4]

    exact = bool(deck.path_marks)
    if exact:
        _rebuild_marked(deck, plant)
        notes.append(f"restored {len(plant.paths)} path(s) from structure comments")
    else:
        traced = _trace_paths(deck, plant)
        notes.append(f"traced {traced} path(s) from the graph; "
                     "blocks are generic (no structure comments in the deck)")

    # Control voltages: a V source onto a switch control node.
    controls = deck.control_nodes()
    for card in deck.sources():
        if card.nodes and card.nodes[0] in controls:
            plant.set_control(card.nodes[0], _control_volts(card.value))

    for cp in plant.capture_points:
        plant.probe(cp.node)
    return PlantImport(plant=plant, exact=exact, notes=notes)


def _rebuild_marked(deck: Deck, plant) -> None:
    """Fold cards into Blocks/Paths using the emitter's own structure comments."""
    from signal_path import Block, Element, Path, Sink, Source

    marks = sorted(deck.path_marks, key=lambda m: m[0])
    structure = sorted(deck.structure, key=lambda s: s[0])
    # Control rails are emitted after the last path but land inside its card
    # slice. Without this the final block adopts every V_CTRL in the deck.
    control_nodes = deck.control_nodes()

    def is_control_rail(card) -> bool:
        return card.letter == "V" and bool(card.nodes) and card.nodes[0] in control_nodes

    for i, (index, name, src_name, dst_name) in enumerate(marks):
        end = marks[i + 1][0] if i + 1 < len(marks) else len(deck.cards)
        slice_cards = deck.cards[index:end]
        blocks_here = [s for s in structure if index <= s[0] < end]

        # Source and Sink emit elements under predictable refs -- V_<name>,
        # R_<name>z, R_<name>L, C_<name>L. Matching those by name beats
        # searching for "a shunt element on the end node": a DUT with a shunt
        # capacitor of its own sits on exactly that node, and the search finds
        # the filter cap, hands its value to the sink as c_in, and leaves the
        # filter one element short.
        def by_ref(ref: str):
            return next((c for c in slice_cards if c.ref.lower() == ref.lower()), None)

        source_card = by_ref(f"V_{src_name}") or next(
            (c for c in slice_cards if c.letter == "V"), None)
        z_out, source_node, waveform = 50.0, "", "SINE(0 1 1k)"
        if source_card is not None:
            waveform = source_card.value
            drive = source_card.nodes[0]
            z_card = by_ref(f"R_{src_name}z") or next(
                (c for c in slice_cards if c.letter == "R" and drive in c.nodes[:2]
                 and c is not source_card), None)
            if z_card is not None:
                source_node = z_card.nodes[1] if z_card.nodes[0] == drive else z_card.nodes[0]
                z_out = _to_float(z_card.value, 50.0)
        source = Source(src_name, source_node or f"{name}_in", waveform, z_out)

        sink_node = blocks_here[-1][4] if blocks_here else source.node
        load = by_ref(f"R_{dst_name}L") or next(
            (c for c in slice_cards if c.letter == "R" and sink_node in c.nodes[:2]
             and any(is_ground(n) for n in c.nodes[:2])), None)
        cap = by_ref(f"C_{dst_name}L")
        sink = Sink(dst_name, sink_node,
                    _to_float(load.value, 75.0) if load else 1e12,
                    _to_float(cap.value, 10e-12) if cap else 0.0)

        blocks: List[Block] = []
        z_card_ref = (z_card.ref if source_card is not None and z_card else "")
        for j, (card_index, kind, block_name, node_a, node_b) in enumerate(blocks_here):
            stop = blocks_here[j + 1][0] if j + 1 < len(blocks_here) else end
            owned = [c for c in deck.cards[card_index:stop]
                     if c is not source_card and c is not load and c is not cap
                     and c.ref != z_card_ref and not is_control_rail(c)]
            block = Block(name=block_name, input_node=node_a, output_node=node_b,
                          kind=kind, elements=[Element(c.ref, c.nodes, c.value, c.comment)
                                               for c in owned])
            blocks.append(block)

        path = Path(name, source, sink, blocks)
        plant.paths.append(path)          # already wired; do NOT re-wire


# An element letter is not intent, but it is not nothing either: an S card IS a
# switch and a T card IS a transmission line. Traced blocks get the kind the
# card itself proves, and nothing more.
_KIND_FOR_LETTER = {"S": "crosspoint", "T": "cable", "O": "cable",
                    "R": "pad", "C": "filter", "L": "filter"}


def _terminated(node: str, nets: Dict[str, List[Tuple[Card, int]]]) -> bool:
    """Does this node carry a resistor to ground? Then something loads it."""
    return any(c.letter == "R" and any(is_ground(n) for n in c.nodes[:2])
               for c, _ in nets.get(node, []))


def _control_volts(value: str) -> float:
    """'DC 5V' / '5' / 'dc 0v' -> volts. Anything unreadable reads as open."""
    text = re.sub(r"(?i)\bdc\b", " ", value).strip()
    return _to_float(text, 0.0)


def _switch_is_closed(card: Card, controls: Dict[str, float],
                      threshold: float = 2.5) -> bool:
    return len(card.nodes) >= 3 and controls.get(card.nodes[2], 0.0) > threshold


def _trace_paths(deck: Deck, plant) -> int:
    """
    Foreign-deck fallback: walk each source forward to a terminated node.

    Series-following rule: from the node you are on, take the one other
    two-terminal-or-switch element that is not the one you arrived by and does
    not go to ground. Ambiguity ends the walk -- guessing which leg is "the"
    path is how an importer starts lying.

    But a matrix input fans out to every crosspoint on its row by construction,
    so the raw rule finds nothing in the one case this engine exists for. The
    resolution is not to guess: it is to read the control rails. An open
    crosspoint is not a leg of any path, and the deck already says which ones
    are open. Prune those first and the fan-out collapses to the route that is
    actually patched -- which is the whole point of asking.
    """
    from signal_path import Block, Element, Path, Sink, Source

    nets = deck.nets()
    controls = {c.nodes[0]: _control_volts(c.value) for c in deck.sources()
                if c.nodes and c.nodes[0] in deck.control_nodes()}
    made = 0

    for source_card in deck.sources():
        if source_card.nodes and source_card.nodes[0] in deck.control_nodes():
            continue                                   # a control rail, not a signal
        node = source_card.nodes[0]
        arrived_by = source_card
        chain: List[Card] = []
        seen: Set[str] = {node}

        while True:
            options = [(c, i) for c, i in nets.get(node, [])
                       if c is not arrived_by and c.letter not in "VI"
                       and (c.is_two_terminal or c.letter in "ST")]
            forward = [(c, i) for c, i in options
                       if not any(is_ground(n) for n in c.nodes[:2]) or c.letter in "ST"]
            # An open crosspoint is never a leg of a path -- not when it is the
            # only option either. Filtering only on fan-out walks the route out
            # the far side of its own destination through a switch the deck
            # plainly says is off.
            forward = [(c, i) for c, i in forward
                       if i < 2 and (c.letter != "S" or _switch_is_closed(c, controls))]
            if len(forward) != 1:
                break
            card, pin = forward[0]
            far = card.nodes[1 - pin] if card.letter != "T" else card.nodes[2]
            if far in seen:
                break
            if _terminated(far, nets) and chain:
                # A node with a load to ground is a destination, not a waypoint.
                chain.append(card)
                node = far
                break
            chain.append(card)
            seen.add(far)
            arrived_by, node = card, far

        if not chain:
            continue

        load = next((c for c, _ in nets.get(node, [])
                     if c.letter == "R" and any(is_ground(n) for n in c.nodes[:2])), None)
        source = Source(source_card.ref.lstrip("Vv") or source_card.ref,
                        source_card.nodes[0], source_card.value, 0.0)
        sink = Sink(node, node, _to_float(load.value, 1e12) if load else 1e12, 0.0)
        blocks = [Block(name=c.ref, input_node=c.nodes[0],
                        output_node=c.nodes[1] if c.letter != "T" else c.nodes[2],
                        kind=_KIND_FOR_LETTER.get(c.letter, "generic"),
                        active=(c.letter != "S" or _switch_is_closed(c, controls)),
                        elements=[Element(c.ref, c.nodes, c.value, c.comment)])
                  for c in chain]
        plant.paths.append(Path(f"{source_card.ref}_path", source, sink, blocks))
        made += 1

    return made


_SUFFIX = {"t": 1e12, "g": 1e9, "meg": 1e6, "k": 1e3, "": 1.0,
           "m": 1e-3, "u": 1e-6, "n": 1e-9, "p": 1e-12, "f": 1e-15, "mil": 25.4e-6}


def _to_float(value: str, default: float = 0.0) -> float:
    """
    SPICE engineering notation -> float.

    'meg' must be tested before 'm', or 1Meg parses as 1 milli -- a factor of a
    billion, and one that produces a plausible-looking simulation rather than an
    error.
    """
    token = _WS.split(value.strip())[0] if value.strip() else ""
    match = re.match(r"^([+-]?[\d.]+(?:[eE][+-]?\d+)?)\s*([a-zA-Z]*)$", token)
    if not match:
        return default
    number, suffix = float(match.group(1)), match.group(2).lower()
    for key in ("meg", "mil", "t", "g", "k", "m", "u", "n", "p", "f", ""):
        if suffix.startswith(key):
            return number * _SUFFIX[key]
    return number


if __name__ == "__main__":  # pragma: no cover
    import sys
    for arg in sys.argv[1:]:
        d = read_netlist(arg)
        print(d.summary())
        result = deck_to_plant(d)
        print(f"  exact={result.exact}; " + "; ".join(result.notes))
