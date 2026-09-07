#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
📚 Bundled KiCad symbol definitions (kicad_symbols.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

A `.kicad_sch` file carries its own copy of every symbol it places, in a
`lib_symbols` block. That is deliberate on KiCad's part: a schematic opens and
renders correctly on a machine that does not have the libraries installed.

So an exporter has to supply them. These twenty-three were harvested from the stock
KiCad libraries (symbol file format version 20241209) and are stored here rather
than read from disk at export time, because a schematic that only opens on a
machine with KiCad installed at a particular path is not a deliverable.

The ten transistors at the bottom were added for the Q, M and J element letters.
They come from Simulation_SPICE rather than Device for one reason that matters:
their pin NUMBERS are 1, 2, 3 (and 4), in SPICE node order -- 1=C 2=B 3=E for the
BJTs, 1=D 2=G 3=S for the FETs, 4=substrate/bulk. Device's own Q_NPN and Q_NMOS
number their pins "B", "C", "E" and "G", "D", "S", which would have needed a
per-symbol pin table for no gain. The exporter's rule that pin n is nodes[n-1]
therefore still holds for every symbol in this file.

Source: KiCad symbol libraries, Device.kicad_sym and Simulation_SPICE.kicad_sym.
Licence: CC-BY-SA 4.0 with the KiCad library exception -- a design using these
symbols carries no licence obligation. See kicad.org/libraries/license.

PIN_POSITIONS is the part the exporter actually computes with: symbol-local pin
coordinates, Y UP. Schematic space is Y DOWN, so placing a symbol at (x, y)
puts pin (px, py) at (x + px, y - py) before rotation. Getting that sign wrong
draws a schematic where every wire misses every pin by twice the pin length,
and KiCad reports it as a circuit with no connections rather than as an error.
"""

from typing import Dict, Tuple

SYMBOL_LIB_VERSION = "20241209"

# lib_id -> {pin number: (x, y, orientation degrees)}, symbol-local, Y up.
PIN_POSITIONS: Dict[str, Dict[str, Tuple[float, float, int]]] = {
    "Device:R": {"1": (0.0, 3.81, 270), "2": (0.0, -3.81, 90)},
    "Device:C": {"1": (0.0, 3.81, 270), "2": (0.0, -3.81, 90)},
    "Device:L": {"1": (0.0, 3.81, 270), "2": (0.0, -3.81, 90)},
    "Device:D": {"1": (-3.81, 0.0, 0), "2": (3.81, 0.0, 180)},
    "Simulation_SPICE:VSIN": {"1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},
    "Simulation_SPICE:VDC": {"1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},
    "Simulation_SPICE:VPULSE": {"1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},
    "Simulation_SPICE:VPWL": {"1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},
    "Simulation_SPICE:SWITCH": {"3": (-5.08, 5.08, 270), "4": (-5.08, -5.08, 90), "1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},
    "Simulation_SPICE:TLINE": {"1": (-7.62, 0.0, 0), "2": (-5.08, -2.54, 90), "4": (5.08, -2.54, 90), "3": (7.62, 0.0, 180)},
    "Simulation_SPICE:0": {"1": (0.0, 0.0, 0)},
    "Simulation_SPICE:ISIN": {"1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},
    "Simulation_SPICE:IDC": {"1": (0.0, 5.08, 270), "2": (0.0, -5.08, 90)},

    # Q, M and J. Pin 1/2/3 is the SPICE node order for all ten -- collector,
    # base, emitter for the BJTs; drain, gate, source for the FETs -- and pin 4
    # is the substrate on a Q card that carries one and the bulk on an M card,
    # which always does.
    "Simulation_SPICE:NPN": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90)},
    "Simulation_SPICE:PNP": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90)},
    "Simulation_SPICE:NPN_Substrate": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90), "4": (7.62, 0.0, 180)},
    "Simulation_SPICE:PNP_Substrate": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90), "4": (7.62, 0.0, 180)},
    "Simulation_SPICE:NMOS": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90)},
    "Simulation_SPICE:PMOS": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90)},
    "Simulation_SPICE:NMOS_Substrate": {"1": (2.54, 5.08, 270), "2": (-3.81, 0.0, 0), "3": (2.54, -5.08, 90), "4": (5.08, -5.08, 90)},
    "Simulation_SPICE:PMOS_Substrate": {"1": (2.54, 5.08, 270), "2": (-3.81, 0.0, 0), "3": (2.54, -5.08, 90), "4": (5.08, -5.08, 90)},
    "Simulation_SPICE:NJFET": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90)},
    "Simulation_SPICE:PJFET": {"1": (2.54, 5.08, 270), "2": (-5.08, 0.0, 0), "3": (2.54, -5.08, 90)},
}

# Verbatim symbol bodies for the schematic's lib_symbols block. The outer
# symbol is renamed to its lib_id; the child unit symbols are NOT -- KiCad
# rejects a schematic whose unit names carry the library prefix.
LIB_SYMBOLS: Dict[str, str] = {}

LIB_SYMBOLS["Device:R"] = r"""
(symbol "Device:R"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "R"
		(at 2.032 0 90)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Value" "R"
		(at 0 0 90)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at -1.778 0 90)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "~"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Resistor"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "R res resistor"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_fp_filters" "R_*"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "R_0_1"
		(rectangle
			(start -1.016 -2.54)
			(end 1.016 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "R_1_1"
		(pin passive line
			(at 0 3.81 270)
			(length 1.27)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -3.81 90)
			(length 1.27)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Device:C"] = r"""
(symbol "Device:C"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "C"
		(at 0.635 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "C"
		(at 0.635 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0.9652 -3.81 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "~"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Unpolarized capacitor"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "cap capacitor"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_fp_filters" "C_*"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "C_0_1"
		(polyline
			(pts
				(xy -2.032 0.762) (xy 2.032 0.762)
			)
			(stroke
				(width 0.508)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy -2.032 -0.762) (xy 2.032 -0.762)
			)
			(stroke
				(width 0.508)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "C_1_1"
		(pin passive line
			(at 0 3.81 270)
			(length 2.794)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -3.81 90)
			(length 2.794)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Device:L"] = r"""
(symbol "Device:L"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 1.016)
		(hide yes)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "L"
		(at -1.27 0 90)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Value" "L"
		(at 1.905 0 90)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "~"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Inductor"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "inductor choke coil reactor magnetic"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_fp_filters" "Choke_* *Coil* Inductor_* L_*"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "L_0_1"
		(arc
			(start 0 2.54)
			(mid 0.6323 1.905)
			(end 0 1.27)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(arc
			(start 0 1.27)
			(mid 0.6323 0.635)
			(end 0 0)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(arc
			(start 0 0)
			(mid 0.6323 -0.635)
			(end 0 -1.27)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(arc
			(start 0 -1.27)
			(mid 0.6323 -1.905)
			(end 0 -2.54)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "L_1_1"
		(pin passive line
			(at 0 3.81 270)
			(length 1.27)
			(name "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -3.81 90)
			(length 1.27)
			(name "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Device:D"] = r"""
(symbol "Device:D"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 1.016)
		(hide yes)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "D"
		(at 0 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Value" "D"
		(at 0 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "~"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Diode"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "D"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=K 2=A"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "diode"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_fp_filters" "TO-???* *_Diode_* *SingleDiode* D_*"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "D_0_1"
		(polyline
			(pts
				(xy -1.27 1.27) (xy -1.27 -1.27)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.27 1.27) (xy 1.27 -1.27) (xy -1.27 0) (xy 1.27 1.27)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.27 0) (xy -1.27 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "D_1_1"
		(pin passive line
			(at -3.81 0 0)
			(length 2.54)
			(name "K"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 3.81 0 180)
			(length 2.54)
			(name "A"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:VSIN"] = r"""
(symbol "Simulation_SPICE:VSIN"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.0254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "V"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "VSIN"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Independent_Sources_for"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Voltage source, sinusoidal"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=+ 2=-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Params" "dc=0 ampl=1 f=1k ac=1"
		(at 2.54 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Sim.Type" "SIN"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "V"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation ac vac"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "VSIN_0_0"
		(arc
			(start -1.27 0)
			(mid -0.635 0.6323)
			(end 0 0)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(arc
			(start 1.27 0)
			(mid 0.635 -0.6323)
			(end 0 0)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(text "+"
			(at 0 1.905 0)
			(effects
				(font
					(size 1.27 1.27)
				)
			)
		)
	)
	(symbol "VSIN_0_1"
		(circle
			(center 0 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
	)
	(symbol "VSIN_1_1"
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:VDC"] = r"""
(symbol "Simulation_SPICE:VDC"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.0254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "V"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "1"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Independent_Sources_for"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Voltage source, DC"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=+ 2=-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "DC"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "V"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "VDC_0_0"
		(polyline
			(pts
				(xy -1.27 0.254) (xy 1.27 0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy -0.762 -0.254) (xy -1.27 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.254 -0.254) (xy -0.254 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.27 -0.254) (xy 0.762 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(text "+"
			(at 0 1.905 0)
			(effects
				(font
					(size 1.27 1.27)
				)
			)
		)
	)
	(symbol "VDC_0_1"
		(circle
			(center 0 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
	)
	(symbol "VDC_1_1"
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:VPULSE"] = r"""
(symbol "Simulation_SPICE:VPULSE"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.0254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "V"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "VPULSE"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Independent_Sources_for"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Voltage source, pulse"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=+ 2=-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "PULSE"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "V"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
			(hide yes)
		)
	)
	(property "Sim.Params" "y1=0 y2=1 td=2n tr=2n tf=2n tw=50n per=100n"
		(at 2.54 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "VPULSE_0_0"
		(polyline
			(pts
				(xy -2.032 -0.762) (xy -1.397 -0.762) (xy -1.143 0.762) (xy -0.127 0.762) (xy 0.127 -0.762) (xy 1.143 -0.762)
				(xy 1.397 0.762) (xy 2.032 0.762)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(text "+"
			(at 0 1.905 0)
			(effects
				(font
					(size 1.27 1.27)
				)
			)
		)
	)
	(symbol "VPULSE_0_1"
		(circle
			(center 0 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
	)
	(symbol "VPULSE_1_1"
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:VPWL"] = r"""
(symbol "Simulation_SPICE:VPWL"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.0254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "V"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "VPWL"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Independent_Sources_for"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Voltage source, piece-wise linear"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=+ 2=-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "V"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
			(hide yes)
		)
	)
	(property "Sim.Params" "pwl=\"0 -1 50n -1 51n 0 97n 1 171n -1 200n -1\""
		(at 2.54 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Sim.Type" "PWL"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "VPWL_0_0"
		(polyline
			(pts
				(xy -1.778 -1.016) (xy -0.762 1.016) (xy -0.254 0) (xy 0.762 0) (xy 1.27 1.27)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(text "+"
			(at 0 1.905 0)
			(effects
				(font
					(size 1.27 1.27)
				)
			)
		)
	)
	(symbol "VPWL_0_1"
		(circle
			(center 0 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
	)
	(symbol "VPWL_1_1"
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:SWITCH"] = r"""
(symbol "Simulation_SPICE:SWITCH"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 1.016)
		(hide yes)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "S"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "SWITCH"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#subsec_Switches"
		(at 0 16.51 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Voltage controlled switch symbol for simulation only"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "SW"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "V"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Params" "thr=0 ron=1"
		(at 2.54 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Sim.Pins" "1=no+ 2=no- 3=ctrl+ 4=ctrl-"
		(at 0 13.97 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "SWITCH_0_1"
		(circle
			(center 0 2.032)
			(radius 0.508)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 0 -2.032)
			(radius 0.508)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.254 1.524) (xy 1.778 -1.524)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "SWITCH_1_1"
		(circle
			(center -5.08 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
		(polyline
			(pts
				(xy -4.826 3.81) (xy -4.318 3.81)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy -4.826 -3.81) (xy -4.318 -3.81)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy -4.572 4.064) (xy -4.572 3.556)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy -2.54 0) (xy 0.889 0)
			)
			(stroke
				(width 0)
				(type dash)
			)
			(fill
				(type none)
			)
		)
		(text "V"
			(at -5.08 0 0)
			(effects
				(font
					(size 1.27 1.27)
				)
			)
		)
		(pin input line
			(at -5.08 5.08 270)
			(length 2.54)
			(name "C+"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin input line
			(at -5.08 -5.08 90)
			(length 2.54)
			(name "C-"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "4"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "N+"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "N-"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:TLINE"] = r"""
(symbol "Simulation_SPICE:TLINE"
	(pin_numbers
		(hide yes)
	)
	(exclude_from_sim no)
	(in_bom no)
	(on_board no)
	(property "Reference" "T"
		(at 0 7.62 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Value" "TLINE"
		(at 0 5.08 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Lossless_Transmission_Lines"
		(at 0 5.08 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Lossless transmission line, for simulation only"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "TLINE"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=1+ 2=1- 3=2+ 4=2-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Params" "z0=50 td=10n"
		(at 0 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "ki_keywords" "lossless transmission line characteristic impedance"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "TLINE_0_1"
		(polyline
			(pts
				(xy -5.08 -1.27) (xy 3.81 -1.27)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(rectangle
			(start -3.81 1.27)
			(end 3.81 -1.27)
			(stroke
				(width -0.0001)
				(type default)
			)
			(fill
				(type background)
			)
		)
		(polyline
			(pts
				(xy -3.81 1.27) (xy 3.81 1.27)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center -3.81 0)
			(radius 1.27)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center -3.81 0)
			(radius 1.27)
			(stroke
				(width -0.0001)
				(type default)
			)
			(fill
				(type background)
			)
		)
		(polyline
			(pts
				(xy -3.81 0) (xy -5.08 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 3.81 0)
			(radius 1.27)
			(stroke
				(width -0.0001)
				(type default)
			)
			(fill
				(type background)
			)
		)
		(arc
			(start 3.8776 1.27)
			(mid 5.0818 0)
			(end 3.8776 -1.27)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 5.08 -1.27) (xy 3.81 -1.27)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "TLINE_1_1"
		(pin passive line
			(at -7.62 0 0)
			(length 2.54)
			(name ""
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at -5.08 -2.54 90)
			(length 1.27)
			(name ""
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 5.08 -2.54 90)
			(length 1.27)
			(name ""
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "4"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 7.62 0 180)
			(length 2.54)
			(name ""
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:0"] = r"""
(symbol "Simulation_SPICE:0"
	(power)
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
		(hide yes)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "#GND"
		(at 0 -5.08 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Value" "0"
		(at 0 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#subsec_Circuit_elements__device"
		(at 0 -10.16 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "0V reference potential for simulation"
		(at 0 -7.62 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "0_0_1"
		(polyline
			(pts
				(xy -1.27 0) (xy 0 -1.27) (xy 1.27 0) (xy -1.27 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "0_1_1"
		(pin power_in line
			(at 0 0 0)
			(length 0)
			(name "~"
				(effects
					(font
						(size 1.016 1.016)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.016 1.016)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:ISIN"] = r"""
(symbol "Simulation_SPICE:ISIN"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.0254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "I"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "ISIN"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Independent_Sources_for"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Current source, sinusoidal"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=+ 2=-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Params" "dc=0 ampl=1 f=1k ac=1"
		(at 2.54 -2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Sim.Device" "I"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
			(hide yes)
		)
	)
	(property "Sim.Type" "SIN"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "ISIN_0_0"
		(arc
			(start -1.27 0)
			(mid -0.635 0.6323)
			(end 0 0)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(arc
			(start 1.27 0)
			(mid 0.635 -0.6323)
			(end 0 0)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "ISIN_0_1"
		(polyline
			(pts
				(xy -0.254 1.778) (xy 0 1.27) (xy 0.254 1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0 1.27) (xy 0 2.286)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 0 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
	)
	(symbol "ISIN_1_1"
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:IDC"] = r"""
(symbol "Simulation_SPICE:IDC"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0.0254)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "I"
		(at 2.54 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "1"
		(at 2.54 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#sec_Independent_Sources_for"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Current source, DC"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=+ 2=-"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "DC"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "I"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "IDC_0_0"
		(polyline
			(pts
				(xy -1.27 0.254) (xy 1.27 0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy -0.762 -0.254) (xy -1.27 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.254 -0.254) (xy -0.254 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.27 -0.254) (xy 0.762 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "IDC_0_1"
		(polyline
			(pts
				(xy -0.254 1.778) (xy 0 1.27) (xy 0.254 1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0 1.27) (xy 0 2.286)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 0 0)
			(radius 2.54)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type background)
			)
		)
	)
	(symbol "IDC_1_1"
		(pin passive line
			(at 0 5.08 270)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 0 -5.08 90)
			(length 2.54)
			(name "~"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""


# =============================================================================
# Q, M and J -- the BJT, MOSFET and JFET families
# =============================================================================

LIB_SYMBOLS["Simulation_SPICE:NPN"] = r"""
(symbol "Simulation_SPICE:NPN"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at -2.54 7.62 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Value" "NPN"
		(at -2.54 5.08 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at 63.5 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_BJTs"
		(at 63.5 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Bipolar transistor symbol for simulation only, substrate tied to the emitter"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "NPN"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "GUMMELPOON"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=C 2=B 3=E"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "NPN_0_1"
		(polyline
			(pts
				(xy -2.54 0) (xy 0.635 0)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 1.905) (xy 0.635 -1.905) (xy 0.635 -1.905)
			)
			(stroke
				(width 0.508)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 0.635) (xy 2.54 2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 -0.635) (xy 2.54 -2.54) (xy 2.54 -2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.27 0)
			(radius 2.8194)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.27 -1.778) (xy 1.778 -1.27) (xy 2.286 -2.286) (xy 1.27 -1.778) (xy 1.27 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.794 -1.27) (xy 2.794 -1.27)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.794 -1.27) (xy 2.794 -1.27)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "NPN_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 2.54)
			(name "B"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_collector line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "C"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_emitter line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "E"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:PNP"] = r"""
(symbol "Simulation_SPICE:PNP"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at -2.54 7.62 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Value" "PNP"
		(at -2.54 5.08 0)
		(effects
			(font
				(size 1.27 1.27)
			)
		)
	)
	(property "Footprint" ""
		(at 35.56 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_BJTs"
		(at 35.56 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Bipolar transistor symbol for simulation only, substrate tied to the emitter"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "PNP"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "GUMMELPOON"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=C 2=B 3=E"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "PNP_0_1"
		(polyline
			(pts
				(xy -2.54 0) (xy 0.635 0)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 1.905) (xy 0.635 -1.905) (xy 0.635 -1.905)
			)
			(stroke
				(width 0.508)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 0.635) (xy 2.54 2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 -0.635) (xy 2.54 -2.54) (xy 2.54 -2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.27 0)
			(radius 2.8194)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.286 -1.778) (xy 1.778 -2.286) (xy 1.27 -1.27) (xy 2.286 -1.778) (xy 2.286 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
	)
	(symbol "PNP_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 2.54)
			(name "B"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_collector line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "C"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_emitter line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "E"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:NPN_Substrate"] = r"""
(symbol "Simulation_SPICE:NPN_Substrate"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 4.445 4.445 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "NPN_Substrate"
		(at 4.445 1.905 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 63.5 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_BJTs"
		(at 63.5 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Bipolar transistor symbol for simulation only, with substrate pin"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "NPN"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "GUMMELPOON"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=C 2=B 3=E"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "NPN_Substrate_0_1"
		(polyline
			(pts
				(xy -2.54 0) (xy 0.635 0)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 1.905) (xy 0.635 -1.905) (xy 0.635 -1.905)
			)
			(stroke
				(width 0.508)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 0.635) (xy 2.54 2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 -0.635) (xy 2.54 -2.54) (xy 2.54 -2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.27 0)
			(radius 2.8194)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.27 -1.778) (xy 1.778 -1.27) (xy 2.286 -2.286) (xy 1.27 -1.778) (xy 1.27 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.54 1.27) (xy 2.54 -1.27) (xy 2.54 0) (xy 5.08 0)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.794 -1.27) (xy 2.794 -1.27)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.794 -1.27) (xy 2.794 -1.27)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "NPN_Substrate_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 2.54)
			(name "B"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_collector line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "C"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_emitter line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "E"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 7.62 0 180)
			(length 2.54)
			(name "Substrate"
				(effects
					(font
						(size 0.5 0.5)
					)
				)
			)
			(number "4"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:PNP_Substrate"] = r"""
(symbol "Simulation_SPICE:PNP_Substrate"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 4.445 4.445 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "PNP_Substrate"
		(at 4.445 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 35.56 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_BJTs"
		(at 35.56 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "Bipolar transistor symbol for simulation only, with substrate pin"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "PNP"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "GUMMELPOON"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=C 2=B 3=E"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "PNP_Substrate_0_1"
		(polyline
			(pts
				(xy -2.54 0) (xy 0.635 0)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 1.905) (xy 0.635 -1.905) (xy 0.635 -1.905)
			)
			(stroke
				(width 0.508)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 0.635) (xy 2.54 2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.635 -0.635) (xy 2.54 -2.54) (xy 2.54 -2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.27 0)
			(radius 2.8194)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.286 -1.778) (xy 1.778 -2.286) (xy 1.27 -1.27) (xy 2.286 -1.778) (xy 2.286 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.54 0) (xy 5.08 0)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 0) (xy 2.54 1.27) (xy 2.54 0) (xy 2.54 -1.27)
			)
			(stroke
				(width 0.1524)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "PNP_Substrate_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 2.54)
			(name "B"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_collector line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "C"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin open_emitter line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "E"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 7.62 0 180)
			(length 2.54)
			(name "Substrate"
				(effects
					(font
						(size 0.5 0.5)
					)
				)
			)
			(number "4"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:NMOS"] = r"""
(symbol "Simulation_SPICE:NMOS"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 5.08 1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "NMOS"
		(at 5.08 -1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 5.08 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_MOSFETs"
		(at 0 -12.7 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "N-MOSFET transistor, drain/source/gate"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "NMOS"
		(at 0 -17.145 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "VDMOS"
		(at 0 -19.05 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=D 2=G 3=S"
		(at 0 -15.24 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "transistor NMOS N-MOS N-MOSFET simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "NMOS_0_1"
		(polyline
			(pts
				(xy 0.254 1.905) (xy 0.254 -1.905)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.254 0) (xy -2.54 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 2.286) (xy 0.762 1.27)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 0.508) (xy 0.762 -0.508)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 -1.27) (xy 0.762 -2.286)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 -1.778) (xy 3.302 -1.778) (xy 3.302 1.778) (xy 0.762 1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.016 0) (xy 2.032 0.381) (xy 2.032 -0.381) (xy 1.016 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(circle
			(center 1.651 0)
			(radius 2.794)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 2.54) (xy 2.54 1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 2.54 1.778)
			(radius 0.254)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(circle
			(center 2.54 -1.778)
			(radius 0.254)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.54 -2.54) (xy 2.54 0) (xy 0.762 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.794 0.508) (xy 2.921 0.381) (xy 3.683 0.381) (xy 3.81 0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 3.302 0.381) (xy 2.921 -0.254) (xy 3.683 -0.254) (xy 3.302 0.381)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "NMOS_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 2.54)
			(name "G"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "D"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "S"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:PMOS"] = r"""
(symbol "Simulation_SPICE:PMOS"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 5.08 1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "PMOS"
		(at 5.08 -1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 5.08 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_MOSFETs"
		(at 0 -12.7 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "P-MOSFET transistor, drain/source/gate"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "PMOS"
		(at 0 -17.145 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "VDMOS"
		(at 0 -19.05 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=D 2=G 3=S"
		(at 0 -15.24 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "transistor PMOS P-MOS P-MOSFET simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "PMOS_0_1"
		(polyline
			(pts
				(xy 0.254 1.905) (xy 0.254 -1.905)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.254 0) (xy -2.54 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 2.286) (xy 0.762 1.27)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 1.778) (xy 3.302 1.778) (xy 3.302 -1.778) (xy 0.762 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 0.508) (xy 0.762 -0.508)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 0.762 -1.27) (xy 0.762 -2.286)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.651 0)
			(radius 2.794)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.286 0) (xy 1.27 0.381) (xy 1.27 -0.381) (xy 2.286 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.54 2.54) (xy 2.54 1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 2.54 1.778)
			(radius 0.254)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(circle
			(center 2.54 -1.778)
			(radius 0.254)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.54 -2.54) (xy 2.54 0) (xy 0.762 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.794 -0.508) (xy 2.921 -0.381) (xy 3.683 -0.381) (xy 3.81 -0.254)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 3.302 -0.381) (xy 2.921 0.254) (xy 3.683 0.254) (xy 3.302 -0.381)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "PMOS_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 2.54)
			(name "G"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "D"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "S"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:NMOS_Substrate"] = r"""
(symbol "Simulation_SPICE:NMOS_Substrate"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 6.985 1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "NMOS_Substrate"
		(at 6.985 -1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 29.845 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_MOSFETs"
		(at 0 -19.05 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "N-channel MOSFET symbol with substrate (bulk) pin"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "NMOS"
		(at 0 -16.51 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "MOS1"
		(at 0 -14.605 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=D 2=G 3=S 4=B"
		(at 0 -12.7 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "mosfet nmos simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "NMOS_Substrate_0_1"
		(polyline
			(pts
				(xy 1.524 1.905) (xy 1.524 -1.905)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.524 0) (xy -1.27 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 2.286) (xy 2.032 1.27)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 1.778) (xy 2.54 1.778) (xy 2.54 2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 0.508) (xy 2.032 -0.508)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 -1.27) (xy 2.032 -2.286)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.286 0) (xy 3.302 0.381) (xy 3.302 -0.381) (xy 2.286 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 2.54 -2.54) (xy 2.54 -1.778) (xy 2.032 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 2.921 0)
			(radius 3.0294)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 5.08 -2.54) (xy 5.08 0) (xy 2.032 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "NMOS_Substrate_1_1"
		(pin input line
			(at -3.81 0 0)
			(length 2.54)
			(name "G"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "D"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "S"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin input line
			(at 5.08 -5.08 90)
			(length 2.54)
			(name "Bulk"
				(effects
					(font
						(size 0.508 0.508)
					)
				)
			)
			(number "4"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:PMOS_Substrate"] = r"""
(symbol "Simulation_SPICE:PMOS_Substrate"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 6.35 1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "PMOS_Substrate"
		(at 6.35 -1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 40.64 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_MOSFETs"
		(at 0 -17.78 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "P-channel MOSFET symbol with substrate (bulk) pin"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "PMOS"
		(at 0 -13.97 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "MOS1"
		(at 0 -15.875 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=D 2=G 3=S 4=B"
		(at 0 -12.065 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "mosfet pmos simulation"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "PMOS_Substrate_0_1"
		(polyline
			(pts
				(xy 1.524 1.905) (xy 1.524 -1.905)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 1.524 0) (xy -1.27 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 2.286) (xy 2.032 1.27)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 1.778) (xy 2.54 1.778) (xy 2.54 2.54)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 0.508) (xy 2.032 -0.508)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.032 -1.27) (xy 2.032 -2.286)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 -2.54) (xy 2.54 -1.778) (xy 2.032 -1.778)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 2.921 0)
			(radius 3.0294)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 3.81 0) (xy 2.794 0.381) (xy 2.794 -0.381) (xy 3.81 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 5.08 -2.54) (xy 5.08 0) (xy 2.032 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "PMOS_Substrate_1_1"
		(pin input line
			(at -3.81 0 0)
			(length 2.54)
			(name "G"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "D"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "S"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin input line
			(at 5.08 -5.08 90)
			(length 2.54)
			(name "Bulk"
				(effects
					(font
						(size 0.508 0.508)
					)
				)
			)
			(number "4"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:NJFET"] = r"""
(symbol "Simulation_SPICE:NJFET"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 5.08 1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "NJFET"
		(at 5.08 -1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 5.08 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_JFETs"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "N-JFET transistor, for simulation only"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "NJFET"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "SHICHMANHODGES"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=D 2=G 3=S"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "transistor NJFET N-JFET"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "NJFET_0_1"
		(polyline
			(pts
				(xy 0 0) (xy -1.016 0.381) (xy -1.016 -0.381) (xy 0 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 0.254 1.905) (xy 0.254 -1.905) (xy 0.254 -1.905)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.27 0)
			(radius 2.8194)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 2.54) (xy 2.54 1.397) (xy 0.254 1.397)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 -2.54) (xy 2.54 -1.27) (xy 0.254 -1.27)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "NJFET_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 5.334)
			(name "G"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "D"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "S"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""

LIB_SYMBOLS["Simulation_SPICE:PJFET"] = r"""
(symbol "Simulation_SPICE:PJFET"
	(pin_numbers
		(hide yes)
	)
	(pin_names
		(offset 0)
	)
	(exclude_from_sim no)
	(in_bom yes)
	(on_board yes)
	(property "Reference" "Q"
		(at 5.08 1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Value" "PJFET"
		(at 5.08 -1.27 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(justify left)
		)
	)
	(property "Footprint" ""
		(at 5.08 2.54 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Datasheet" "https://ngspice.sourceforge.io/docs/ngspice-html-manual/manual.xhtml#cha_JFETs"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Description" "P-JFET transistor, for simulation only"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Device" "PJFET"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Type" "SHICHMANHODGES"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "Sim.Pins" "1=D 2=G 3=S"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(property "ki_keywords" "transistor PJFET P-JFET"
		(at 0 0 0)
		(effects
			(font
				(size 1.27 1.27)
			)
			(hide yes)
		)
	)
	(symbol "PJFET_0_1"
		(polyline
			(pts
				(xy -1.143 0) (xy -0.127 0.381) (xy -0.127 -0.381) (xy -1.143 0)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type outline)
			)
		)
		(polyline
			(pts
				(xy 0.254 1.905) (xy 0.254 -1.905) (xy 0.254 -1.905)
			)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(circle
			(center 1.27 0)
			(radius 2.8194)
			(stroke
				(width 0.254)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 2.54) (xy 2.54 1.397) (xy 0.254 1.397)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
		(polyline
			(pts
				(xy 2.54 -2.54) (xy 2.54 -1.27) (xy 0.254 -1.27)
			)
			(stroke
				(width 0)
				(type default)
			)
			(fill
				(type none)
			)
		)
	)
	(symbol "PJFET_1_1"
		(pin input line
			(at -5.08 0 0)
			(length 5.334)
			(name "G"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "2"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 5.08 270)
			(length 2.54)
			(name "D"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "1"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
		(pin passive line
			(at 2.54 -5.08 90)
			(length 2.54)
			(name "S"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
			(number "3"
				(effects
					(font
						(size 1.27 1.27)
					)
				)
			)
		)
	)
	(embedded_fonts no)
)
"""
