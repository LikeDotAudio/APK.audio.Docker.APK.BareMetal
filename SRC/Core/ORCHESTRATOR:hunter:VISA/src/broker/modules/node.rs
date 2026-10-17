// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Which directory is the node — the one `Core/`, `contracts/` and the module
//! crates are siblings under — and the two tests it is judged by: is this folder a
//! module, and does this directory hold one.

use std::fs;
use std::path::{Path, PathBuf};

use super::names::{module_name, protocol_token};
use super::rules::PLUGIN_POD;

/// The node this run belongs to — the directory `Core/`, `contracts/` and every
/// module crate are siblings under.
///
/// THIS WAS `backend_dir`, AND THE NAME WAS THE DEFECT. It resolved
/// `<stack>/backend`, a level that dissolved on 2026-09-04 when 6,505 files rose
/// one directory. Neither spelling it tried could reach the node anyway:
/// `tree_in_root` crosses `APK:PODS/` (or the image's `APK:DOCKERS/`) to a tree filed INSIDE a stack, and
/// `APK:BareMetal` IS the stack, so both candidates joined the name to itself and
/// the `unwrap_or_else` fallback answered on every bench. Every reader below it
/// then failed the way this module's comments say readers here always fail —
/// quietly, and in the boot log for a day:
///
///     ℹ️  [BROKER] no mqtt crate under ComProtocols; using the loopback.
///     🛑 [MQTT] /app/APK:BareMetal/backend/ComProtocols is not a directory
///
/// Zero protocol configs, zero statuses, and `select` reaching the loopback by
/// accident rather than by decision — which is the one property PLAN-35.03
/// exists to protect.
///
/// RESOLVED BY WHAT IT HOLDS, NOT BY WHERE IT SITS. Every earlier version named
/// a path and hoped. This one accepts a candidate only when it actually carries
/// a module folder — the same "holds any, not exists" rule
/// `protocol_census.read_tree` applies, and the reason the census could read the
/// tree on a bench where the publisher could not. A directory that kept the name
/// and lost the crates therefore loses to one that has them.
///
/// THE TWO UNDERSCORE-SPELLED CANDIDATES BELOW ARE DELIBERATE AND STAY COUNTED.
/// They are the pre-rename directory name, tried on purpose so a bench still
/// holding the old checkout resolves instead of falling through to the loopback.
/// They are also the ONLY two mentions of that name left in this tree, and
/// `check_baremetal_stale_paths.py` counts them: that ratchet must not judge
/// whether a mention is a defect (its own contract says so), so a mention kept
/// on purpose is declared HERE, beside the code, and never exempted in
/// `baremetal_module_facts.py:STALE_PATHS`. Delete these two lines when no bench
/// carries the old name, and lower the baseline in the same act. This comment
/// deliberately does not SPELL the name -- a note explaining two mentions must
/// not become a third one. PLAN-861.01.
pub fn node_directory(root: &Path) -> PathBuf {
    [
        root.to_path_buf(),
        root.join("APK:BareMetal"),
        root.join("APK_BareMetal"),
        // A source checkout: `<root>/APK:PODS/APK:BareMetal/SRC`. The
        // `CONTAINER_SPLIT` candidates below are the image's staged layout.
        // Today's checkout: `<root>/PODS/POD.THICK/NODE.BareMetal/SRC`.
        root.join(crate::CHECKOUT_SPLIT).join(crate::NODE_POD).join("NODE.BareMetal").join(crate::STACK_SOURCE),
        root.join(crate::LEGACY_CHECKOUT_SPLIT).join("APK:BareMetal").join(crate::STACK_SOURCE),
        // The same node one pod down, where a checkout keeps it since every
        // stack became its own repository: `<root>/APK:PODS/POD:APK_THICK/APK:BareMetal/SRC`.
        root.join(crate::LEGACY_CHECKOUT_SPLIT).join(PLUGIN_POD).join("APK:BareMetal").join(crate::STACK_SOURCE),
        root.join(crate::CONTAINER_SPLIT).join("APK:BareMetal"),
        // AND THE HALF OF THE STACK THE CRATES ARE IN. Every stack was cut into
        // `SRC/` and `Docker/` on 2026-09-10 and the module crates went with the
        // sources, so the candidate above kept its name and lost the crates —
        // which is exactly the case the header says loses to one that has them.
        // Tried after it, so a pre-split checkout still answers first. There is
        // no underscore-spelled twin of this line on purpose: a bench still
        // holding the old NAME predates the split and cannot hold this SHAPE.
        // PLAN-788.01.
        root.join(crate::CONTAINER_SPLIT).join("APK:BareMetal").join(crate::STACK_SOURCE),
        root.join(crate::CONTAINER_SPLIT).join("APK_BareMetal"),
    ]
    .into_iter()
    // A NODE THAT HOLDS NO MODULE IS STILL THE NODE. The plugin crates left it
    // for their own repositories (see `PLUGIN_POD`), so on a checkout the
    // BareMetal sources carry `Core/` and the roster's `Core/Database/` and not
    // one module folder — and "holds a module" alone rejected every candidate
    // and answered the image's path on a checkout. A `Core` workspace beside it
    // is the other thing only the node has.
    .find(|candidate| holds_a_module(candidate) || candidate.join("Core").join("Cargo.toml").is_file())
    .unwrap_or_else(|| root.join(crate::CONTAINER_SPLIT).join("APK:BareMetal"))
}

/// A module folder: a name the taxonomy recognises and a `config.ini` in it.
pub(in crate::broker) fn is_module(path: &Path) -> bool {
    module_name(path).and_then(protocol_token).is_some() && path.join("config.ini").is_file()
}

/// Whether `directory` carries at least one `<Kind><sep><token>/config.ini` —
/// directly, or as a stack's `<stack>/SRC/config.ini`.
pub(in crate::broker) fn holds_a_module(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        is_module(&path) || is_module(&path.join(crate::STACK_SOURCE))
    })
}

#[cfg(test)]
#[path = "node_tests.rs"]
mod tests;
