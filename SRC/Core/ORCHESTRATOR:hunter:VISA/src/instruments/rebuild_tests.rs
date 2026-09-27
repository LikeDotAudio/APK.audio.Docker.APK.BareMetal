// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `rebuild.rs` — the empty-walk refusal and the stale-binary sentence.

use super::*;
use crate::instruments::fixtures::stage_baremetal;

/// The refusal is the whole safety of the flag: `build` prunes stamped folders
/// this pass did not produce, so a rebuild from an empty list would DELETE the
/// console tree rather than leave it alone.
#[test]
fn rebuilding_from_no_stamps_refuses_rather_than_pruning() {
    let temporary = std::env::temp_dir().join(format!("oa-norebuild-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:FrontEnd").join("Gui_Frames")).unwrap();
    stage_baremetal(&temporary);

    assert!(devices_from_stamps(&temporary).is_empty());
    let refused = rebuild_from_stamps(&temporary);
    assert!(refused.is_err(), "an empty stamp walk must refuse, not rebuild");
    assert!(
        refused.unwrap_err().contains("refusing to rebuild"),
        "the refusal must say why, so the operator does not reach for --force",
    );

    let _ = std::fs::remove_dir_all(&temporary);
}

/// PLAN-1029.01. `apkaudio-orchestrator v0.1.0` is the only thing a rebuild has
/// ever said about the binary writing the tree, and that string has never
/// changed — so an operator could not tell a fresh build from one predating a
/// pruning rule. The binary's own mtime can, and this is the decision behind the
/// line, taken apart from the filesystem that supplies it.
#[test]
fn a_binary_older_than_its_own_sources_says_so() {
    use std::time::{Duration, SystemTime};
    let built = SystemTime::UNIX_EPOCH + Duration::from_secs(1_757_000_000);

    // Source written a minute after the build: stale, and the sentence counts it.
    let note = super::stale_binary_note(Some(built), Some(built + Duration::from_secs(60)));
    assert!(note.as_deref().unwrap().contains("60s BEFORE"), "{note:?}");

    // Built after the source it compiled: nothing to say.
    assert_eq!(super::stale_binary_note(Some(built + Duration::from_secs(60)), Some(built)), None);

    // THE ONE-SECOND FLOOR. A build and the file it compiled routinely share a
    // timestamp, and a warning on every fresh build is a warning nobody reads.
    assert_eq!(super::stale_binary_note(Some(built), Some(built)), None);
    assert_eq!(
        super::stale_binary_note(Some(built), Some(built + Duration::from_millis(999))),
        None
    );

    // The container carries the binary and no sources; a missing half is not a
    // reason to refuse to rebuild a console tree.
    assert_eq!(super::stale_binary_note(Some(built), None), None);
    assert_eq!(super::stale_binary_note(None, Some(built)), None);
}
