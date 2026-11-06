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
//! The `INSTRUMENT.` prefix belongs to the FOLDER in the bench library and to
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

// The generated-tree side, leaves first. Each child owns one job; see its header.
mod admin_pages;
mod identity;
mod trees;
mod stamps;
mod library;
mod device_panels;
mod repeat;
mod groups;
mod collected;
mod build;
mod rebuild;

mod panel_template;

// The roster, carved out under PLAN-343.01 — a CHILD module; see its header.
mod roster;

// Every device presents its own panel, retained on the bus — see its header.
pub mod esp32;
pub mod present;
// …and empties the retained panels it (or a run of it that lost its ledger) left for dead boxes.
pub mod orphans;

// ── The façade: every path an importer names resolves unchanged ────────────
//
// `allow(unused_imports)`: this is a binary crate, so a re-export nothing
// outside this folder names yet reads as unused. The siblings import each
// other directly; these lines are the folder's public face, kept whole.

#[allow(unused_imports)]
pub use build::{build, build_into};
pub use collected::{console_types, devices_from_collected};
#[allow(unused_imports)]
pub use identity::Device;
#[allow(unused_imports)]
pub use library::Declared;
#[allow(unused_imports)]
pub(crate) use library::{family_directory, FAMILY_PREFIX};
#[allow(unused_imports)]
pub use rebuild::{rebuild_from_stamps, rebuild_from_stamps_into};
#[allow(unused_imports)]
pub use stamps::devices_from_stamps;

// present.rs reads these as `super::{…}` and is not edited.
use stamps::STAMP;
use trees::{tree_root, CONSOLE_TREE, INSTRUMENT_TREE};

// Each child's tests sit beside it as `<child>_tests.rs`; these are the
// helpers they share.
#[cfg(test)]
#[path = "fixtures_tests.rs"]
mod fixtures;
