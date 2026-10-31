// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! A model's command names, read off its own `.komand` table into its capability sheet.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::Value;
use std::path::Path;

/// The key `with_komand_names` writes into a model's capability sheet.
///
/// Private to this file and to `prune_unbindable`. It rides in the sheet rather
/// than in a table of its own because the sheet is the only per-model thing
/// `prepare` is handed, and widening `prepare`'s signature would have reached
/// into `instruments_tests.rs`.
pub(super) const KOMAND_NAMES: &str = "komand_names";

/// A model's capability sheet, plus every command name its own KOMAND table holds.
///
/// `<Model>.gui` says what the instrument IS; `<Model>.komand` says what it can
/// be TOLD. `load_capabilities` already walks the directory that holds both, so
/// the second is read there and carried alongside the first.
///
/// ABSENT IS NOT EMPTY. A model with no `.komand` at all gets no key here, and
/// `prune_unbindable` then prunes nothing — a console generated for a model the
/// library has never described is a different fault, held by PLAN-750.01, and
/// stripping every control off it would hide that rather than fix it.
pub(crate) fn with_komand_names(mut caps: Value, model_directory: &Path) -> Value {
    let Some(table) = std::fs::read_dir(model_directory).ok().and_then(|rd| {
        let mut hits: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map_or(false, |e| e == "komand"))
            .collect();
        hits.sort();
        hits.into_iter().next()
    }) else {
        return caps;
    };
    let Ok(body) = std::fs::read_to_string(&table) else { return caps };
    let Ok(document) = serde_json::from_str::<Value>(&body) else { return caps };

    // The four verb buckets `verbs::do_cmd`/`set` look in, and the same four
    // `hour_chime.KOMAND_VERBS` and §8.1 of `run_harvest_section8.py` read.
    let mut names: Vec<Value> = Vec::new();
    for verb in ["set", "do", "rig", "nab"] {
        if let Some(Value::Object(bucket)) = document.get(verb) {
            names.extend(bucket.keys().map(|k| Value::String(k.clone())));
        }
    }
    if names.is_empty() {
        return caps;
    }
    if let Value::Object(map) = &mut caps {
        map.insert(KOMAND_NAMES.to_string(), Value::Array(names));
    }
    caps
}

#[cfg(test)]
#[path = "komand_names_tests.rs"]
mod komand_names_tests;
