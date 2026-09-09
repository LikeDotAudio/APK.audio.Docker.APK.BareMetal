// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! SCPI and KOMAND vocabulary helpers.

use std::path::{Path, PathBuf};
use serde_json::Value;

use super::komand_root;

/// Where a model's two authored files live, by model name.
pub(crate) fn model_directory(root: &Path, model: &str) -> Option<PathBuf> {
    let families = std::fs::read_dir(komand_root(root)).ok()?;
    for family in families.flatten() {
        let Ok(models) = std::fs::read_dir(family.path()) else { continue };
        for directory in models.flatten() {
            let name = directory.file_name();
            let name = name.to_str().unwrap_or_default();
            // `HP_8903B` -> `8903B`, matching load_capabilities' key.
            if name.splitn(2, '_').last().unwrap_or(name) == model {
                return Some(directory.path());
            }
        }
    }
    None
}

/// One command's SCPI out of a model's KOMAND table, whichever verb holds it.
pub(crate) fn komand_scpi(root: &Path, model: &str, command: &str) -> Option<String> {
    let directory = model_directory(root, model)?;
    let path = directory.join(format!("{model}.komand"));
    let document: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    for verb in ["do", "set", "rig", "nab"] {
        if let Some(s) = document.get(verb).and_then(|v| v.get(command))
            .and_then(|c| c.get("scpi")).and_then(|s| s.as_str())
        {
            return Some(s.to_string());
        }
    }
    None
}
