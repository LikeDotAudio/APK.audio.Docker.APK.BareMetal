// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `device_state` / `device_doc` — a readout pointed at what discovery already publishes.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::Value;

/// Does this prefix carry the device as one retained JSON object rather than a
/// leaf per field? Only VISA so far; every other agent still publishes leaves.
fn is_device_object(base: &str) -> bool {
    base.contains("/Protocols/visa/Device/")
}

/// Point a readout at a field the discovery agent already publishes.
///
/// `"device_state": "status"` becomes `topic: "<device prefix>/status"` — the
/// very topic the browse agent retained when it found the device. A VISA device
/// is instead ONE retained JSON object at its prefix, so there it becomes
/// `topic: "<device prefix>", field: "status"` and the widget reads that key
/// (see `window.oaFieldOf` in comMQTT/MqttProvider.jsx). Nothing new
/// has to be published for a console to show what a device IS: its name, model,
/// address and online state are already on the bus, retained, and a panel that
/// re-derived them from a snapshot would only be able to go stale.
///
/// It is also what makes a console honest about a device it cannot drive. A
/// discovery-only family gets a real panel showing live truth rather than a
/// mock-up of controls that would do nothing if pressed.
pub(crate) fn bind_state(node: &mut Value, base: &str) -> usize {
    let mut bound = 0;
    match node {
        Value::Object(map) => {
            if let Some(Value::String(field)) = map.get("device_state").cloned() {
                if is_device_object(base) {
                    map.insert("topic".to_string(), Value::String(base.to_string()));
                    map.insert("field".to_string(), Value::String(field));
                } else {
                    map.insert("topic".to_string(), Value::String(format!("{base}/{field}")));
                }
                bound += 1;
            }
            // `"device_doc": true` — the device IS one JSON document at its
            // prefix (avb, sap), with no leaf per field to point at, so the
            // widget reads the prefix itself.
            if map.get("device_doc") == Some(&Value::Bool(true)) {
                map.insert("topic".to_string(), Value::String(base.to_string()));
                bound += 1;
            }
            for (_, v) in map.iter_mut() {
                bound += bind_state(v, base);
            }
        }
        Value::Array(items) => {
            for item in items {
                bound += bind_state(item, base);
            }
        }
        _ => {}
    }
    bound
}

#[cfg(test)]
#[path = "bind_state_tests.rs"]
mod bind_state_tests;
