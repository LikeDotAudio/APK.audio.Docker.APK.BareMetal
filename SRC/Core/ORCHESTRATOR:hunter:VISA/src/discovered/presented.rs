// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Discovered tables, presented on the bus like every device panel.
//!
//! PLAN-3427.01. `write_panels_into` and `write_scan_panel` write the
//! Discovered display's tabs — one folder per category under
//! `FrontEnd/Gui_Frames/0_discovered/` — and those files reached a browser only
//! through the node's shared `gui-frames` volume, which the web stack read and
//! the editor API's save route wrote: shared mutable state across repositories. The
//! house rule is that a panel is presented retained at
//! `APK.audio/System/Gui/Panels/<key>`, so each tab folder this module finds is
//! one panel document in the shape `instruments::present` already publishes
//! and the shell's bus-panels frame already grafts:
//!
//! ```text
//! { "key": "Discovered-4_Audio_Over_IP_midi", "folder": "midi",
//!   "source": "orchestrator",
//!   "placements": [ { "at": "Discovered/4_Audio_Over_IP",
//!                     "frames": [ { "path": "midi.json", "content": {…} } ] } ] }
//! ```
//!
//! A folder's DIRECT `.json` files are its frames; a folder under it is its own
//! panel (`0_All_Discovered/All_Discovered.json` and
//! `0_All_Discovered/all_discovered/all_discovered.json` are two), which is how
//! the server's walk would have drawn them. `present` publishes these beside
//! the device panels, only when changed, and empties a key whose folder went.
//! The display that grafts them names `"panels": "Discovered"`
//! (`OS/Discovered/display.json`).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use super::tabs::out_dir;

/// The placement root, and the `"panels"` value of the OS display that draws
/// it. The display's own id, so a tab lands where the files used to be served.
pub const PLACEMENT: &str = "Discovered";

/// Who presented these, for a reader telling them apart from a plugin's.
const SOURCE: &str = "orchestrator";

/// `{key: panel document}` for every Discovered tab folder under `root`.
pub fn panel_documents(root: &Path) -> BTreeMap<String, Value> {
    let base = out_dir(root);
    let mut documents = BTreeMap::new();
    for entry in walkdir::WalkDir::new(&base).min_depth(1).into_iter().flatten() {
        if !entry.file_type().is_dir() {
            continue;
        }
        let directory = entry.path();
        let frames = frames_in(directory);
        if frames.is_empty() {
            continue;
        }
        let Ok(rel) = directory.strip_prefix(&base) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        // Hidden and dunder folders are skipped, as the server's walk skips them.
        if rel.split('/').any(|seg| seg.starts_with('.') || seg.starts_with("__")) {
            continue;
        }
        let (parent, folder) = match rel.rsplit_once('/') {
            Some((parent, leaf)) => (parent.to_string(), leaf.to_string()),
            None => (String::new(), rel.clone()),
        };
        // ONE TOPIC SEGMENT: the contract's own folding (`sanitize_segment`), so
        // `10_Google and Apple/appletv` is a legal key and the same one each pass.
        let key = apkaudio_contracts::topics::sanitize_segment(&format!("{PLACEMENT}-{rel}"));
        let at = if parent.is_empty() { PLACEMENT.to_string() } else { format!("{PLACEMENT}/{parent}") };
        documents.insert(
            key.clone(),
            json!({
                "key": key,
                "folder": folder,
                "source": SOURCE,
                "placements": [ { "at": at, "frames": frames } ],
            }),
        );
    }
    documents
}

/// A folder's own `.json` files as `{path, content}`, by name. Not recursive:
/// a subfolder is a tab of its own and its own panel.
fn frames_in(directory: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(directory) else { return Vec::new() };
    let mut files: Vec<(String, std::path::PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            (name.ends_with(".json") && !name.starts_with('.')).then(|| (name, e.path()))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|(name, path)| {
            let content: Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
            Some(json!({ "path": name, "content": content }))
        })
        .collect()
}

#[cfg(test)]
#[path = "presented_tests.rs"]
mod tests;
