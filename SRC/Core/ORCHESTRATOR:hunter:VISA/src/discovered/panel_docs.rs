// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The serialisable panel documents the Discovered tab is drawn from, and
//! `write_json`, the one way they reach disk.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use super::Fields;

// These are structs rather than `serde_json::json!` maps on purpose. A JSON
// object is unordered in theory, but the UI renders a block's fields in the
// order they appear, so key order here is layout: build the scan panel from a
// map and serde's alphabetical ordering silently moves the RESCAN button below
// the activity feed. Struct fields serialize in declaration order, which makes
// the layout explicit and stable.

#[derive(Serialize)]
pub(super) struct En {
    #[serde(rename = "En")]
    pub(super) en: String,
}

impl En {
    pub(super) fn new(text: impl Into<String>) -> Self {
        Self { en: text.into() }
    }
}

#[derive(Serialize)]
pub(super) struct Behavior {
    pub(super) overflow_ns: &'static str,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ActiveLabel {
    active: LabelText,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct LabelText {
    text: En,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ToggleLabel {
    active: LabelText,
    inactive: LabelText,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct Layout {
    height: u32,
    width: serde_json::Value,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct Actuator {
    #[serde(rename = "type")]
    kind: &'static str,
    topic: &'static str,
    label: ToggleLabel,
    layout: Layout,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct LabelField {
    #[serde(rename = "type")]
    kind: &'static str,
    label: ActiveLabel,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ActivityField {
    #[serde(rename = "type")]
    kind: &'static str,
    description: En,
    layout: Layout,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ScanFields {
    rescan: Actuator,
    clear: Actuator,
    last_scan: LabelField,
    activity: ActivityField,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ScanControls {
    #[serde(rename = "type")]
    kind: &'static str,
    label: ActiveLabel,
    fields: ScanFields,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ScanBin {
    #[serde(rename = "type")]
    kind: &'static str,
    description: En,
    behavior: Behavior,
    blocks: BTreeMap<String, ScanControls>,
}

#[derive(Serialize)]
pub(super) struct TableBlock {
    #[serde(rename = "type")]
    pub(super) kind: &'static str,
    pub(super) description: En,
    /// Live rows. `data` below is the cold-start snapshot so the table is
    /// populated the moment the panel loads; this topic then replaces it as
    /// devices change, with no rebuild and no browser refresh.
    pub(super) topic: String,
    pub(super) headers: Vec<String>,
    pub(super) data: Vec<Fields>,
    /// When `data` was written, in unix seconds — the age of the snapshot.
    ///
    /// Every row in `data` carries a `_row_state`, and that verdict was true at
    /// this instant and at no other. Without a stamp the browser cannot tell a
    /// snapshot written a second ago from one written in July, so it renders
    /// both the same green, and a panel file that outlives its bench keeps
    /// insisting the instruments are online. The static `/api` fallbacks make
    /// that permanent: they are COMMITTED, so a page served without a backend
    /// shows whatever the last committed scan believed, forever.
    ///
    /// The widget compares this against the same window `row_state` uses and
    /// falls back to `unknown` once the snapshot is older than it — which is the
    /// honest answer, because a stale snapshot knows nothing about now.
    pub(super) snapshot_at: u64,
    #[serde(rename = "Sort")]
    pub(super) sort: bool,
}

#[derive(Serialize)]
pub(super) struct TableBin {
    #[serde(rename = "type")]
    pub(super) kind: &'static str,
    pub(super) description: En,
    pub(super) behavior: Behavior,
    pub(super) blocks: BTreeMap<String, TableBlock>,
}

pub(super) fn write_json<T: Serialize>(path: &Path, doc: &T) -> std::io::Result<()> {
    let body = serde_json::to_string_pretty(doc)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, body)
}
