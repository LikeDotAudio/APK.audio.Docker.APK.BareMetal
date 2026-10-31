// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Reading the authored library: the template roots, a family's folder, the
//! merged manifest, one template's path, and the capability sheets.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::panel_template::with_komand_names;
use super::trees::read_panel;

/// Every root a family's authored files may live under, VISA bench first.
///
/// A family is declared and drawn by the crate that speaks its protocol:
/// `Audio:Dante/gui/dante/dante.json` beside `Audio:Dante/src/`. The VISA bench
/// is the one root holding many families, because one crate drives all thirteen
/// of them over one transport. So this is a stack rather than a path, and the
/// order is precedence: a name that exists in two roots resolves to the bench.
///
/// Rebuilt per call rather than cached. It is a handful of `read_dir`s against a
/// tree of forty entries, run a handful of times per build pass, and a cache
/// here would mean a crate added mid-session draws nothing until a restart — the
/// exact failure mode `library_root` was written to end.
///
/// A DEPTH, NOT A NAMED TREE, for the reason `broker::module_dirs` states at
/// length: this walked the node root plus the one folder called `Vendors`, and a
/// crate that moved into a group folder stopped having a console with nothing
/// logged anywhere. `Audio:*` and `CLOCK:PTP` went into `AUDIO/` and `CLOCK/` on
/// 2026-09-04 and `Protocol-*` into `Protocol/` on 2026-09-07; measured at the
/// repair, this returned **7** crate roots where the tree holds **13**, and the
/// six it had lost are exactly the six families the old `check.sh deviceguis`
/// lane (retired since; nothing replaces it) was reporting as `NO CONSOLE` — avb, dante, dante_channels, midi, nmos, ptp.
/// Every one of them had a panel authored, in a folder nothing looked in.
///
/// So a directory carrying `gui/` is a crate and is taken; anything else is a
/// GROUP and is descended into, to `MAX_TEMPLATE_DEPTH`. That is the node root
/// at 1, a group at 2 and `Vendors/<vendor>/` at 3.
///
/// `check_device_consoles.py` mirrors this function and must move with it — the
/// two are read against each other, and a root one of them knows is a console
/// the other reports as missing.
pub(super) const MAX_TEMPLATE_DEPTH: usize = 3;

fn template_roots(root: &Path) -> Vec<PathBuf> {
    fn crates_in(directory: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            if path.join("gui").is_dir() {
                out.push(path);
                continue;
            }
            if depth + 1 < MAX_TEMPLATE_DEPTH {
                crates_in(&path, depth + 1, out);
            }
        }
    }

    let mut roots = vec![crate::library_root(root)];
    let mut crates: Vec<PathBuf> = Vec::new();
    crates_in(&crate::baremetal_root(root), 0, &mut crates);
    // Sorted as one list, vendors among the rest: the order is PRECEDENCE, and
    // two benches serving the same commit must resolve a family the same way.
    crates.sort();
    roots.extend(crates.into_iter().map(|c| c.join("gui")));
    roots
}

/// The folder prefix a bench family carries: `INSTRUMENTS/INSTRUMENT.DMM/`.
pub(crate) const FAMILY_PREFIX: &str = "INSTRUMENT.";

/// A family's folder under one root: `<base>/INSTRUMENT:<itype>` when that
/// exists, else `<base>/<itype>`. The prefix is the directory's only — the
/// family NAME everywhere it is data stays bare — and the bare fallback is
/// what every crate root (`gui/dante/`) and any pre-prefix tree still use.
///
/// THE TABLE FIRST (INSTRUMENTS IMPROVEMENTS #4): `<base>/families.json`
/// (`{"families": {"DMM": "INSTRUMENT.DMM", …}}`) names each family's folder,
/// so this does not restate INSTRUMENTS' prefix rule. A base without the file
/// (every crate root, a pre-table tree) or a family it does not list falls back
/// to the rule.
pub(crate) fn family_directory(base: &Path, itype: &str) -> PathBuf {
    if let Some(folder) = families_table(base).and_then(|t| t.get(itype).cloned()) {
        let listed = base.join(folder);
        if listed.is_dir() {
            return listed;
        }
    }
    let prefixed = base.join(format!("{FAMILY_PREFIX}{itype}"));
    if prefixed.is_dir() { prefixed } else { base.join(itype) }
}

/// `families` out of `<base>/families.json`, or None when there is none.
fn families_table(base: &Path) -> Option<std::collections::HashMap<String, String>> {
    let text = std::fs::read_to_string(base.join("families.json")).ok()?;
    let doc: Value = serde_json::from_str(&text).ok()?;
    let table = doc.get("families")?.as_object()?;
    Some(table.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
}

/// Where a family's own files are, or None if no root declares it.
fn template_root_for(root: &Path, itype: &str) -> Option<PathBuf> {
    template_roots(root).into_iter().find(|r| family_directory(r, itype).is_dir())
}

/// Every family declaration, merged across the roots in `template_roots` order.
///
/// One table keyed by device type, exactly as the single `manifest.json` was
/// before the families moved into their crates — so `build` still asks it one
/// question per device. A family declared twice keeps the first root's entry,
/// which is the bench. The root `check.sh instruments` lane holds the bench's
/// half (`manifest.json` against the `INSTRUMENT.*` folders, both ways); the
/// crates' own families are held by nothing since `check.sh binding` retired.
pub(super) fn read_manifest(root: &Path) -> Option<Value> {
    let mut merged = serde_json::Map::new();
    for base in template_roots(root) {
        let Some(Value::Object(entries)) = read_panel(&base.join("manifest.json")) else { continue };
        for (key, value) in entries {
            if key.starts_with('_') { continue }
            merged.entry(key).or_insert(value);
        }
    }
    (!merged.is_empty()).then(|| Value::Object(merged))
}

fn komand_root(root: &Path) -> PathBuf {
    // Same tree as the panels: an instrument's vocabulary and its control
    // surface are two halves of one declaration and now live together.
    crate::library_root(root)
}

// ── Instrument facts ─────────────────────────────────────────────────────────

/// What each model IS, from `Instruments/<Family>/<Model>/model.json`.
///
/// Channel counts and voltage/current ranges are properties of the instrument,
/// so they live with the SCPI vocabulary rather than in the panel. They must be
/// machine-readable here: this is what clamps a widget, and without it the 8V
/// module and the 60V module get the same one.
///
/// Keyed by model name, not by type — model names are unique across the KOMAND
/// tree, and a second type→directory table is a second thing to keep in sync.
/// The directory may carry a manufacturer prefix (`HP_8903B`), which is split
/// off so the key is the bare model.
pub(super) fn load_capabilities(root: &Path) -> HashMap<String, Value> {
    // THE WALK IS LIB.BENCH's (`declared::sheets`) since the VISA scan, which
    // reads the same sheets for its declared list, left for its own process
    // (PLAN-3316.01 step 6.6). Same order, same first-key-wins; the KOMAND
    // command names are this process's addition.
    let mut caps = HashMap::new();
    for (key, model_directory, value) in apkaudio_bench::declared::sheets(&komand_root(root)) {
        caps.entry(key).or_insert(with_komand_names(value, &model_directory));
    }
    caps
}

/// An instrument that is wired to the bench but cannot be discovered — the
/// shared type since PLAN-3316.01 step 6.6 (the VISA plugin reads it too).
pub use apkaudio_bench::declared::Declared;

/// Instruments declared in their own capability sheet rather than found.
///
/// Discovery asks `*IDN?` and believes the answer — useless for a switch matrix
/// that takes commands and answers none. So the sheet says so (see
/// `apkaudio_bench::declared` for the shape). The rule lives in LIB.BENCH, read
/// by `apk-visa` for its scan; this is the same answer for this repository,
/// kept for the tests that pin it against the shipped library.
#[cfg(test)]
pub fn declared_devices(root: &Path) -> Vec<Declared> {
    apkaudio_bench::declared::declared_devices(&komand_root(root))
}

// ── Files ────────────────────────────────────────────────────────────────────

/// Path of one of an instrument's two authored files.
pub(super) fn template(root: &Path, itype: &str, suffix: &str) -> PathBuf {
    // `INSTRUMENT:<itype>/gui/<itype><suffix>.json` on the bench; a crate root
    // is already a `gui/` and holds `<itype>/<itype><suffix>.json` directly.
    let leaf = |base: PathBuf| {
        let family = family_directory(&base, itype);
        let nested_gui = family.join("gui").join(format!("{itype}{suffix}.json"));
        if nested_gui.is_file() {
            nested_gui
        } else {
            family.join(format!("{itype}{suffix}.json"))
        }
    };
    // The fallback keeps the RETURN TYPE a path rather than an Option: callers
    // read it and treat "not there" as "not authored", which is the same answer
    // an undeclared family gave when there was one root.
    template_root_for(root, itype)
        .map(leaf)
        .unwrap_or_else(|| leaf(crate::library_root(root)))
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod library_tests;

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod capabilities_tests;

#[cfg(test)]
mod families_table_tests {
    use super::*;

    #[test]
    fn the_table_names_the_folder_and_the_rule_is_the_fallback() {
        let base = std::env::temp_dir().join(format!("apk-families-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Odd.DMM")).unwrap();
        std::fs::create_dir_all(base.join(format!("{FAMILY_PREFIX}LCR"))).unwrap();
        std::fs::write(base.join("families.json"), r#"{"version":1,"families":{"DMM":"Odd.DMM"}}"#).unwrap();
        assert_eq!(family_directory(&base, "DMM"), base.join("Odd.DMM"), "the table wins");
        assert_eq!(family_directory(&base, "LCR"), base.join(format!("{FAMILY_PREFIX}LCR")), "unlisted: the rule");
        assert_eq!(family_directory(&base, "VNA"), base.join("VNA"), "neither: the bare name");
        let _ = std::fs::remove_dir_all(&base);
    }
}
