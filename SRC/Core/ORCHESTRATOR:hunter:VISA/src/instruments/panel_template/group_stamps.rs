// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The discovered-membership markers: `link_veto` and `bank_names`.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::{Map, Value};

/// Hand the link widget its members' veto topics.
///
/// `"link_veto": true` on a `_GuiLinkGang` node is a marker the builder
/// resolves, the same shape as `komand_readout` and `komand_listen`. It has to be
/// stamped rather than authored because the panel is written once and the
/// membership is whatever was discovered.
pub(crate) fn stamp_link_veto(node: &mut Value, veto: &Map<String, Value>) {
    match node {
        Value::Object(map) => {
            if map.get("link_veto") == Some(&Value::Bool(true)) {
                map.insert("link_veto_topics".to_string(), Value::Object(veto.clone()));
            }
            for (_, v) in map.iter_mut() {
                stamp_link_veto(v, veto);
            }
        }
        Value::Array(items) => {
            for item in items {
                stamp_link_veto(item, veto);
            }
        }
        _ => {}
    }
}

/// `"bank_names": true` — same marker discipline as `link_veto` and
/// `komand_readout`: authored once, resolved against whatever was discovered.
pub(crate) fn stamp_bank_names(node: &mut Value, names: &Map<String, Value>) {
    match node {
        Value::Object(map) => {
            if map.get("bank_names") == Some(&Value::Bool(true)) {
                map.insert("names".to_string(), Value::Object(names.clone()));
            }
            for (_, v) in map.iter_mut() {
                stamp_bank_names(v, names);
            }
        }
        Value::Array(items) => {
            for item in items {
                stamp_bank_names(item, names);
            }
        }
        _ => {}
    }
}
