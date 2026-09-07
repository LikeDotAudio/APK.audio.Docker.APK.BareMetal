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
//! Owns: where `bench.json` lives, and the merge of a scan into it.
//! Must not: delete a row, or renumber one.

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
    let mut appended = Vec::new();
    for d in found {
        if listed.contains(&d.resource) {
            continue;
        }
        out.push(d.clone());
        let device = d
            .write_topic
            .rsplit('/')
            .nth(1)
            .and_then(|s| s.strip_prefix("Dev"))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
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
