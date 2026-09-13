#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🧮 ngspice runner + output parser (ngspice_run.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Runs a netlist through ngspice in batch mode and hands back clean, typed data.

WHY THIS DOES NOT PARSE .print OUTPUT
    The obvious approach -- ".print tran v(a) v(b)", then scan stdout for the
    "Index  time  v(a)" header and read rows until a blank line -- silently
    truncates. ngspice paginates .print output: it re-emits the header, a rule
    line and a blank line roughly every 50 data rows. A parser that stops at
    the first blank line keeps ~50 of 100,000 rows and reports success.

    Verified against ngspice-42 on the research netlist:
    100,014 data rows arrive as ~1,900 separate paginated blocks.

    Two ways out, both implemented here:
      * preferred  -- a .control block with `wrdata`, which writes a plain
                      whitespace-separated table with exactly one header line;
      * fallback   -- parse_print_stream(), which understands pagination and
                      stitches every block back together.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import tempfile
from dataclasses import dataclass
from typing import Dict, Iterator, List, Optional, Sequence, Tuple

NGSPICE = shutil.which("ngspice") or "ngspice"


class NgspiceError(RuntimeError):
    pass


@dataclass
class Result:
    """A parsed transient run: `signals` maps a probe name to its sample list."""

    time: List[float]
    signals: Dict[str, List[float]]
    stdout: str
    netlist_path: str

    def __len__(self) -> int:
        return len(self.time)

    def peak(self, name: str) -> float:
        return max(abs(v) for v in self.signals[name])

    def rms(self, name: str) -> float:
        xs = self.signals[name]
        return (sum(v * v for v in xs) / len(xs)) ** 0.5 if xs else 0.0

    def gain_decibels(self, out: str, ref: str) -> float:
        """Peak-referenced transfer in dB. -inf when the output is truly dead."""
        import math
        number, den = self.peak(out), self.peak(ref)
        if number <= 0 or den <= 0:
            return float("-inf")
        return 20 * math.log10(number / den)


# =============================================================================
# Running
# =============================================================================

def run_netlist(netlist: str, workdir: Optional[str] = None,
                name: str = "deck", timeout: int = 600) -> Result:
    """
    Write `netlist` to disk, run it, and parse the CSV that its wrdata line wrote.

    The deck is expected to contain a `.control ... wrdata <file> ... .endc`
    block. `csv_out` in Plant.to_netlist() controls the filename.
    """
    # Absolute, because ngspice is spawned with cwd=workdir: a relative deck
    # path would be resolved twice and quietly miss.
    workdir = os.path.abspath(workdir or tempfile.mkdtemp(prefix="apk_spice_"))
    os.makedirs(workdir, exist_ok=True)
    deck = os.path.join(workdir, f"{name}.cir")
    with open(deck, "w") as fh:
        fh.write(netlist)

    process = subprocess.run(
        [NGSPICE, "-b", deck],
        cwd=workdir, capture_output=True, text=True, timeout=timeout,
    )
    out = process.stdout + process.stderr

    fatal = [ln for ln in out.splitlines()
             if "Error on line" in ln or "Simulation interrupted" in ln
             or "fatal error" in ln.lower() or "can't open" in ln.lower()]
    if process.returncode != 0 and not fatal:
        fatal = [f"ngspice exited {process.returncode}"] + out.splitlines()[-5:]
    if fatal:
        raise NgspiceError(f"ngspice failed on {deck}:\n" + "\n".join(fatal[:10]))

    csv = _find_wrdata_target(netlist, workdir)
    if csv and os.path.exists(csv):
        time, signals = parse_wrdata(csv)
    else:
        time, signals = parse_print_stream(out)

    if not time:
        raise NgspiceError(
            f"ngspice produced no data rows for {deck}. "
            "Check that the deck has a .control/wrdata block or a .print line."
        )
    return Result(time=time, signals=signals, stdout=out, netlist_path=deck)


def _find_wrdata_target(netlist: str, workdir: str) -> Optional[str]:
    m = re.search(r"^\s*wrdata\s+(\S+)", netlist, re.MULTILINE | re.IGNORECASE)
    return os.path.join(workdir, m.group(1)) if m else None


# =============================================================================
# Parsing -- wrdata (preferred)
# =============================================================================

def parse_wrdata(path: str) -> Tuple[List[float], Dict[str, List[float]]]:
    """
    Two wrdata layouts have to be handled:

      * `set wr_vecnames` + `set wr_singlescale` (what Plant emits) gives a
        header row and one time column:   time  v(a)  v(b)
      * bare `wrdata` gives NO header and repeats the abscissa before every
        signal:                           t v(a) t v(b) t v(c)

    Without wr_vecnames there are no names to recover, so columns fall back to
    col1, col2, ... -- which is why Plant always sets both options.
    """
    with open(path) as fh:
        lines = [ln.strip() for ln in fh if ln.strip()]
    if not lines:
        return [], {}

    header = lines[0].split()
    if _looks_numeric(header):
        # No header: interleaved scale/value pairs.
        column_count = len(header)
        names = [f"col{i // 2 + 1}" for i in range(1, column_count, 2)]
        return _read_rows(lines, 0, column_count, names, lambda i: 2 * i + 1)

    # Header present. Single-scale layout is time + one column per signal.
    names = header[1:]
    return _read_rows(lines, 1, len(header), names, lambda i: i + 1)


def _read_rows(lines, start, width, names, column_of):
    time: List[float] = []
    signals: Dict[str, List[float]] = {n: [] for n in names}
    for ln in lines[start:]:
        parts = ln.split()
        if len(parts) != width or not _looks_numeric(parts):
            continue
        time.append(float(parts[0]))
        for i, n in enumerate(names):
            signals[n].append(float(parts[column_of(i)]))
    return time, signals


def _looks_numeric(parts: Sequence[str]) -> bool:
    try:
        for p in parts:
            float(p)
        return True
    except ValueError:
        return False


# =============================================================================
# Parsing -- .print stream (pagination-aware fallback)
# =============================================================================

_HEADER = re.compile(r"^Index\s+(\S+)\s+(.*)$")


def parse_print_stream(text: str) -> Tuple[List[float], Dict[str, List[float]]]:
    """
    Stitch a paginated ngspice .print table back into one dataset.

    Pagination looks like:

        Index   time            v(a)            v(b)
        --------------------------------------------------------
        0       0.000000e+00    0.000000e+00    0.000000e+00
        ... ~50 rows ...
        <blank>
        <title line>
        Transient Analysis  ...
        --------------------------------------------------------
        Index   time            v(a)            v(b)
        ...

    So: a header line RESETS the column map but never ends the dataset, and a
    blank line means "page break", not "end of data". The naive parser in the
    research prototype treats both as terminal.
    """
    time: List[float] = []
    signals: Dict[str, List[float]] = {}
    names: List[str] = []
    seen_rows = 0

    for raw in text.splitlines():
        line = raw.strip()
        m = _HEADER.match(line)
        if m:
            names = m.group(2).split()
            for n in names:
                signals.setdefault(n, [])
            continue
        if not names or not line or line.startswith("-"):
            continue
        parts = line.split()
        # Index + abscissa + one column per probe
        if len(parts) != len(names) + 2 or not _looks_numeric(parts):
            continue
        try:
            index = int(float(parts[0]))
        except ValueError:
            continue
        # Guard against a duplicated page: indices are monotonic in one run.
        if seen_rows and index < seen_rows - 1:
            continue
        seen_rows = max(seen_rows, index + 1)
        time.append(float(parts[1]))
        for i, n in enumerate(names):
            signals[n].append(float(parts[i + 2]))
    return time, signals


def iter_print_stream(stream: Iterator[str]) -> Iterator[Dict[str, float]]:
    """
    Streaming variant for the WebSocket path: yields one dict per row as lines
    arrive, so a long transient can be graphed while it is still solving.
    Handles pagination exactly as parse_print_stream does.
    """
    names: List[str] = []
    for raw in stream:
        line = raw.strip()
        m = _HEADER.match(line)
        if m:
            names = m.group(2).split()
            continue
        if not names or not line or line.startswith("-"):
            continue
        parts = line.split()
        if len(parts) != len(names) + 2 or not _looks_numeric(parts):
            continue
        row = {"time": float(parts[1])}
        for i, n in enumerate(names):
            row[n] = float(parts[i + 2])
        yield row


if __name__ == "__main__":  # pragma: no cover
    import sys
    if len(sys.argv) < 2:
        print(f"usage: {sys.argv[0]} <netlist.cir>")
        raise SystemExit(2)
    with open(sys.argv[1]) as fh:
        res = run_netlist(fh.read(), name=os.path.basename(sys.argv[1])[:-4])
    print(f"{len(res)} rows, signals: {', '.join(res.signals)}")
    for n in res.signals:
        print(f"  {n:24s} peak={res.peak(n):.6g}  rms={res.rms(n):.6g}")
