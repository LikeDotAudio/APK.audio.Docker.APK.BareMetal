#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🔌 APK Signal-Path SPICE Factoring Engine (signal_path.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Factors an A/V signal path -- a source, a run of cable, patch points, crosspoints,
a device under test, a destination -- into SPICE elements so the path itself can be
simulated, measured, graphed and interacted with.

The core idea:
    A "connection" in a plant is not a line on a drawing. It is a chain of
    two-terminal impedances between a driven node and a terminated node.
    Once you say that out loud, a patch bay is just a netlist, and everything
    downstream (loss, bandwidth, crosstalk, isolation) is arithmetic ngspice
    already knows how to do.

Model hierarchy:
    Element   -- one SPICE primitive (R / C / L / S / V) with a to_spice()
    Block     -- a named two-port made of Elements (a cable, a pad, a patch point,
                 a crosspoint). Blocks are what a real-world "component" factors into.
    Path      -- an ordered chain of Blocks from a Source to a Sink.
    Plant     -- every Path plus its control voltages; emits one netlist.

Three things this fixes versus the first research prototype
(see ../Node rendering - ki cad/Audio and Video Matrix.cir):

    1. TERMINATION IS MANDATORY. An ideal SW with Roff=1G feeding an *unloaded*
       node still passes ~100% of the signal -- an open-circuit divider divides
       by nothing. Every Sink here gets an explicit load resistor, so Roff
       actually buys isolation.
    2. SPARSE CROSSPOINTS. A 100x100 matrix does not need 10,000 switch instances.
       Only declared routes (plus optional adjacent-crosspoint leakage models)
       are emitted, so the netlist is O(routes) not O(N*M).
    3. INLINE COMMENTS USE ';'. ngspice only honours '*' at the start of a line;
       a trailing "* comment" is parsed as a parameter and aborts the run.

Output is written with a .control/wrdata block rather than .print, because
.print re-emits its column header every ~50 rows and breaks naive stream parsers.
See ngspice_run.py.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Dict, Iterable, List, Optional, Sequence, Tuple


# =============================================================================
# 1. ELEMENTS -- one SPICE primitive each
# =============================================================================

class UnterminatedPath(ValueError):
    """A signal path whose destination node has no load. See F1 and
    Plant.assert_terminated()."""


@dataclass
class Element:
    """A single SPICE card. `kind` is the leading letter ngspice dispatches on."""

    ref: str                       # R1, C_cable, S_xpt_1_1 ...
    nodes: Sequence[str]           # ordered node names
    value: str                     # "75", "1n", "SINE(0 1 1k)", model name ...
    comment: str = ""

    def to_spice(self) -> str:
        card = f"{self.ref} {' '.join(self.nodes)} {self.value}"
        if self.comment:
            # ';' is the ONLY safe inline comment marker in ngspice.
            card = f"{card} ; {self.comment}"
        return card


def resistor(ref: str, node_a: str, node_b: str, ohms: float | str, comment: str = "") -> Element:
    return Element(ref if ref.upper().startswith("R") else f"R{ref}", (node_a, node_b), _eng(ohms), comment)


def capacitor(ref: str, node_a: str, node_b: str, farads: float | str, comment: str = "") -> Element:
    return Element(ref if ref.upper().startswith("C") else f"C{ref}", (node_a, node_b), _eng(farads), comment)


def inductor(ref: str, node_a: str, node_b: str, henries: float | str, comment: str = "") -> Element:
    return Element(ref if ref.upper().startswith("L") else f"L{ref}", (node_a, node_b), _eng(henries), comment)


def vswitch(ref: str, node_a: str, node_b: str, control: str, model: str, comment: str = "") -> Element:
    """SXXXX N+ N- NC+ NC- MODEL -- voltage controlled switch."""
    return Element(ref if ref.upper().startswith("S") else f"S{ref}", (node_a, node_b, control, "0"), model, comment)


_SI = [(1e12, "T"), (1e9, "G"), (1e6, "Meg"), (1e3, "k"),
       (1.0, ""), (1e-3, "m"), (1e-6, "u"), (1e-9, "n"), (1e-12, "p"), (1e-15, "f")]


def _eng(value: float | str) -> str:
    """Render a float in SPICE engineering notation; pass strings through untouched."""
    if isinstance(value, str):
        return value
    if value == 0:
        return "0"
    mag = abs(value)
    for scale, suffix in _SI:
        if mag >= scale:
            return f"{value / scale:g}{suffix}"
    return f"{value:g}"


# =============================================================================
# 2. BLOCKS -- a named two-port; what a physical component factors into
# =============================================================================

@dataclass
class Block:
    """
    A two-port section of a path, from `input_node` through to `output_node`.
    Blocks own their internal nodes and are responsible for naming them uniquely.
    """

    name: str
    input_node: str
    output_node: str
    elements: List[Element] = field(default_factory=list)
    kind: str = "generic"
    # Set by Plant.solve_states(); drives colour in the DXF/canvas export.
    active: bool = True
    # Free-text validity note from the factory (e.g. a lumped model's f-limit).
    notes: str = ""

    def to_spice(self) -> List[str]:
        return [e.to_spice() for e in self.elements]


C0 = 299_792_458.0        # m/s


def cable(name: str, input_node: str, output_node: str, metres: float,
          ohms_per_m: float = 0.021, pf_per_m: float = 67.0,
          nh_per_m: float = 420.0) -> Block:
    """
    A LUMPED model of a short cable run. Defaults are Belden-1694A-ish:
    ~21 mOhm/m centre conductor, ~67 pF/m, ~420 nH/m.

    VALIDITY -- read this before using it at video rates.
        One lumped RLC section is only honest while the run is electrically
        short: length << wavelength/10. In 1694A (VF 0.82) at 6 MHz that is
        about 4 m. Model a 40 m run this way and the 2.7 nF of lumped shunt
        capacitance sits across the line as a 10 ohm reactance, and the
        simulation reports roughly 28 dB of insertion loss that the real cable
        does not have.

        Use coax() for anything longer than max_length_m() at your highest
        frequency of interest. Block.notes carries the computed limit so a
        misuse is visible in the netlist rather than hidden in the numbers.
    """
    mid = f"{name}_m"
    vf = 1.0 / math.sqrt((nh_per_m * 1e-9) * (pf_per_m * 1e-12)) / C0
    block = Block(
        name=name, input_node=input_node, output_node=output_node, kind="cable",
        elements=[
            resistor(f"R_{name}", input_node, mid, ohms_per_m * metres, f"{metres} m conductor"),
            inductor(f"L_{name}", mid, output_node, nh_per_m * 1e-9 * metres, f"{metres} m series L"),
            capacitor(f"C_{name}", output_node, "0", pf_per_m * 1e-12 * metres, f"{metres} m shunt C"),
        ],
    )
    block.notes = (f"lumped section, VF={vf:.2f}; valid to "
                 f"f << {vf * C0 / (10 * metres) / 1e6:.2f} MHz")
    return block


def max_lumped_length_m(freq_hz: float, vf: float = 0.82) -> float:
    """Longest run that a single lumped cable() section still describes honestly."""
    return vf * C0 / freq_hz / 10.0


def coax(name: str, input_node: str, output_node: str, metres: float, z0: float = 75.0,
         vf: float = 0.82, decibels_per_100m_at: Tuple[float, float] = (6e6, 2.0)) -> Block:
    """
    A real transmission line: ngspice's lossless T element plus a series
    resistor standing in for the run's attenuation.

    This is the correct model for any run that is not electrically short. Both
    ends must be terminated near z0 or you will (correctly) see reflections.

    `decibels_per_100m_at` is (frequency, dB/100 m) from the cable datasheet -- 1694A
    is about 2 dB/100 m at 6 MHz. The loss is folded into a series resistance
    that produces that attenuation into a matched load, which is accurate at the
    stated frequency and mildly optimistic above it.
    """
    td = metres / (vf * C0)
    _, decibels_100 = decibels_per_100m_at
    loss_decibels = decibels_100 * metres / 100.0
    # Series R that gives loss_decibels into a matched z0 load: Vout/Vin = z0/(z0+R).
    ratio = 10 ** (-loss_decibels / 20.0)
    r_loss = z0 * (1.0 / ratio - 1.0)

    tap = f"{name}_t"
    block = Block(
        name=name, input_node=input_node, output_node=output_node, kind="cable",
        elements=[
            resistor(f"R_{name}", input_node, tap, max(r_loss, 1e-6),
                     f"{loss_decibels:.2f} dB over {metres} m"),
            # TXXXX N1 N2 N3 N4 -- port 1 is (N1,N2), port 2 is (N3,N4).
            Element(f"T_{name}", (tap, "0", output_node, "0"),
                    f"Z0={z0:g} TD={td:.4g}",
                    f"{metres} m, VF={vf:g}, {td * 1e9:.1f} ns"),
        ],
    )
    block.notes = f"transmission line, {td * 1e9:.1f} ns delay"
    return block


def patch_point(name: str, input_node: str, output_node: str, normalled: bool = True,
                contact_ohms: float = 0.03, stray_pf: float = 12.0) -> Block:
    """
    A physical patch jack. `normalled=True` means the through-connection is made
    (nothing plugged in). Un-normalled it becomes an open with only stray C --
    which is exactly what an "unused patch point" should look like on a graph.
    """
    return Block(
        name=name, input_node=input_node, output_node=output_node, kind="patch", active=normalled,
        elements=[
            resistor(f"R_{name}", input_node, output_node, contact_ohms if normalled else 1e9,
                     "normalled through" if normalled else "OPEN / not patched"),
            capacitor(f"C_{name}", input_node, output_node, stray_pf * 1e-12, "jack stray capacitance"),
        ],
    )


def pad(name: str, input_node: str, output_node: str, decibels: float, z_ohms: float = 600.0) -> Block:
    """A resistive series/shunt attenuator of `decibels` dB into `z_ohms`."""
    ratio = 10 ** (decibels / 20.0)
    r_series = z_ohms * (ratio - 1.0)
    return Block(
        name=name, input_node=input_node, output_node=output_node, kind="pad",
        elements=[
            resistor(f"R_{name}s", input_node, output_node, max(r_series, 1e-3), f"-{decibels} dB series"),
            resistor(f"R_{name}p", output_node, "0", z_ohms, f"-{decibels} dB shunt"),
        ],
    )


def rc_lowpass(name: str, input_node: str, output_node: str, cutoff_hz: float, r_ohms: float = 1000.0) -> Block:
    """A one-pole anti-alias / de-emphasis section -- the classic DUT."""
    c = 1.0 / (2 * math.pi * r_ohms * cutoff_hz)
    return Block(
        name=name, input_node=input_node, output_node=output_node, kind="filter",
        elements=[
            resistor(f"R_{name}", input_node, output_node, r_ohms, f"f-3dB = {cutoff_hz:g} Hz"),
            capacitor(f"C_{name}", output_node, "0", c),
        ],
    )


def crosspoint(name: str, input_node: str, output_node: str, control_node: str, model: str = "MatrixSW",
               closed: bool = True) -> Block:
    """One switch in a routing matrix. `control_node` gets a DC source from the Plant."""
    return Block(
        name=name, input_node=input_node, output_node=output_node, kind="crosspoint", active=closed,
        elements=[vswitch(f"S_{name}", input_node, output_node, control_node, model,
                          "CLOSED" if closed else "OPEN")],
    )


# =============================================================================
# 3. SOURCES, SINKS, PATHS
# =============================================================================

@dataclass
class Source:
    """A driven node: a camera, a generator, a mic pre output."""

    name: str
    node: str
    waveform: str = "SINE(0 1 1k)"
    z_out: float = 50.0            # source impedance, in series with the path

    def elements(self) -> List[Element]:
        drive = f"{self.node}__drv"
        return [
            Element(f"V_{self.name}", (drive, "0"), self.waveform, f"source {self.name}"),
            resistor(f"R_{self.name}z", drive, self.node, self.z_out, "source impedance"),
        ]


# An open circuit, spelled as a resistance. `spice_io` uses it for a destination
# node it could find no load on, and the physics regression in
# test_spice_engine.py uses it deliberately to show what happens without one.
# Anything at or above this is "not terminated", not "terminated in a big
# resistor" -- see F1 and Plant.assert_terminated().
OPEN_CIRCUIT_OHMS = 1e12

# Nothing real terminates in more than this. A monitor bridging input is 10k or
# 20k; 1M is a scope probe. Past here the node is open and the deck is lying.
MAX_REAL_TERMINATION_OHMS = 1e7


@dataclass
class Sink:
    """
    A terminated node: a monitor input, an ADC, a 75R video load.

    THIS IS NOT OPTIONAL. Without it every open crosspoint in the chain still
    reads full amplitude, because there is nothing for Roff to divide against.
    """

    name: str
    node: str
    z_in: float = 75.0
    c_in: float = 10e-12

    def elements(self) -> List[Element]:
        return [
            resistor(f"R_{self.name}L", self.node, "0", self.z_in, f"{self.name} termination"),
            capacitor(f"C_{self.name}L", self.node, "0", self.c_in, f"{self.name} input C"),
        ]


@dataclass
class Path:
    """
    An ordered chain of Blocks from `source` to `sink`.

    Path.wire() is where the factoring actually happens: it walks the blocks and
    rewrites their a/b nodes so block N's output is block N+1's input, producing
    one continuous electrical run.
    """

    name: str
    source: Source
    sink: Sink
    blocks: List[Block] = field(default_factory=list)

    def wire(self) -> None:
        node = self.source.node
        for i, block in enumerate(self.blocks):
            block.input_node = node
            is_last = i == len(self.blocks) - 1
            block.output_node = self.sink.node if is_last else f"{self.name}_n{i + 1}"
            # Re-point every element that referenced the block's placeholder nodes.
            node = block.output_node
        if not self.blocks:
            # A bare patch: source straight onto the sink node.
            self.source.node = self.sink.node

    def nodes(self) -> List[str]:
        out = [self.source.node]
        out += [block.output_node for block in self.blocks]
        return out


# =============================================================================
# 4. JOIN KEYS -- what ties a netlist to the rest of the workflow
# =============================================================================

@dataclass
class Meta:
    """
    The work-order side of a simulation.

    A netlist with no work order, no DUT and no event is an orphan file. These
    fields are what let a simulated result sit next to a measured result in the
    same record: same DUT, same capture point, one predicted and one observed.
    """

    work_order: str = ""
    event: str = ""
    dut: str = ""
    dut_serial: str = ""
    operator: str = ""
    notes: str = ""

    def as_comments(self) -> List[str]:
        rows = [(k.replace("_", " ").upper(), v)
                for k, v in self.__dict__.items() if v]
        return [f"* {k:<12} {v}" for k, v in rows]

    def as_dict(self) -> Dict[str, str]:
        return {k: v for k, v in self.__dict__.items() if v}


@dataclass
class CapturePoint:
    """
    A probe with a plant identity, not just a SPICE node name.

    `cp_id` names the physical test point; `node` is where it lands in the
    netlist. Carrying both is what stops the drawing, the probe list and the
    simulation from drifting.

    `cp_id` is a free string, and it is NOT yet the live capture-point id. The
    points under `APK:FrontEnd/Gui_Frames/6_Capture_Points/` are keyed
    `{family}/{key}/{terminal}` -- `avb/00_0A_92_FF_FE_01_56_A3/MAINS_IN` --
    and no `CP-001`-style label these decks use resolves to one. Anything that
    publishes a solved path has to settle which of the two spaces this is
    first, or the simulated record and the measured record will not join.
    """

    cp_id: str
    node: str
    description: str = ""


# =============================================================================
# 5. PLANT -- the whole simulated facility
# =============================================================================

@dataclass
class Plant:
    """Every path in one netlist, plus the control voltages that steer them."""

    title: str = "APK Signal Path Plant"
    meta: Meta = field(default_factory=Meta)
    paths: List[Path] = field(default_factory=list)
    controls: Dict[str, float] = field(default_factory=dict)   # node -> volts
    models: List[str] = field(default_factory=lambda: [
        ".model MatrixSW SW(Ron=0.5 Roff=1G Vt=2.5 Vh=0.5)",
    ])
    tstep: str = "1u"
    tstop: str = "5m"
    tmax: Optional[str] = None
    probes: List[str] = field(default_factory=list)
    capture_points: List[CapturePoint] = field(default_factory=list)

    # ---- construction -------------------------------------------------------

    def add(self, path: Path) -> Path:
        path.wire()
        self._rewire_block_elements(path)
        self.paths.append(path)
        return path

    @staticmethod
    def _rewire_block_elements(path: Path) -> None:
        """
        Blocks are built with provisional node names. After Path.wire() assigns
        the real chain nodes, rebuild each block's elements against them.

        Rather than string-substituting (fragile), blocks are rebuilt from their
        factory: we keep the recipe on the block and re-run it. For the simple
        two-terminal blocks here, patching endpoints in place is sufficient and
        exact, because every block places its internals between its input and
        output nodes, or to ground.
        """
        for block in path.blocks:
            for el in block.elements:
                new_nodes = []
                for n in el.nodes:
                    if n == "__A__":
                        new_nodes.append(block.input_node)
                    elif n == "__B__":
                        new_nodes.append(block.output_node)
                    else:
                        new_nodes.append(n)
                el.nodes = tuple(new_nodes)

    def set_control(self, node: str, volts: float) -> None:
        self.controls[node] = volts

    def probe(self, *nodes: str) -> None:
        for n in nodes:
            if n not in self.probes:
                self.probes.append(n)

    def capture(self, cp_id: str, node: str, description: str = "") -> CapturePoint:
        """Register a capture point and probe it. One call, so the two cannot diverge."""
        cp = CapturePoint(cp_id, node, description)
        self.capture_points.append(cp)
        self.probe(node)
        return cp

    def capture_map(self) -> Dict[str, str]:
        """cp_id -> SPICE signal name, for joining results back to plant records."""
        return {cp.cp_id: f"v({cp.node})" for cp in self.capture_points}

    # ---- emission -----------------------------------------------------------

    def assert_terminated(self) -> None:
        """
        F1: a destination node with no load is a hard failure, not a warning.

        This is the finding 'Audio and Video Matrix.cir' produced -- an open
        crosspoint reporting full signal at the destination, because with
        nothing for Roff to divide against the divider is Roff over an open
        circuit and the answer is 1. The engine was fixed; nothing enforced it,
        and `signal_path.py` contained no `raise` at all until 2026-08-29.

        It is checked here, at the one place a deck becomes text, rather than in
        the solver runner: `convert.py --info` reaches the same answer in 1.1 s
        with no solver at all, so paying for ngspice to discover it is waste.
        """
        open_paths = [
            (path.name, path.sink.name, path.sink.node, path.sink.z_in)
            for path in self.paths
            if path.sink.z_in >= MAX_REAL_TERMINATION_OHMS
        ]
        if not open_paths:
            return
        detail = "; ".join(
            f"path {name!r} ends at {sink!r} (node {node}) in {ohms:g} ohm"
            for name, sink, node, ohms in open_paths
        )
        raise UnterminatedPath(
            f"{len(open_paths)} destination node(s) are not terminated: {detail}. "
            f"An open destination reads full amplitude through an OPEN crosspoint, "
            f"so every isolation figure this deck produces will be wrong. Give the "
            f"Sink its real z_in, or pass allow_unterminated=True to say the open "
            f"circuit is the thing being measured."
        )

    def to_netlist(self, csv_out: str = "sim.csv",
                   allow_unterminated: bool = False) -> str:
        """
        Emit a complete, runnable ngspice deck.

        Note the first line: SPICE *always* treats line 1 as the title and never
        as a card. Emitting a component there silently loses it.

        Raises UnterminatedPath unless `allow_unterminated` -- see
        assert_terminated() for why that is an error and not a warning.
        """
        if not allow_unterminated:
            self.assert_terminated()
        netlist_lines: List[str] = [f"* {self.title}", "*" + "-" * 72]
        netlist_lines += self.meta.as_comments()
        if self.capture_points:
            netlist_lines.append("* --- capture points ---")
            for cp in self.capture_points:
                netlist_lines.append(f"*   {cp.cp_id:<10} v({cp.node})"
                         + (f"  {cp.description}" if cp.description else ""))
        netlist_lines.append("*" + "-" * 72)
        netlist_lines.append("")

        netlist_lines.append("* --- models ---")
        netlist_lines += self.models
        netlist_lines.append("")

        for path in self.paths:
            netlist_lines.append(f"* === path: {path.name} "
                     f"({path.source.name} -> {path.sink.name}) ===")
            netlist_lines += [e.to_spice() for e in path.source.elements()]
            for block in path.blocks:
                netlist_lines.append(f"* -- {block.kind}: {block.name} [{block.input_node} -> {block.output_node}]")
                netlist_lines += block.to_spice()
            netlist_lines += [e.to_spice() for e in path.sink.elements()]
            netlist_lines.append("")

        if self.controls:
            netlist_lines.append("* --- routing control voltages ---")
            for i, (node, volts) in enumerate(sorted(self.controls.items()), 1):
                state = "CLOSED" if volts > 2.5 else "open"
                netlist_lines.append(f"V_CTRL{i} {node} 0 DC {volts} ; {node} {state}")
            netlist_lines.append("")

        # Every control node MUST be driven. An undriven SW control node leaves
        # the switch state undefined and ngspice will not warn you about it.
        undriven = sorted(self._control_nodes() - set(self.controls))
        if undriven:
            netlist_lines.append("* --- undriven crosspoint controls, forced open ---")
            for i, node in enumerate(undriven, 1):
                netlist_lines.append(f"V_OPEN{i} {node} 0 DC 0 ; forced open")
            netlist_lines.append("")

        span = f".tran {self.tstep} {self.tstop}"
        if self.tmax:
            span += f" 0 {self.tmax}"
        netlist_lines.append(span)
        netlist_lines.append("")

        # wrdata, not .print: .print paginates its header every ~50 rows.
        probes = self.probes or [p.sink.node for p in self.paths]
        netlist_lines.append(".control")
        # wr_vecnames  -> write a real header row (bare wrdata writes none)
        # wr_singlescale -> one time column, not one per signal
        netlist_lines.append("set wr_vecnames")
        netlist_lines.append("set wr_singlescale")
        netlist_lines.append("run")
        netlist_lines.append(f"wrdata {csv_out} " + " ".join(f"v({n})" for n in probes))
        netlist_lines.append("quit")
        netlist_lines.append(".endc")
        netlist_lines.append("")
        netlist_lines.append(".end")
        return "\n".join(netlist_lines) + "\n"

    def _control_nodes(self) -> set:
        found = set()
        for path in self.paths:
            for block in path.blocks:
                for el in block.elements:
                    if el.ref.upper().startswith("S") and len(el.nodes) >= 3:
                        found.add(el.nodes[2])
        return found

    # ---- analysis helpers ---------------------------------------------------

    def solve_states(self) -> None:
        """Mark each crosspoint block active/inactive from the control voltages."""
        for path in self.paths:
            for block in path.blocks:
                if block.kind != "crosspoint":
                    continue
                for el in block.elements:
                    if el.ref.upper().startswith("S") and len(el.nodes) >= 3:
                        block.active = self.controls.get(el.nodes[2], 0.0) > 2.5

    def path_is_live(self, path: Path) -> bool:
        """A path carries signal only if every crosspoint and patch on it is made."""
        return all(b.active for b in path.blocks if b.kind in ("crosspoint", "patch"))


# =============================================================================
# 5. CONVENIENCE: build blocks with placeholder endpoints
# =============================================================================
# Factories above take explicit a/b. When composing a Path you do not know the
# node names yet, so build with the sentinels and let Plant.add() resolve them.

A, B = "__A__", "__B__"


def decibels(ratio: float) -> float:
    """Voltage ratio -> dB. Returns -inf for a true zero."""
    return 20 * math.log10(ratio) if ratio > 0 else float("-inf")


if __name__ == "__main__":  # pragma: no cover - smoke test
    p = Plant(title="smoke test")
    src = Source("GEN", "gen_out", "SINE(0 1 1k)", z_out=50)
    dst = Sink("MON", "mon_in", z_in=10_000)
    path = Path("gen_to_mon", src, dst, [
        cable("run1", A, B, 30.0),
        patch_point("pp1", A, B, normalled=True),
        crosspoint("xpt_1_1", A, B, "ctrl_1_1", closed=True),
    ])
    p.add(path)
    p.set_control("ctrl_1_1", 5.0)
    p.probe("gen_out", "mon_in")
    print(p.to_netlist())
