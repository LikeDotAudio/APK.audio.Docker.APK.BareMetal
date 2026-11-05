// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One device's panels: binding one panel document to one device (`prepare`)
//! and stamping a device's whole instrument file (`instantiate`).
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{Map, Value};

use super::admin_pages;
use super::identity::{device_folder_slug, slot_of, Device};
use super::library::template;
use super::panel_template::{
    apply_domains, bind_control, bind_node, bind_readout, bind_state, channel_count,
    prune_unbindable, repeat_channels, substitute,
};
use super::trees::{read_panel, write_panel};

// ── Template binding ─────────────────────────────────────────────────────────

/// Bind one panel document to one device: tokens, limits, topics, slot.
///
/// Every panel goes through here, whether it was stamped on its own or nested
/// into a group, so a module strip in the bank-of-8 is bound exactly as tightly
/// as the same strip on its own tab. Returns `(doc, (writes, reads))` — what the
/// panel can SAY against what it can HEAR, counted apart because a console with
/// controls and no readouts (PLAN-60.02) is invisible under one "bound" total.
pub(super) fn prepare(
    document: &Value,
    device: &Device,
    tokens: Option<&BTreeMap<String, String>>,
    caps_by_model: &HashMap<String, Value>,
) -> (Value, (usize, usize)) {
    let slot = slot_of(&device.resource);
    let empty = Value::Object(Map::new());
    let caps = caps_by_model.get(&device.model).unwrap_or(&empty);

    let mut marks = tokens.cloned().unwrap_or_default();
    marks.entry("model".into()).or_insert_with(|| device.model.clone());
    marks.entry("resource".into()).or_insert_with(|| device.resource.clone());
    marks.entry("family".into()).or_insert_with(|| device.dtype.clone());
    // The device's identity as a topic segment — the same string its folder is
    // named for. A panel needs it to address something ABOUT this instrument
    // that is not on this instrument: the LINK page and a module's own page are
    // two files, and "this module is excluded from the link" is one fact they
    // both have to see.
    marks
        .entry("slug".into())
        .or_insert_with(|| device_folder_slug(device));
    marks
        .entry("slot".into())
        .or_insert_with(|| slot.map(|s| s.to_string()).unwrap_or_else(|| "-".into()));

    let mut document = prune_unbindable(substitute(document, &marks), caps);
    apply_domains(&mut document, caps);

    // SCPI channel numbering is 1-based; the GPIB secondary address is 0-based.
    //
    // Both spellings of the index go out, because both are in use across the
    // vocabularies this binds: a mainframe addresses a slot as
    // `INST:NSEL <chan>`, the Rigol a channel as `:CHANnel<n>:SCALe`. They name
    // the same fact, and a strip that stands for one channel means the same
    // thing by either.
    let mut parameters = BTreeMap::new();
    if let Some(chan) = marks.get("chan") {
        parameters.insert("chan".to_string(), chan.clone());
        parameters.insert("n".to_string(), chan.clone());
    } else if let Some(s) = slot {
        parameters.insert("chan".to_string(), (s + 1).to_string());
        parameters.insert("n".to_string(), (s + 1).to_string());
    }

    let (mut writes, mut reads) = (bind_node(&mut document, &device.write_topic, &device.model, &parameters), 0);

    // `/Read` is where the VISA daemon publishes what the instrument answered;
    // the Write topic is where commands go.
    if let Some(base) = device.write_topic.strip_suffix("/Write") {
        reads += bind_readout(&mut document, &format!("{base}/Read"));
        // The same base serves the other two directions a non-VISA device uses:
        // `<base>/Control/<Verb>` for what the operator asks of it, and what its
        // discovery agent already says about it: `<base>/<field>` leaves, or for
        // VISA one object at `<base>` read by key (see `bind_state`).
        writes += bind_control(&mut document, base);
        reads += bind_state(&mut document, base);
    }
    (document, (writes, reads))
}

/// Stamp `<Type>.json` for one device, exploding its top-level keys to tabs.
///
/// The frontend builds tabs from folders (`WindowManager.TabContainer`), so the
/// instrument file's top-level keys carry the sub-tab structure and the author
/// writes one flat file instead of five folders of one panel each:
///
/// ```text
/// {"amplitude": {...}, "bandwidth": {...}}  ->  0_amplitude/, 1_bandwidth/
/// ```
///
/// Key order is tab order, which is why the `<i>_` prefix goes on: TabContainer
/// sorts on it, and OaTopicMaker strips it back off, so the topic a widget
/// publishes on is unchanged by the numbering.
///
/// A key may instead hold a MAP of panels — the Router's `Coax` tab is two cards
/// stacked in one pane — which is the same either-a-node-or-a-map test
/// LoaderOrchestrator already makes on a file's own root. One key and one panel
/// means no sub-tab at all: the file lands straight in the device folder, as the
/// single-panel types (DMM, Load, LCR, …) have always rendered.
pub(super) fn instantiate(
    root: &Path,
    itype: &str,
    out_directory: &Path,
    device: &Device,
    caps: &HashMap<String, Value>,
) -> (usize, (usize, usize)) {
    let path = template(root, itype, "");
    let Some(document) = read_panel(&path) else {
        println!("[instrument-gui] template missing: {}", path.display());
        return (0, (0, 0));
    };
    let Some(entries) = document.as_object() else {
        return (0, (0, 0));
    };

    let channels = channel_count(caps, &device.model);

    // Every device also gets an Info and a System Admin page, and every page a
    // header naming the box (admin_pages.rs) — so there is no single-panel
    // layout any more: the family's own page is the first of three tabs.
    let api = admin_pages::model_api(root, device);
    let head = admin_pages::header(&api, device);
    let mut pages: Vec<(String, Value)> = entries.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for extra in [admin_pages::info_page(&api, device), admin_pages::admin_page(&api, device)] {
        if let Some((k, v)) = extra.as_object().and_then(|m| m.iter().next()) {
            pages.push((k.clone(), v.clone()));
        }
    }

    let (mut panels, mut counts) = (0, (0, 0));
    for (i, (tab, node)) in pages.iter().enumerate() {
        // Either the value IS a panel, or it is a map of them.
        let stack: Map<String, Value> = if node.get("type").map(|t| t.is_string()) == Some(true) {
            let mut m = Map::new();
            m.insert(tab.clone(), node.clone());
            m
        } else {
            node.as_object().cloned().unwrap_or_default()
        };
        for (j, (name, panel)) in stack.iter().enumerate() {
            let mut one = Map::new();
            one.insert(name.clone(), panel.clone());
            let (mut bound, n) = prepare(&Value::Object(one), device, None, caps);
            repeat_channels(&mut bound, &device.model, channels);
            admin_pages::with_header(&mut bound, &head);
            write_panel(
                &out_directory.join(format!("{i}_{tab}")).join(format!("{j}_{name}.json")),
                &bound,
            );
            counts = (counts.0 + n.0, counts.1 + n.1);
            panels += 1;
        }
    }
    (panels, counts)
}

#[cfg(test)]
#[path = "binding_tests.rs"]
mod binding_tests;
