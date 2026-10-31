// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Discovered mirror's STATUS source — the retained presence documents at
//! `APK.audio/Discovery/{protocol}/{deviceId}`. PLAN-3318.01.
//!
//! Owns: reading those documents and the links that join them to table rows,
//! and folding the answer into each row before anything draws it. Must not:
//! re-derive liveness from a hunter's own fields when a presence document
//! speaks for the row — that is the second opinion this file retires.
//!
//! WHY A LINK AND NOT A MATCH. A presence document is status only —
//! `lastOnline`, `lastOffline`, `lastDiscovered` — with no make, model or
//! address, so nothing in it says which row it is about. The tracker in
//! `apk-plugin-runner::presence` writes `{hunter prefix}/presence_topic` = the
//! Discovery topic once per device per process, and a row finds its status by
//! its own `_topic_prefix`, or the nearest parent that has a link (a RAVENNA
//! stream row under the host its presence is kept for).
//!
//! A row nothing links keeps the hunter's own `last_online` reading, as before.

use apkaudio_contracts::discovery_presence::{self, DiscoveryPresence};
use apkaudio_contracts::time::unix_ms_from_iso;

use super::{Collected, State};

/// The presence family. Everything under it is a document or a retraction.
/// Built from the contract's `discovery` family (BM-06): `APK.audio/Discovery/`.
pub static PRESENCE_ROOT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let all = apkaudio_contracts::topics::discovery_wildcard(None).expect("the family root");
    all.strip_suffix('#').map(str::to_string).unwrap_or(all)
});
/// The leaf the tracker writes under a hunter's `Device/…` prefix.
pub const LINK_LEAF: &str = "presence_topic";
/// The subscription that brings both documents in. The links ride on the
/// mirror's existing `System/Protocols/#`.
/// `APK.audio/System/Protocols/` — the protocol family's root, from the contract.
static PROTOCOLS_ROOT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let all = apkaudio_contracts::topics::protocols_wildcard();
    all.strip_suffix('#').map(str::to_string).unwrap_or(all)
});
pub static SUBSCRIPTION: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("{}+/+", *PRESENCE_ROOT));

/// Row fields this file adds. Hidden from the columns; read by `row_state` and
/// `rows_for`.
pub const STATE_FIELD: &str = "_presence";
pub const ONLINE_FIELD: &str = "_presence_last_online";
pub const OFFLINE_FIELD: &str = "_presence_last_offline";

/// Take a presence document or a link. `true` when the topic was one of those,
/// so `ingest` stops there — a link is not a device field, and a document is
/// not a device row.
pub fn ingest(state: &mut State, topic: &str, payload: &str) -> bool {
    if topic.starts_with(PRESENCE_ROOT.as_str()) {
        match discovery_presence::parse(payload.as_bytes()) {
            Some(doc) => {
                state.presence.insert(topic.to_string(), doc);
            }
            // A retraction, or a v1 DeviceRecord (MIDI, VISA) that is not a
            // status statement: either way there is no presence to read here.
            None => {
                state.presence.remove(topic);
            }
        }
        return true;
    }
    if let Some(prefix) = topic.strip_suffix(&format!("/{LINK_LEAF}")) {
        if topic.starts_with(PROTOCOLS_ROOT.as_str()) {
            let target = payload.trim();
            if target.is_empty() {
                state.presence_links.remove(prefix);
            } else {
                state.presence_links.insert(prefix.to_string(), target.to_string());
            }
            return true;
        }
    }
    false
}

/// The presence document for a row's prefix: its own link, or the nearest
/// parent's, never climbing above the protocol's `Device` level.
fn document_for<'a>(state: &'a State, prefix: &str) -> Option<&'a DiscoveryPresence> {
    let mut at = prefix;
    loop {
        if let Some(topic) = state.presence_links.get(at) {
            return state.presence.get(topic);
        }
        let (parent, _) = at.rsplit_once('/')?;
        if parent.ends_with("/Device") {
            return None;
        }
        at = parent;
    }
}

/// Fold each linked row's status into its fields. Called on the snapshot, so
/// the panels, the live tables and the watcher's fingerprint all read it.
pub fn fold(collected: &mut Collected, state: &State) {
    for blocks in collected.values_mut() {
        for fields in blocks.values_mut() {
            let Some(doc) = fields.get("_topic_prefix").and_then(|p| document_for(state, p)) else {
                continue;
            };
            let word = if discovery_presence::is_online(doc) { "online" } else { "offline" };
            fields.insert(STATE_FIELD.to_string(), word.to_string());
            let online = doc.last_online.as_ref().map(|s| s.to_string());
            let offline = doc.last_offline.as_ref().map(|s| s.to_string());
            for (key, stamp) in [(ONLINE_FIELD, online), (OFFLINE_FIELD, offline)] {
                match stamp {
                    Some(s) => fields.insert(key.to_string(), s.to_string()),
                    None => fields.remove(key),
                };
            }
        }
    }
}

/// An RFC 3339 stamp as unix seconds, for the renderers that already speak
/// them.
pub fn unix_secs(iso: &str) -> Option<f64> {
    unix_ms_from_iso(iso).map(|ms| ms as f64 / 1000.0)
}

#[cfg(test)]
#[path = "presence_status_tests.rs"]
mod tests;
