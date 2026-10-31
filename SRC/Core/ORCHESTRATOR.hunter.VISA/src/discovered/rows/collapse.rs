// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One box, one row: the ghost collapse for categories whose agents can key
//! one device under two retained names.

use std::collections::BTreeMap;

use apkaudio_contracts::presence;

use crate::discovered::Fields;

/// Categories whose rows are collapsed to one per physical box before drawing.
///
/// Only `appletv` today, and deliberately only `appletv`: NMOS merges on
/// host+port and printers on the Bonjour UUID, neither of which a device can
/// change its mind about mid-discovery. See `collapse_by_identity`.
pub(in crate::discovered) const COLLAPSE_BY_IDENTITY: [&str; 1] = ["appletv"];

/// One box, one row — whatever the broker is still holding.
///
/// GHOSTS. A retained topic keyed on a name the device has stopped answering to
/// is a row nothing will ever retract — one Apple TV on `44.44.44.150` appears
/// as both `…/Device/Living_Room` and `…/Device/Living-Room_local` because
/// `_sleep-proxy._udp` and `_raop._tcp` answer with different spellings during
/// discovery. Agents key on the hostname and retract the names they watched a
/// host advertise, which stops new ghosts; it cannot clear a key no live device
/// will claim again, and a long-running broker holds those.
///
/// So the mirror collapses defensively, on the same identity
/// `load_snapshots_from_disk` uses on cold start: the address the device answers
/// on plus the model it says it is. Newest `last_online` wins — the ghost is by
/// definition the spelling that stopped being updated — and the winning row
/// brings its own `_topic_prefix`, so `GO` opens the console the live topics are
/// actually on. A row missing either half of the identity is LEFT ALONE: merging
/// on a guess would take a real device off the table.
pub(in crate::discovered) fn collapse_by_identity(rows: Vec<Fields>) -> Vec<Fields> {
    let identity = |row: &Fields| -> Option<String> {
        let addresses = row.get("addresses").map(|v| v.trim()).unwrap_or("");
        let model_id = row.get("model_id").map(|v| v.trim()).unwrap_or("");
        if addresses.is_empty() || model_id.is_empty() {
            return None;
        }
        // Unit separator: neither an address list nor a model id contains one,
        // so no pair of fields can spell another pair's identity.
        Some(format!("{addresses}\u{1f}{model_id}"))
    };

    // A row with no timestamp loses to one that has any, and two rows with none
    // keep the first — which is the block order, and `Blocks` is a BTreeMap.
    //
    // A row an agent is currently asserting beats every stamp, however fresh
    // the stamp reads. `-1` sorts BELOW every real timestamp as a number, so
    // comparing the raw field would hand the seat to exactly the ghost this
    // function exists to drop — the spelling that stopped being updated is the
    // one still carrying a big number. Live first, then arrival order among the
    // live, then the stamp among the dead.
    let answered_at = |row: &Fields| -> (u8, f64) {
        let raw = row.get("last_online").map(|v| v.trim()).unwrap_or("");
        if presence::is_online_now(raw) {
            let since = row
                .get("online_since")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .unwrap_or(f64::NEG_INFINITY);
            return (1, since);
        }
        (0, raw.parse::<f64>().unwrap_or(f64::NEG_INFINITY))
    };

    let mut kept: Vec<Fields> = Vec::with_capacity(rows.len());
    let mut seat: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        match identity(&row) {
            None => kept.push(row),
            Some(id) => match seat.get(&id) {
                Some(&taken) => {
                    if answered_at(&row) > answered_at(&kept[taken]) {
                        kept[taken] = row;
                    }
                }
                None => {
                    seat.insert(id, kept.len());
                    kept.push(row);
                }
            },
        }
    }
    kept
}

#[cfg(test)]
#[path = "collapse_tests.rs"]
mod tests;
