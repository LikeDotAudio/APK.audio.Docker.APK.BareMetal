// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Repeating unit composition and bank label generation.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{json, Map, Value};

use super::{
    device_slug, host_of, prepare, slot_of, template, Device,
};
use super::panels::read_panel;
use super::panel_template::{
    stamp_bank_names, stamp_link_veto,
};

/// Where one device says "the link page must not drive me".
pub(crate) fn link_veto_topic(itype: &str, device: &Device) -> String {
    format!(
        "APK.audio/Gui/Link/{itype}/{}/exclude",
        device_slug(&device.model, &device.resource)
    )
}

/// What to call each bar in a bank graph.
pub(crate) fn bank_names(members: &[(BTreeMap<String, String>, Device)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (_tokens, device) in members {
        let Some(base) = device.write_topic.strip_suffix("/Write") else { continue };
        let mut segs = base.rsplit('/');
        let (Some(devid), Some(model)) = (segs.next(), segs.next()) else { continue };
        let label = match slot_of(&device.resource) {
            Some(slot) => format!("CH{} · {}", slot + 1, device.model),
            None => {
                let host = host_of(&device.resource);
                let tail = host.rsplit('.').next().unwrap_or(&host).to_string();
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

/// `(repeating block, {deck name: deck block})` from `<Type>_N.json`.
pub(crate) fn unit_blocks(root: &Path, itype: &str) -> (Option<Value>, Map<String, Value>) {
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

/// Compose N bound copies of one unit template into a single group panel.
pub(crate) fn repeat_unit(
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
                let (tokens, device) = &members[0];
                let (mut bound, n): (Value, (usize, usize)) = prepare(block, device, Some(tokens), caps);
                if let Some(map) = bound.as_object_mut() {
                    let layout = map
                        .entry("layout".to_string())
                        .or_insert_with(|| json!({}));
                    if let Some(l) = layout.as_object_mut() {
                        l.insert("col_span".to_string(), json!(members.len().max(1)));
                    }
                }
                stamp_link_veto(&mut bound, &veto);
                stamp_bank_names(&mut bound, &bank_names(members));
                counts = (counts.0 + n.0, counts.1 + n.1);
                fields.insert(wanted_deck.to_string(), bound);
            }
        }
    }

    for (tokens, device) in members {
        let (copy, n): (Value, (usize, usize)) = prepare(&unit, device, Some(tokens), caps);
        counts = (counts.0 + n.0, counts.1 + n.1);
        let index = tokens.get("n").cloned().unwrap_or_default();
        fields.insert(format!("Unit_{index}"), copy);
    }

    let name = spec.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let description = spec
        .get("description")
        .cloned()
        .unwrap_or_else(|| json!({ "En": name }));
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
