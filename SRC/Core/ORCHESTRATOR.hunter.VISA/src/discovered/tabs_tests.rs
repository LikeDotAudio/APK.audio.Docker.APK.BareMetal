// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `tabs`: group placement and the promoted-tab leftover sweep.

use super::*;
use crate::discovered::panels::write_panels;
use crate::discovered::state::{Agents, Blocks, Collected};

#[test]
fn categories_land_in_the_right_tab_group() {
    // Network discoveries are named explicitly…
    assert_eq!(group_for("ravenna"), "4_Audio_Over_IP");
    assert_eq!(group_for("printers"), "12_Other");
    assert_eq!(group_for("cast_Speaker"), "10_Google and Apple");
    // …and anything left came off the bench, including instrument types
    // nobody has added to a list yet.
    assert_eq!(group_for("DMM"), "1_Lab_Instruments");
    assert_eq!(group_for("SomeNewInstrumentType"), "1_Lab_Instruments");
    // PTP is promoted out of the groups entirely.
    assert_eq!(top_level_tab("ptp"), Some(("5_PTP", "PTP")));
    assert_eq!(top_level_tab("DMM"), None);
}

/// A promoted category must not leave a second tab behind.
///
/// `prune` is a no-op by design, so nothing else clears the folder a category
/// used to live in — and `nmos` had one under `4_Audio_Over_IP/` on the bench
/// where it was promoted. Both tabs then draw the same live topic, which reads
/// as two devices tables that disagree only in where they sit.
#[test]
fn promoting_a_category_removes_the_folder_it_was_grouped_in() {
    let root = std::env::temp_dir().join(format!("apkaudio-promote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let discovered = root.join("FrontEnd/Gui_Frames/0_discovered");
    let stale = discovered.join("4_Audio_Over_IP/nmos");
    std::fs::create_dir_all(&stale).expect("a leftover grouped folder");
    std::fs::write(stale.join("nmos.json"), "{}").expect("with a panel in it");

    write_panels(&root, &Collected::new(), &Agents::new(), false).expect("panels written");

    let promoted = discovered.join("0_NMOS/NMOS.json");
    let survived = stale.exists();
    let sibling_kept = discovered.join("4_Audio_Over_IP").exists();
    let promoted_exists = promoted.exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(promoted_exists, "the promoted tab was not written");
    assert!(!survived, "the grouped folder is still there and the tab is drawn twice");
    // The GROUP survives — Dante and RAVENNA still live in it.
    assert!(sibling_kept, "the whole group folder was removed, not just the category");
}

/// The leftover named after the TAB, not after the category — PLAN-789.01.
///
/// `promoting_a_category_removes_the_folder_it_was_grouped_in` above proves the
/// folder called `nmos`. This bench had the OTHER one: a boot that read the
/// promoted document's key back as a category name wrote
/// `1_Lab_Instruments/NMOS/NMOS.json`, and it sat there with FOUR ROWS in it
/// while `0_NMOS/NMOS.json` drew the same four. `category_for_document` refuses
/// to make new ones; `clear_grouped_leftover` is what clears the ones already
/// on a bench, and nothing proved that half.
///
/// A ROW IS WHY THIS MATTERS AND WHY IT IS SEEDED HERE. The sibling test's
/// leftover is `{}` — empty, and an empty stale panel draws an empty duplicate
/// tab. This one holds rows, so before it was cleared the same four devices
/// were drawn twice under two different tabs, which reads as two tables that
/// disagree only in where they sit.
#[test]
fn a_leftover_named_after_the_promoted_tab_is_cleared_too() {
    let root = std::env::temp_dir().join(format!("apkaudio-promote-tab-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let discovered = root.join("FrontEnd/Gui_Frames/0_discovered");
    let stale = discovered.join("1_Lab_Instruments/NMOS");
    std::fs::create_dir_all(&stale).expect("a leftover named after the tab");
    std::fs::write(
        stale.join("NMOS.json"),
        r#"{"NMOS":{"blocks":{"Devices":{"rows":[[1],[2],[3],[4]]}}}}"#,
    )
    .expect("with four rows in it");

    write_panels(&root, &Collected::new(), &Agents::new(), false).expect("panels written");

    let survived = stale.exists();
    let promoted_exists = discovered.join("0_NMOS/NMOS.json").exists();
    let group_kept = discovered.join("1_Lab_Instruments").exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(promoted_exists, "the promoted tab was not written");
    assert!(
        !survived,
        "the tab-named leftover is still there and its four rows are drawn twice"
    );
    assert!(group_kept, "the whole group folder was removed, not just the leftover");
}

/// A tab name that is ALSO a live category is somebody's tab and is left alone.
///
/// This is the guard `clear_grouped_leftover` states and the reason PLAN-789.01
/// step 2 refuses a name-cased lookup: `1_Lab_Instruments/PTP` is a leftover on
/// a bench where nothing reports a `PTP` type, and is a real instrument tab on
/// a bench where something does. The two are told apart by whether the name is
/// in the live category set THIS pass, never by how it is spelled.
#[test]
fn a_tab_name_that_is_a_live_category_survives_the_sweep() {
    let root = std::env::temp_dir().join(format!("apkaudio-promote-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let discovered = root.join("FrontEnd/Gui_Frames/0_discovered");
    let claimed = discovered.join("1_Lab_Instruments/PTP");
    std::fs::create_dir_all(&claimed).expect("a folder named like the promoted tab");
    std::fs::write(claimed.join("PTP.json"), "{}").expect("with a panel in it");

    // `PTP` is a category this pass, so the folder called `PTP` is its own.
    let mut collected = Collected::new();
    collected.insert("PTP".to_string(), Blocks::new());

    write_panels(&root, &collected, &Agents::new(), false).expect("panels written");

    let survived = claimed.exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(survived, "a live category's own folder was swept as a leftover");
}

/// A manifest key starting with `_` (`_note`) is a comment, not a category: it
/// must not become an always-present tab (and so a `Discovered-…__note` panel).
#[test]
fn a_manifest_comment_key_is_not_a_category() {
    let root = std::env::temp_dir().join(format!("apk-tabs-note-{}", std::process::id()));
    std::fs::create_dir_all(root.join("INSTRUMENTS")).unwrap();
    std::fs::write(root.join("INSTRUMENTS/manifest.json"),
                   r#"{"_note": "what this file is", "DMM": {}}"#).unwrap();
    let cats = always_present(&root);
    assert!(cats.contains("DMM"), "the instrument category is present: {cats:?}");
    assert!(!cats.iter().any(|c| c.starts_with('_')), "a comment key became a tab: {cats:?}");
    let _ = std::fs::remove_dir_all(&root);
}
