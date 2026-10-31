// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `presented`: the Discovered tabs the mirror writes become panel
//! documents the shell's bus-panels frame grafts (PLAN-3427.01).

use super::*;
use crate::discovered::panels::{write_panels, write_scan_panel};
use crate::discovered::{ingest, State};

fn written(tag: &str) -> std::path::PathBuf {
    let mut state = State::default();
    let topic = apkaudio_contracts::topics::protocols("visa", &["Device", "DMM", "34401A", "Dev0", "model"])
        .expect("a legal topic");
    ingest(&mut state, &topic, "34401A", true);
    let root = std::env::temp_dir().join(format!("apkaudio-presented-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write_panels(&root, &state.collected, &state.agents, false).expect("panels written");
    write_scan_panel(&root, &state.collected, 1, false).expect("scan panel written");
    root
}

/// A discovered device's category tab is one retained panel, placed where
/// the file sat under `0_discovered`, carrying the very table the file holds.
#[test]
fn a_discovered_tab_is_a_panel_placed_where_its_folder_was() {
    let root = written("tab");
    let docs = panel_documents(&root);

    let dmm = &docs["Discovered-1_Lab_Instruments_DMM"];
    assert_eq!(dmm["folder"], "DMM");
    assert_eq!(dmm["source"], "orchestrator");
    assert_eq!(dmm["placements"][0]["at"], "Discovered/1_Lab_Instruments");
    let frame = &dmm["placements"][0]["frames"][0];
    assert_eq!(frame["path"], "DMM.json");
    let rows = frame["content"]["DMM"]["blocks"]["Devices"]["data"].as_array().expect("rows");
    assert!(rows.iter().any(|r| r["model"] == "34401A"), "{rows:#?}");

    // The scan panel is a top-level tab, so its placement is the display itself.
    let scan = &docs["Discovered-0_Scan"];
    assert_eq!(scan["placements"][0]["at"], "Discovered");
    assert_eq!(scan["placements"][0]["frames"][0]["path"], "Scan.json");
    let _ = std::fs::remove_dir_all(&root);
}

/// Every key is one legal topic segment — a space or a `/` in a folder name
/// cannot leave the panel unpublishable.
#[test]
fn every_key_is_a_legal_panel_topic() {
    let root = written("keys");
    let grouped = out_dir(&root).join("10_Google and Apple/appletv");
    std::fs::create_dir_all(&grouped).unwrap();
    std::fs::write(grouped.join("appletv.json"), "{}").unwrap();

    let docs = panel_documents(&root);
    assert!(docs.contains_key("Discovered-10_Google_and_Apple_appletv"), "{:?}", docs.keys());
    for key in docs.keys() {
        apkaudio_contracts::topics::gui_panels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
    }
    let _ = std::fs::remove_dir_all(&root);
}
