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
mod build;
#[allow(unused_imports)]
pub use build::*;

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

#[cfg(test)]
// `../` because this is the only module here that is a DIRECTORY: `#[path]`
// resolves against `src/instruments/`, while every other `_tests.rs` in this
// crate sits flat in `src/` beside a flat subject. Splitting `instruments.rs`
// into `instruments/mod.rs` moved the anchor and left this pointing at a file
// that has never existed, which failed the whole crate to compile under `cfg(test)`.
#[path = "../instruments_tests.rs"]
mod tests;
