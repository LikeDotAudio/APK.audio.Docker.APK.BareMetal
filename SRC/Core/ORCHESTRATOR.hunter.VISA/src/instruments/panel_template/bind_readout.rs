// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The reply-topic markers: `komand_readout`, `komand_hydrate`, `komand_listen`,
//! `komand_listen_all` and `komand_awaits`, bound to a device's `/Read` side.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::{Map, Value};

/// Point display widgets at the device's SCPI reply topic.
///
/// A query is only half a readout: KOMAND sends `:READ?` to the Write topic, the
/// VISA daemon executes it and publishes the answer (retained) to `/Read`. A
/// widget marked `"komand_readout": true` gets `topic` set to that reply topic, so
/// the meter shows what the instrument said instead of a dash. Without this the
/// panel can command an instrument but never hear it.
///
/// The template cannot hardcode the topic — it is per device — which is why this
/// is a marker the builder resolves rather than a literal.
pub(crate) fn bind_readout(node: &mut Value, read_topic: &str) -> usize {
    let mut bound = 0;
    match node {
        Value::Object(map) => {
            if map.get("komand_readout") == Some(&Value::Bool(true)) {
                map.insert("topic".to_string(), Value::String(read_topic.to_string()));
                bound += 1;
            }
            // A HYDRATING control keeps its own topic — that is where the
            // operator's commands go — and gains a second, read-only source it
            // listens to for where the instrument actually is. Two topics, two
            // directions: `topic` is what this control says, `komand_hydrate_topic`
            // is what it is told. Stamped here for the same reason as the
            // readout: the template cannot know a per-device topic.
            if map.get("komand_hydrate") == Some(&Value::Bool(true)) {
                map.insert("komand_hydrate_topic".to_string(), Value::String(read_topic.to_string()));
                bound += 1;
            }
            // `komand_listen: "<command>/<field>"` names the reading this control
            // takes its value from. Bound by NAME, so it survives a reply gaining
            // a field — unlike an index into the joined string.
            // `komand_listen_all: {"<command>/<field>": "<expected>"}` — a control
            // whose state is DERIVED from several readings at once. High
            // Sensitivity is not a setting the instrument reports; it is the
            // combination preamp-on AND zero attenuation. Binding it to one
            // field would make it disagree with the two controls it shares
            // hardware with.
            if let Some(Value::Object(spec)) = map.get("komand_listen_all").cloned() {
                if let Some(dev_base) = read_topic.strip_suffix("/Read") {
                    let mut stamped = Map::new();
                    for (name, expected) in &spec {
                        stamped.insert(format!("{dev_base}/Reading/{name}"), expected.clone());
                    }
                    map.insert("komand_listen_all_topics".to_string(), Value::Object(stamped));
                    bound += 1;
                }
            }
            if let Some(Value::String(name)) = map.get("komand_listen") {
                if let Some(dev_base) = read_topic.strip_suffix("/Read") {
                    let topic = format!("{dev_base}/Reading/{name}");
                    map.insert("komand_listen_topic".to_string(), Value::String(topic));
                    bound += 1;
                }
            }
            // `komand_awaits: "<command>/<field>"` — the reading a polling loop
            // watches for to know its last request has landed. Same naming as
            // `komand_listen` and bound the same way; the difference is that
            // nothing DISPLAYS it. A loop that fires on a fixed timer either
            // undershoots the instrument or queues work behind it, and a scope
            // capture is 1.4 seconds of GPIB — a rate no author can guess and
            // the bus can simply report.
            if let Some(Value::String(name)) = map.get("komand_awaits") {
                if let Some(dev_base) = read_topic.strip_suffix("/Read") {
                    let topic = format!("{dev_base}/Reading/{name}");
                    map.insert("komand_awaits_topic".to_string(), Value::String(topic));
                    bound += 1;
                }
            }
            for (_, v) in map.iter_mut() {
                bound += bind_readout(v, read_topic);
            }
        }
        Value::Array(items) => {
            for item in items {
                bound += bind_readout(item, read_topic);
            }
        }
        _ => {}
    }
    bound
}
