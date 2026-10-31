// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The `STAMP` marker: writing it beside every generated folder, and reading
//! the device list back out of the console tree.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use super::identity::Device;
use super::roster;
use super::trees::{read_panel, tree_root, CONSOLE_TREE};

/// Marker file identifying a generated device folder.
///
/// Pruning only ever deletes directories carrying this, so a hand-authored panel
/// dropped into the same tree survives — deleting someone's authored work
/// because it sat in a generated directory is not a recoverable mistake.
pub(super) const STAMP: &str = ".generated-by-apkaudio";

pub(super) fn write_stamp(directory: &Path, body: &Value) {
    let _ = std::fs::create_dir_all(directory);
    if let Ok(text) = serde_json::to_string_pretty(body) {
        let _ = std::fs::write(directory.join(STAMP), text);
    }
}

/// Every device the console tree already remembers — the inverse of `write_stamp`.
///
/// `write_stamp` records the whole of a `Device` beside the panels it produced,
/// so the console tree IS the device list and no broker is needed to say what
/// was on the bench. This reads it back, which is what makes an offline rebuild
/// possible: `build` is a pure function of its slice, and the slice is on disk.
///
/// `CONSOLE_TREE` and not the instrument tree, because every device is stamped
/// there regardless of the family's declared home — see `build`. The group
/// stamps under `INSTRUMENT_TREE` carry `group`/`members` rather than the four
/// device fields, and would decode to nothing here anyway; reading one tree
/// keeps that from being an accident.
///
/// Sorted by slug so a rebuild is reproducible: `walkdir` yields directory
/// order, and a device list whose order depends on the filesystem would make
/// the `Dev<n>` index a fact about the inode table.
pub fn devices_from_stamps(root: &Path) -> Vec<Device> {
    let out = tree_root(root, CONSOLE_TREE);
    let mut found: BTreeMap<String, Device> = BTreeMap::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_dir() {
            continue;
        }
        let stamp = entry.path().join(STAMP);
        if !stamp.is_file() {
            continue;
        }
        let Some(body) = read_panel(&stamp) else { continue };
        let field = |key: &str| body.get(key).and_then(|v| v.as_str()).map(str::to_string);
        // All four or none. A stamp missing one is a group marker or a hand-made
        // file, and inventing an empty write topic for it would stamp a console
        // bound to nothing — the failure the four-field check exists to refuse.
        let (Some(dtype), Some(model), Some(resource), Some(write_topic)) = (
            field("type"),
            field("model"),
            field("resource"),
            field("write_topic"),
        ) else {
            continue;
        };
        let key = entry
            .path()
            .strip_prefix(&out)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| model.clone());
        // A FIFTH FIELD AND NOT A FIFTH REQUIREMENT: stamps written before
        // PLAN-787.01 have no serial, and refusing those would empty the tree.
        let serial = roster::real_serial(&field("serial").unwrap_or_default());
        found.insert(key, Device { dtype, model, resource, write_topic, serial });
    }
    found.into_values().collect()
}

#[cfg(test)]
#[path = "stamps_tests.rs"]
mod stamps_tests;
