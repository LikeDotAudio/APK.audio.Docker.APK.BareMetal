# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""One retained JSON object per VISA device, read into a discovery record.

Split out of instrument_launcher.py (ROAD-3756); re-exported from it.
"""
from __future__ import annotations

import json
from typing import List, Optional, Tuple

from instrument_identity import _text, is_ignored_device, usable_serial
from trust_decay import ABSENT_STATUSES, document_is_fresh


# ONE RETAINED OBJECT PER VISA DEVICE. The hunter now publishes the whole
# device as a JSON object on .../visa/Device/<Type>/<Model>/<DevId> (eight
# segments) instead of one leaf per field; an EMPTY payload there means gone.
# Same announcing rule as the leaves: only resource or raw_idn may create.
_META_DEV_IDS = {"event", "status", "lifecycle", "channels", "n-a", "state", "device", ""}
_NOT_FAMILIES = ("all_discovered", "alldiscovered", "all-discovered", "connectionmap")


def visa_device_object(parts: List[str], payload: str, retained: bool = False,
                       now: Optional[float] = None) -> Optional[Tuple[dict, bool]]:
    """(info, allow_create) for a VISA device-object topic, else None.

    None means "not an object" — the caller keeps its leaf handling. An empty
    payload yields an offline update that never creates.

    info["_verified"] says whether THIS document proves the device present
    now: connected == "1", no absent status, and either received live or
    stamped fresh (see document_is_fresh). A retained replay is history.
    """
    if len(parts) != 8 or parts[3] != "visa":
        return None
    family, model, dev_id = parts[5], parts[6], parts[7]
    if family.lower() in _NOT_FAMILIES or dev_id.lower() in _META_DEV_IDS or dev_id.isdigit():
        return None
    if is_ignored_device(dev_id, "visa"):
        return None
    node = "/".join(parts)
    lookup_id = f"{model.lower()}-{dev_id.lower()}" if (dev_id.lower().startswith("dev") and model) else dev_id
    info = {"id": lookup_id, "family": family, "model": model, "protocol": "visa", "raw_dev": dev_id,
            "write_topic": f"{node}/Write", "read_topic": f"{node}/Read", "_verified": False}
    if not payload.strip():
        info["status"] = "offline"
        return info, False
    try:
        obj = json.loads(payload)
    except ValueError:
        return None
    if not isinstance(obj, dict):
        return None
    doc = {k: _text(v) for k, v in obj.items()}
    resource = doc.get("resource", "")
    if resource:
        info["resource"] = resource
        info["ip"] = resource
    for src, dst in (("manufacturer", "make"), ("model", "model"), ("serial", "serial"),
                     ("uuid", "uuid"), ("hostname", "hostname"), ("mac", "mac"),
                     ("presence_topic", "presence_topic")):
        if doc.get(src):
            info[dst] = doc[src]
    # NO SERIAL OF ITS OWN ("0"): the operator's declared asset tag is the one
    # the VISA hunter files it under (apkaudio_visa::asset_tags), so the record
    # — and APK_INSTRUMENT_DEVICE_ID — carry the same id as its presence.
    if not usable_serial(doc.get("serial")) and usable_serial(doc.get("asset_tag")):
        info["serial"] = doc["asset_tag"]
    if not family and doc.get("device_type"):
        info["family"] = doc["device_type"]
    if "connected" in doc:
        info["status"] = "online" if doc["connected"] == "1" else "offline"
    # The hunter's heartbeat re-*IDN?s by resource and says so here when the
    # instrument stops answering: that is the device NOT being there.
    if doc.get("status", "").lower() in ABSENT_STATUSES or doc.get("reachable") == "0":
        info["status"] = "offline"
    present = doc.get("connected") == "1" and info.get("status") != "offline"
    info["_verified"] = present and (not retained or document_is_fresh(doc, now))
    return info, bool(resource or doc.get("raw_idn"))
