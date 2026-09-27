// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `tokens.rs` — substitution rewrites key names as well as values.

use super::*;
use serde_json::json;

#[test]
fn substitution_rewrites_key_names_as_well_as_values() {
    // The key is the panel's identity in the frontend tree, so eight copies
    // named `PSU_Module_${n}` must become eight DIFFERENT names.
    let mut tokens = BTreeMap::new();
    tokens.insert("n".to_string(), "3".to_string());
    let doc = json!({ "PSU_Module_${n}": { "label": "Module ${n}" } });
    let out = substitute(&doc, &tokens);
    assert!(out.get("PSU_Module_3").is_some());
    assert_eq!(out["PSU_Module_3"]["label"], "Module 3");

    // An unknown token is left alone rather than blanked — a `<value>` SCPI
    // placeholder must survive to KOMAND's own substitution pass.
    let out = substitute(&json!({"cmd": "VOLT ${unknown}"}), &tokens);
    assert_eq!(out["cmd"], "VOLT ${unknown}");
}
