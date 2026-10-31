// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Cold start: seed the mirror from the panel files an earlier run wrote, so
//! the tables are not empty while the broker's retained replay arrives.

use std::path::Path;

use super::state::{Fields, State};
use super::tabs::{category_for_document, out_dir};

const IDENTITY_FIELDS: [&str; 6] = ["resource", "addresses", "source", "host", "model", "device"];

/// Seed `state.collected` from an earlier run's panels. A row with none of
/// `IDENTITY_FIELDS` is DROPPED and counted, never keyed on its own position:
/// that named 54 rows `dev_<n>` and put them in `bench.json` (PLAN-207.01).
///
/// A document whose key does not resolve to a category is dropped and named,
/// never seeded — see `category_for_document`.
pub fn load_snapshots_from_disk(root: &Path, state: &mut State) {
    let dir = out_dir(root);
    if !dir.is_dir() { return; }

    fn walk_dir(root: &Path, path: &Path, state: &mut State, dropped: &mut usize, ghosts: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk_dir(root, &p, state, dropped, ghosts);
                } else if p.extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&content) {
                            if let Some(obj) = doc.as_object() {
                                for (key, val) in obj {
                                    if key == "Device_Scan" { continue; }
                                    let Some(cat) = category_for_document(root, &p, key) else {
                                        ghosts.push(format!("{} names '{key}'", p.display()));
                                        continue;
                                    };
                                    let cat = &cat;
                                    if let Some(blocks) = val.get("blocks").and_then(|b| b.as_object()) {
                                        for (_blk_name, blk_val) in blocks {
                                            if let Some(data) = blk_val.get("data").and_then(|d| d.as_array()) {
                                                let cat_entry = state.collected.entry(cat.clone()).or_default();
                                                for row in data {
                                                    if let Some(row_obj) = row.as_object() {
                                                        let mut fields = Fields::new();
                                                        for (k, v) in row_obj {
                                                            if let Some(s) = v.as_str() {
                                                                fields.insert(k.clone(), s.to_string());
                                                            }
                                                        }
                                                        let Some(key) = IDENTITY_FIELDS.iter().find_map(|f| fields.get(*f)).cloned()
                                                            else { *dropped += 1; continue; };
                                                        cat_entry.insert(key, fields);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut dropped = 0usize;
    let mut ghosts = Vec::new();
    walk_dir(root, &dir, state, &mut dropped, &mut ghosts);
    println!("[discovered-gui] loaded snapshots from disk: {} category(ies), {dropped} address-less row(s) dropped", state.collected.len());
    for ghost in &ghosts {
        println!("⚠️  [DISCOVERED-GUI] not a category, not seeded: {ghost}");
    }
}

#[cfg(test)]
#[path = "snapshots_tests.rs"]
mod tests;
