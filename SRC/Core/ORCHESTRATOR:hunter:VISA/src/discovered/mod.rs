// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Discovered-device panels and live tables — the Rust port of
//! `build_discovered_gui.py`.
//!
//! Collects the retained discovery topics every protocol agent publishes and
//! turns them into two things:
//!
//! - **panel files** under `FrontEnd/Gui_Frames/0_discovered/`, because folders
//!   make tabs: one directory per device category is one tab in the UI.
//! - **live row topics** under `APK.audio/System/Gui/Discovered/<category>`, which
//!   the `OcaTable` widget subscribes to.
//!
//! The panel files are this node's working copy. Each tab folder is also
//! presented RETAINED at `APK.audio/System/Gui/Panels/<key>` (`presented`,
//! published by `instruments::present`), which is how it reaches a browser:
//! no other container reads these files (PLAN-3427.01).
//!
//! The split matters. A panel file is a snapshot, so a table written to disk
//! only changes when something regenerates it AND the browser is reloaded. The
//! live topic carries rows appearing, vanishing and changing state without
//! either. Columns and new categories still need a rebuild — that is the one
//! thing live rows cannot deliver, and the only reason to reload.
//!
//! This runs IN-PROCESS, not as a spawned interpreter. Duplicate rescans are
//! held off by an `AtomicBool` rather than a flock, the device map goes straight
//! to the instrument-panel builder rather than through a second five-second
//! collect, and the broker host is the one the orchestrator was configured with
//! (`MQTT_HOST`, which is `broker` in the container) rather than a hardcoded
//! `127.0.0.1`.

mod ingest;
mod mirror;
mod panel_docs;
mod panels;
mod pivots;
/// The Discovered tabs as panel documents for `Gui/Panels/<key>` (PLAN-3427.01).
pub(crate) mod presented;
mod publishing;
mod rows;
mod send;
mod snapshots;
mod state;
mod tabs;
mod topics;

/// The retained presence join (PLAN-3318.01): the status documents under
/// `APK.audio/Discovery/` and the links that tie them to rows.
pub(crate) mod presence_status;

/// The protocol-family registry — column order, tab group, top-level promotion
/// and the always-present set, all read from `families.json`.
///
/// Declared HERE rather than in `main.rs` because it is this module's data and
/// nothing else reads it, and because `main.rs` is a god file three sessions are
/// splitting at once — a `mod` line added there is a merge conflict for a fact
/// that belongs in this module.
pub(crate) mod families;

// What the rest of the crate reaches through `discovered::`.
pub use ingest::ingest;
pub use mirror::Mirror;
pub(crate) use rows::family_of;
pub use state::{Blocks, Collected, Fields, State};

#[cfg(test)]
#[path = "fixtures_tests.rs"]
mod fixtures;
