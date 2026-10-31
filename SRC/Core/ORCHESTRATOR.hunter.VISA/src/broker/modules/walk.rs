// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The descent: where a module walk starts, every module folder below it in a
//! stable order, and the one crate folder a protocol token names.

use std::fs;
use std::path::{Path, PathBuf};

use super::names::{module_name, protocol_token, stack_token};
use super::node::{holds_a_module, is_module, node_directory};
use super::rules::{MAX_MODULE_DEPTH, NEVER_A_GROUP, PLUGIN_POD, POD_GROUPS};

/// Whether a pod carries a module in one of its stacks or stack groups.
pub(in crate::broker) fn pod_holds_a_module(pod: &Path) -> bool {
    holds_a_module(pod) || POD_GROUPS.iter().any(|group| holds_a_module(&pod.join(group)))
}

/// Every directory a module walk starts from: the node, then the plugin pod when
/// it holds a module and is not the node.
///
/// TWO ROOTS SINCE EVERY STACK BECAME ITS OWN REPOSITORY. The module crates moved
/// out of `APK:BareMetal/` to `APK:PODS/POD:APK/APK:{plugin,lib}:<NAME>/SRC`, a
/// sibling of the node rather than anything under it, so a walk from the node
/// alone found zero modules — the quiet failure this file has now explained four
/// times. The node stays first: the image stages its `config.ini`s under
/// `APK:DOCKERS/APK:BareMetal`, and that is still where it reads them.
pub fn module_roots(root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![node_directory(root)];
    for split in crate::SPLITS {
        for pod_name in [crate::NODE_POD, PLUGIN_POD] {
            let pod = root.join(split).join(pod_name);
            if !roots.contains(&pod) && pod_holds_a_module(&pod) {
                roots.push(pod);
            }
        }
    }
    roots
}

/// Every module folder this node carries, in a stable order.
///
/// A DEPTH, NOT A LIST OF NAMED TREES. A module is a crate directory holding a
/// `config.ini` whose name the taxonomy recognises. Everything else that is a
/// directory is a GROUP, and this walk descends through groups to
/// `MAX_MODULE_DEPTH` rather than naming them.
///
/// It was `node root, plus the one folder called Vendors` until 2026-09-07, and
/// that spelling went quiet twice in three days for the same reason
/// `protocol_token` (`names.rs`) went quiet three times. `Audio:*` and `CLOCK:PTP`
/// moved into `AUDIO/` and `CLOCK/` on 2026-09-04 and `Protocol-*` into
/// `Protocol/` on 2026-09-07; each move dropped its crates out of this walk
/// with no error anywhere, because a directory whose modules have gone one
/// level down reads exactly like a directory that never had any. Measured at
/// the moment of repair: this function returned **5** module folders — the
/// five `Discovery:*` crates that had not moved yet — where the tree holds
/// **23**. Eighteen crates' `config.ini` stopped being published to
/// `<topic>/config`, and the shell's Listening column stopped having anything
/// to read.
///
/// A group folder is not a module and cannot become one by accident: it needs
/// a name the closed taxonomy in `KIND_PREFIXES` recognises AND a `config.ini`
/// beside it. `Modules:ESP32/` and `Instruments:VISA/` are groups today for
/// the second reason and would still be groups under a kind prefix.
///
/// Sorted at every level, and modules ahead of the groups beside them, so two
/// benches serving the same commit publish the same list in the same order —
/// `read_dir` order is a fact about a filesystem, not about this repository.
pub fn module_dirs(root: &Path) -> Vec<PathBuf> {
    fn modules_in(directory: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    !name.starts_with('.') && !NEVER_A_GROUP.contains(&name)
                })
            })
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        children.sort();

        let (modules, groups): (Vec<PathBuf>, Vec<PathBuf>) =
            children.into_iter().partition(|path| is_module(path));
        // IN A POD, ONLY A STACK IS A MODULE. `PODS/POD.THICK/AUDIO.komand` has a
        // `config.ini` beside it and a name `protocol_token` reads as the kind
        // `Audio` — it is the definition plane, which the old `APK:audio:komand`
        // spelling kept out by its prefix alone.
        let pod_level = directory
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("POD.") || n.starts_with("POD:"));
        out.extend(modules.into_iter().filter(|path| {
            !pod_level || module_name(path).and_then(stack_token).is_some()
        }));

        if depth + 1 >= MAX_MODULE_DEPTH {
            return;
        }
        // A POD IS DESCENDED ONLY THROUGH ITS MODULE STACKS. It also holds the
        // static site, whose `APK:OS/Footer/clock-faces` and
        // `APK:OS/Header/audio-toggle` are kind-prefixed names inside the depth
        // bound — groups today only because neither carries a `config.ini`.
        // `protocol_census.scan_root` applies the same filter.
        let in_pod = directory
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("POD.") || n.starts_with("POD:"));
        for group in groups {
            let name = group.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if in_pod && stack_token(name).is_none() && !POD_GROUPS.contains(&name) {
                continue;
            }
            modules_in(&group, depth + 1, out);
        }
    }

    let mut modules = Vec::new();
    for start in module_roots(root) {
        modules_in(&start, 0, &mut modules);
    }
    modules
}

/// The module crate folder for `proto`, whatever the folders happen to be
/// called today.
///
/// Case-folded on both sides because the panel's token is lower case (`dnssd`,
/// `smpte2138`) and several folders are not (`Audio:Dante`, `CLOCK:PTP`,
/// `Discovery.ChromeCast`). Current spellings win over legacy ones, and that
/// tie-break is DEFENSIVE RATHER THAN LOAD-BEARING as of PLAN-267.01:
/// `apkaudio-MacLookup/` is gone from disk, but the mechanism that put it there
/// can put it back. `apkaudio-maclookup`'s cache path is `env!(
/// "CARGO_MANIFEST_DIR")` — baked at compile time — and `persist()` calls
/// `create_dir_all` on it, so any binary linked against a pre-091bcc9f rlib
/// RECREATES the legacy folder the next time it writes a vendor. That is how the
/// folder came back on 2026-09-02, four days after a clean `R100` rename. A
/// legacy directory here is therefore a live process's droppings, never the
/// crate, and must never win the lookup.
pub fn protocol_crate_dir(root: &Path, proto: &str) -> Option<PathBuf> {
    let wanted = proto.to_lowercase();

    let mut legacy = None;
    for path in module_dirs(root) {
        let Some(name) = module_name(&path) else {
            continue;
        };
        let Some(token) = protocol_token(name) else {
            continue;
        };
        if token.to_lowercase() != wanted {
            continue;
        }
        // `apkaudio-` and `oaCom` are the two dead prefixes the taxonomy still
        // accepts; everything else on it is current.
        if !(name.starts_with("apkaudio-") || name.starts_with("oaCom")) {
            return Some(path);
        }
        legacy.get_or_insert(path);
    }
    legacy
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
