// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The panel-template rewriting engine — tokens in, a concrete panel out.
//!
//! Owns the PURE half of building a device console: given a template `Value`
//! tree and a token map, expand the tokens, apply the capability domains, bind
//! every readout/control/state node to its MQTT topic, and repeat the whole
//! thing once per channel. Nothing here reads a file, writes one, or knows what
//! a `Device` is — hand it JSON and a map and it hands JSON back.
//!
//! MUST NOT grow an I/O path or a `Device`. That is the boundary this module
//! exists to draw: `instruments.rs` keeps the filesystem, the roster and the
//! MQTT client and calls in here for the tree work. A `Path` argument added
//! below puts the two halves back in one file, which is the 1,984-line god
//! function WP-18 / PLAN-45.02 is splitting.
//!
//! The dependency surface was derived by the compiler rather than chosen: cut
//! the block, build, and read the E0425s. Twelve of the twenty functions here
//! are called from `instruments.rs` and are `pub(crate)`; the other eight are
//! reached only from inside this module and stay private to it.

// One walk per file; see each child's header.
mod bind_control;
mod bind_node;
mod bind_readout;
mod bind_state;
mod domains;
mod komand_names;
mod prune;
mod tokens;
mod units;

// The façade: every name a sibling imports resolves unchanged.
#[allow(unused_imports)]
pub(crate) use tokens::{token_re, substitute, expand_tokens};
#[allow(unused_imports)]
pub(crate) use units::unit_ratio;
#[allow(unused_imports)]
pub(crate) use domains::apply_domains;
#[allow(unused_imports)]
pub(crate) use bind_readout::bind_readout;
#[allow(unused_imports)]
pub(crate) use bind_control::bind_control;
#[allow(unused_imports)]
pub(crate) use bind_state::bind_state;
#[allow(unused_imports)]
pub(crate) use bind_node::bind_node;
#[allow(unused_imports)]
pub(crate) use komand_names::with_komand_names;
#[allow(unused_imports)]
pub(crate) use prune::prune_unbindable;

#[allow(unused_imports)]
use regex::Regex;
#[allow(unused_imports)]
use serde_json::{Map, Value};
#[allow(unused_imports)]
use std::collections::{BTreeMap, BTreeSet, HashMap};
#[allow(unused_imports)]
use std::path::Path;

/// How many analog channels this model declares, or None if it says nothing.
pub(crate) fn channel_count(caps: &HashMap<String, Value>, model: &str) -> Option<u64> {
    caps.get(model)
        .and_then(|c| c.get("channels"))
        .and_then(|c| c.as_u64())
        .filter(|n| *n > 0)
}

/// What one channel is called, and what colour it wears.
///
/// The colours are the scope's own: channel 1 yellow, 2 green, 3 blue, 4 purple,
/// which is how every four-channel instrument on this bench paints its screen.
/// They live here rather than in the panel because a panel authored once cannot
/// carry a different colour per copy — and a trace, the strip that drives it and
/// the row that measures it must all be the same colour or the tab stops reading
/// as one channel.
pub(crate) fn channel_tokens(i: u64) -> BTreeMap<String, String> {
    const COLORS: [&str; 4] = ["#FFD400", "#3DDC4A", "#3D9BFF", "#B06CFF"];
    let mut t = BTreeMap::new();
    t.insert("n".to_string(), i.to_string());
    t.insert("chan".to_string(), i.to_string());
    t.insert("label".to_string(), format!("CH{i}"));
    t.insert(
        "color".to_string(),
        COLORS[((i as usize).saturating_sub(1)) % COLORS.len()].to_string(),
    );
    t
}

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

/// One prepared copy per channel: tokens filled, handlers told their index.
pub(crate) fn copies(node: &Value, channels: u64) -> Vec<(BTreeMap<String, String>, Value)> {
    (1..=channels)
        .map(|i| {
            let tokens = channel_tokens(i);
            let mut copy = substitute(node, &tokens);
            stamp_channel(&mut copy, &i.to_string());
            (tokens, copy)
        })
        .collect()
}

/// Does `${n}` appear anywhere below here — in a key or in a string?
pub(crate) fn marked(node: &Value) -> bool {
    match node {
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| k.contains("${n}") || marked(v)),
        Value::Array(items) => items.iter().any(marked),
        Value::String(s) => s.contains("${n}"),
        _ => false,
    }
}

/// Expand every marked ARRAY ENTRY into one entry per channel.
///
/// Marked BLOCKS are already gone by the time this runs and their copies carry
/// no `${n}`, so this only ever reaches lists that were authored per-channel —
/// the graph's `traces`, and the `sources` its axis picks the freshest of.
pub(crate) fn repeat_arrays(node: &mut Value, channels: u64) {
    match node {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                if marked(item) {
                    out.extend(copies(item, channels).into_iter().map(|(_, v)| v));
                } else {
                    out.push(item.clone());
                }
            }
            for item in out.iter_mut() {
                repeat_arrays(item, channels);
            }
            *items = out;
        }
        Value::Object(map) => {
            for (_, v) in map.iter_mut() {
                repeat_arrays(v, channels);
            }
        }
        _ => {}
    }
}

/// Drop every marked block and array entry, for a model with no channel count.
pub(crate) fn strip_marked(panel: &mut Value) {
    if let Some(blocks) = panel.get_mut("blocks").and_then(|b| b.as_object_mut()) {
        blocks.retain(|name, block| !name.contains("${n}") && !marked(block));
    }
    fn prune(node: &mut Value) {
        match node {
            Value::Array(items) => {
                items.retain(|i| !marked(i));
                for item in items.iter_mut() {
                    prune(item);
                }
            }
            Value::Object(map) => {
                for (_, v) in map.iter_mut() {
                    prune(v);
                }
            }
            _ => {}
        }
    }
    prune(panel);
}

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

/// Split into groups of `size`; `"all"` means one group of everything.
pub(crate) fn chunk<T: Clone>(items: &[T], size: &Value) -> Vec<Vec<T>> {
    if size.as_str() == Some("all") {
        return if items.is_empty() {
            vec![]
        } else {
            vec![items.to_vec()]
        };
    }
    let n = size.as_u64().unwrap_or(0) as usize;
    if n == 0 {
        return vec![];
    }
    items.chunks(n).map(|c| c.to_vec()).collect()
}

/// Tell every handler in one repeated strip which channel it speaks for.
///
/// `prepare` already stamped `target`, `model` and the topics; only the index is
/// per-copy. Inserted into the existing `params` rather than replacing it, so a
/// slot stamped upstream is not lost.
fn stamp_channel(node: &mut Value, chan: &str) {
    match node {
        Value::Object(map) => {
            if let Some(Value::Object(handler)) = map.get_mut("komand_handler") {
                let params = handler
                    .entry("params".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(p) = params {
                    p.insert("chan".to_string(), Value::String(chan.to_string()));
                    p.insert("n".to_string(), Value::String(chan.to_string()));
                }
            }
            for (_, v) in map.iter_mut() {
                stamp_channel(v, chan);
            }
        }
        Value::Array(items) => {
            for item in items {
                stamp_channel(item, chan);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "panel_template_tests.rs"]
mod panel_template_tests;
