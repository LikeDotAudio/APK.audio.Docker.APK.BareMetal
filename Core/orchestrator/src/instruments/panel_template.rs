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

use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

/// `${name}`, and deliberately not `<name>`: panel templates carry SCPI
/// fragments (`"command_value": "VOLT <value>"`) and KOMAND's own command tables
/// use `<chan>`, `<n>`, `<slot>`. Two substitution passes run over this data —
/// this one at build time, KOMAND's at send time — and giving them the same
/// delimiter is how a slot number ends up where a voltage belongs.
pub(crate) fn token_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$\{(\w+)\}").unwrap())
}

/// Replace `${...}` through a copied template — in values AND in key names.
///
/// Key names matter as much as values: a panel's identity in the frontend tree
/// is its top-level key, so eight copies of one module template all named
/// `Power_Module_1` would be eight panels claiming to be the same panel. That
/// single differing line is the only thing the eight hand-maintained module
/// files ever encoded.
pub(crate) fn substitute(node: &Value, tokens: &BTreeMap<String, String>) -> Value {
    match node {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(expand_tokens(k, tokens), substitute(v, tokens));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| substitute(v, tokens)).collect()),
        Value::String(s) => Value::String(expand_tokens(s, tokens)),
        other => other.clone(),
    }
}

/// One string's `${...}`, filled from `tokens`. An unknown token is left as
/// written, so a pass that does not know `n` yet hands `${n}` on intact to the
/// pass that does — which is what lets a channel strip survive `prepare` and be
/// repeated afterwards.
pub(crate) fn expand_tokens(s: &str, tokens: &BTreeMap<String, String>) -> String {
    token_re()
        .replace_all(s, |c: &regex::Captures| {
            tokens.get(&c[1]).cloned().unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

/// Resolve `"komand_domain": "volt"` against the model's capability sheet.
///
/// The template names the quantity; the model supplies units and limits. A
/// template cannot hardcode them and stay one template — this bench runs four
/// module models spanning 8V/16A to 60V/2.5A off the same panel.
/// How many `to` there are in one `from`, within a single quantity.
///
/// Conversion is defined only inside a family: Hz→MHz is arithmetic, Hz→dBm is
/// not, and `None` means "leave the number alone" rather than guess.
pub(crate) fn unit_ratio(from: &str, to: &str) -> Option<f64> {
    const FAMILIES: [&[(&str, f64)]; 4] = [
        &[("hz", 1.0), ("khz", 1e3), ("mhz", 1e6), ("ghz", 1e9)],
        &[("uv", 1e-6), ("mv", 1e-3), ("v", 1.0), ("kv", 1e3)],
        &[("ns", 1e-9), ("us", 1e-6), ("ms", 1e-3), ("s", 1.0)],
        &[("ua", 1e-6), ("ma", 1e-3), ("a", 1.0)],
    ];
    let f = from.trim().to_lowercase();
    let t = to.trim().to_lowercase();
    if f == t {
        return Some(1.0);
    }
    for fam in FAMILIES {
        let fv = fam.iter().find(|(u, _)| *u == f).map(|(_, v)| *v);
        let tv = fam.iter().find(|(u, _)| *u == t).map(|(_, v)| *v);
        if let (Some(a), Some(b)) = (fv, tv) {
            return Some(a / b);
        }
    }
    None
}

pub(crate) fn apply_domains(node: &mut Value, caps: &Value) -> usize {
    let mut resolved = 0;
    match node {
        Value::Object(map) => {
            if let Some(Value::String(key)) = map.get("komand_domain").cloned() {
                match caps.get("domains").and_then(|d| d.get(&key)) {
                    Some(Value::Object(spec)) => {
                        let entry = map
                            .entry("domain".to_string())
                            .or_insert_with(|| Value::Object(Map::new()));
                        if let Value::Object(existing) = entry {
                            // The model declares the limit in the INSTRUMENT's
                            // units; the widget displays in its own. Copying the
                            // numbers across verbatim clamped a MHz fader to
                            // 3000000000 — the right limit, three orders of
                            // magnitude wrong. Scale into the widget's units and
                            // leave its `units` alone; only fall back to the
                            // model's unit when the widget declares none.
                            let widget_unit = existing
                                .get("units")
                                .and_then(|u| u.as_str())
                                .map(|u| u.to_string());
                            let spec_unit = spec.get("units").and_then(|u| u.as_str()).map(|u| u.to_string());
                            let factor = match (&spec_unit, &widget_unit) {
                                (Some(f), Some(t)) => unit_ratio(f, t),
                                _ => None,
                            };
                            for (k, v) in spec {
                                if k == "units" && widget_unit.is_some() {
                                    continue;
                                }
                                let scaled = match (factor, v.as_f64()) {
                                    (Some(r), Some(n)) if k == "min" || k == "max" => {
                                        // Round to 12 significant figures: 100000 Hz / 1e6
                                        // is 0.09999999999999999 in binary floating point,
                                        // and a limit renders on screen.
                                        let scaled = n * r;
                                        let scaled = format!("{scaled:.12e}")
                                            .parse::<f64>()
                                            .unwrap_or(scaled);
                                        serde_json::Number::from_f64(scaled)
                                            .map(Value::Number)
                                            .unwrap_or_else(|| v.clone())
                                    }
                                    _ => v.clone(),
                                };
                                existing.insert(k.clone(), scaled);
                            }
                        }
                        resolved += 1;
                    }
                    // Silence here would look identical to a clamped widget.
                    _ => println!(
                        "[instrument-gui] no '{key}' domain for model {} — widget left unclamped",
                        caps.get("model").and_then(|m| m.as_str()).unwrap_or("?")
                    ),
                }
            }
            for (_, v) in map.iter_mut() {
                resolved += apply_domains(v, caps);
            }
        }
        Value::Array(items) => {
            for item in items {
                resolved += apply_domains(item, caps);
            }
        }
        _ => {}
    }
    resolved
}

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
                let topic = format!("{base}/Control/{verb}");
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

/// Point a readout at a field the discovery agent already publishes.
///
/// `"device_state": "status"` becomes `topic: "<device prefix>/status"` — the
/// very topic the browse agent retained when it found the device. Nothing new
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
            if let Some(Value::String(field)) = map.get("device_state") {
                let topic = format!("{base}/{field}");
                map.insert("topic".to_string(), Value::String(topic));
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
