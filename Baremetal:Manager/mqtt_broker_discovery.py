#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
📡 APK:BareMetal shared MQTT broker discovery (mqtt_broker_discovery.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)
Location: APK:BareMetal/mqtt_broker_discovery.py

One candidate list, for every chain in this tree that has to find a broker.

Why this file exists at all
---------------------------
`cargo_workspace.py`, `Monitor Probes/SpaceNavigator/spacenavigator_probe.py`
and `Monitor Probes/Linux Desktop Monitor/linux_desktop_monitor.py` each
carried their own copy of the same constant. The copies were not the same:

  · `cargo_workspace.py` listed the loopback FOURTH of four, behind three
    public brokers, and `find_working_broker()` returns the first socket that
    answers — so on any bench with an internet route it published to
    test.mosquitto.org and never reached the mosquitto listening on that very
    machine.
  · the two probes already had the configured broker and the loopback ahead of
    the public entries, so the ordering was never their defect. Theirs was the
    tail: a local mosquitto that is merely DOWN sent host names, hardware
    inventory, disk and network telemetry and six-axis input from a puck on a
    desk to an unauthenticated broker anyone may also publish into.

Three copies that had already drifted as a class is the argument for one list.
`MQTT Data base/mqtt_agent.py` states the posture this module implements:

    No public fallback. This agent used to try test.mosquitto.org,
    broker.hivemq.com and broker.emqx.io FIRST and reached the internet on
    every start while a mosquitto was listening on loopback; failing over to a
    public unauthenticated broker turns a local outage into a disclosure.

The outage is exactly the moment nobody is watching. See PLAN-06.01, PLAN-101.01.

The contract
------------
`candidates()` puts the local broker first, unless a caller asks `public_first`
— which reorders a list it cannot add to (see `candidates()`). Public brokers
are not in the list unless the CALLER asks (`allow_public=True`) AND the
operator typed the opt-in (`APK_ALLOW_PUBLIC_BROKERS`). Both, not either: the
probes pass no `allow_public`, so no environment can put a probe on a public bus.
"""

import os

# The opt-in. One name, so `grep -rn APK_ALLOW_PUBLIC_BROKERS` finds every
# chain that can reach a broker this shop does not own.
ALLOW_PUBLIC_ENVIRONMENT = "APK_ALLOW_PUBLIC_BROKERS"

LOOPBACK_BROKER = ("127.0.0.1", 1883, "Local Loopback Broker")

# Kept rather than deleted: a bench that WANTS a remote broker is a real case.
# It just has to be typed, once, on purpose.
PUBLIC_MQTT_BROKERS = [
    ("test.mosquitto.org", 1883, "Eclipse Mosquitto Public Broker"),
    ("broker.hivemq.com", 1883, "HiveMQ Public Broker"),
    ("broker.emqx.io", 1883, "EMQX Public Broker"),
]


def public_brokers_allowed():
    """True only where the operator opted in with APK_ALLOW_PUBLIC_BROKERS."""
    return os.environ.get(ALLOW_PUBLIC_ENVIRONMENT, "").strip().lower() in ("1", "true", "yes", "on")


def candidates(configured=None, allow_public=False, include_loopback=True,
               public_first=False):
    """The broker candidate list, local first.

    `configured` is an optional (host, port) from a config.ini — it goes ahead of
    the loopback, because a shop that named its own broker meant it. It is
    dropped when it IS the loopback, so the list never tests the same socket
    twice under two labels.

    `include_loopback=False` is the one exception to "local first, always", and
    only a caller INSIDE A CONTAINER may ask for it: 127.0.0.1 there is the
    container, not the bench, so the loopback is a socket that cannot ever
    answer and every publish spends a connection refusal on it. It is ignored
    unless `configured` names somewhere else to go — a container nobody told
    where the broker is keeps the loopback, because then the refusal is the
    true report of that, and the list is never empty.

    Public brokers are appended only when the caller allows them and the
    operator opted in. A caller that never passes `allow_public` can never
    reach a public broker, whatever the environment says.

    `public_first=True` PREPENDS them instead — the ordering this file was
    written to prevent, offered back to the one caller that wants it: the
    Container Manager, whose report is meant to reach a page hosted off this
    bench whether or not a broker is up on it. `report.py` states that case at
    its call site, and `grep -rn public_first` is the whole list of chains that
    publish to a stranger's broker before their own.

    It changes nothing unless both opt-ins have already put public brokers in
    the list, so it can reorder and cannot introduce one.
    """
    found = [LOOPBACK_BROKER]
    if configured:
        host, port = configured[0], int(configured[1])
        if (host, port) != (LOOPBACK_BROKER[0], LOOPBACK_BROKER[1]):
            found.insert(0, (host, port, "Configured Broker"))
            if not include_loopback:
                found.remove(LOOPBACK_BROKER)

    if allow_public and public_brokers_allowed():
        # PREPEND, not insert-at-0-in-a-loop: the public entries keep their own
        # order relative to each other either way round, so a reader comparing
        # the two orders is comparing one thing and not two.
        found = (PUBLIC_MQTT_BROKERS + found) if public_first else (found + PUBLIC_MQTT_BROKERS)
    return found


def describe_posture(allow_public=False, public_first=False):
    """One line for a probe's banner: what this run may and may not reach."""
    if allow_public and public_brokers_allowed():
        if public_first:
            return (f"PUBLIC FIRST, local second; public brokers ENABLED by "
                    f"{ALLOW_PUBLIC_ENVIRONMENT}")
        return f"local first; public brokers ENABLED by {ALLOW_PUBLIC_ENVIRONMENT}"
    if allow_public:
        return f"local only (set {ALLOW_PUBLIC_ENVIRONMENT}=1 to allow public brokers)"
    return "local only; this chain has no public fallback by design"
