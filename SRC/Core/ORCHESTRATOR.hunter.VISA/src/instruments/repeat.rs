// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Composing N bound copies of one unit template into a single group panel,
//! with its header deck, its LINK veto table and its bank-graph names.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move, cut
//! from the live code (the uncompiled `repeat.rs` that sat here had drifted).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{json, Map, Value};

use super::device_panels::prepare;
use super::identity::{device_folder_slug, host_of, slot_of, Device};
use super::library::template;
use super::panel_template::{stamp_bank_names, stamp_link_veto};
use super::trees::read_panel;

/// `(repeating block, {deck name: deck block})` from `<Type>_N.json`.
///
/// The N file is an ordinary panel — one OcaBin — so it opens in the WYSIWYG
/// editor like anything else. Grouping unwraps it: the repeating block becomes
/// one field of a generated station block, reached by composition rather than by
/// writing the same strip out N times.
///
/// The repeating block is the one carrying `${n}` in its NAME, because that is
/// already what makes N copies of it N distinct panels rather than one panel
/// claiming to exist N times. Every OTHER block is a header deck — a strip that
/// commands the whole group (`OUTP:ALL`) rather than one member — which a group
/// spec asks for by name. Power keeps both of its decks that way: the bank of
/// eight gets the logger, the quads get the master interlock, and neither needs
/// a folder of its own to live in.
fn unit_blocks(root: &Path, itype: &str) -> (Option<Value>, Map<String, Value>) {
    let Some(document) = read_panel(&template(root, itype, "_N")) else {
        return (None, Map::new());
    };
    let Some(outer) = document.as_object().and_then(|o| o.values().next()) else {
        return (None, Map::new());
    };
    let blocks = match outer.get("blocks").and_then(|b| b.as_object()) {
        Some(b) => b.clone(),
        None => Map::new(),
    };
    let unit = blocks
        .iter()
        .find(|(name, _)| name.contains("${n}"))
        .map(|(_, b)| b.clone());
    let decks: Map<String, Value> = blocks
        .into_iter()
        .filter(|(name, _)| !name.contains("${n}"))
        .collect();
    (unit, decks)
}

/// Where one device says "the link page must not drive me".
///
/// Outside the GUI panel tree on purpose: it belongs to the INSTRUMENT, not to
/// either page that shows it, and both pages are regenerated whenever the bench
/// changes. Nothing subscribes but LinkGang and the toggle itself — this is a
/// UI act that touches no instrument, which is the point of being able to drop
/// a module out of a link without first putting it back where it was.
fn link_veto_topic(itype: &str, device: &Device) -> String {
    // The contract's `gui` builder (BM-06); a slug the segment rule refuses is
    // joined under the same root so the toggle keeps one address.
    let slug = device_folder_slug(device);
    apkaudio_contracts::topics::gui(&["Link", itype, &slug, "exclude"]).unwrap_or_else(|_| {
        format!("{}/Link/{itype}/{slug}/exclude", apkaudio_contracts::topics::GUI_ROOT)
    })
}

/// What to call each bar in a bank graph.
///
/// A bank graph finds its rows on the bus, so all it can name them after is the
/// reading topic — `66104A/Dev3`, which says the model and a per-model counter
/// and nothing about WHICH MODULE. In a mainframe holding a 66101A, two 66102As
/// and four 66104As that is not an identity anyone at the rack can use.
///
/// The builder knows: the VISA secondary address IS the slot, and the channel
/// the module answers to is slot + 1 — the same number `prepare` stamps into
/// `INST:NSEL`. Keyed the way BankBars keys a row it has parsed off a topic.
///
/// Absent slots stay absent: a chassis with nothing in slot 3 numbers its
/// modules 1,2,3,5,6,7,8, because renumbering them 1-7 would put a name on a
/// bar that no longer matches the label on the hardware.
pub(super) fn bank_names(members: &[(BTreeMap<String, String>, Device)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (_tokens, device) in members {
        let Some(base) = device.write_topic.strip_suffix("/Write") else { continue };
        let mut segs = base.rsplit('/');
        let (Some(devid), Some(model)) = (segs.next(), segs.next()) else { continue };
        // A MODULE has a slot; a standalone instrument has an address. Naming
        // either one after its position in the discovery list would be a number
        // that looks like the rack's and is not: eight 34401As at GPIB 4, 11,
        // 12, 13 and 1, 2, 3, 5 would come out CH1..CH8 in whatever order the
        // scan happened to sort them, and CH4 would be the meter at gpib7,11.
        let label = match slot_of(&device.resource) {
            Some(slot) => format!("CH{} · {}", slot + 1, device.model),
            None => {
                let host = host_of(&device.resource);
                let tail = host.rsplit('.').next().unwrap_or(&host).to_string();
                // The GPIB designator if there is one, else just the host.
                let address = device
                    .resource
                    .split("::")
                    .find(|s| s.to_lowercase().starts_with("gpib"))
                    .map(|s| s.to_string());
                match address {
                    Some(a) => format!("{tail} · {a}"),
                    None => format!("{tail} · {}", device.model),
                }
            }
        };
        out.insert(format!("{model}/{devid}"), Value::String(label));
    }
    out
}

/// Compose N bound copies of one unit template into a single group panel.
///
/// Each copy is bound to its own device, its own slot and its own model's
/// ranges. A hand-authored group panel cannot be: it carries one set of widgets,
/// and a chassis holds several module models, so the 8V strip and the 60V strip
/// come out identical and neither is right about its limits.
///
/// `members` is `[(tokens, device)]` — the caller decides what repeats: sibling
/// modules across a mainframe, or channels within one instrument.
pub(super) fn repeat_unit(
    root: &Path,
    itype: &str,
    spec: &Value,
    members: &[(BTreeMap<String, String>, Device)],
    station_id: &str,
    root_key: &str,
    caps: &HashMap<String, Value>,
) -> (Option<Value>, (usize, usize)) {
    let (unit, decks) = unit_blocks(root, itype);
    let Some(unit) = unit else {
        println!(
            "[instrument-gui] {} has no ${{n}} block to repeat",
            template(root, itype, "_N").display()
        );
        return (None, (0, 0));
    };

    let mut fields = Map::new();
    let mut counts = (0usize, 0usize);

    // Which unit stands for which device, as a topic the DEVICE owns.
    //
    // A link page and a module's own page are two files, so a control on one
    // cannot be named by the other — and "this module is excluded from the
    // link" has to be one fact, not two that can disagree. Keyed by the device
    // slug, it is a topic both pages can spell from what they already know: the
    // module page substitutes `${slug}` into its own toggle, and the link page
    // is told the whole table here.
    let veto: Map<String, Value> = members
        .iter()
        .map(|(tokens, device)| {
            let index = tokens.get("n").cloned().unwrap_or_default();
            (
                format!("Unit_{index}"),
                Value::String(link_veto_topic(itype, device)),
            )
        })
        .collect();

    if let Some(wanted_deck) = spec.get("header").and_then(|h| h.as_str()) {
        match decks.get(wanted_deck) {
            None => println!(
                "[instrument-gui] {itype}_N.json has no '{wanted_deck}' deck — {} built without its header",
                spec.get("name").and_then(|n| n.as_str()).unwrap_or("?")
            ),
            Some(block) => {
                // The header commands the whole group (`OUTP:ALL`), so it binds
                // to the first member — any of them reaches the mainframe.
                let (tokens, device) = &members[0];
                let (mut bound, n) = prepare(block, device, Some(tokens), caps);
                // The header is about the whole bank, so it spans every column
                // the units occupy rather than being squeezed into the first.
                if let Some(map) = bound.as_object_mut() {
                    let layout = map
                        .entry("layout".to_string())
                        .or_insert_with(|| json!({}));
                    if let Some(l) = layout.as_object_mut() {
                        l.insert("col_span".to_string(), json!(members.len().max(1)));
                    }
                }
                stamp_link_veto(&mut bound, &veto);
                // A bank graph is about every member, not the one the deck
                // happens to be bound to.
                stamp_bank_names(&mut bound, &bank_names(members));
                counts = (counts.0 + n.0, counts.1 + n.1);
                fields.insert(wanted_deck.to_string(), bound);
            }
        }
    }

    for (tokens, device) in members {
        let (copy, n) = prepare(&unit, device, Some(tokens), caps);
        counts = (counts.0 + n.0, counts.1 + n.1);
        let index = tokens.get("n").cloned().unwrap_or_default();
        fields.insert(format!("Unit_{index}"), copy);
    }

    let name = spec.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let description = spec
        .get("description")
        .cloned()
        .unwrap_or_else(|| json!({ "En": name }));
    // `"columns": "units"` — one column per member, whatever the bench has.
    //
    // A bank of meters reads across: volts, amps and watts stacked in a strip,
    // strips side by side, so the eye compares the same quantity along a row.
    // The count cannot be authored because it is however many modules were
    // found, so the manifest names the RULE and the builder does the counting.
    let columns = match spec.get("columns") {
        Some(Value::String(s)) if s == "units" => json!(members.len().max(1)),
        Some(other) => other.clone(),
        None => json!(std::cmp::min(4, members.len())),
    };

    let station = json!({
        "type": "OcaBlock",
        "description": description,
        "layout_columns": columns,
        "fields": Value::Object(fields),
    });
    let station_key = spec
        .get("station")
        .and_then(|s| s.as_str())
        .unwrap_or("Station");

    let document = json!({
        root_key: {
            "type": "OcaBin",
            "id": station_id,
            "geometry": { "anchor": "NSEW" },
            "behavior": { "overflow_ns": "auto", "overflow_ew": "auto", "fluid_ew": true },
            "blocks": { station_key: station },
        }
    });
    (Some(document), counts)
}

#[cfg(test)]
#[path = "repeat_tests.rs"]
mod repeat_tests;
