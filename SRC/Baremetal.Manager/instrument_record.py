# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""InstrumentRecord: one discovered instrument and its container state.

Split out of instrument_launcher.py (ROAD-3756); re-exported from it.
"""
from __future__ import annotations

import dataclasses
from typing import List

from instrument_identity import now_iso



@dataclasses.dataclass
class InstrumentRecord:
    """One discovered instrument and its container state."""

    device_id: str
    family: str
    model: str
    make: str
    resource: str
    serial: str = ""
    # WHICH PROTOCOL FOUND IT, kept because it is the TYPE of last resort: a
    # Chromecast is not a bench instrument and will never answer *IDN?, but
    # `chromecast` is a true thing to call it and "Generic" never was.
    protocol: str = ""
    status: str = "discovered"  # discovered, online, offline, unresponsive
    write_topic: str = ""
    read_topic: str = ""
    first_seen: str = dataclasses.field(default_factory=now_iso)
    last_seen: str = dataclasses.field(default_factory=now_iso)
    container_name: str = ""
    container_id: str = ""
    container_status: str = "unlaunched"  # unlaunched, running, stopped, error
    last_error: str = ""
    mounts: List[str] = dataclasses.field(default_factory=list)
    # WHAT IT WAS VERIFIED AS. The MAC is only ever recorded from a verifying
    # sighting (the device said so, or ARP at its IP while it was proven
    # present) — never from a retained replay — so an ARP match later is a
    # re-verification rather than a tautology.
    mac: str = ""
    uuid: str = ""

    def as_dict(self) -> dict:
        return dataclasses.asdict(self)
