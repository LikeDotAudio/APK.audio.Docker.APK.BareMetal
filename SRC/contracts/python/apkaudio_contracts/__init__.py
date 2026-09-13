# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
apkaudio_contracts — The Python binding of @apkaudio/contracts.

Provides topic building, mailbox validation, retain-flag rules, and LWT heartbeat payload generation.
"""

from .topics import (
    ROOT,
    DIR_INCOMING,
    DIR_OUTGOING,
    INCOMING_RETAINED,
    INCOMING_SAMPLED,
    OUTGOING_ONESHOT,
    OUTGOING_SETPOINT,
    retains,
)
from .baremetal_io import (
    module_incoming,
    module_outgoing,
    device_incoming,
    device_outgoing,
    module_inbox,
    module_wildcard,
)
from .agent_state import AgentState
from .heartbeat import create_heartbeat

__all__ = [
    "ROOT",
    "DIR_INCOMING",
    "DIR_OUTGOING",
    "INCOMING_RETAINED",
    "INCOMING_SAMPLED",
    "OUTGOING_ONESHOT",
    "OUTGOING_SETPOINT",
    "retains",
    "module_incoming",
    "module_outgoing",
    "device_incoming",
    "device_outgoing",
    "module_inbox",
    "module_wildcard",
    "AgentState",
    "create_heartbeat",
]
