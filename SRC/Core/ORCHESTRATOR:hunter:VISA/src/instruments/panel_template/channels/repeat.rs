// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Repeat every `${n}` thing in a tab, once per channel the model has.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

use super::super::tokens::{expand_tokens, substitute};
use super::arrays::repeat_arrays;
use super::ask_every::ask_every_channel;
use super::copies::copies;
use super::marked::{marked, strip_marked};

/// Repeat every `${n}` thing in a tab, once per channel the model has.
///
/// `<Type>_N.json` repeats a block into a GROUP panel — the bank of eight, the
/// quads. A scope wants the same repetition INSIDE its own tabs: the amplitude
/// tab is one channel strip authored once and stamped four times for the
/// 4-channel Rigol, twice for a 54641D. Same convention, same tokens.
///
/// `${n}` marks the thing that repeats in the two places a panel can hold a
/// list — a BLOCK NAME, and an ARRAY ENTRY. The name is what makes N copies of a
/// strip N distinct widgets rather than one claiming to exist N times; the array
/// is how the DATASET graph names one series per channel, and it has no names to
/// carry the mark. Everything else is left alone.
///
/// Runs AFTER `prepare`, which leaves `${n}` alone because it holds no such
/// token. The copies therefore inherit the device's topics and model binding
/// already, and this adds only what differs between them: the channel each one
/// addresses.
///
/// A model that declares no channel count loses the marked block rather than
/// showing `${n}` on screen — an unexpanded token in a label is a widget that
/// lies about which channel it drives.
pub(crate) fn repeat_channels(doc: &mut Value, model: &str, channels: Option<u64>) {
    let Some(panel) = doc.as_object_mut().and_then(|o| o.values_mut().next()) else { return };
    if !marked(panel) {
        return;
    }
    let Some(n) = channels else {
        println!(
            "[instrument-gui] {model} declares no channel count in its .gui — \
             its per-channel controls are dropped"
        );
        // Fall through with zero copies rather than leaving `${n}` on screen.
        strip_marked(panel);
        return;
    };

    // Count-aware wording, so ONE authored label reads right on every scope:
    // GET BOTH TRACES on a two-channel 54641D, GET ALL 4 TRACES on the Rigol.
    let mut counts = BTreeMap::new();
    counts.insert("channels".to_string(), n.to_string());
    counts.insert(
        "all_traces".to_string(),
        if n == 2 { "BOTH TRACES".to_string() } else { format!("ALL {n} TRACES") },
    );
    *panel = substitute(panel, &counts);
    ask_every_channel(panel, n);

    if let Some(blocks) = panel.get_mut("blocks").and_then(|b| b.as_object_mut()) {
        let mut out = Map::new();
        for (name, block) in blocks.iter() {
            if !name.contains("${n}") {
                out.insert(name.clone(), block.clone());
                continue;
            }
            for (tokens, copy) in copies(block, n) {
                out.insert(expand_tokens(name, &tokens), copy);
            }
        }
        *blocks = out;
    }
    repeat_arrays(panel, n);
}

#[cfg(test)]
#[path = "repeat_tests.rs"]
mod repeat_tests;
