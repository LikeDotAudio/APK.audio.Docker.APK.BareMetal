#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""📡 The one broker candidate list, for every chain on this node that has to find one.

A RE-EXPORT SINCE 2026-10-30 (W06 / MANAGER.Docktor IMPROVEMENTS #1): the list,
its two opt-ins and the posture line moved verbatim into the contract,
`apkaudio_contracts.broker_candidates`, so DockTor and this node import one copy
instead of DockTor reaching into this file. The rules below are that module's;
they are kept here because this is where the node's callers read them.

Owns: the candidate order, and the two opt-ins that guard it. `candidates()`
puts the configured broker first and the loopback next; `public_brokers_allowed()`
reads the operator's `APK_ALLOW_PUBLIC_BROKERS`; `describe_posture()` prints in
one line what a given run may reach.

Must not: fall back to a public broker on its own. A public entry requires the
CALLER to pass `allow_public` AND the operator to have set that variable — both,
never either. The probes pass neither, so no environment can put host names,
hardware inventory or six-axis desk telemetry onto an unauthenticated bus anyone
may also subscribe to. A local broker being down is not a reason to disclose; it
is the moment nobody is watching. The ruling is PLAN-06.01 and PLAN-101.01, and
`Storage:MQTT/mqtt_agent.py` states the same posture at its own call site.

Must not: be copied into a caller. A chain holding its own list is a list that
can order the loopback behind a public broker while this one does not, and
`find_working_broker()` publishes to the first socket that answers.

Non-obvious constraints:
  · `public_first=True` REORDERS a list it cannot add to. It applies only where
    both opt-ins have already admitted public entries, so the one caller that
    wants it — DockTor, whose report must reach a page hosted off
    this bench — cannot use it to introduce a broker the two gates refused.
  · `include_loopback=False` is for a caller INSIDE A CONTAINER, where
    127.0.0.1 is the container and not the bench. It is honoured only when
    `configured` names somewhere else to go, so the list is never empty and a
    container nobody told where the broker is still spends its refusal locally.
  · `grep -rn APK_ALLOW_PUBLIC_BROKERS` and `grep -rn public_first` are each the
    complete list of chains that can reach a broker this shop does not own.
"""

import os
import sys

try:  # the node: node_paths knows where contracts/python is
    import node_paths
    node_paths.contracts_on_path()
except Exception:  # noqa: BLE001 — a caller that copied only this file
    _here = os.path.dirname(os.path.abspath(__file__))
    for _up in range(2, 6):
        _candidate = os.path.join(_here, *([".."] * _up), "contracts", "python")
        if os.path.isdir(os.path.join(_candidate, "apkaudio_contracts")):
            sys.path.insert(0, os.path.abspath(_candidate))
            break

from apkaudio_contracts.broker_candidates import (  # noqa: E402,F401
    ALLOW_PUBLIC_ENVIRONMENT,
    LOOPBACK_BROKER,
    PUBLIC_MQTT_BROKERS,
    candidates,
    describe_posture,
    public_brokers_allowed,
)
