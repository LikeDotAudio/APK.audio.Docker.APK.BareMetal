Hi Anthony. You have a few great options for running SPICE simulations on Linux, depending on whether you prefer a quick command-line tool, a full open-source GUI, or running the industry-standard Windows software.

Here is a breakdown of the three best approaches:

## 1. The Native Command Line: Ngspice

Ngspice is an open-source, mixed-level, mixed-signal circuit simulator that runs natively on Linux. It is incredibly fast and perfect if you prefer working directly with SPICE netlists (`.cir` files).

**To install on Debian/Ubuntu-based systems:**

```bash
sudo apt update
sudo apt install ngspice

```

**To run a simulation:**
Navigate to the directory containing your netlist and run:

```bash
ngspice your_circuit.cir

```

*Tip: Once inside the interactive prompt, you can type `run` to execute the simulation and `plot` to graph your nodes (e.g., `plot v(out)`).*

---

## 2. The Native GUI: KiCad (with built-in Ngspice)

If you want to draw schematics visually rather than writing text netlists, **KiCad** is the premier open-source electronics design suite for Linux. It uses Ngspice under the hood for its simulation engine.

**To install:**

```bash
sudo apt install kicad

```

Once installed, you can open the Schematic Editor, place your components (make sure to assign SPICE models to them), and use the built-in **Inspect > Simulator** tool to run AC, DC, and Transient analyses directly from your drawing.

---

## 3. The Industry Standard: LTspice (via WINE)

Analog Devices does not make a native Linux version of LTspice, but it runs flawlessly on Linux using WINE (a Windows compatibility layer). Most engineers actually prefer this route because LTspice's solver is so highly optimized.

1. **Install WINE:** Required to run Windows applications.
Open your terminal and run `sudo apt install wine` (or your distribution's equivalent).


2. **Download the LTspice installer:**
Head to the Analog Devices website and download the standard Windows installer (usually a `.msi` or `.exe` file).


3. **Run the installer through WINE:**
In your terminal, navigate to your Downloads folder and execute the installer with WINE:

```bash
wine LTspice64.msi

```


4. **Launch LTspice:**
Once installed, you should be able to launch it from your standard Linux application menu, or by running `wine ~/.wine/drive_c/Program\ Files/LTC/LTspiceXVII/XVIIx64.exe`.