#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🧪 SIMULATION: TEST THE TEST (test_the_test.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

A simulation that only draws a waveform tells you nothing about whether the
*measurement you are about to make on real hardware* is a valid measurement.
This module turns a Plant into a set of numeric limits, evaluates them, and
emits a verdict record that a real interface test can be graded against.

Why this step exists, concretely:

    The research prototype's 30x30 matrix simulated cleanly, ran for 11 minutes
    across 10,900 crosspoints, and reported the routed signal arriving at the
    destination at full amplitude. It also reported the signal arriving at full
    amplitude with EVERY crosspoint open, because no output node was terminated.
    A waveform plot looked correct in both cases.

    One isolation limit -- "with all crosspoints open, the destination must read
    at least 60 dB down" -- catches that in under a second. That is what testing
    the test means: prove the rig can tell a pass from a fail before you trust it
    to grade hardware.

Each Limit is checked against a simulated result. The same Limit objects are
what a bench measurement should later be graded against, so the predicted and
the observed number are compared on identical terms.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass, field
from typing import Callable, Dict, List, Optional

from ngspice_run import Result, run_netlist
from signal_path import Plant


# =============================================================================
# Limits
# =============================================================================

@dataclass
class Limit:
    """
    One numeric expectation.

    `metric` names how the value is derived; `lo`/`hi` bound it (either may be
    None for a one-sided limit). Units are dB for gain/isolation, volts for
    level, hertz for bandwidth.
    """

    name: str
    metric: str                     # gain_decibels | isolation_db | peak_v | rms_v
    out: str                        # signal name, e.g. "v(mon_in)"
    ref: str = ""                   # reference signal for ratio metrics
    lo: Optional[float] = None
    hi: Optional[float] = None
    cp_id: str = ""                 # plant capture point this limit belongs to

    def evaluate(self, result: Result) -> "Verdict":
        try:
            if self.metric == "gain_decibels":
                value = result.gain_decibels(self.out, self.ref)
            elif self.metric == "isolation_db":
                # Isolation is reported positive-down: 60 means 60 dB of rejection.
                value = -result.gain_decibels(self.out, self.ref)
            elif self.metric == "peak_v":
                value = result.peak(self.out)
            elif self.metric == "rms_v":
                value = result.rms(self.out)
            else:
                raise ValueError(f"unknown metric {self.metric!r}")
        except KeyError as exc:
            return Verdict(self, float("nan"), False,
                           f"signal {exc.args[0]!r} not in results")

        reasons = []
        if self.lo is not None and not value >= self.lo:
            reasons.append(f"{value:.2f} < min {self.lo:.2f}")
        if self.hi is not None and not value <= self.hi:
            reasons.append(f"{value:.2f} > max {self.hi:.2f}")
        # An infinite isolation is a pass, but a NaN never is.
        if math.isnan(value):
            reasons.append("value is NaN")
        return Verdict(self, value, not reasons, "; ".join(reasons))


@dataclass
class Verdict:
    limit: Limit
    value: float
    passed: bool
    reason: str = ""

    def as_dict(self) -> Dict:
        return {
            "limit": self.limit.name,
            "capture_point": self.limit.cp_id,
            "metric": self.limit.metric,
            "signal": self.limit.out,
            "reference": self.limit.ref,
            "value": None if math.isnan(self.value) else self.value,
            "min": self.limit.lo,
            "max": self.limit.hi,
            "result": "PASS" if self.passed else "FAIL",
            "reason": self.reason,
        }


# =============================================================================
# A Case = one plant configuration plus the limits that must hold in it
# =============================================================================

@dataclass
class Case:
    """
    One state of the plant. `setup` mutates the Plant (throws routes, pulls
    patches) before the run; `limits` are what must be true afterwards.
    """

    name: str
    setup: Callable[[Plant], None]
    limits: List[Limit] = field(default_factory=list)


@dataclass
class Report:
    meta: Dict
    cases: List[Dict] = field(default_factory=list)

    @property
    def passed(self) -> bool:
        return all(c["result"] == "PASS" for c in self.cases)

    def as_dict(self) -> Dict:
        return {
            "meta": self.meta,
            "result": "PASS" if self.passed else "FAIL",
            "cases": self.cases,
        }

    def to_json(self, indent: int = 2) -> str:
        return json.dumps(self.as_dict(), indent=indent)

    def to_text(self) -> str:
        out = [f"TEST THE TEST -- {self.meta.get('title', 'plant')}"]
        for k, v in self.meta.items():
            if k != "title":
                out.append(f"  {k:<12} {v}")
        out.append("")
        for case in self.cases:
            out.append(f"[{case['result']}] {case['name']}")
            for v in case["verdicts"]:
                bounds = []
                if v["min"] is not None:
                    bounds.append(f">= {v['min']:g}")
                if v["max"] is not None:
                    bounds.append(f"<= {v['max']:g}")
                value = "nan" if v["value"] is None else f"{v['value']:.2f}"
                cp = f" {v['capture_point']}" if v["capture_point"] else ""
                out.append(f"    {v['result']:4s}{cp} {v['limit']:<28} "
                           f"{value:>9}  ({' '.join(bounds) or 'no bound'})"
                           + (f"  -- {v['reason']}" if v["reason"] else ""))
            out.append("")
        out.append("OVERALL: " + ("PASS" if self.passed else "FAIL"))
        return "\n".join(out)


def run_cases(plant: Plant, cases: List[Case], workdir: str = "out") -> Report:
    """
    Run each Case against the plant and collect verdicts.

    The plant is mutated in place by each setup, so cases must set every control
    they depend on rather than relying on what a previous case left behind.
    """
    meta = {"title": plant.title, **plant.meta.as_dict()}
    report = Report(meta=meta)

    for case in cases:
        case.setup(plant)
        plant.solve_states()
        netlist = plant.to_netlist(csv_out=f"{_slug(case.name)}.csv")
        result = run_netlist(netlist, workdir=workdir, name=_slug(case.name))
        verdicts = [lim.evaluate(result) for lim in case.limits]
        report.cases.append({
            "name": case.name,
            "rows": len(result),
            "result": "PASS" if all(v.passed for v in verdicts) else "FAIL",
            "verdicts": [v.as_dict() for v in verdicts],
        })
    return report


def _slug(s: str) -> str:
    return "".join(c if c.isalnum() else "_" for c in s.lower()).strip("_")[:48]
