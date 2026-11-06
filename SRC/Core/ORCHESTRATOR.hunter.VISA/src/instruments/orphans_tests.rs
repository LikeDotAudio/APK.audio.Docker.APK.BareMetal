// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `orphans.rs` — which retained panels a node may empty.

use super::*;
use serde_json::json;

fn visa(write: &str) -> String {
    format!("{}Device/{write}/Write", *VISA_TOPIC_ROOT)
}

fn panel(write: &str, by: Option<&str>) -> Value {
    let mut doc = json!({ "device": { "write_topic": write }, "placements": [{ "at": "Device_Consoles" }] });
    if let Some(by) = by {
        doc[PRESENTER_FIELD] = json!(by);
    }
    doc
}

#[test]
fn a_dead_box_s_unsigned_panel_is_emptied_and_nobody_else_s_is_touched() {
    // The 2026-11-05 broker: legacy unsigned panels for dead GPIB boxes, a live
    // one, this node's own current panel, another node's, and a Discovered table.
    let scope = visa("Oscilloscope/54641D/Dev716");
    let supply = visa("Power/66101A/Dev730-0");
    let router = visa("Router/3235/Dev710");
    let retained: BTreeMap<String, Value> = [
        ("54641D_MY42000785", panel(&scope, None)),            // dead, unsigned: an orphan
        ("66101A_44-44-44-222-gpib7-30-0", panel(&supply, None)), // live now: kept
        ("3235_44-44-44-222-gpib7-10", panel(&router, Some("me"))), // presented this pass: kept
        ("54641D_MY42000747", panel(&visa("Oscilloscope/54641D/Dev76"), Some("me"))), // mine, gone: an orphan
        ("4263A_3145J01840", panel(&visa("LCR/4263A/Dev711"), Some("other"))),   // another node's: never touched
        ("Discovered-nmos", json!({ "placements": [{ "at": "Discovered" }] })),  // not an instrument panel
        ("ptp-x", panel("APK.audio/System/Protocols/ptp/Device/x/Control", None)), // not VISA
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let keep: BTreeSet<String> = ["3235_44-44-44-222-gpib7-10".to_string()].into();
    let live: BTreeSet<String> = [supply.clone(), router.clone()].into();

    let gone = orphans(&retained, &keep, "me", &live);
    assert_eq!(gone, ["54641D_MY42000747", "54641D_MY42000785"]);
}

#[test]
fn slim_keeps_only_what_ownership_reads() {
    let big = json!({ "presenter": "me", "device": { "write_topic": "t", "model": "M" },
                      "placements": [{ "at": "x", "frames": [{ "path": "a", "content": "…" }] }] });
    assert_eq!(slim(&big), json!({ "presenter": "me", "device": { "write_topic": "t" }, "placements": [1] }));
}

#[test]
fn the_presenter_id_is_made_once_and_kept() {
    let root = std::env::temp_dir().join(format!("oa-orphans-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let first = presenter_id(&root);
    assert!(first.starts_with('p') && first.len() == 17, "{first}");
    assert_eq!(presenter_id(&root), first, "read back, not remade");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_census_counts_only_retained_panels_one_level_down() {
    let mut census = Census::default();
    let body = serde_json::to_vec(&panel(&visa("DMM/34401A/DevttyUSB0"), None)).unwrap();
    census.take(&format!("{PANELS_TOPIC_ROOT}/34401A_ASRL-dev-ttyUSB0"), &body, true);
    census.take(&format!("{PANELS_TOPIC_ROOT}/live"), &body, false);             // a forward, not the broker's set
    census.take(&format!("{PANELS_TOPIC_ROOT}/gone"), b"", true);                // an emptied topic
    census.take(&format!("{PANELS_TOPIC_ROOT}/a/b"), &body, true);               // not a panel key
    assert_eq!(census.panels.keys().collect::<Vec<_>>(), ["34401A_ASRL-dev-ttyUSB0"]);
    assert!(census.last.is_some());
}
