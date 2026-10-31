// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `per_channel` — the GET ALL press, as one command and its follow-ups.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::Value;

use super::super::tokens::expand_tokens;
use super::tokens::channel_tokens;

/// Turn `"per_channel": "waveform_${n}"` into one command and the rest as its
/// follow-ups — the GET ALL press.
///
/// It cannot be a single query. A scope selects its waveform source with a
/// WRITE, and on the DS1104Z a write standing between two chained queries takes
/// the second reply with it: `:WAV:SOUR CHAN1;:WAV:DATA?;:WAV:SOUR CHAN2;
/// :WAV:DATA?` answers with channel 1 alone. Four separate messages all answer —
/// 1.4 s for the set — so this fills `command` with the first channel and
/// `readback` with the others, which `dispatch_readback` already sends one at a
/// time (verbs/mod.rs).
///
/// Stamped rather than authored because the list is as long as the instrument
/// has channels, and the panel is written once for every scope on the bench.
pub(crate) fn ask_every_channel(node: &mut Value, channels: u64) {
    match node {
        Value::Object(map) => {
            if let Some(Value::Object(handler)) = map.get_mut("komand_handler") {
                if let Some(Value::String(template)) = handler.get("per_channel").cloned() {
                    let names: Vec<String> = (1..=channels)
                        .map(|i| expand_tokens(&template, &channel_tokens(i)))
                        .collect();
                    handler.insert("command".to_string(), Value::String(names[0].clone()));
                    handler.insert(
                        "readback".to_string(),
                        Value::String(names[1..].join(",")),
                    );
                    handler.remove("per_channel");
                }
            }
            for (_, v) in map.iter_mut() {
                ask_every_channel(v, channels);
            }
        }
        Value::Array(items) => {
            for item in items {
                ask_every_channel(item, channels);
            }
        }
        _ => {}
    }
}
