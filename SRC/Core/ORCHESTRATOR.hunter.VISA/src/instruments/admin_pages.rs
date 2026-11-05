// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! EVERY PANEL SAYS WHOSE IT IS, AND EVERY DEVICE GETS AN INFO AND AN ADMIN PAGE.
//!
//! The owner's rule (2026-11-04): "inside each and every touch panel there
//! should be the name of the device and the make and model and the address and
//! a full info page and a full systems admin page … tied to various things
//! about the device." So, for every device this node stamps:
//!
//! * a **header** block first on every page — name, make · model, address —
//!   so a panel lifted out on its own (a touch panel, a popped-out console)
//!   still says which box it drives;
//! * an **Info** page — name, make, model, family, what it is, address, serial,
//!   the device's topic, its live identity (`*IDN?` when the model has one) and
//!   how many commands its library declares;
//! * a **System Admin** page — every system-side command THIS MODEL declares
//!   (Common/IEEE-488.2, System, Status, Calibration, Memory, Network, Lock,
//!   Diagnostics…), as buttons, grouped by subsystem, with one readout that
//!   shows the instrument's last reply.
//!
//! Nothing here is invented per device: make, description and commands come
//! from the model's own `INSTRUMENT.<Family>/<model>/<model>.api.json`, and the
//! pages are template JSON passed through the same `prepare` as the family's
//! own pages, so their `komand_handler`s and `komand_readout`s bind to this
//! device's topics exactly as every other widget does. A model with no api.json
//! still gets the header and an Info page; its Admin page says there is nothing
//! declared rather than inventing SCPI a non-SCPI box would not understand.

use serde_json::{json, Map, Value};
use std::path::Path;

use super::identity::Device;
use super::library::family_directory;

/// The tabs these pages take, after the family's own.
pub(crate) const INFO_TAB: &str = "info";
pub(crate) const ADMIN_TAB: &str = "system_admin";
/// The header block's key — first in every page's `blocks`.
pub(crate) const HEADER_BLOCK: &str = "Device";

/// Which subsystems are "system administration", by the lower-cased prefix of a
/// command's `subsystem`, and the heading each gets. A wire convention of SCPI
/// and IEEE 488.2 (the subsystem names are the standard's), not a device list.
const ADMIN_SUBSYSTEMS: &[(&str, &str)] = &[
    ("common", "Common (IEEE 488.2)"),
    ("ieee", "IEEE 488"),
    ("syst", "System"),
    ("stat", "Status"),
    ("cal", "Calibration"),
    ("mem", "Memory"),
    ("nvol", "Memory"),
    ("lan", "Network"),
    ("teln", "Network"),
    ("kloc", "Lock"),
    ("diag", "Diagnostics"),
    ("test", "Diagnostics"),
];

/// One command a model declares.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Command {
    pub verb: String,
    pub name: String,
    pub subsystem: String,
    pub description: String,
    pub scpi: String,
    pub takes_args: bool,
}

/// What a model's api.json says about itself; empty when there is none.
#[derive(Debug, Default, Clone)]
pub(crate) struct ModelApi {
    pub manufacturer: String,
    pub notes: String,
    pub commands: Vec<Command>,
}

pub(crate) fn model_api(root: &Path, device: &Device) -> ModelApi {
    let path = family_directory(&crate::library_root(root), &device.dtype)
        .join(&device.model)
        .join(format!("{}.api.json", device.model));
    let Some(doc) = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return ModelApi::default();
    };
    parse_api(&doc)
}

pub(crate) fn parse_api(doc: &Value) -> ModelApi {
    let text = |v: Option<&Value>| v.and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut commands = Vec::new();
    if let Some(endpoints) = doc.get("endpoints").and_then(|e| e.as_object()) {
        for (verb, list) in endpoints {
            let entries: Vec<&Value> = match list {
                Value::Object(m) => m.values().collect(),
                Value::Array(a) => a.iter().collect(),
                _ => continue,
            };
            for c in entries {
                let name = text(c.get("command"));
                if name.is_empty() {
                    continue;
                }
                let takes_args = c.get("args").and_then(|a| a.as_array()).map(|a| !a.is_empty()).unwrap_or(false)
                    || c.get("arg").and_then(|a| a.get("kind")).and_then(|k| k.as_str()).map(|k| k != "none").unwrap_or(false);
                commands.push(Command {
                    verb: verb.clone(),
                    name,
                    subsystem: text(c.get("subsystem")),
                    description: text(c.get("description")),
                    scpi: text(c.get("scpi")),
                    takes_args,
                });
            }
        }
    }
    ModelApi { manufacturer: text(doc.get("manufacturer")), notes: text(doc.get("notes")), commands }
}

/// The admin heading a subsystem files under, or None when it is not admin.
pub(crate) fn admin_group(subsystem: &str) -> Option<&'static str> {
    let s = subsystem.to_ascii_lowercase();
    ADMIN_SUBSYSTEMS.iter().find(|(p, _)| s.starts_with(p)).map(|(_, h)| *h)
}

/// "HP / Agilent / Keysight" → the name a person reads; the model alone when unknown.
fn display_name(api: &ModelApi, device: &Device) -> String {
    if api.manufacturer.is_empty() { device.model.clone() } else { format!("{} {}", api.manufacturer, device.model) }
}

fn label(text: &str) -> Value {
    json!({"En": text, "Fr": text, "De": text, "Es": text})
}

fn readonly(caption: &str, value: &str, width: &str) -> Value {
    json!({
        "type": "_TextInput", "label": label(caption), "value_default": if value.is_empty() { "—" } else { value },
        "read_only": true, "layout": {"width": width, "font": 12}
    })
}

fn block(title: &str, columns: u64, fields: Map<String, Value>) -> Value {
    let mut description = label(title);
    description["show_label"] = json!(true);
    json!({"type": "OcaBlock", "description": description, "layout_columns": columns, "layout": {"weight": 0}, "fields": fields})
}

fn button(dtype: &str, c: &Command) -> Value {
    let caption = c.name.trim_start_matches("Do_").trim_start_matches("Get_").replace('_', " ").to_uppercase();
    let tip = if c.scpi.is_empty() { c.description.clone() } else { format!("{} — {}", c.scpi, c.description) };
    json!({
        "type": "_GuiActuator", "AES70": "OcaBooleanActuator",
        "label": {"inactive": {"text": label(&caption), "text_size": 11, "text_color": "#cccccc"}},
        "tooltip": tip,
        "layout": {"height": 34, "width": "100%", "stretch": "width", "font": 11, "padx": 3, "pady": 3},
        "komand_handler": {"enable": true, "komand_type": c.verb, "sub_path": dtype, "command": c.name, "input_name": "", "converter": ""}
    })
}

fn last_reply() -> Value {
    json!({
        "type": "_TextInput", "label": label("Last reply"), "value_default": "---",
        "komand_readout": true, "read_only": true, "layout": {"width": "100%", "font": 13}
    })
}

/// The header block: which box this page drives.
pub(crate) fn header(api: &ModelApi, device: &Device) -> Value {
    let make = if api.manufacturer.is_empty() { "—".to_string() } else { api.manufacturer.clone() };
    let mut f = Map::new();
    f.insert("Name".into(), readonly("Device", &display_name(api, device), "40%"));
    f.insert("Make_Model".into(), readonly("Make · Model", &format!("{make} · {}", device.model), "30%"));
    f.insert("Address".into(), readonly("Address", &device.resource, "30%"));
    block("Device", 3, f)
}

/// The Info page, as a one-panel template (`{"info": OcaBin}`).
pub(crate) fn info_page(api: &ModelApi, device: &Device) -> Value {
    let mut ident = Map::new();
    for (k, caption, value) in [
        ("Name", "Name", display_name(api, device)),
        ("Make", "Make", api.manufacturer.clone()),
        ("Model", "Model", device.model.clone()),
        ("Family", "Family", device.dtype.clone()),
        ("Description", "What it is", api.notes.clone()),
    ] {
        ident.insert(k.into(), readonly(caption, &value, "100%"));
    }
    let mut wire = Map::new();
    let prefix = device.write_topic.trim_end_matches("/Write").to_string();
    for (k, caption, value) in [
        ("Address", "Address (VISA resource)", device.resource.clone()),
        ("Serial", "Serial", device.serial.clone()),
        ("Topic", "Device topic", prefix),
        ("Write_Topic", "Commands go to", device.write_topic.clone()),
    ] {
        wire.insert(k.into(), readonly(caption, &value, "100%"));
    }
    let mut live = Map::new();
    if let Some(idn) = api.commands.iter().find(|c| c.verb == "get" && c.scpi.eq_ignore_ascii_case("*IDN?")) {
        live.insert("Ask_Identity".into(), button(&device.dtype, idn));
    }
    live.insert("Identity_Readout".into(), last_reply());
    let mut counts = Map::new();
    for verb in ["get", "set", "do", "rig", "nab"] {
        let n = api.commands.iter().filter(|c| c.verb == verb).count();
        if n > 0 {
            counts.insert(format!("Count_{verb}"), readonly(&verb.to_uppercase(), &n.to_string(), "20%"));
        }
    }
    let mut blocks = Map::new();
    blocks.insert(HEADER_BLOCK.into(), header(api, device));
    blocks.insert("Identity".into(), block("Identity", 1, ident));
    blocks.insert("On_The_Wire".into(), block("On the wire", 1, wire));
    blocks.insert("Live".into(), block("Live identity", 2, live));
    if !counts.is_empty() {
        blocks.insert("Commands".into(), block("Commands this model declares", 5, counts));
    }
    json!({ INFO_TAB: {"type": "OcaBin", "description": label("Info"), "behavior": {"overflow_ns": "auto"}, "blocks": blocks} })
}

/// The System Admin page: every admin command this model declares, by subsystem.
pub(crate) fn admin_page(api: &ModelApi, device: &Device) -> Value {
    let mut groups: Vec<(&'static str, Vec<&Command>)> = Vec::new();
    for c in api.commands.iter().filter(|c| (c.verb == "do" || c.verb == "get") && !c.takes_args) {
        let Some(heading) = admin_group(&c.subsystem) else { continue };
        match groups.iter_mut().find(|(h, _)| *h == heading) {
            Some((_, list)) => list.push(c),
            None => groups.push((heading, vec![c])),
        }
    }
    let mut blocks = Map::new();
    blocks.insert(HEADER_BLOCK.into(), header(api, device));
    let mut reply = Map::new();
    reply.insert("Admin_Readout".into(), last_reply());
    blocks.insert("Reply".into(), block("Reply", 1, reply));
    if groups.is_empty() {
        let mut none = Map::new();
        none.insert("Nothing".into(), readonly("System commands", "This model's library declares none", "100%"));
        blocks.insert("None".into(), block("System administration", 1, none));
    }
    for (heading, list) in groups {
        let mut fields = Map::new();
        for c in list {
            fields.insert(c.name.clone(), button(&device.dtype, c));
        }
        let key = heading.replace([' ', '(', ')', '.'], "_");
        blocks.insert(key, block(heading, 4, fields));
    }
    json!({ ADMIN_TAB: {"type": "OcaBin", "description": label("System Admin"), "behavior": {"overflow_ns": "auto"}, "blocks": blocks} })
}

/// Put the header first in every OcaBin of a page document, unless it has one.
pub(crate) fn with_header(document: &mut Value, header: &Value) {
    let Some(panels) = document.as_object_mut() else { return };
    for panel in panels.values_mut() {
        let Some(bin) = panel.as_object_mut() else { continue };
        let Some(blocks) = bin.get("blocks").and_then(|b| b.as_object()).cloned() else { continue };
        if blocks.contains_key(HEADER_BLOCK) {
            continue;
        }
        let mut first = Map::new();
        first.insert(HEADER_BLOCK.into(), header.clone());
        first.extend(blocks);
        bin.insert("blocks".into(), Value::Object(first));
    }
}

#[cfg(test)]
#[path = "admin_pages_tests.rs"]
mod admin_pages_tests;
