#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🔀 Format converter (convert.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

One command between the three representations of the same circuit.

    ngspice deck   .cir .net .sp .spice .ckt
    KiCad sheet    .kicad_sch
    CAD drawing    .dxf

    python3 convert.py matrix.kicad_sch matrix.cir      # spice the KiCad
    python3 convert.py matrix.cir       matrix.kicad_sch
    python3 convert.py matrix.cir       matrix.dxf
    python3 convert.py matrix.dxf       matrix.cir
    python3 convert.py matrix.cir       --info

Every pair goes through `Deck`, so there are six conversions and one graph.

What survives, and what does not
--------------------------------
Deck <-> DXF is exact: the drawing carries the deck on its `APK_SPICE` layer.

Deck -> KiCad -> Deck is exact for R, C, L, D, V, I, S and T, verified by
`test_io_roundtrip.py` against a real kicad-cli and a real ngspice. Element
letters with no honest two-terminal symbol are listed as skipped rather than
drawn as something they are not.

DXF -> anything requires a DXF this toolchain wrote. Geometry alone does not
describe a circuit and this tool will not guess at one.
"""

from __future__ import annotations

import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from spice_io import Deck, deck_to_plant, parse_netlist, read_netlist    # noqa: E402

SPICE_EXT = {".cir", ".net", ".sp", ".spice", ".ckt"}


def _format_of(path: str) -> str:
    ext = os.path.splitext(path)[1].lower()
    if ext in SPICE_EXT:
        return "spice"
    if ext == ".kicad_sch":
        return "kicad"
    if ext == ".dxf":
        return "dxf"
    raise SystemExit(f"unknown format for {path!r} "
                     f"(expected one of: {', '.join(sorted(SPICE_EXT))}, "
                     ".kicad_sch, .dxf)")


def load(path: str, use_cli: bool = True) -> Deck:
    kind = _format_of(path)
    if kind == "spice":
        return read_netlist(path)
    if kind == "kicad":
        from kicad_io import kicad_sch_to_deck                           # noqa: PLC0415
        result = kicad_sch_to_deck(path, prefer_cli=use_cli)
        for warning in result.warnings:
            print(f"  ! {warning}", file=sys.stderr)
        print(f"  read via {result.route}", file=sys.stderr)
        return result.deck
    from dxf_io import read_dxf                                          # noqa: PLC0415
    return read_dxf(path)


def save(deck: Deck, path: str, flatten: bool = True) -> None:
    kind = _format_of(path)
    if kind == "spice":
        from spice_io import write_netlist                               # noqa: PLC0415
        write_netlist(deck.flatten() if flatten and deck.subckts else deck, path)
        return
    if kind == "kicad":
        from kicad_io import write_kicad_sch                             # noqa: PLC0415
        result = write_kicad_sch(deck, path, flatten=flatten)
        print(f"  {result.placed} symbols placed", file=sys.stderr)
        for ref, why in result.skipped:
            print(f"  ! skipped {ref}: {why}", file=sys.stderr)
        for warning in result.warnings:
            print(f"  ! {warning}", file=sys.stderr)
        return
    from dxf_io import write_dxf                                         # noqa: PLC0415
    controls = {c.nodes[0]: _volts(c.value) for c in deck.sources()
                if c.nodes and c.nodes[0] in deck.control_nodes()}
    write_dxf(deck, path, open_switch_controls=controls, flatten=flatten)


def _volts(value: str) -> float:
    from spice_io import _control_volts                                  # noqa: PLC0415
    return _control_volts(value)


def describe(deck: Deck) -> None:
    print(deck.summary())
    if deck.subckts:
        print("  subcircuits:")
        for name, sub in deck.subckts.items():
            print(f"    {name:<24} {len(sub.ports):>5} ports, {len(sub.cards):>6} cards")
        flat = deck.flatten()
        print(f"  flattened: {flat.summary()}")
        deck = flat
    if deck.models:
        print("  models: " + "; ".join(deck.models))
    if deck.directives:
        print("  analyses: " + "; ".join(deck.directives))
    result = deck_to_plant(deck)
    print(f"  signal paths ({'from structure comments' if result.exact else 'traced'}):")
    for path in result.plant.paths:
        chain = " -> ".join([path.source.node]
                            + [b.output_node for b in path.blocks])
        print(f"    {path.name}: {chain}")
        print(f"      via {len(path.blocks)} block(s), "
              f"terminated in {path.sink.z_in:g} ohm")
    for note in result.notes:
        print(f"    note: {note}")


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="Convert between ngspice decks, KiCad schematics and DXF drawings.")
    parser.add_argument("input")
    parser.add_argument("output", nargs="?",
                        help="output file; omit with --info")
    parser.add_argument("--info", action="store_true",
                        help="describe the input instead of converting it")
    parser.add_argument("--no-flatten", action="store_true",
                        help="keep .subckt calls as calls instead of expanding them")
    parser.add_argument("--no-kicad-cli", action="store_true",
                        help="read KiCad files with the built-in geometric reader only")
    args = parser.parse_args(argv)

    deck = load(args.input, use_cli=not args.no_kicad_cli)
    if args.info or not args.output:
        describe(deck)
        return 0
    save(deck, args.output, flatten=not args.no_flatten)
    print(f"{args.input} -> {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
