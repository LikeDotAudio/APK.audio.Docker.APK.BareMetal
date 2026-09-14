# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Topic constants and retain rules for APK.audio bus framing."""

ROOT = "APK.audio"

DIR_INCOMING = "incoming"
DIR_OUTGOING = "outgoing"
DIRECTIONS = (DIR_INCOMING, DIR_OUTGOING)

# Retained conclusions (Item -> Bus)
INCOMING_RETAINED = (
    "state",
    "detail",
    "interface",
    "selftest",
    "selftest_result",
    "selftest_report",
)

# Un-retained samples (Item -> Bus)
INCOMING_SAMPLED = ("telemetry", "discovered")

# Un-retained gestures (Bus -> Item)
OUTGOING_ONESHOT = ("command", "selftest_run")

# Retained setpoints (Bus -> Item)
OUTGOING_SETPOINT = ("enable", "selftest")


def retains(direction: str, leaf: str) -> bool:
    """Return True if leaf in direction MUST be published with MQTT retain=True."""
    if direction == DIR_INCOMING:
        if leaf in INCOMING_RETAINED:
            return True
        if leaf in INCOMING_SAMPLED:
            return False
        raise ValueError(f"Unknown incoming leaf: {leaf}")
    elif direction == DIR_OUTGOING:
        if leaf in OUTGOING_SETPOINT:
            return True
        if leaf in OUTGOING_ONESHOT:
            return False
        raise ValueError(f"Unknown outgoing leaf: {leaf}")
    else:
        raise ValueError(f"Unknown direction: {direction}")
