// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Discovered GUI's protocol-family registry — read from a data file.
//!
//! Owns every fact the discovery panels know about a family: its column order,
//! which group folder its tab shelves under, whether it is promoted to a
//! top-level tab, and whether its tab exists before anything is discovered.
//!
//! `families.json` beside this file is the authority. It is compiled in as the
//! default so a deployment needs no extra file, and an on-disk copy at
//! `<library_root>/discovered-families.json` replaces it whole — which is what
//! makes *adding a device family a data file rather than code*.
//!
//! MUST NOT hold the instrument half of the always-present set: those categories
//! come from the panel-template manifest at scan time, and a second copy of that
//! list is a second thing to keep in sync (`discovered::always_present`).
//!
//! Load order is a real constraint. `install` is called once from startup, which
//! is the only place that knows `root`; every accessor below is `&'static` so
//! the lookups need no `root` threaded through them. An accessor reached before
//! `install` silently gets the compiled-in default rather than the deployment's
//! override — correct columns, but not the operator's — so install early.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;

/// The compiled-in default. The on-disk override is read against this shape, so
/// a malformed override falls back to a registry that is known to parse.
const BUILT_IN: &str = include_str!("families.json");

#[derive(Deserialize)]
pub(crate) struct Registry {
    default_family: String,
    default_group: String,
    #[serde(default)]
    prefixes: Vec<Prefix>,
    families: BTreeMap<String, Family>,
}

#[derive(Deserialize)]
struct Prefix {
    prefix: String,
    family: String,
    group: String,
}

#[derive(Deserialize)]
struct Family {
    #[serde(default)]
    columns: Vec<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    top_level_tab: Option<(String, String)>,
    #[serde(default)]
    always_present: bool,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// Install the registry, preferring an on-disk override.
///
/// Non-fatal in every failure mode, and loud in each: without the override the
/// panels behave exactly as the shipped default describes, which is a working
/// GUI rather than an empty one. Only the first call wins — `OnceLock` — so a
/// second install from a test or a re-scan cannot swap the tables underneath a
/// half-written panel tree.
pub(crate) fn install(root: &Path) {
    if REGISTRY.get().is_some() {
        return;
    }
    let path = crate::library_root(root).join("discovered-families.json");
    let from_disk = match std::fs::read_to_string(&path) {
        Ok(body) => match serde_json::from_str::<Registry>(&body) {
            Ok(registry) => {
                println!("ℹ️  [DISCOVERED-GUI] family registry read from {}", path.display());
                Some(registry)
            }
            Err(e) => {
                println!("⚠️  [DISCOVERED-GUI] {} does not parse ({e}) — using the built-in families", path.display());
                None
            }
        },
        // Expected on every deployment that has not overridden anything.
        Err(_) => None,
    };
    let _ = REGISTRY.set(from_disk.unwrap_or_else(built_in));
}

fn built_in() -> Registry {
    serde_json::from_str(BUILT_IN)
        .expect("families.json is compiled in and must parse — a syntax error here is a build-time mistake")
}

fn registry() -> &'static Registry {
    REGISTRY.get_or_init(built_in)
}

impl Registry {
    /// Column order for a family; remaining keys append alphabetically.
    fn columns_for(&self, family: &str) -> &[String] {
        self.families.get(family).map(|f| f.columns.as_slice()).unwrap_or(&[])
    }

    /// Which column family a category's table follows.
    ///
    /// A family routes to ITSELF exactly when it declares columns and is neither
    /// the default nor a prefix target. That is a derivation rather than a second
    /// list, and it is the fix for the bug this registry was built out of: five
    /// network families had column orders and were absent from the hand-kept
    /// routing list, so their tables silently fell back to the VISA instrument
    /// columns — which name none of the fields they carry, leaving every column
    /// to sort alphabetically. A family with columns is now unreachable only if
    /// it has none.
    fn family_of(&self, category: &str) -> &str {
        if let Some(prefix) = self.prefixes.iter().find(|p| category.starts_with(&p.prefix)) {
            return prefix.family.as_str();
        }
        if let Some((name, family)) = self.families.get_key_value(category) {
            let is_prefix_target = self.prefixes.iter().any(|p| p.family == *name);
            if !family.columns.is_empty() && *name != self.default_family && !is_prefix_target {
                return name.as_str();
            }
        }
        self.default_family.as_str()
    }

    /// Which group folder a category's tab belongs in.
    fn group_for(&self, category: &str) -> &str {
        if let Some(prefix) = self.prefixes.iter().find(|p| category.starts_with(&p.prefix)) {
            return prefix.group.as_str();
        }
        self.families
            .get(category)
            .and_then(|f| f.group.as_deref())
            .unwrap_or(&self.default_group)
    }

    /// Categories promoted OUT of the group folders to sit as their own top-level
    /// tab, in the same shape as `0_Scan`: `0_discovered/<folder>/<Name>.json`
    /// with no intermediate category directory.
    fn top_level_tab(&self, category: &str) -> Option<(&str, &str)> {
        self.families
            .get(category)?
            .top_level_tab
            .as_ref()
            .map(|(folder, name)| (folder.as_str(), name.as_str()))
    }

    /// The promoted tab a category is DRAWN under, inverted back to the family.
    ///
    /// `write_panels` names a promoted category's document after its tab rather
    /// than after itself — `nmos` is written to `0_NMOS/NMOS.json` with `NMOS`
    /// as the document's one top-level key — and `load_snapshots_from_disk`
    /// reads that key back as a category name. Without this inverse the reader
    /// MANUFACTURES a category no agent ever published, and it is self-feeding:
    /// the invented `NMOS` has no group of its own, so it lands in the default
    /// group, gets written to `1_Lab_Instruments/NMOS/NMOS.json`, and is read
    /// back again on the next boot. Measured 2026-09-07 — `NMOS`, `PTP` and
    /// `All_Discovered` each had a permanent second tab holding a stale subset
    /// of the real one's rows (4 of 42 for NMOS), and the old `check.sh
    /// deviceguis` lane (since retired) reported the ghost as a device family
    /// with no console. `families_tests.rs` holds the inverse now.
    ///
    /// A DISPLAY NAME AND A CATEGORY ARE DIFFERENT NAMESPACES and this is the
    /// only bridge between them. Do not fold case to cross it: `PTP` as a VISA
    /// instrument type and `ptp` as a protocol family are two different things
    /// that may both exist, and a fold would silently merge them.
    fn family_for_tab(&self, tab: &str) -> Option<&str> {
        self.families.iter().find_map(|(family, f)| match &f.top_level_tab {
            Some((_, name)) if name == tab => Some(family.as_str()),
            _ => None,
        })
    }

    /// The protocol half of the always-present set. The instrument half is read
    /// from the panel-template manifest by `discovered::always_present`.
    fn always_present_protocols(&self) -> BTreeSet<String> {
        self.families
            .iter()
            .filter(|(_, f)| f.always_present)
            .map(|(name, _)| name.clone())
            .collect()
    }
}

// The `&'static` free functions the panel builder calls. Every one is the method
// above read off the installed registry, which is what lets the lookups take no
// `root` and the methods take no global.

pub(crate) fn columns_for(family: &str) -> &'static [String] {
    registry().columns_for(family)
}

pub(crate) fn family_of(category: &str) -> &'static str {
    registry().family_of(category)
}

pub(crate) fn group_for(category: &str) -> &'static str {
    registry().group_for(category)
}

pub(crate) fn top_level_tab(category: &str) -> Option<(&'static str, &'static str)> {
    registry().top_level_tab(category)
}

pub(crate) fn always_present_protocols() -> BTreeSet<String> {
    registry().always_present_protocols()
}

pub(crate) fn family_for_tab(tab: &str) -> Option<&'static str> {
    registry().family_for_tab(tab)
}

#[cfg(test)]
#[path = "families_tests.rs"]
mod tests;
