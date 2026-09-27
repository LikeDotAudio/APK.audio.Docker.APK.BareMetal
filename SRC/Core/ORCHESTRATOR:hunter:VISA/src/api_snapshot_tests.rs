// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `check_static_snapshots`: the `--write-api-snapshot --check` answer, which
//! must say "current" right after a write, "stale" after a panel changes, and
//! write nothing either way (LOOSE-api-snapshot).

use super::{check_static_snapshots, write_static_snapshots};

fn fixture(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir()
        .join(format!("apkaudio-api-snapshot-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("FrontEnd/Gui_Frames/0_tab")).unwrap();
    std::fs::write(root.join("FrontEnd/Gui_Frames/0_tab/panel.json"), r#"{"label": "Ünïcode"}"#).unwrap();
    root
}

#[test]
fn a_fresh_write_checks_current_and_a_changed_panel_checks_stale() {
    let root = fixture("stale");
    let tree = root.join("FrontEnd/api/tree.json");

    assert_eq!(check_static_snapshots(&root).len(), 2, "no snapshot on disk is two stale files");
    assert!(!tree.exists(), "a check writes nothing");

    write_static_snapshots(&root);
    assert_eq!(check_static_snapshots(&root), Vec::<String>::new(), "just written is current");

    std::fs::write(root.join("FrontEnd/Gui_Frames/0_tab/panel.json"), r#"{"label": "moved"}"#).unwrap();
    let before = std::fs::read(&tree).unwrap();
    let stale = check_static_snapshots(&root);
    assert_eq!(stale.len(), 1, "the panel edit stales tree.json alone: {stale:?}");
    assert!(stale[0].contains("tree.json"), "{stale:?}");
    assert_eq!(std::fs::read(&tree).unwrap(), before, "a check writes nothing");

    let _ = std::fs::remove_dir_all(&root);
}

/// The byte form is not the question: the committed copies were written by
/// Python, which spells `1e-06` where serde writes `1e-6`. Same document.
#[test]
fn a_different_spelling_of_the_same_document_is_not_stale() {
    let root = fixture("spelling");
    write_static_snapshots(&root);
    let tree = root.join("FrontEnd/api/tree.json");
    let pretty = serde_json::to_string_pretty(
        &serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&tree).unwrap()).unwrap(),
    )
    .unwrap();
    std::fs::write(&tree, pretty).unwrap();
    assert_eq!(check_static_snapshots(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}
