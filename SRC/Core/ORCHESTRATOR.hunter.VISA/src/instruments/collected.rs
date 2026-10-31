// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Turning the discovery mirror's `collected` map into `build`'s device list,
//! and deciding which categories have a console at all.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move. The
//! `devices_from_collected` doc, which had drifted onto
//! `visa_fields_verified_now`, is back on its own function.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::discovered::{Collected, Fields};

use super::identity::{Device, VISA_TOPIC_ROOT};
use super::library::read_manifest;
use super::roster;

/// First of `keys` this device actually carries, cleaned up for use as an
/// identity — a topic segment, a folder name, a token in a panel.
///
/// The families disagree about what the same fact is called: a meter has a
/// `model`, a Cast speaker a `friendly_name`, an Apple TV a `device`, a printer
/// a `printer`, a RAVENNA node a `stream`. They are all the answer to "what is
/// this thing called", so they are asked for in one place rather than in a
/// dozen `match` arms that would each have to be kept in step with its agent.
fn first_field(fields: &Fields, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(raw) = fields.get(*key) else { continue };
        // `addresses` is a LIST — "44.44.44.155, fe80::4ad6:...%enp12s0". The
        // first entry is the routable one the agents put first, and a comma in
        // a folder name helps nobody.
        //
        // ONLY `addresses`. A VISA resource has commas of its own —
        // `TCPIP::gw::gpib7,11::INSTR` — and cutting it there turned every
        // instrument on a gateway's bus into `TCPIP::gw::gpib7`: one address,
        // so the roster knew 3 instruments where 14 answered.
        let one = if *key == "addresses" { raw.split(',').next().unwrap_or(raw.as_str()) } else { raw.as_str() }.trim();
        if one.is_empty() || one == "N/A" {
            continue;
        }
        return Some(one.replace(' ', "_"));
    }
    None
}

/// Which authored console template serves each of these categories.
///
/// A VISA category is its own type, so it names its template directly.
/// Everything else is one protocol family spread across several categories —
/// the four `cast_*` tabs are all Google Cast — so the family names the
/// template and one authored console serves the lot. Category is tried FIRST
/// so a single tab can still be specialised without giving every other tab in
/// its family a copy of the panel.
///
/// A CATEGORY ABSENT FROM THE RESULT HAS NO CONSOLE, and that is the ordinary
/// case rather than a fault — most families have none. It is also the whole
/// definition of "controllable" on this bench, which is why the resolution is
/// stated here once and asked for twice: `devices_from_collected` stamps a
/// panel per device from it, and `discovered::build_controllable_rows` lists
/// exactly the devices it stamped. Two copies of this precedence would be two
/// answers to one question the first time either moved, and the table would
/// then promise consoles that were never generated.
///
/// The manifest is read ONCE per call and the callers pass every category they
/// have. It is the disk read in this module that sits on the publish path.
pub fn console_types(
    root: &Path,
    categories: impl Iterator<Item = String>,
) -> BTreeMap<String, String> {
    let manifest = read_manifest(root);
    let authored = |key: &str| manifest.as_ref().and_then(|m| m.get(key)).is_some();

    let mut types = BTreeMap::new();
    for category in categories {
        if authored(&category) {
            types.insert(category.clone(), category);
        } else {
            let family = crate::discovered::family_of(&category);
            if authored(family) {
                types.insert(category, family.to_string());
            }
        }
    }
    types
}

/// Does this VISA row say, in its own fields, that the instrument proved
/// itself within the trust window? `connected` 1 AND a fresh `verified_at`.
fn visa_fields_verified_now(fields: &Fields) -> bool {
    let doc: serde_json::Map<String, Value> = fields
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    apkaudio_bench::device_doc::text(&doc, "connected").trim() == "1"
        && apkaudio_bench::device_doc::is_fresh(&doc, apkaudio_bench::device_doc::now_secs())
}

/// Adapt the discovery mirror's `collected` map to `build`'s device list.
///
/// VISA categories ARE the knowledge-base type (DMM, Spectrum, …), so the
/// category name selects the template. `_topic_prefix` is recorded by the
/// collector for every family because the device's Write topic cannot be
/// reconstructed from the row fields alone — the VISA Dev index appears in none
/// of them, and neither does a Cast device's category.
///
/// Every family, not only VISA: a discovered thing that can be addressed can
/// have a console, and after `discovered::ingest` learned to record the topic
/// prefix universally, they all can. What still gates a device is whether
/// anyone has AUTHORED a console for its kind — an unauthored family is
/// reported and skipped, the same way an unauthored instrument type is.

pub fn devices_from_collected(root: &Path, collected: &Collected) -> Vec<Device> {
    let types = console_types(root, collected.keys().cloned());
    let mut devices = Vec::new();

    for (category, blocks) in collected {
        let Some(dtype) = types.get(category) else { continue };

        for (block, fields) in blocks {
            let Some(prefix) = fields.get("_topic_prefix") else {
                continue;
            };
            // A VISA document that is not verified NOW did not answer this
            // pass, whatever it once said. Left out here so the roster reads
            // it as unconfirmed rather than as found; its console still comes
            // from the roster row, keyed by serial. See `device_doc`'s trust
            // window.
            if prefix.starts_with(VISA_TOPIC_ROOT.as_str()) && !visa_fields_verified_now(fields) {
                continue;
            }
            // The block name is the last resort for both, and a good one: it is
            // what the collector already chose as this device's identity within
            // its category, so it is unique there by construction.
            let fallback = block.replace(' ', "_");
            devices.push(Device {
                dtype: dtype.clone(),
                model: first_field(fields, &["model", "friendly_name", "device", "service",
                                             "printer", "stream", "instance"])
                    .unwrap_or_else(|| fallback.clone()),
                resource: first_field(fields, &["resource", "addresses", "address", "hostname",
                                                 "host", "source", "mac"])
                    .unwrap_or(fallback),
                serial: roster::real_serial(&first_field(fields, &["serial"]).unwrap_or_default()),
                write_topic: format!("{prefix}/Write"),
            });
        }
    }

    // `collected` is a BTreeMap, so its keys are already unique and sorted --
    // the BTreeSet this used to collect into was saying so a second time.
    for category in collected.keys().filter(|c| !types.contains_key(*c)) {
        println!("[instrument-gui] no console authored for '{category}' — its devices are                   listed in Discovered but have no control surface");
    }
    devices
}

#[cfg(test)]
#[path = "collected_tests.rs"]
mod collected_tests;
