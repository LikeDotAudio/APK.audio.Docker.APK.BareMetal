// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `device_control` — a control pointed at its device's own control topic.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::Value;

/// Point a control at the topic its device's own agent is listening on.
///
/// `"device_control": "Volume"` on a widget becomes
/// `topic: "<device prefix>/Control/Volume"`, and the protocol agent that owns
/// that device subscribes to `<its prefix>/Control/#` and executes what lands.
///
/// This is the non-VISA half of `komand_handler`, and it is deliberately much
/// smaller. A bench instrument needs KOMAND in the middle because SCPI is a
/// per-MODEL vocabulary: two DMMs answer the same question in different words,
/// so something has to look the words up. A Cast speaker does not have that
/// problem — every Google Cast device on earth takes the same `SET_VOLUME`, and
/// so does every AirPlay receiver. Routing that through a per-model command
/// table would mean authoring one table per piece of consumer hardware anybody
/// ever plugs in, to translate a verb into itself.
///
/// So the console publishes the operator's value straight onto the device's own
/// control topic, and the agent that speaks the protocol is the only thing that
/// needs to know what the protocol is. The template cannot write that topic
/// itself — it is per device — which is why this is a marker the builder
/// resolves, exactly like `komand_readout` above.
pub(crate) fn bind_control(node: &mut Value, base: &str) -> usize {
    let mut bound = 0;
    match node {
        Value::Object(map) => {
            if let Some(Value::String(verb)) = map.get("device_control") {
                // THE LEAF IS THE CONTRACT'S, not a literal. `base` is the
                // device prefix the caller already resolved, so the whole
                // address cannot be composed here — but the one word the two
                // vendor agents match on can come from the same place they
                // read it from, which is what stops the third spelling drifting
                // from the other two. PLAN-914.01.
                let leaf = apkaudio_contracts::topics::DEVICE_CONTROL_LEAF;
                let topic = format!("{base}/{leaf}/{verb}");
                map.insert("topic".to_string(), Value::String(topic));
                bound += 1;
            }
            for (_, v) in map.iter_mut() {
                bound += bind_control(v, base);
            }
        }
        Value::Array(items) => {
            for item in items {
                bound += bind_control(item, base);
            }
        }
        _ => {}
    }
    bound
}

#[cfg(test)]
#[path = "bind_control_tests.rs"]
mod bind_control_tests;
