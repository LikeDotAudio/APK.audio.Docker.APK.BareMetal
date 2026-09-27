// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `komand_names.rs` — reading a model's command names off its `.komand`.
//!
//! Were the inline `prune_tests` block of `panel_template.rs` (PLAN-520.01).

use super::*;
use serde_json::json;

#[test]
fn a_model_with_no_komand_file_gets_no_key() {
    let dir = std::env::temp_dir().join("apkaudio-prune-tests-empty");
    let _ = std::fs::create_dir_all(&dir);
    let caps = with_komand_names(json!({ "model": "X" }), &dir);
    assert!(caps.get(KOMAND_NAMES).is_none());
}

#[test]
fn the_four_verb_buckets_are_all_read() {
    let dir = std::env::temp_dir().join("apkaudio-prune-tests-table");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(
        dir.join("X.komand"),
        json!({
            "set": { "A": {} }, "do": { "B": {} },
            "rig": { "C": {} }, "nab": { "D": {} }
        })
        .to_string(),
    )
    .unwrap();
    let caps = with_komand_names(json!({ "model": "X" }), &dir);
    let names: Vec<&str> =
        caps[KOMAND_NAMES].as_array().unwrap().iter().filter_map(|n| n.as_str()).collect();
    assert_eq!(names, ["A", "B", "C", "D"]);
}
