# SPICE Signal-Path Engine

Factors an A/V signal path — source, cable, patch points, crosspoints, DUT,
destination — into SPICE elements, so a *connection* becomes something you can
simulate, measure against limits, graph, draw, and hand to the bench.

This is the second pass on the research under
`../Node rendering - ki cad/`. That pass
established the idea and the plumbing. This one makes the physics correct and
adds the pass/fail layer.

## Run it

```bash
sudo apt install ngspice          # ngspice-42 or later
sudo apt install kicad            # optional: kicad-cli, for the KiCad round trip
# The whole suite (by hand: the root check.sh lane that ran it is retired). Counted 2026-08-29.
python3 -m pytest -q                                              # 75 tests
python3 -m pytest -q -m "not needs_kicad and not needs_ngspice"   # 42 blocking
python3 -m pytest -q -m needs_ngspice                             # 20, want ngspice
python3 -m pytest -q -m needs_kicad                               # 15, want kicad-cli

# Or one file at a time:
python3 test_spice_engine.py      # 25 tests, 7 real solver runs
python3 test_io_roundtrip.py      # 40 tests across the three file formats
python3 test_convert.py           # 10 tests, no binaries -- the CLI and F1
python3 examples/av_matrix.py     # the flagship case
```

`examples/av_matrix.py` prints a graded report and writes netlists, CSVs,
a JSON report and two DXF drawings into `out/`.

## The model

```
Element   one SPICE card            R_run 
Block     a named two-port          coax(), patch_point(), crosspoint(), pad(), rc_lowpass()
Path      Source -> [Block...] -> Sink
Plant     every Path + control voltages + capture points + work-order metadata
```

`Path.wire()` is where the factoring happens: it walks the blocks and rewrites
their endpoints so block *N*'s output is block *N+1*'s input. You describe the
run the way it is physically assembled; the netlist falls out.

```python
plant.add(Path("cam1_to_mon2", cam1, mon2, [
    coax("run_truck", A, B, 40.0, z0=75),          # 40 m to the patch bay
    patch_point("pp_in_07", A, B, normalled=True),
    crosspoint("xpt_s1_1_1", A, B, CTRL_S1),       # matrix stage 1
    coax("run_tie", A, B, 3.0, z0=75),
    patch_point("pp_tie_02", A, B, normalled=True),
    crosspoint("xpt_s2_1_2", A, B, CTRL_S2),       # matrix stage 2
    coax("run_mon", A, B, 12.0, z0=75),
]))
```

## Four things this pass fixes

**1. Termination is mandatory.** An ideal switch with `Roff=1G` feeding an
*unloaded* node still passes the whole signal — an open-circuit divider divides
by nothing. Measured on the original netlist under ngspice-42 with **every**
crosspoint open, the destination peaks at **0.68 V of a 0.7 V source — 0.23 dB
of isolation**. 97% of the signal arrives through a matrix that is routing
nothing. Every `Sink` here carries an explicit load, which turns the same
open crosspoint into **better than 100 dB**.

**2. Long runs are transmission lines, not lumped RC.** One lumped RLC section
is only honest while the run is electrically short — under about 4 m in 1694A at
6 MHz. `cable()` keeps the lumped model and records its own validity limit in
`Block.notes`; `coax()` uses ngspice's `T` element and is correct at any length.
The difference on a 40 m run at 6 MHz is **28 dB of loss that is not there**.

**3. Inline comments use `;`.** ngspice honours `*` only at the start of a line.
`Install Spice/first.cir` aborts under ngspice-42 with `unknown parameter (*)`
for exactly this reason.

**4. Output goes through `wrdata`, not `.print`.** ngspice paginates `.print`
output, re-emitting the header every ~50 rows. A parser that stops at the first
blank line keeps 55 of 100,014 rows and reports success. `Plant` emits a
`.control` block with `set wr_vecnames` + `set wr_singlescale`;
`parse_print_stream()` is a pagination-aware fallback for decks you did not
generate.

## Test the test

A waveform plot cannot tell you whether the measurement you are about to make is
a valid measurement. `test_the_test.py` turns a plant into numeric limits:

```python
Case("both crosspoints open", both_open, [
    Limit("end-to-end isolation", "isolation_db", OUT_N, IN, lo=60.0, cp_id="CP-140"),
])
```

The original 30x30 netlist simulated cleanly, ran 11 min 45 s across 10,900
crosspoints, and drew a correct-looking waveform in **every** state including the
one where nothing was routed. One isolation limit catches that in milliseconds.

The same `Limit` objects are what a bench measurement should later be graded
against, so the predicted and observed numbers are compared on identical terms.

## Import and export

Everything above builds a plant in Python and emits a netlist. That is one
direction, and it means a circuit that arrives from anywhere else -- KiCad, a
vendor, a colleague, last year's job -- cannot enter the system at all.

`convert.py` is the other direction, and the two make a loop:

```bash
python3 convert.py matrix.kicad_sch matrix.cir       # spice the KiCad
python3 convert.py matrix.cir       matrix.kicad_sch # draw the SPICE
python3 convert.py matrix.cir       matrix.dxf
python3 convert.py matrix.dxf       matrix.cir
python3 convert.py matrix.cir       --info           # what is in here, and what is routed
```

Three formats, one graph. Every pair goes through `Deck` -- a flat, faithful,
card-level model of a netlist -- so there are six conversions and one thing to
get right.

```
                 .kicad_sch
                  ^      |
                  |      v
   .cir  <---->  Deck  <---->  .dxf
                  |  ^
                  v  |
                Plant  (Source -> Blocks -> Sink, when the structure is there)
```

**`--info` is the useful one.** Point it at the original 30x30 research netlist
and it answers the question the netlist does not:

```
$ python3 convert.py "../Node rendering - ki cad/full_matrix_sim.cir" --info
Auto-Generated Full A/V Matrix & Patch Point Netlist: 10 cards (3 subckt, 7 vsource), 12091 nodes, 1 models
  subcircuits:
    CROSSPOINT                   3 ports,      1 cards
    VID_MATRIX_30x30           960 ports,    900 cards
    AUD_MATRIX_100x100       10200 ports,  10000 cards
  flattened: ... 11807 cards (11800 switch, 7 vsource), 12091 nodes, 1 models
  models: .model MatrixSW SW(Ron=0.1 Roff=1Gig Vt=2.5 Vh=0.5)
  analyses: .tran 10n 1m
  signal paths (traced):
    V_CAM1_path: vid_in_1 -> V_PATCH_1 -> vid_final_2
      via 2 block(s), terminated in 1e+12 ohm
    V_MIC1_path: aud_in_1 -> A_PATCH_1
      via 1 block(s), terminated in 1e+12 ohm
```

11,800 crosspoints; two of them are carrying anything. The reduction is not a
heuristic -- an open crosspoint is not a leg of a path, and the deck's own
control rails say which ones are open.

Note the last column: `terminated in 1e+12 ohm`. Nothing in that netlist is
loaded, which is the defect this whole engine exists to catch -- and it is
visible in a summary line before anything is simulated.

### What survives

| Route | Fidelity |
|---|---|
| `.cir` -> `Deck` -> `.cir` | byte-identical, and a fixpoint |
| `Plant` -> `.cir` -> `Deck` -> `Plant` | exact: paths, blocks, meta, capture points, controls |
| `Deck` <-> `.dxf` | byte-identical -- the drawing carries the deck |
| `Deck` -> `.kicad_sch` -> `Deck` | every card, node and value, for R C L D V I S T |
| `.dxf` from anywhere else | refused, not guessed at |

The KiCad round trip is checked two ways: card-for-card, and by running both
decks through ngspice and comparing the gain. KiCad's netlister reformats
sources (`SINE(0 0.7 6Meg)` comes back as `DC 0 SIN( 0 0.7 6Meg )`, `DC 5V` as
`DC 5`); the values are identical and so are the numbers out of the solver.

### Why the drawing carries its own netlist

A DXF is lines, circles and text. A resistor in a drawing is a zigzag; a zigzag
is six line segments; six line segments are also a lightning bolt and the
letter W at the wrong scale. Shape recognition on CAD geometry is guesswork,
and a netlist assembled from guesses is worse than no netlist, because it runs.

So every DXF written here has an `APK_SPICE` layer holding the deck as text,
one card per line, written from the same `Deck` in the same call as the
geometry. Read-back is exact and survives a round trip through LibreCAD. Freeze
the layer and nobody has to look at it. A DXF without that layer raises
`NoManifestError` rather than inventing components.

### Reading a KiCad schematic

Two routes, in order. `kicad-cli sch export netlist --format spice` first,
because KiCad's own netlister is the definition of what a schematic means. Then
a pure-Python geometric reader -- parse the S-expression, union coincident pin
ends, wire ends, junctions, labels and power symbols into nets -- so a build
machine with no KiCad on it can still read a schematic out of the repository.
The two are tested against each other on the same file. What the fallback
cannot resolve (buses, hierarchical sheets) it reports in
`KicadImport.warnings` rather than returning a smaller circuit.

Exported schematics carry the `Sim.*` properties KiCad's own ngspice
integration reads, so they simulate *inside KiCad* as well as through this
engine. Crosspoints and transmission lines are written as raw SPICE: KiCad's
`SW` template describes a switch with `thr`/`ron` and cannot carry a `.model`
name, and `Roff` is the entire point -- it is what buys isolation.

## Files

| File | What it is |
|---|---|
| `signal_path.py` | Element / Block / Path / Plant, and the netlist emitter |
| `ngspice_run.py` | Runner, `wrdata` parser, pagination-aware `.print` parser, streaming iterator |
| `test_the_test.py` | Limits, Cases, verdicts, JSON/text reports |
| `netlist_to_dxf.py` | Layered DXF export of a Plant, colour-coded by routed state |
| `spice_io.py` | Netlist parser, `Deck`, subcircuit flattening, `Deck` <-> `Plant` |
| `kicad_io.py` | `.kicad_sch` writer, and reader via kicad-cli or geometry |
| `kicad_symbols.py` | Bundled KiCad symbol definitions, so a schematic opens anywhere |
| `dxf_io.py` | Deck <-> DXF, with the embedded netlist manifest |
| `convert.py` | The command line across all three formats |
| `examples/av_matrix.py` | Two-stage video matrix, four routing cases, graded |
| `test_spice_engine.py` | 25 regression tests; 20 want a real ngspice, 5 are the F1 enforcement and need none |
| `test_convert.py` | 10 tests over the CLI, the format detection and the round trip. Pure Python |
| `test_io_roundtrip.py` | 35 round-trip tests against a real ngspice and a real kicad-cli |

## Where this sits in the workflow

Against the execution flowchart, this covers the middle band:

- **SPLINK: INTERFACES** → the `Path`/`Block` model — an interface list factored
  into elements
- **EXECUTION: CAD** → `netlist_to_dxf.py` out, `dxf_io.py` and `kicad_io.py`
  both ways: a drawing or a KiCad sheet is now an input as well as an output
- **SIMULATION** → `ngspice_run.py`
- **SIMULATION: TEST THE TEST** → `test_the_test.py`
- **EXECUTION: CAPTURE POINTS** → `Plant.capture()`, which registers the plant's
  own capture-point ID alongside the SPICE node and rings it green in the DXF
- **EXECUTION: DEVICE UNDER TEST** → `Meta(work_order=…, dut=…, dut_serial=…)`
  in the netlist header, so a simulated result and a bench result land in the
  same record

Not yet wired: publishing reports onto the MQTT bus, and anything in the
EVENT / GANTT lane.

## Caveats

- `coax()` folds cable attenuation into a series resistor calibrated at one
  frequency. That is accurate at the stated frequency and mildly optimistic above
  it. For a real loss-vs-frequency curve, use ngspice's `O`/LTRA element.
- Crosspoint isolation figures above roughly 120 dB are below the solver's noise
  floor and should be read as "open", not as a number.
- `patch_point()` models the jack's stray capacitance but not the normalling
  contact's own crosstalk to adjacent jacks.
- Nothing here models digital transport. SPICE solves volts and amps; SDI, Dante
  and AES67 payloads are out of scope by construction.
- The KiCad exporter draws R, C, L, D, V, I, S, T and the three transistor
  letters Q, M and J. A card with no honest symbol -- an XSPICE `A` block,
  whose terminals are the code model's rather than the card's -- is listed in
  `KicadExport.skipped` rather than drawn as something it is not.
- Q, M and J take their polarity from the `.model`, never from the letter:
  `Q1 c b e 2N3904` names a model and nothing else, so an NPN and a PNP are
  told apart by reading `.model 2N3904 NPN(...)`. A card whose model is absent
  from the deck, or whose model type cannot belong to that letter, is skipped
  with the reason named -- drawing a PNP with an NPN body would put a circuit
  that could not work on the page.
- Exported schematics use SPICE refdes (`R_run_truck`, not `R1`), so KiCad
  reports annotation warnings when you open one. The netlist is what has to
  match; renaming for KiCad's benefit would break the join back to the deck.
- The geometric KiCad reader does not descend hierarchical sheets or expand
  buses. It says so in `KicadImport.warnings`; kicad-cli handles both.
