// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Per-device instrument panels — one control surface per discovered instrument.
//!
//! The Rust port of `build_instrument_panels.py`. Authored panels live in
//! `Instruments/`, alongside each model's KOMAND vocabulary — a control surface
//! and the commands behind it are two halves of one declaration. This module
//! stamps ONE INSTANCE PER DISCOVERED DEVICE into the frontend tree: eight
//! 34401As on the bench become eight tabs, each bound to its own VISA resource,
//! rather than one hand-placed tab bound to no instrument in particular.
//!
//! An instrument type is TWO authored files, in the family's `gui/`:
//!
//! ```text
//! INSTRUMENT:<Type>/gui/<Type>.json     the instrument      — stamped once per device
//! INSTRUMENT:<Type>/gui/<Type>_N.json   N of the instrument — the block that repeats
//! ```
//!
//! The `INSTRUMENT:` prefix belongs to the FOLDER in the bench library and to
//! nothing else — the device type, the topic, the manifest key and `${family}`
//! all stay `<Type>`. `family_directory` is the one place that spells it; a
//! crate root (`gui/dante/dante.json`) and a pre-prefix tree resolve bare.
//!
//! A device panel's sub-tab structure comes from the instrument file's
//! top-level keys, so the tree the author edits is flat and the tree the UI
//! renders is not. That makes key ORDER load-bearing throughout this module —
//! see the `preserve_order` note in Cargo.toml.
//!
//! Generated output is data, and pruned when a device disappears. It is this
//! node's WORKING COPY and nobody else's: it lives on the node's own volume and
//! is not in any repository. A browser never reads it — after every build,
//! `present` publishes each stamped device's panel retained at
//! `APK.audio/System/Gui/Panels/<device>` and empties the topic when its folder
//! is pruned, so the device presents its own interface (see present.rs). The
//! 394 files once committed under the thin client's `7_Device_Consoles` were a
//! frozen copy of this tree, and were deleted when the bus took over.
//!
//! THAT REBUILD DOES NOT NEED A BROKER. `build` is a pure function of its
//! `&[Device]` slice — it holds no client and reads no bus; only its production
//! caller (`Discovered::build()`) needs MQTT. And the slice is already on disk:
//! `write_stamp` records all four `Device` fields into every generated folder's
//! `STAMP`, so the tree is its own device list. `devices_from_stamps` reads it
//! back and `rebuild_from_stamps` — reached as `--rebuild-consoles` — calls
//! `build` with it and never constructs a `Mirror`. Use that to land a template
//! change with the rig down (PLAN-566.01); it refuses an empty walk, because
//! `prune` would take the tree with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::discovered::{Collected, Fields};
mod panel_template;

// The roster, carved out under PLAN-343.01 — a CHILD module; see its header.
#[path = "roster.rs"]
mod roster;

// Every device presents its own panel, retained on the bus — see its header.
pub mod present;
use roster::{merge_roster, roster_path, state_path};

use panel_template::{
    apply_domains, bind_control, bind_node, bind_readout, bind_state, channel_count,
    channel_tokens, chunk, prune_unbindable, repeat_channels, stamp_bank_names, stamp_link_veto,
    substitute, with_komand_names,
};

mod identity;
#[allow(unused_imports)]
pub use identity::*;
mod trees;
#[allow(unused_imports)]
pub use trees::*;
mod stamps;
#[allow(unused_imports)]
pub use stamps::*;
mod library;
#[allow(unused_imports)]
pub use library::*;
mod device_panels;
#[allow(unused_imports)]
pub use device_panels::*;
mod repeat;
#[allow(unused_imports)]
pub use repeat::*;
mod groups;
#[allow(unused_imports)]
pub use groups::*;
mod collected;
#[allow(unused_imports)]
pub use collected::*;

/// Rebuild the console tree from the stamps already on disk, with no bus.
///
/// The tree is tracked generated data, so a template change is only landable
/// alongside a regenerated tree — and until this existed the only writer was
/// `Discovered::build()`, off a settled retained-MQTT mirror. That made a
/// one-line template edit conditional on the rig being up.
///
/// IT REFUSES AN EMPTY LIST, and that refusal is the whole safety of the flag.
/// `build` prunes every stamped folder that this pass did not produce, so a
/// rebuild that recovered nothing would not leave the tree alone — it would
/// delete it. A run against a checkout with no console tree is a mistake, not
/// an instruction to empty one.
pub fn rebuild_from_stamps(root: &Path) -> Result<(usize, usize), String> {
    rebuild_from_stamps_into(root, root)
}

/// The same rebuild, writing somewhere else — `--rebuild-consoles-into <dir>`.
///
/// The stamps and the templates are read from `root`, which is the real
/// checkout; every folder written and every folder PRUNED is under `into`. A
/// rebuild whose only possible output was the tracked tree could not be
/// measured without being believed first, and the empty-walk refusal below
/// catches the total wipe and nothing smaller. PLAN-788.01.
/// WHICH BINARY IS ABOUT TO WRITE THE TREE, and whether it predates the code in
/// the checkout it is reading.
///
/// `apkaudio-orchestrator v0.1.0` is what the rebuild has always announced, and
/// that string has never once changed: the crate version is `0.1.0` and has been
/// since the crate was written, so the one line identifying the writer cannot
/// tell a binary built five minutes ago from one built before `prune_unbindable`
/// existed. That matters because this binary is REBUILT BY HAND — nothing in the
/// rebuild path compiles anything — so a console tree can be regenerated by a
/// build that predates a pruning rule, putting a control back that the census
/// then flags on the next run. PLAN-1029.01.
///
/// THE BINARY'S OWN MTIME IS THE FACT, not a version somebody has to remember to
/// bump and not a git hash this crate would need a `build.rs` to bake in. It is
/// a property of the file that is running, it costs one `stat`, and it is
/// exactly what "is this stale?" means. It is compared against the newest source
/// file in this crate, which is the tree a `cargo build` would have consumed.
///
/// Every part is optional and the line degrades rather than failing: the
/// container carries the binary and no sources, and a `current_exe` that cannot
/// be read is not a reason to refuse to rebuild a console tree.
fn newest_mtime_under(dir: &Path) -> Option<std::time::SystemTime> {
    let mut newest: Option<std::time::SystemTime> = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(here) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&here) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.ends_with(".rs") {
                continue;
            }
            // `*_tests.rs` IS NOT A REASON TO CALL A BINARY STALE. This crate
            // keeps its cases in flat `<subject>_tests.rs` files pulled in under
            // `#[cfg(test)]`, so editing one changes nothing a release binary
            // contains — and measured on 2026-09-10, editing one and running
            // `cargo run` left the bin's mtime where it was and this warning
            // firing at 13s on a binary that was completely current. A warning
            // that goes off when nothing is wrong is the one nobody reads.
            if name.ends_with("_tests.rs") {
                continue;
            }
            if let Ok(at) = entry.metadata().and_then(|m| m.modified()) {
                if newest.is_none_or(|best| at > best) {
                    newest = Some(at);
                }
            }
        }
    }
    newest
}

/// The sentence, or None when there is nothing worth saying.
///
/// Pure, so the decision can be tested without a filesystem: a binary at least
/// one second older than the newest source it was supposedly built from is
/// stale and says so. The one-second floor is deliberate — a build and the file
/// it compiled routinely share a timestamp on a coarse filesystem, and a warning
/// that fires on every fresh build is a warning nobody reads.
fn stale_binary_note(
    binary_built: Option<std::time::SystemTime>,
    newest_source: Option<std::time::SystemTime>,
) -> Option<String> {
    let (built, source) = (binary_built?, newest_source?);
    let behind = source.duration_since(built).ok()?;
    if behind.as_secs() < 1 {
        return None;
    }
    Some(format!(
        "⚠️  [CONSOLES] this binary was built {}s BEFORE the newest source in its own crate — \
         it is about to write a console tree from code that is not in it. Rebuild before \
         believing this run (PLAN-1029.01)",
        behind.as_secs()
    ))
}

/// Print who is writing, as concretely as this process can say it.
fn announce_writer() {
    let exe = std::env::current_exe().ok();
    let built = exe
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let seconds_old = built
        .and_then(|at| std::time::SystemTime::now().duration_since(at).ok())
        .map(|d| format!("{}s old", d.as_secs()))
        .unwrap_or_else(|| "age unknown".to_string());
    println!(
        "[instrument-gui] writer: {} ({seconds_old})",
        exe.as_deref().map(|p| p.display().to_string()).unwrap_or_else(|| "<unknown>".into())
    );
    // `CARGO_MANIFEST_DIR` is baked at compile time and is absent from the
    // container's filesystem, which is why the comparison is an Option and not
    // an assertion.
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    if let Some(note) = stale_binary_note(built, newest_mtime_under(&sources)) {
        println!("{note}");
    }
}

pub fn rebuild_from_stamps_into(root: &Path, into: &Path) -> Result<(usize, usize), String> {
    let devices = devices_from_stamps(root);
    if devices.is_empty() {
        return Err(format!(
            "no {STAMP} stamps under {} — refusing to rebuild, because a rebuild \
             from an empty device list PRUNES the console tree rather than leaving \
             it alone",
            tree_root(root, CONSOLE_TREE).display(),
        ));
    }
    let recovered = devices.len();
    println!(
        "[instrument-gui] apkaudio-orchestrator v{} — rebuilding {recovered} device console(s) from {STAMP} stamps — no broker",
        env!("CARGO_PKG_VERSION")
    );
    announce_writer();
    let (panels, built) = build_into(root, into, &devices);

    // SAY IT WHEN A REBUILD LOST A DEVICE, because losing one is silent
    // otherwise and its consequence is a deletion. A stamped device whose
    // family no longer resolves to a template is skipped, and a skipped device
    // is not in `wanted`, so `prune` takes its folder — the tree loses a
    // console because a manifest moved, not because the device did. That is
    // what a rebuild against the real tree turned up on 2026-09-06: `avb`,
    // `dante` and `ptp` are declared in crates `template_roots` walks one level
    // too high to reach, and five stamped folders were pruned for it —
    // PLAN-649.01 holds that.
    //
    // Measured by walking the stamps AGAIN rather than by comparing counts:
    // `build` merges the bench roster, so `built` legitimately exceeds
    // `recovered` and a count comparison would report nothing. What matters is
    // which stamps stopped existing.
    let survivors: BTreeSet<String> = devices_from_stamps(into)
        .into_iter()
        .map(|d| d.resource)
        .collect();
    let lost: Vec<&Device> = devices
        .iter()
        .filter(|d| !survivors.contains(&d.resource))
        .collect();
    for device in &lost {
        println!(
            "[instrument-gui] ⚠ lost {} ({}) — its console was pruned; the family \
             declares no reachable template",
            device.model, device.dtype,
        );
    }
    if !lost.is_empty() {
        println!(
            "[instrument-gui] ⚠ {} of {recovered} stamped device(s) did not survive the \
             rebuild — do NOT commit this tree until the 'no template for type' lines \
             above are answered",
            lost.len(),
        );
    }
    Ok((panels, built))
}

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
        .partition(|d| d.write_topic.starts_with(VISA_TOPIC_ROOT));
    let mut roster = merge_roster(root, &visa);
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
// `../` because this is the only module here that is a DIRECTORY: `#[path]`
// resolves against `src/instruments/`, while every other `_tests.rs` in this
// crate sits flat in `src/` beside a flat subject. Splitting `instruments.rs`
// into `instruments/mod.rs` moved the anchor and left this pointing at a file
// that has never existed, which failed the whole crate to compile under `cfg(test)`.
#[path = "../instruments_tests.rs"]
mod tests;
