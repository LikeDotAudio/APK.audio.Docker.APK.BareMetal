// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Where a category's panel file lives on disk — its group folder, or its own
//! top-level tab — and the same rule run backwards to read a file's category.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::families;

// Folders make tabs, so nesting a category inside a group folder nests its tab.
// The groups, the top-level promotions and the always-present protocol set are
// all entries in `families.json` now, with the reasoning for each carried across
// beside the data it explains — see `families.rs`.

/// Every category that gets a tab regardless of what is on the bus.
///
/// The instrument half is READ from the panel-template manifest rather than
/// listed in `families.json`, for the same reason the group falls back to a
/// default: a second copy of the instrument-type list is a second thing to keep
/// in sync, and the symptom of forgetting is a tab that never appears.
pub(super) fn always_present(root: &Path) -> BTreeSet<String> {
    families::install(root);
    let mut cats = families::always_present_protocols();
    let manifest = crate::library_root(root).join("manifest.json");
    match std::fs::read_to_string(&manifest) {
        Ok(body) => match serde_json::from_str::<serde_json::Value>(&body) {
            // A key starting with `_` (`_note`) is the manifest's comment, not a
            // category: it got a tab of its own, and a panel on the bus.
            Ok(serde_json::Value::Object(map)) => {
                cats.extend(map.keys().filter(|k| !k.starts_with('_')).cloned())
            }
            _ => println!("⚠️  [DISCOVERED-GUI] {} is not a JSON object", manifest.display()),
        },
        // Not fatal: without it the instrument tabs simply go back to appearing
        // only once something is discovered.
        Err(e) => println!("⚠️  [DISCOVERED-GUI] no instrument manifest ({e}) — instrument tabs will appear only when found"),
    }
    cats
}

pub(super) fn top_level_tab(category: &str) -> Option<(&'static str, &'static str)> {
    families::top_level_tab(category)
}

/// Delete the folder a promoted category used to live in.
///
/// `prune` is deliberately a no-op — panels are retained so a tab that stops
/// being discovered does not vanish — so promoting a category to a top-level
/// tab leaves its old grouped folder standing and the tab appears TWICE, once
/// at the strip and once inside the group it came from. `nmos` did, under
/// `4_Audio_Over_IP/`, on the bench where the promotion was made.
///
/// Nothing else can clear it. The moment `families.json` stops naming a group
/// for a category, the group it came from is written down nowhere, so a later
/// pass has no way to look it up. What IS still true is the shape: a directory
/// named exactly after a category that is no longer grouped, sitting inside a
/// group folder, is that category's leftover and nothing else.
///
/// TWO NAMES, because the promotion leaves two folders behind. One is the
/// category's own (`nmos`), from before it was promoted. The other is the
/// TAB's (`NMOS`), written by a boot that read the promoted document's key back
/// as a category name — the fault `category_for_document` now refuses, and this
/// is what clears the ones already on a bench. Measured 2026-09-07: three of
/// them, `NMOS`, `PTP` and `All_Discovered`, rewritten every boot.
///
/// CASE IS NOT FOLDED AND `live` IS THE GUARD. `1_Lab_Instruments/PTP` would be
/// a real tab if the instrument knowledge base ever recognised a `PTP` type,
/// and the promoted protocol category is `ptp`; a tab name that is also a live
/// category is somebody's tab and is left alone.
pub(super) fn clear_grouped_leftover(root: &Path, category: &str, tab: &str, live: &BTreeSet<String>) {
    let mut names = vec![category];
    if tab != category && !live.contains(tab) {
        names.push(tab);
    }
    let Ok(entries) = std::fs::read_dir(out_dir(root)) else { return };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        for name in &names {
            let stale = entry.path().join(name);
            if !stale.is_dir() {
                continue;
            }
            match std::fs::remove_dir_all(&stale) {
                Ok(()) => println!(
                    "[discovered-gui] {category} is a top-level tab now — removed {}",
                    stale.display()
                ),
                Err(e) => println!("⚠️  [DISCOVERED-GUI] {} stayed behind: {e}", stale.display()),
            }
        }
    }
}

/// Which group folder a category's tab belongs in.
pub(super) fn group_for(category: &str) -> &'static str {
    families::group_for(category)
}

pub(super) fn out_dir(root: &Path) -> PathBuf {
    crate::frontend_root(root).join("Gui_Frames").join("0_discovered")
}

/// The category a panel document on disk is evidence of, or `None`.
///
/// A DOCUMENT KEY IS NOT A CATEGORY NAME, and reading it as one is how the
/// discovery tree grew tabs nobody published. `write_panels` names a promoted
/// category's document after its TAB — `nmos` is written to `0_NMOS/NMOS.json`
/// under the key `NMOS` — so a reader that seeds `collected` straight from the
/// key invents `NMOS`, which has no group, lands in the default group, is
/// written to `1_Lab_Instruments/NMOS/NMOS.json`, and is read back as a
/// category again on the next boot. Measured 2026-09-07: `NMOS` (4 rows beside
/// the real one's 42), `PTP` and `All_Discovered` (15) each held a permanent
/// ghost tab, and every boot rewrote all three.
///
/// The test is the writer's own placement rule run backwards: this document is
/// evidence of category `c` exactly when `write_panels` would have written
/// THIS PATH for `c`. That admits a VISA type the knowledge base recognised
/// and `families.json` has never heard of — `group_for` gives it the default
/// group and the path agrees — while refusing a key the writer would have
/// filed somewhere else. `family_for_tab` is the one bridge between the two
/// namespaces; see the argument there for why case is never folded to cross
/// it.
pub(super) fn category_for_document(root: &Path, path: &Path, key: &str) -> Option<String> {
    let placed = |category: &str| -> PathBuf {
        match top_level_tab(category) {
            Some((folder, doc)) => out_dir(root).join(folder).join(format!("{doc}.json")),
            None => out_dir(root)
                .join(group_for(category))
                .join(category)
                .join(format!("{category}.json")),
        }
    };
    if placed(key) == path {
        return Some(key.to_string());
    }
    match families::family_for_tab(key) {
        Some(family) if placed(family) == path => Some(family.to_string()),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
