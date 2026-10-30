# 🕹️ The SpaceMouse prototype, migrated as pseudocode

**Author:** Anthony P. Kuzub (i @ Like . audio)
**Location:** `APK:BareMetal/Monitor Probes/SpaceNavigator/pseudocode/`
**Migrated from:** `~/Documents/3d Connections - Space Mouse 3dmouse/` — three Rust crates and a
Python launcher, 619 lines of `main.rs` across `usb_mouse_streamer`, `spacemouse_decoder` and
`spacemouse_tui`.

---

## Why pseudocode and not three crates

The prototype works. It finds the puck, claims its interrupt endpoint and prints what comes out,
and the TUI draws it on gauges. None of that is in question, and none of it is what this repository
needs from it.

What it needs is the **knowledge**: which endpoint, which report ids, which byte order, which full
scale, and the shape of the read loop that turns those into six numbers. That knowledge is about
forty lines. The three crates around it are eight hundred lines of `rusb` boilerplate — the same
twelve-line endpoint search copied three times, the same device scan copied three times, the same
manual-selection fallback copied three times — plus a terminal UI that duplicates a window this
shell already knows how to draw.

Migrating the crates would import four copies of every decision. Migrating the pseudocode imports
each decision once, in a form the Python probe already running on this bench can be checked
against, and in a form the next implementation — Rust, Python or otherwise — can be written from
without anybody having to read `rusb`'s documentation to find out what the code was doing.

**And the prototype disagreed with itself.** `spacemouse_tui` scales its gauges against ±356 counts;
`spacenavigator_probe.py` normalises against `FULL_SCALE = 350.0`. Both were measured on the same
puck, neither is a specification, and neither program knew the other existed. That is the exact
failure a literal buried in a `match` arm produces, and it is why every number below is now a
**setting** with a default rather than a constant with a comment — see
`APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/SpaceMouse/settings/space-mouse-settings.js`.

## The four files

| File | From | What it carries |
| :--- | :--- | :--- |
| `01-find-the-puck.pseudo.md` | all three crates, and the probe | Two ways to find the device — USB descriptor scan and the sysfs walk — and why the probe uses the second |
| `02-raw-usb-transport.pseudo.md` | `usb_mouse_streamer` | Claiming the interrupt endpoint and reading frames, with the cost of doing it |
| `03-report-decoder.pseudo.md` | `spacemouse_decoder` | Report ids 0x01/0x02/0x03, little-endian `i16` axes, the button bitmask — and the bug in the CLI's display |
| `04-the-visualiser.pseudo.md` | `spacemouse_tui` | The producer/consumer split, the tick, and what the gauges became |

## Where each piece landed in APK.audio

| Prototype | Lives now as |
| :--- | :--- |
| Device discovery | `find_puck()` in `spacenavigator_probe.py`, and the **Device** group of the configuration page |
| Raw USB transport | Pseudocode only — the probe reads the kernel event node instead. The **Transport** group is where a bench chooses between them |
| Report decoding | Pseudocode only, for the same reason. The **Report map** group carries every number it needs |
| Axis conditioning | The **Axes** group — six axes × ten settings, which the prototype had as one hardcoded divisor |
| The TUI's gauges | `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/SpaceMouse/axes/draw-axis-meters.js`, centre-zero rather than fill-from-left |
| The TUI's event log | The live column of `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/SpaceMouse/mount-space-mouse/mount-space-mouse.js` |
| `run_rust.py`'s menu | Nothing. A menu that asks which of three programs to compile is a menu that exists because there were three programs |

## What is deliberately NOT here

**No `Cargo.toml`, no `rusb` dependency, no third Rust workspace.** `APK:BareMetal/backend/` is
already a Cargo workspace and `APK:Softapps/…/Scanalyzer` is another; a third one carrying a USB
device driver would be a build to keep green for the sake of a program that has been run by hand
about six times.

**No root.** The event node on this machine is world-readable. The raw USB path needs the kernel
driver detached, which takes the puck away from every other program on the machine for as long as
it runs, and the honest place for that is a `plugdev` udev rule and a deliberate choice in the
**Transport** group — not a `sudo` in a launcher script.

**No database.** Nothing here opens SQLite. Everything that contributes to the record does it
through the bus, so the puck is written down by the same bridge that writes every other node.
