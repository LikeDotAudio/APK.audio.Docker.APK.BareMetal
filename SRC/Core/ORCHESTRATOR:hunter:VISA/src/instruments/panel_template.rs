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
use regex::Regex;
#[allow(unused_imports)]
use serde_json::{Map, Value};
#[allow(unused_imports)]
use std::collections::{BTreeMap, BTreeSet, HashMap};
#[allow(unused_imports)]
use std::path::Path;

/// The key `with_komand_names` writes into a model's capability sheet.
///
/// Private to this file and to `prune_unbindable`. It rides in the sheet rather
/// than in a table of its own because the sheet is the only per-model thing
/// `prepare` is handed, and widening `prepare`'s signature would have reached
/// into `instruments_tests.rs`.
const KOMAND_NAMES: &str = "komand_names";

/// A model's capability sheet, plus every command name its own KOMAND table holds.
///
/// `<Model>.gui` says what the instrument IS; `<Model>.komand` says what it can
/// be TOLD. `load_capabilities` already walks the directory that holds both, so
/// the second is read there and carried alongside the first.
///
/// ABSENT IS NOT EMPTY. A model with no `.komand` at all gets no key here, and
/// `prune_unbindable` then prunes nothing — a console generated for a model the
/// library has never described is a different fault, held by PLAN-750.01, and
/// stripping every control off it would hide that rather than fix it.
pub(crate) fn with_komand_names(mut caps: Value, model_directory: &Path) -> Value {
    let Some(table) = std::fs::read_dir(model_directory).ok().and_then(|rd| {
        let mut hits: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map_or(false, |e| e == "komand"))
            .collect();
        hits.sort();
        hits.into_iter().next()
    }) else {
        return caps;
    };
    let Ok(body) = std::fs::read_to_string(&table) else { return caps };
    let Ok(document) = serde_json::from_str::<Value>(&body) else { return caps };

    // The four verb buckets `verbs::do_cmd`/`set` look in, and the same four
    // `hour_chime.KOMAND_VERBS` and §8.1 of `run_harvest_section8.py` read.
    let mut names: Vec<Value> = Vec::new();
    for verb in ["set", "do", "rig", "nab"] {
        if let Some(Value::Object(bucket)) = document.get(verb) {
            names.extend(bucket.keys().map(|k| Value::String(k.clone())));
        }
    }
    if names.is_empty() {
        return caps;
    }
    if let Value::Object(map) = &mut caps {
        map.insert(KOMAND_NAMES.to_string(), Value::Array(names));
    }
    caps
}

/// Drop every control bound to a command THIS MODEL's table cannot resolve.
///
/// The census asked the family and the agent asks the model, and for the whole
/// life of the console tree those were two different questions. `Set_System_Beeper`
/// is in the Oscilloscope family because the DS1104Z has it; the 54641D's own
/// table has no beeper command of any kind, and the instrument itself — Agilent
/// 54641D, MY42000785, firmware A.02.20, asked over VXI-11 on 2026-09-07 —
/// answers `-113,"Undefined header"` to every spelling of one. So both 54641D
/// consoles drew a BEEPER button that had never worked, and pressing it logged
/// `Command 'Set_System_Beeper' not found in KOMAND repository for model '54641D'`
/// into an activity log nobody was watching. PLAN-520.01.
///
/// A CONTROL IS DROPPED, NOT DISABLED. A greyed-out button is a promise that the
/// instrument might one day take the command; this one cannot, ever, and the
/// panel that shows it is lying about what the box does.
///
/// The write side and the read side are treated differently on purpose:
///
///   `command`   unresolvable -> the whole field goes. There is nothing left for
///               it to do.
///   `readback`  a COMMA-SEPARATED list, and the unresolvable names are struck
///               out of it while the field stays. A working button with one dead
///               readout is still a working button, and deleting it would take a
///               control the operator has away for a cosmetic fault.
///
/// Template names (`${…}`, `<…>`) are left alone — they are resolved later, by
/// KOMAND, against values this pass does not have.
pub(crate) fn prune_unbindable(mut node: Value, caps: &Value) -> Value {
    let Some(Value::Array(declared)) = caps.get(KOMAND_NAMES) else { return node };
    let vocabulary: BTreeSet<&str> = declared.iter().filter_map(|n| n.as_str()).collect();
    if vocabulary.is_empty() {
        return node;
    }
    let model = caps.get("model").and_then(|m| m.as_str()).unwrap_or("?");
    strike(&mut node, &vocabulary, model);
    node
}

/// True for a name KOMAND fills in later rather than one this pass can check.
fn deferred(name: &str) -> bool {
    name.contains("${") || name.contains('<')
}

fn strike(node: &mut Value, vocabulary: &BTreeSet<&str>, model: &str) {
    match node {
        Value::Object(map) => {
            let doomed: Vec<String> = map
                .iter()
                .filter(|(_, field)| {
                    field
                        .get("komand_handler")
                        .and_then(|h| h.get("command"))
                        .and_then(|c| c.as_str())
                        .is_some_and(|c| !c.is_empty()
                            && !deferred(c)
                            && !vocabulary.contains(c))
                })
                .map(|(name, _)| name.clone())
                .collect();
            for name in doomed {
                // Said out loud: a control removed in silence looks exactly like
                // a control that was never authored, and the next person to open
                // the template wonders why their button never appears.
                println!(
                    "[instrument-gui] {model}: dropping control '{name}' — its command is not \
                     in {model}.komand"
                );
                map.remove(&name);
            }
            if let Some(Value::Object(handler)) = map.get_mut("komand_handler") {
                if let Some(Value::String(readback)) = handler.get(KOMAND_READBACK).cloned() {
                    let kept: Vec<&str> = readback
                        .split(',')
                        .map(str::trim)
                        .filter(|n| !n.is_empty()
                            && (deferred(n) || vocabulary.contains(n)))
                        .collect();
                    if kept.join(",") != readback {
                        match kept.is_empty() {
                            true => handler.remove(KOMAND_READBACK),
                            false => handler
                                .insert(KOMAND_READBACK.to_string(), Value::String(kept.join(","))),
                        };
                    }
                }
            }
            for (_, value) in map.iter_mut() {
                strike(value, vocabulary, model);
            }
        }
        Value::Array(items) => {
            for item in items {
                strike(item, vocabulary, model);
            }
        }
        _ => {}
    }
}

/// What a control asks the instrument to say back — one name, or several.
const KOMAND_READBACK: &str = "readback";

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

// ── the model question ───────────────────────────────────────────────────────
//
// Inline rather than in `instruments_tests.rs` because these two functions are
// private to this file's own contract and are the only thing here that reads a
// `.komand` off disk. PLAN-520.01.
#[cfg(test)]
mod prune_tests {
    use super::*;
    use serde_json::json;

    /// A model whose table carries `Reset_Device` and `Get_System_Date`,
    /// and — like the real 54641D — no beeper command of any kind.
    fn sheet() -> Value {
        json!({
            "model": "54641D",
            KOMAND_NAMES: ["Reset_Device", "Get_System_Date", "Set_System_Date"],
        })
    }

    fn panel() -> Value {
        json!({
            "fields": {
                "Reset_Device": {
                    "komand_handler": { "command": "Reset_Device", "model": "54641D" }
                },
                "Beeper_State": {
                    "komand_handler": {
                        "command": "Set_System_Beeper",
                        "readback": "Get_System_Beeper",
                        "model": "54641D"
                    }
                },
                "Clock": {
                    "komand_handler": {
                        "command": "Set_System_Date",
                        "readback": "Get_System_Date,Get_System_Beeper",
                        "model": "54641D"
                    }
                }
            }
        })
    }

    #[test]
    fn a_control_its_model_cannot_resolve_is_dropped() {
        let pruned = prune_unbindable(panel(), &sheet());
        let fields = pruned.get("fields").unwrap();
        assert!(fields.get("Beeper_State").is_none(), "the BEEPER button must not survive");
        assert!(fields.get("Reset_Device").is_some(), "a command the model HAS must survive");
    }

    #[test]
    fn a_dead_readback_strikes_the_name_and_keeps_the_button() {
        let pruned = prune_unbindable(panel(), &sheet());
        let clock = pruned.pointer("/fields/Clock").expect("the clock control must survive");
        assert_eq!(
            clock.pointer("/komand_handler/readback").and_then(|r| r.as_str()),
            Some("Get_System_Date"),
            "only the unresolvable half of the readback list is struck",
        );
    }

    /// ABSENT IS NOT EMPTY — a model with no `.komand` at all keeps every
    /// control, because "no table" is a different fault (PLAN-750.01) and
    /// stripping the console bare would hide it.
    #[test]
    fn a_model_with_no_table_loses_nothing() {
        let pruned = prune_unbindable(panel(), &json!({ "model": "8903B" }));
        assert!(pruned.pointer("/fields/Beeper_State").is_some());
    }

    /// A name KOMAND fills in at send time is not this pass's to judge.
    #[test]
    fn a_template_name_is_left_alone() {
        let doc = json!({ "f": { "komand_handler": { "command": "Set_CH<n>_Scale" } } });
        assert!(prune_unbindable(doc, &sheet()).pointer("/f").is_some());
    }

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
}

#[cfg(test)]
#[path = "panel_template_tests.rs"]
mod panel_template_tests;
