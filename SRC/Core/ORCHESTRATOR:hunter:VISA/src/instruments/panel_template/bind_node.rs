// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Every `komand_handler` told its target topic, its model and its params.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Recursively stamp device binding onto every `komand_handler` in a panel.
///
/// `target` is the topic the VISA daemon executes SCPI on; without it KOMAND
/// publishes every command to its global pub topic, which nothing subscribes to
/// — the reason the panels never actually drove an instrument. `model` narrows
/// KOMAND's SCPI lookup to this instrument's command table instead of "first
/// command of that name found in any model".
///
/// `params` are the constants this instance addresses itself with — `chan` for a
/// mainframe slot or a scope channel. The command table is per model, and four
/// of the eight modules here are 66104As, so the slot cannot live in the table:
/// it read `INST:NSEL 1` for every one of them. KOMAND substitutes these before the
/// widget value (`apkaudio-komand/src/verbs/mod.rs`, `apply_params`).
pub(crate) fn bind_node(
    node: &mut Value,
    write_topic: &str,
    model: &str,
    params: &BTreeMap<String, String>,
) -> usize {
    let mut stamped = 0;
    match node {
        Value::Object(map) => {
            if let Some(Value::Object(handler)) = map.get_mut("komand_handler") {
                handler.insert("target".to_string(), Value::String(write_topic.to_string()));
                handler.insert("model".to_string(), Value::String(model.to_string()));
                if !params.is_empty() {
                    let mut p = Map::new();
                    for (k, v) in params {
                        p.insert(k.clone(), Value::String(v.clone()));
                    }
                    handler.insert("params".to_string(), Value::Object(p));
                }
                stamped += 1;
            }
            for (_, v) in map.iter_mut() {
                stamped += bind_node(v, write_topic, model, params);
            }
        }
        Value::Array(items) => {
            for item in items {
                stamped += bind_node(item, write_topic, model, params);
            }
        }
        _ => {}
    }
    stamped
}
