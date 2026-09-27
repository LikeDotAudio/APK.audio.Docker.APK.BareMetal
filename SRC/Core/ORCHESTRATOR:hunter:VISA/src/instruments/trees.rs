// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The generated frame trees: where they live, reading and writing one panel
//! file, and pruning the folders no live device or group asked for.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::stamps::STAMP;

/// Output root for by-type instrument panels: the Instruments tab.
///
/// `left_100`, not `left_50` — an instrument gets the FULL tab width, because a
/// bench panel reads better across the whole window than squeezed into a column.
/// See `WindowManager.parseSplitName` — `/^(left|right|top|bottom)_(\d+)$/`,
/// the number being percent of the parent.
pub(super) fn out_root(root: &Path) -> PathBuf {
    tree_root(root, INSTRUMENT_TREE)
}

/// The frame tree the bench's own panels are written into.
pub(super) const INSTRUMENT_TREE: &str = "1_Instruments/left_100";

/// The frame tree behind the Device Consoles display — ONE TAB PER DEVICE.
///
/// This tree is deliberately FLAT: a device folder sits directly in it, so the
/// tab strip's tier 1 is the device and tier 2 is that device's own panels.
/// Every other tree in this module nests the device one level down under a
/// family or type tab. This one must not: a tier-1 strip of
/// RAVENNA / SAP / NMOS / GOOGLE CAST makes finding one box depend on knowing
/// which protocol found it first, and the nine VISA types name no `tree` at all,
/// so they would fall to `INSTRUMENT_TREE` and leave the bench off a display
/// that promises everything the scan found.
///
/// So there is no family tab here and every device is stamped in, VISA
/// included. See `build` for the two placements a bench instrument gets.
pub(super) const CONSOLE_TREE: &str = "7_Device_Consoles";

/// Which frame tree a family's consoles land in, and therefore which OS display
/// shows them.
///
/// A bench instrument belongs on the Instruments tab (`out_root`). A Cast
/// speaker in the next room does not — filing it there would put a television in
/// the rack and the Instruments tab would stop meaning "the bench". So a
/// family's manifest entry may name its own tree with `"tree"`, and every
/// network family does.
///
/// `"tree"` names a family's SECOND home, not its only one: every device is on
/// Device Consoles regardless, and this says whether it is ALSO filed by type on
/// the bench.
pub(super) fn tree_root(root: &Path, tree: &str) -> PathBuf {
    let mut path = crate::frontend_root(root).join("Gui_Frames");
    for segment in tree.split('/') {
        path = path.join(segment);
    }
    path
}

/// Load one authored panel, or None if it isn't one.
pub(super) fn read_panel(path: &Path) -> Option<Value> {
    let body = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&body) {
        Ok(v) => Some(v),
        Err(e) => {
            println!("[instrument-gui] skipping malformed {}: {e}", path.display());
            None
        }
    }
}

pub(super) fn write_panel(path: &Path, document: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(document) {
        Ok(body) => {
            if let Err(e) = std::fs::write(path, body) {
                println!("[instrument-gui] could not write {}: {e}", path.display());
            }
        }
        Err(e) => println!("[instrument-gui] could not serialize {}: {e}", path.display()),
    }
}

/// Delete generated folders that no longer match a live device or group.
///
/// `wanted` holds paths relative to the output root. Matching on the stamp file
/// rather than on a fixed depth, because a device panel sits at `<tab>/<slug>`
/// and a group panel one level deeper at `<tab>/<group>/<slug>`. Only stamped
/// directories are removed — see `STAMP`.
pub(super) fn prune(root: &Path, tree: &str, wanted: &BTreeSet<String>) {
    let out = tree_root(root, tree);
    if !out.is_dir() {
        return;
    }

    let mut stale = Vec::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_dir() || !entry.path().join(STAMP).is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&out) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if !wanted.contains(&rel) {
            stale.push((rel, entry.path().to_path_buf()));
        }
    }
    for (rel, path) in stale {
        let _ = std::fs::remove_dir_all(&path);
        println!("[instrument-gui] pruned {rel}");
    }

    // Empty tab/group folders go with them, so a type that vanished from the
    // bench does not leave a dead tab behind. Deepest-first, so a group folder
    // emptied by its own pruning is collected in the same pass.
    let mut dirs: Vec<PathBuf> = walkdir::WalkDir::new(&out)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.path().to_path_buf())
        .collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for directory in dirs {
        if directory == out {
            continue;
        }
        if std::fs::read_dir(&directory).map(|mut e| e.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(&directory);
        }
    }
}
