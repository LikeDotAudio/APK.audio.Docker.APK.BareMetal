// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Retained panels nobody will ever clear — found on the broker and emptied.
//!
//! `present` clears what its ledger says it published. A ledger can be lost:
//! it lived beside the panel trees until the `gui-frames` volume went
//! (PLAN-3427.01), so every panel the node had published before the move was
//! left retained with nobody listing it. On 2026-11-05 that was ten GPIB
//! instruments — two 54641Ds, the 4263A, seven 661xxA modules, both 3322xAs —
//! all dead, all still showing a tab and a bus prefix (ROAD-3542).
//!
//! So, once per run, after the trust window has passed (`VERIFIED_TTL_SECS`, by
//! when every live box has proved itself again), the mirror's own connection
//! takes a census of the retained `Gui/Panels/+` set (subscribe, wait out the
//! replay, unsubscribe — no second broker client) and empties each panel that is
//!
//! * SIGNED with this node's presenter id and not presented this pass — its own
//!   panel from an earlier run; or
//! * UNSIGNED (written before panels were signed), an instrument panel whose box
//!   (`device.write_topic` under the VISA root) is not verified now on the bus.
//!   Unreachable is dead: no node would present that box, so whoever wrote it,
//!   emptying it is what that node's own pass would do.
//!
//! A panel signed by ANOTHER node is never touched, nor any unsigned panel that
//! is not a VISA instrument (Discovered tables, Cast, NMOS — not this module's
//! to judge). The presenter id is a random token kept in the node's state
//! directory: it names a run's lineage, never a host or an address.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::identity::VISA_TOPIC_ROOT;
use super::present::{ledger_path, panel_topic, PANELS_TOPIC_ROOT};

/// The field every presented panel carries: who presented it.
pub const PRESENTER_FIELD: &str = "presenter";
const PRESENTER_FILE: &str = "presenter-id";

/// This node's presenter id, made once and kept beside the ledger.
pub fn presenter_id(root: &Path) -> String {
    let path = ledger_path(root).with_file_name(PRESENTER_FILE);
    if let Ok(id) = std::fs::read_to_string(&path) {
        let id = id.trim().to_string();
        if !id.is_empty() {
            return id;
        }
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in format!("{nanos}:{}:{:p}", std::process::id(), &path).bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let id = format!("p{hash:016x}");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, &id);
    id
}

/// The keys to empty, from the retained set `{key: payload}`. Pure.
///
/// `keep`: what this pass presents. `live`: the Write topic of every box
/// verified now (`devices_from_collected`).
pub fn orphans(
    retained: &BTreeMap<String, Value>,
    keep: &BTreeSet<String>,
    me: &str,
    live: &BTreeSet<String>,
) -> Vec<String> {
    retained
        .iter()
        .filter(|(key, _)| !keep.contains(*key))
        .filter(|(_, doc)| match doc.get(PRESENTER_FIELD).and_then(Value::as_str) {
            Some(by) => by == me,
            None => {
                let write = doc.pointer("/device/write_topic").and_then(Value::as_str).unwrap_or("");
                let placed = doc.get("placements").and_then(Value::as_array).is_some_and(|p| !p.is_empty());
                placed && write.starts_with(VISA_TOPIC_ROOT.as_str()) && !live.contains(write)
            }
        })
        .map(|(key, _)| key.clone())
        .collect()
}

/// Only what `orphans` reads, so a 37 MB replay is not held whole.
pub fn slim(doc: &Value) -> Value {
    serde_json::json!({
        PRESENTER_FIELD: doc.get(PRESENTER_FIELD).cloned().unwrap_or(Value::Null),
        "device": { "write_topic": doc.pointer("/device/write_topic").cloned().unwrap_or(Value::Null) },
        "placements": if doc.get("placements").and_then(Value::as_array).is_some_and(|p| !p.is_empty()) { serde_json::json!([1]) } else { serde_json::json!([]) },
    })
}

/// The retained panels a census is collecting (`discovered::mirror` routes
/// `Gui/Panels/+` here while one runs), and when the last one arrived.
#[derive(Default)]
pub struct Census {
    pub panels: BTreeMap<String, Value>,
    pub last: Option<Instant>,
}

impl Census {
    /// One message off the mirror's socket. Only RETAINED, non-empty panels
    /// count: a live forward of our own publish is not the broker's set.
    pub fn take(&mut self, topic: &str, payload: &[u8], retain: bool) {
        self.last = Some(Instant::now());
        let Some(key) = topic.strip_prefix(PANELS_TOPIC_ROOT).and_then(|k| k.strip_prefix('/')) else { return };
        if !retain || payload.is_empty() || key.contains('/') {
            return;
        }
        if let Ok(doc) = serde_json::from_slice::<Value>(payload) {
            self.panels.insert(key.to_string(), slim(&doc));
        }
    }
}

/// The census filter.
pub fn subscription() -> String {
    format!("{PANELS_TOPIC_ROOT}/+")
}

/// Empty this node's orphans from a finished census. Returns the keys emptied.
pub fn empty(client: &rumqttc::Client, root: &Path, retained: &BTreeMap<String, Value>,
             keep: &BTreeSet<String>, live: &BTreeSet<String>) -> Vec<String> {
    let gone = orphans(retained, keep, &presenter_id(root), live);
    for key in &gone {
        let _ = client.publish(panel_topic(key).as_str(), rumqttc::QoS::AtLeastOnce, true, Vec::<u8>::new());
        println!("[instrument-gui] emptied retained panel {key}: nobody presents it and its box is not verified");
    }
    gone
}

/// How long a census waits: quiet for `QUIET` after the replay, `MOST` at most.
pub const QUIET: Duration = Duration::from_secs(3);
pub const MOST: Duration = Duration::from_secs(60);

#[cfg(test)]
#[path = "orphans_tests.rs"]
mod orphans_tests;
