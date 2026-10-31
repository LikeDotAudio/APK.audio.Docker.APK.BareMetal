// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One build pass: merge the roster, place every device's panels, build the
//! group views, then prune what this pass did not produce.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::json;

use super::device_panels::instantiate;
use super::groups::build_group_panels;
use super::identity::{device_folder_slug, Device, VISA_TOPIC_ROOT};
use super::library::{load_capabilities, read_manifest};
use super::roster::merge_roster_into;
use super::stamps::write_stamp;
use super::trees::{prune, tree_root, CONSOLE_TREE, INSTRUMENT_TREE};

// The tests' spelling; the mirror calls `build_into` so a checkout run can
// write somewhere other than the tree it reads (PLAN-3391.01).
#[cfg_attr(not(test), allow(dead_code))]
pub fn build(root: &Path, devices: &[Device]) -> (usize, usize) {
    build_into(root, root, devices)
}

/// The same build, writing somewhere else.
///
/// `root` is READ — the templates, the manifests, the roster, the stamps.
/// `into` is WRITTEN — the frame trees and the prune. They are the same
/// directory in production and the whole point of the split is that they need
/// not be: `--rebuild-consoles` had exactly one possible output, the checkout
/// it was compiled out of, so the one command every console plan names under
/// "how it is known to be done" could not be run by anybody unwilling to bet
/// the tracked tree on it. `prune` DELETES. A rebuild that can be pointed at a
/// scratch directory can be diffed before it is believed. PLAN-788.01.
pub fn build_into(root: &Path, into: &Path, devices: &[Device]) -> (usize, usize) {
    // Build for the BENCH, not for the scan — see merge_roster. Only the VISA
    // half: the roster is a record of instruments, keyed by VISA resource, and
    // a discovered Cast speaker or Apple TV has no place in it. They still get
    // consoles — they simply skip the step that remembers a bench between
    // scans, because there is no bench to remember them on.
    let (visa, others): (Vec<Device>, Vec<Device>) = devices
        .iter()
        .cloned()
        .partition(|d| d.write_topic.starts_with(VISA_TOPIC_ROOT.as_str()));
    // Read from `root`, written under `into`: a scratch build does not
    // rewrite the node's bench.json or state.json (LOOSE-state-json).
    let mut roster = merge_roster_into(root, into, &visa);
    roster.extend(others);
    let devices = &roster[..];
    let Some(manifest) = read_manifest(root) else {
        println!("[instrument-gui] no family declared by any manifest.json under {} \
                  or the BareMetal crates", crate::library_root(root).display());
        return (0, 0);
    };
    let caps = load_capabilities(root);

    // `{tree: {tab/slug}}`. Pruning is per tree, because a tree that built
    // nothing this pass says nothing about the others — a bench that answered
    // while the network scan was still filling must not take the Cast consoles
    // down with it, nor the other way round.
    let mut wanted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let (mut written, mut built) = (0, 0);
    let mut by_type: BTreeMap<String, Vec<Device>> = BTreeMap::new();

    for device in devices {
        by_type.entry(device.dtype.clone()).or_default().push(device.clone());
        let Some(spec) = manifest.get(&device.dtype) else {
            // A discovered type with no authored template (VNA, Counter, DAQ,
            // SMU today). A silent skip would read as a broken build.
            println!(
                "[instrument-gui] no template for type '{}' — {} skipped",
                device.dtype, device.model
            );
            continue;
        };
        let tab = spec.get("tab").and_then(|t| t.as_str()).unwrap_or("");
        let home = spec.get("tree").and_then(|t| t.as_str()).unwrap_or(INSTRUMENT_TREE);
        let slug = device_folder_slug(device);

        // WHERE THIS DEVICE'S PANELS GO — one entry per (tree, path-under-it).
        //
        // Device Consoles always, flat, because tier 1 there is the device
        // itself (see CONSOLE_TREE). A family that named a DIFFERENT home —
        // in practice the nine VISA bench types, which name none and so fall to
        // INSTRUMENT_TREE — is stamped a second time, by type, into that home.
        //
        // Two placements rather than a move: the displays answer different
        // questions. Instruments is the bench filed by type, and its group
        // views (0_Bank_All, 0_LINK) are built against INSTRUMENT_TREE and only
        // mean anything beside the instruments they gang. Device Consoles is
        // the flat roll-call of what the scan found. Relocating the meters
        // would have emptied the first to fill the second.
        let mut targets: Vec<(&str, String)> = vec![(CONSOLE_TREE, slug.clone())];
        if home != CONSOLE_TREE {
            targets.push((home, format!("{tab}/{slug}")));
        }

        let mut any = false;
        for (tree, rel) in &targets {
            let out_directory = tree_root(into, tree).join(rel);
            // Rewrite rather than merge: a stale panel from a previous template
            // is worse than a missing one, and the folder is generated data.
            if out_directory.is_dir() {
                let _ = std::fs::remove_dir_all(&out_directory);
            }
            let (panels, counts) = instantiate(root, &device.dtype, &out_directory, device, &caps);
            if panels == 0 {
                continue;
            }
            write_stamp(
                &out_directory,
                &json!({
                    "type": device.dtype,
                    "model": device.model,
                    "resource": device.resource,
                    "write_topic": device.write_topic,
                    "serial": device.serial,
                }),
            );
            wanted.entry((*tree).to_string()).or_default().insert(rel.clone());
            written += panels;
            any = true;
            println!("[instrument-gui] {tree}/{rel} — {panels} panel(s), {} write / \
                      {} read topic(s)", counts.0, counts.1);
        }
        // Counted once per DEVICE, not once per placement — `built` is how many
        // instruments got a surface, and stamping one twice does not make two.
        if any {
            built += 1;
        }
    }

    // Group views come after the per-device pass because they are about the
    // bench rather than about one instrument — which modules share a mainframe,
    // how many channels a scope has. Nothing to build until every device is in.
    for (dtype, group_devices) in &by_type {
        let Some(spec) = manifest.get(dtype) else { continue };
        if spec.get("groups").and_then(|g| g.as_array()).map(|g| g.is_empty()) != Some(false) {
            continue;
        }
        let tab = spec.get("tab").and_then(|t| t.as_str()).unwrap_or("");
        let (gw, gb, gwanted) =
            build_group_panels(root, into, dtype, spec, tab, group_devices, &caps);
        written += gw;
        built += gb;
        // A group view gathers a BENCH — which modules share a mainframe, which
        // meters link. `build_group_panels` writes it through `out_root`, so it
        // belongs to the instrument tree whatever tree its members chose.
        wanted.entry(INSTRUMENT_TREE.to_string()).or_default().extend(gwanted);
    }

    // KEEP THE OLD STATE when this pass built nothing.
    //
    // An empty `wanted` set does not mean every instrument on the bench
    // vanished — on a fresh boot it means the discovery mirror had not filled
    // yet. Pruning on that reading deleted every device panel and rebuilt it
    // seconds later once the scan landed: churn on every restart, and a window
    // where the operator's panels are simply gone.
    //
    // A device that has genuinely disappeared is pruned by the next pass that
    // builds something — the pass that can actually tell the difference between
    // "gone" and "not known yet".
    if wanted.is_empty() {
        println!("[instrument-gui] nothing discovered yet — keeping the panels already on disk");
    } else {
        for (tree, paths) in &wanted {
            prune(into, tree, paths);
        }
    }
    (written, built)
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod build_tests;
