// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bench roster — what is INSTALLED, as against what answered today.
//!
//! Carved out of `instruments/mod.rs` under PLAN-343.01, which holds the seven
//! files the god-function work is breaking up. A CHILD module attached with
//! `#[path]` rather than a sibling, the same choice `discovered_publishing.rs`
//! made and for the same reason: `use super::*` reaches `Device`, `read_panel`
//! and the rest without a single `pub(crate)`, so the move widened no
//! visibility. A sibling would have needed five, which is a redesign wearing a
//! move's clothes.
//!
//! `pub(super)` on the two entry points and NOT wider. Private in a child is
//! reachable by the child alone; `pub(super)` restores exactly the reach these
//! had as private items of `mod.rs` -- that file and its descendants, which
//! includes `instruments_tests.rs` -- and adds nothing. The move is a move.
//!
//! A SCAN THAT MISSES A DEVICE IS A FACT ABOUT THE SCAN. The builder once took
//! the scan as the whole truth and deleted every folder not in it, so one pass
//! where a GPIB gateway did not enumerate took out eight multimeters, seven
//! supply modules and two loads, panels and all.
//!
//! Owns: where `bench.json` lives, the merge of a scan into it, and the
//! allocation of `Dev<n>` to a device the record has never seen.
//! Must not: delete a row, or renumber one that is already listed.

use super::*;

/// The bench roster: what is INSTALLED, as opposed to what answered today.
const ROSTER: &str = "Core/Database/bench.json";

// Under the node, not the repository root: the two are a stack apart since the
// `APK:DOCKERS/` reorg, and only `node_directory` knows how to cross that. It was
// `backend_dir(root).join(ROSTER)` until 2026-09-05, which named a `backend/`
// level that dissolved on 2026-09-04 -- so the roster read as absent and the
// bench looked like it owned nothing.
pub(super) fn roster_path(root: &Path) -> PathBuf {
    crate::broker::node_directory(root).join(ROSTER)
}

/// Everything the bench has, whether or not this scan found it — see the module
/// header for what that cost when it was not so.
///
/// The roster also PINS the device index. `Dev<n>` is otherwise a per-model
/// counter over discovery order, so a scan that misses the meter at gpib7,4
/// renumbers every meter behind it: panels keep their topics and start reading
/// a different instrument. An index that moves is worse than one that is
/// occasionally absent.
///
/// A device found but not listed is APPENDED rather than argued with — the
/// record should learn from the bench, not need hand-editing every time
/// something new is plugged in. Existing rows are never rewritten, so aliases
/// and hand-set flags survive.
///
/// AN APPENDED ROW TAKES A FREE INDEX, NEVER THE ONE IT ARRIVED WITH.
/// `Dev<n>` reaches here already stamped, by `Protocol-visa`'s
/// `resource_manager.rs`, as a per-`(category, model)` counter over ONE sweep's
/// enumeration order. Two sweeps therefore both start at zero: the meter behind
/// the GPIB gateway and the meter on the local card are both `DMM/34401A/Dev0`,
/// and appending that verbatim pinned one Write topic onto two boxes. Measured
/// 2026-09-07: **14 of the 30 `(type, model, dev)` keys in `bench.json` were
/// claimed by more than one row**, and **8 of the 28 Write topics in
/// `7_Device_Consoles` were claimed by two or three consoles** — every button
/// on the losing panel driving the winning instrument. PLAN-519.01.
///
/// So the index the scan supplies is a SUGGESTION, honoured only when it is
/// free. This is not renumbering: a listed row keeps its index for ever, and
/// only a device the record has never seen is given one.
///
/// TWO ADDRESSES INTO ONE BOX MUST STILL LAND ON ONE TOPIC. The 33210A answers
/// at `.160`, `.162` and `.171` and is one instrument, so its three rows share
/// `Dev0` on purpose — `Capture Points/…/Generator` files all three under
/// serial `MY48000299`. The roster records that with a `serial` column, and
/// rows agreeing on a serial are ONE identity here: they neither collide nor
/// consume two indices. A found device carries no serial (`Device` has four
/// fields and the stamp holds those four), so a second address for a box
/// already listed is appended as a new identity and the operator joins them by
/// writing the serial into both rows — which is what "curated and
/// hand-editable" is for. PLAN-787.01 holds plumbing the serial through.
pub(super) fn merge_roster(root: &Path, found: &[Device]) -> Vec<Device> {
    let path = roster_path(root);
    let mut document = read_panel(&path).unwrap_or_else(|| json!({
        "schemaVersion": 1,
        "devices": [],
    }));

    let rows: Vec<Value> = document
        .get("devices")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();

    let by_resource: HashMap<String, Device> = found
        .iter()
        .map(|d| (d.resource.clone(), d.clone()))
        .collect();

    let mut out: Vec<Device> = Vec::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();

    // `(type, model)` -> the indices already spoken for, and by which identity.
    // Identity is the serial where the row declares one and the VISA resource
    // otherwise, so three addresses on one serial hold ONE index between them
    // and two boxes can never hold the same one.
    let mut claimed: HashMap<(String, String), BTreeMap<u64, String>> = HashMap::new();

    for row in &rows {
        let (Some(resource), Some(dtype), Some(model)) = (
            row.get("resource").and_then(|v| v.as_str()),
            row.get("type").and_then(|v| v.as_str()),
            row.get("model").and_then(|v| v.as_str()),
        ) else {
            println!("[instrument-gui] roster row without resource/type/model — skipped");
            continue;
        };
        listed.insert(resource.to_string());
        let device = row.get("dev").and_then(|v| v.as_u64()).unwrap_or(0);

        // The instrument is the authority on what it IS; the roster is the
        // authority on where it sits and what to call its topic.
        let (dtype, model) = match by_resource.get(resource) {
            Some(live) if live.model != model => {
                println!("[instrument-gui] {resource} is listed as {model} but answered \
                          {} — using the instrument's answer", live.model);
                (live.dtype.clone(), live.model.clone())
            }
            Some(live) => (live.dtype.clone(), live.model.clone()),
            None => (dtype.to_string(), model.to_string()),
        };

        // A row's identity: its serial if it declared one, else its resource.
        let identity = row
            .get("serial")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| resource.to_string());
        let key = (dtype.replace(' ', "_"), model.replace(' ', "_"));
        match claimed.entry(key.clone()).or_default().entry(device) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(identity);
            }
            std::collections::btree_map::Entry::Occupied(slot) if *slot.get() != identity => {
                // Never repaired here — the roster is curated and renumbering a
                // listed row moves a panel's topic under it. Reported, because
                // the alternative is two consoles quietly driving one box.
                println!("[instrument-gui] roster: {}/{} Dev{device} is claimed by both \
                          '{}' and '{identity}' — both consoles will drive one instrument; \
                          give one of them a free index in bench.json",
                         key.0, key.1, slot.get());
            }
            _ => {}
        }

        out.push(Device {
            dtype: dtype.replace(' ', "_"),
            model: model.replace(' ', "_"),
            resource: resource.to_string(),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/{}/{}/Dev{device}/Write",
                dtype.replace(' ', "_"),
                model.replace(' ', "_")
            ),
        });
    }

    // Anything the scan turned up that the record has never seen.
    //
    // ONE RESOURCE IS ONE ROW, AND `listed` HAS TO GROW AS THIS LOOP RUNS.
    // It was only ever filled from the rows already on disk, so a resource the
    // record had never seen but that appeared TWICE in one sweep was appended
    // twice — and, since PLAN-519.01 gave each append a free index, twice under
    // two different `Dev<n>`, which is two consoles for one box. `by_resource`
    // above is a HashMap and had already collapsed the repeat for the type
    // lookup; this loop walks `found` itself and did not. Measured 2026-09-07:
    // 14 of the 52 rows in `bench.json` were the interface address
    // `TCPIP::44.44.44.222::gpib7` written over and over under four models.
    // PLAN-650.01.
    let mut appended = Vec::new();
    for d in found {
        if !listed.insert(d.resource.clone()) {
            continue;
        }
        let key = (d.dtype.clone(), d.model.clone());
        let taken = claimed.entry(key).or_default();
        let suggested = d
            .write_topic
            .rsplit('/')
            .nth(1)
            .and_then(|s| s.strip_prefix("Dev"))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        // The scan's index if it is free, else the lowest that is. See the
        // header: the sweep counts from zero per model and two sweeps collide.
        let device = if taken.contains_key(&suggested) {
            let mut n = 0;
            while taken.contains_key(&n) {
                n += 1;
            }
            println!("[instrument-gui] {} {} at {} arrived as Dev{suggested}, which \
                      {} already holds — filed as Dev{n}",
                     d.dtype, d.model, d.resource, taken[&suggested]);
            n
        } else {
            suggested
        };
        taken.insert(device, d.resource.clone());

        let mut placed = d.clone();
        placed.write_topic = format!(
            "APK.audio/System/Protocols/visa/Device/{}/{}/Dev{device}/Write",
            d.dtype, d.model
        );
        out.push(placed);
        appended.push(json!({
            "resource": d.resource,
            "type": d.dtype,
            "model": d.model,
            "dev": device,
            "host": d.resource.split("::").nth(1).unwrap_or(""),
        }));
        println!("[instrument-gui] {} {} at {} is new — added to the bench roster",
                 d.dtype, d.model, d.resource);
    }

    if !appended.is_empty() {
        let mut all = rows;
        all.extend(appended);
        document["devices"] = Value::Array(all);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(&document) {
            Ok(text) => {
                let _ = std::fs::write(&path, text + "\n");
            }
            Err(e) => println!("[instrument-gui] could not write the roster: {e}"),
        }
    }

    if out.is_empty() {
        return found.to_vec();
    }
    println!("[instrument-gui] roster: {} instrument(s) known, {} answered this scan",
             out.len(), found.len());
    out
}
