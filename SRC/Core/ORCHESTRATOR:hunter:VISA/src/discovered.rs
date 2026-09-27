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

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;

mod ingest;
mod panel_docs;
mod rows;
mod state;
mod tabs;
mod topics;

pub use ingest::ingest;
pub(crate) use rows::family_of;
pub use rows::{row_state, rows_for};
pub use state::{Agents, Blocks, Collected, Fields, State};
pub use topics::LIVE_TABLE_PREFIX;
pub(crate) use topics::announces_a_rebuild;

use panel_docs::{write_json, Behavior, En, TableBin, TableBlock};
use rows::status::unix_now;
use tabs::{always_present, category_for_document, clear_grouped_leftover, group_for, out_dir, top_level_tab};
use topics::{
    CLEAR_TOPIC, CONTROLLABLE_DIGEST_KEY, CONTROLLABLE_TOPIC, HUNTERS_DIGEST_KEY, HUNTERS_TOPIC, RESCAN_TOPIC,
    SUBSCRIPTIONS,
};
#[cfg(test)]
use apkaudio_contracts::presence;
#[cfg(test)]
use rows::{collapse::collapse_by_identity, HIDDEN_COLUMNS};

/// How long the retained replay must be silent before it counts as finished.
const QUIET_MS: u64 = 750;

/// Upper bound on waiting for the replay, so a chatty bus cannot stall a scan.
const MAX_SETTLE_SECONDS: u64 = 30;

/// The protocol-family registry — column order, tab group, top-level promotion
/// and the always-present set, all read from `families.json`.
///
/// Declared HERE rather than in `main.rs` because it is this module's data and
/// nothing else reads it, and because `main.rs` is a god file three sessions are
/// splitting at once — a `mod` line added there is a merge conflict for a fact
/// that belongs in this file.
pub(crate) mod presence_status;

pub(crate) mod families;

pub fn build_connection_map_rows(collected: &Collected, scanning: bool) -> Vec<Fields> {
    let mut map_rows = Vec::new();
    for (category, blocks) in collected.iter() {
        let (_headers, rows) = rows_for(category, blocks, scanning);
        for row in rows {
            let mut map_entry = Fields::new();
            let model = row.get("model")
                .or_else(|| row.get("device"))
                .or_else(|| row.get("printer"))
                .or_else(|| row.get("stream"))
                .cloned()
                .unwrap_or_else(|| "Unknown Device".to_string());

            let address = row.get("resource")
                .or_else(|| row.get("addresses"))
                .or_else(|| row.get("source"))
                .or_else(|| row.get("host"))
                .or_else(|| row.get("mac"))
                .cloned()
                .unwrap_or_else(|| "N/A".to_string());

            let port = row.get("port")
                .or_else(|| row.get("rtp_port"))
                .cloned()
                .unwrap_or_else(|| "N/A".to_string());

            let status = row.get("status").cloned().unwrap_or_else(|| "unknown".to_string());
            let last_seen = row.get("last_seen").cloned().unwrap_or_else(|| "".to_string());
            let row_state = row.get("_row_state").cloned().unwrap_or_else(|| "unknown".to_string());

            let subnet = if address.starts_with("USB") {
                "Local USB Bus".to_string()
            } else if address.contains('.') {
                let parts: Vec<&str> = address.split('.').collect();
                if parts.len() >= 3 {
                    format!("{}.{}.{}.0/24", parts[0], parts[1], parts[2])
                } else {
                    "LAN Network".to_string()
                }
            } else {
                "Local Bus / mDNS".to_string()
            };

            map_entry.insert("subnet".to_string(), subnet);
            map_entry.insert("family".to_string(), category.clone());
            map_entry.insert("device".to_string(), model);
            map_entry.insert("address".to_string(), address);
            map_entry.insert("port".to_string(), port);
            map_entry.insert("status".to_string(), status);
            map_entry.insert("last_seen".to_string(), last_seen);
            map_entry.insert("_row_state".to_string(), row_state);
            // CARRIED, NOT DROPPED. This is a pivot of `rows_for`'s output into
            // seven named columns, and the seven were chosen for what a reader
            // wants to see -- so the underscore-prefixed keys, which OcaTable
            // reads and never draws, were lost with everything else unnamed.
            // `_topic_prefix` is the one that costs something: it is what the
            // GO column joins on, so the table that lists EVERY discovered
            // device was the one table on the desk from which none of them
            // could be opened. Absent on a row that never had one, which is
            // how the column decides whether to appear at all.
            if let Some(prefix) = row.get("_topic_prefix") {
                map_entry.insert("_topic_prefix".to_string(), prefix.clone());
            }

            map_rows.push(map_entry);
        }
    }
    map_rows
}

/// The Discovered tab's control panel: RESCAN and CLEAR actuators, Subnet Connection Map table, and activity feed.
fn write_scan_panel(root: &Path, collected: &Collected, device_count: usize, scanning: bool) -> std::io::Result<()> {
    let scan_dir = out_dir(root).join("0_Scan");
    std::fs::create_dir_all(&scan_dir)?;
    let stamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

    let status = if scanning {
        "⏳ SCAN IN PROGRESS — rows below are last scan's results and are shown amber until it finishes.".to_string()
    } else {
        format!("Last scan: {stamp} — {device_count} device(s).")
    };

    let connection_map_rows = build_connection_map_rows(collected, scanning);

    let doc = serde_json::json!({
        "Device_Scan": {
            "type": "OcaBin",
            "description": { "En": "Device discovery controls and subnet connection map" },
            "behavior": { "overflow_ns": "auto" },
            "blocks": {
                "Controls": {
                    "type": "OcaBlock",
                    "label": { "active": { "text": { "En": "Device Discovery Controls" } } },
                    "fields": {
                        "rescan": {
                            "type": "_GuiActuator",
                            "topic": RESCAN_TOPIC,
                            "label": {
                                "active": { "text": { "En": "RESCANNING..." } },
                                "inactive": { "text": { "En": "RESCAN DEVICES" } }
                            },
                            "layout": { "height": 50, "width": 250 }
                        },
                        "clear": {
                            "type": "_GuiActuator",
                            "topic": CLEAR_TOPIC,
                            "label": {
                                "active": { "text": { "En": "CLEARING..." } },
                                "inactive": { "text": { "En": "CLEAR ALL DEVICES" } }
                            },
                            "layout": { "height": 50, "width": 250 }
                        },
                        "last_scan": {
                            "type": "_GuiLabel",
                            "label": {
                                "active": {
                                    "text": { "En": format!("{status} Rows update live; reload only to pick up new tabs or columns.") }
                                }
                            }
                        },
                        "activity": {
                            "type": "_GuiScanActivity",
                            "description": { "En": "Discovery Activity" },
                            "layout": { "height": 220, "width": "100%" }
                        }
                    }
                },
                "Connection_Map": {
                    "type": "OcaTable",
                    "description": { "En": "Device Family & Network Topology Mind Map" },
                    "topic": "APK.audio/System/Gui/Discovered/ConnectionMap",
                    "headers": ["family", "subnet", "device", "address", "port", "status", "last_seen"],
                    "data": connection_map_rows,
                    "snapshot_at": unix_now() as u64,
                    "Sort": true
                }
            }
        }
    });

    write_json(&scan_dir.join("Scan.json"), &doc)?;
    println!("[discovered-gui] wrote scan control panel ({device_count} device(s) at {stamp})");
    Ok(())
}

const IDENTITY_FIELDS: [&str; 6] = ["resource", "addresses", "source", "host", "model", "device"];

/// Seed `state.collected` from an earlier run's panels. A row with none of
/// `IDENTITY_FIELDS` is DROPPED and counted, never keyed on its own position:
/// that named 54 rows `dev_<n>` and put them in `bench.json` (PLAN-207.01).
///
/// A document whose key does not resolve to a category is dropped and named,
/// never seeded — see `category_for_document`.
pub fn load_snapshots_from_disk(root: &Path, state: &mut State) {
    let dir = out_dir(root);
    if !dir.is_dir() { return; }

    fn walk_dir(root: &Path, path: &Path, state: &mut State, dropped: &mut usize, ghosts: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk_dir(root, &p, state, dropped, ghosts);
                } else if p.extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&content) {
                            if let Some(obj) = doc.as_object() {
                                for (key, val) in obj {
                                    if key == "Device_Scan" { continue; }
                                    let Some(cat) = category_for_document(root, &p, key) else {
                                        ghosts.push(format!("{} names '{key}'", p.display()));
                                        continue;
                                    };
                                    let cat = &cat;
                                    if let Some(blocks) = val.get("blocks").and_then(|b| b.as_object()) {
                                        for (_blk_name, blk_val) in blocks {
                                            if let Some(data) = blk_val.get("data").and_then(|d| d.as_array()) {
                                                let cat_entry = state.collected.entry(cat.clone()).or_default();
                                                for row in data {
                                                    if let Some(row_obj) = row.as_object() {
                                                        let mut fields = Fields::new();
                                                        for (k, v) in row_obj {
                                                            if let Some(s) = v.as_str() {
                                                                fields.insert(k.clone(), s.to_string());
                                                            }
                                                        }
                                                        let Some(key) = IDENTITY_FIELDS.iter().find_map(|f| fields.get(*f)).cloned()
                                                            else { *dropped += 1; continue; };
                                                        cat_entry.insert(key, fields);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut dropped = 0usize;
    let mut ghosts = Vec::new();
    walk_dir(root, &dir, state, &mut dropped, &mut ghosts);
    println!("[discovered-gui] loaded snapshots from disk: {} category(ies), {dropped} address-less row(s) dropped", state.collected.len());
    for ghost in &ghosts {
        println!("⚠️  [DISCOVERED-GUI] not a category, not seeded: {ghost}");
    }
}

/// The headers of the `Agent` block — one row per fact the agent published.
///
/// A property table rather than columns, because the keys differ per protocol
/// (`udp_blocked` is a PTP concept and means nothing to Dante) and a fixed
/// column set would either invent blanks or silently drop the interesting one.
/// The qualifier that must survive any rewording of these panel headers: it is
/// what tells a reader the table is a measurement of a network at a moment
/// rather than a live list. One constant, so the two sites cannot drift apart.
const SCAN_SNAPSHOT: &str = "scan snapshot";

use apkaudio_contracts::agent_state::{
    AgentState, AGENT_LEAF_DETAIL, AGENT_LEAF_INTERFACE, AGENT_LEAF_STATE,
};

const AGENT_HEADERS: [&str; 2] = ["property", "value"];

/// Turn one agent's reported facts into `OcaTable` rows.
///
/// Ordered by the map, which is `BTreeMap` — so `detail` precedes `state`
/// precedes `udp_*` on every write, and the file does not churn in git for
/// having been serialised in a different order.
fn agent_rows(facts: &Fields) -> Vec<Fields> {
    facts
        .iter()
        .map(|(key, value)| {
            Fields::from([
                ("property".to_string(), key.clone()),
                ("value".to_string(), value.clone()),
            ])
        })
        .collect()
}

/// One row per agent that has reported, for the `Hunters` live table.
///
/// THE KEYS HERE ARE THE COLUMN NAMES and the only statement of them left in
/// this file — `discovered_tests.rs` ties them to `hunters.json` both ways.
///
/// `state` is carried through VERBATIM, including a word outside the contract's
/// closed vocabulary. `AgentState::parse` returning `None` means a publisher
/// that did not go through `agent_state.rs`, and showing it as itself is the
/// only way that is ever noticed; folding it into `unavailable` would make the
/// one case the contract exists to catch look like the ordinary bad news.
///
/// `_row_state` is DERIVED here and is the widget's three-value colour, not a
/// fourth state word. `partial` maps to `unknown` — amber — because a half-open
/// capture is honestly neither online nor offline, and that is the distinction
/// the `partial` word was added to the vocabulary to preserve. `under_test`
/// maps there too, for the same reason and not the same cause: an agent on the
/// workbench can see perfectly well and is not to be believed.
fn build_hunter_rows(agents: &Agents) -> Vec<Fields> {
    agents
        .iter()
        .map(|(agent, facts)| {
            let word = facts.get(AGENT_LEAF_STATE).cloned().unwrap_or_default();
            let row_state = match AgentState::parse(&word) {
                Some(AgentState::Listening) => "online",
                Some(AgentState::Unavailable) => "offline",
                // Withdrawn onto the workbench — amber BY NAME rather than by
                // falling off the end of the match. It is neither online nor
                // offline, and it is not the contract-violation case either:
                // somebody put it there on purpose (PLAN-459.01). The `state`
                // column carries the word itself, so the row says which.
                Some(AgentState::UnderTest) => "unknown",
                // `partial`, and anything the contract does not admit.
                _ => "unknown",
            };
            Fields::from([
                ("agent".to_string(), agent.clone()),
                ("state".to_string(), word),
                (
                    "interface".to_string(),
                    facts.get(AGENT_LEAF_INTERFACE).cloned().unwrap_or_default(),
                ),
                (
                    "finding".to_string(),
                    facts.get(AGENT_LEAF_DETAIL).cloned().unwrap_or_default(),
                ),
                ("_row_state".to_string(), row_state.to_string()),
            ])
        })
        .collect()
}

/// Everything discovered that can actually be DRIVEN, on one topic.
///
/// `Discovered` answers *what is out there*, twenty-three tabs at a time.
/// `Hunters` answers *who is looking*. Neither answers the question somebody
/// standing at the bench actually has — **which of these can I open and turn a
/// knob on** — and it is not a filter over either of them, because the fact
/// that settles it is in a third place: whether a console was authored for the
/// device's kind, which is a file on disk and not a field on the row.
///
/// So the join is made here, from the two halves already on hand: the collected
/// mirror, and `instruments::console_types` — the SAME resolution
/// `devices_from_collected` uses to decide what to stamp, asked rather than
/// re-derived. A row appears here if and only if a console was generated for
/// that device, which is what makes the tab's claim true rather than hopeful.
///
/// `_topic_prefix` is carried and is the whole point: it is what OcaTable's GO
/// column joins on, so every row here opens the panel that drives it. A device
/// whose ingest recorded no prefix is NOT controllable by this definition —
/// there is no topic to write to — and is left out rather than listed with a
/// button that could never do anything.
///
/// Sorted by console kind then by name, so the eight 34401As arrive together.
/// The order is load-bearing beyond reading: the payload is hashed to decide
/// whether to publish at all, and an unstable order would republish the whole
/// table on every pass while claiming it had changed.
fn build_controllable_rows(root: &Path, collected: &Collected, scanning: bool) -> Vec<Fields> {
    let types = crate::instruments::console_types(root, collected.keys().cloned());

    let mut out: Vec<Fields> = Vec::new();
    for (category, blocks) in collected.iter() {
        let Some(console) = types.get(category) else { continue };
        let (_headers, rows) = rows_for(category, blocks, scanning);
        for row in rows {
            let Some(prefix) = row.get("_topic_prefix").cloned() else { continue };

            // The families disagree about what "what is this called" is called:
            // a meter has a `model`, a Cast speaker a `friendly_name`, an Apple
            // TV a `device`, a printer a `printer`. Same list as
            // `instruments::first_field` asks in, because the name on this row
            // and the name on the panel it opens should be the same word.
            let device = ["model", "friendly_name", "device", "service", "printer",
                          "stream", "instance"]
                .iter()
                .find_map(|k| row.get(*k).filter(|v| !v.trim().is_empty()))
                .cloned()
                .unwrap_or_else(|| prefix.rsplit('/').next().unwrap_or("").to_string());

            let address = ["resource", "addresses", "address", "hostname", "host",
                           "source", "mac"]
                .iter()
                .find_map(|k| row.get(*k).filter(|v| !v.trim().is_empty()))
                .cloned()
                .unwrap_or_else(|| "N/A".to_string());

            out.push(Fields::from([
                ("device".to_string(), device),
                ("console".to_string(), console.clone()),
                ("family".to_string(), category.clone()),
                ("address".to_string(), address),
                (
                    "status".to_string(),
                    row.get("status").cloned().unwrap_or_else(|| "unknown".to_string()),
                ),
                (
                    "last_seen".to_string(),
                    row.get("last_seen").cloned().unwrap_or_default(),
                ),
                (
                    "_row_state".to_string(),
                    row.get("_row_state").cloned().unwrap_or_else(|| "unknown".to_string()),
                ),
                ("_topic_prefix".to_string(), prefix),
            ]));
        }
    }

    out.sort_by(|a, b| {
        let key = |r: &Fields| {
            (
                r.get("console").cloned().unwrap_or_default(),
                r.get("device").cloned().unwrap_or_default(),
                r.get("address").cloned().unwrap_or_default(),
                r.get("_topic_prefix").cloned().unwrap_or_default(),
            )
        };
        key(a).cmp(&key(b))
    });
    out
}

/// Write one panel per category. Returns how many were written.
///
/// NOTHING IS PRUNED: a category panel stays on disk after its devices stop
/// answering. There was a `prune()` here whose doc described deleting them and
/// whose body returned immediately; PLAN-343.01 deleted it and states the rule
/// here instead.
///
/// `agents` is carried alongside `collected` because an empty device table is
/// ambiguous on its own. `apkaudio-ptp` publishes `state=unavailable` with the
/// permission error in `detail` when it cannot open a socket, and publishes
/// `state=listening` when it opened one and heard nothing — two opposite
/// findings behind the same empty table. Persisting the agent's own report is
/// what lets a panel tell the reader which of the two it is looking at.
pub fn write_panels(
    root: &Path,
    collected: &Collected,
    agents: &Agents,
    scanning: bool,
) -> std::io::Result<usize> {
    // The union, not just what was discovered: an always-present category with
    // no devices still gets its (empty) panel, so its tab is there to fill in.
    let empty = Blocks::new();
    let mut categories: BTreeSet<String> = collected.keys().cloned().collect();
    categories.extend(always_present(root));

    let mut written = 0;
    for category in &categories {
        let category = category.as_str();
        let blocks = collected.get(category).unwrap_or(&empty);
        let (folder, doc_name, cat_dir) = match top_level_tab(category) {
            Some((folder, doc_name)) => {
                clear_grouped_leftover(root, category, doc_name, &categories);
                (folder, doc_name.to_string(), out_dir(root).join(folder))
            }
            None => {
                let folder = group_for(category);
                (folder, category.to_string(), out_dir(root).join(folder).join(category))
            }
        };
        std::fs::create_dir_all(&cat_dir)?;
        let (headers, rows, topic) = if category == "all_discovered" {
            let headers = vec![
                "family".to_string(),
                "subnet".to_string(),
                "device".to_string(),
                "address".to_string(),
                "port".to_string(),
                "status".to_string(),
                "last_seen".to_string(),
            ];
            let rows = build_connection_map_rows(collected, scanning);
            let topic = format!("{LIVE_TABLE_PREFIX}/ConnectionMap");
            (headers, rows, topic)
        } else {
            let (h, r) = rows_for(category, blocks, scanning);
            let t = format!("{LIVE_TABLE_PREFIX}/{category}");
            (h, r, t)
        };
        let n_rows = rows.len();
        let n_cols = headers.len();

        // The library OcaTable (libControl/text/OcaTable) — the component built
        // for exactly this: sticky header, zebra rows, row-count footer, own
        // scroll region.
        let mut blocks_out = BTreeMap::from([(
            "Devices".to_string(),
            TableBlock {
                kind: "OcaTable",
                // A panel inside the `Discovered` window does not need to say
                // "Discovered": the window is already titled with it, and the
                // OcaBin wrapping this block says it again. Written the old way
                // the word appeared twice stacked, under a window title that
                // said it a third time, above three rows of table.
                description: En::new(format!("{category} devices")),
                topic,
                headers,
                data: rows,
                snapshot_at: unix_now() as u64,
                sort: true,
            },
        )]);

        // Only when the agent actually said something. An absent block means
        // "this agent has never reported" — a third state again, and distinct
        // from a block that is present and says `unavailable`.
        if let Some(facts) = agents.get(category) {
            blocks_out.insert(
                "Agent".to_string(),
                TableBlock {
                    kind: "OcaTable",
                    description: En::new(format!(
                        "What the {category} agent reports about its own ability to look"
                    )),
                    topic: format!("APK.audio/System/Protocols/{category}/Agent"),
                    headers: AGENT_HEADERS.iter().map(|h| h.to_string()).collect(),
                    data: agent_rows(facts),
                    snapshot_at: unix_now() as u64,
                    // Insertion order is already the BTreeMap's key order;
                    // re-sorting in the widget would only re-derive it.
                    sort: false,
                },
            );
        }

        let doc = BTreeMap::from([(
            doc_name.clone(),
            TableBin {
                kind: "OcaBin",
                // `(scan snapshot)` is real information and survives the
                // rewording: it says this is a measurement of a network at a
                // moment rather than a live list. "Discovered" is not -- see
                // the OcaTable above.
                description: En::new(format!("{category} ({SCAN_SNAPSHOT})")),
                behavior: Behavior { overflow_ns: "auto" },
                blocks: blocks_out,
            },
        )]);

        write_json(&cat_dir.join(format!("{doc_name}.json")), &doc)?;
        written += 1;
        println!("[discovered-gui] wrote {folder}/{doc_name} ({n_rows} device(s), {n_cols} columns)");
    }
    Ok(written)
}

// ── Publishing ───────────────────────────────────────────────────────────────
//
// In `discovered_publishing.rs`. A child module, not a sibling: it publishes from
// this file's private constants and row builders, and `super::*` reaches them, so
// the move widened nothing. `pub use` keeps `discovered::publish_live_tables`
// spelled exactly as every caller already spells it, and the plain `use` puts
// the two private ones back in this
// scope — which is also what `discovered_tests.rs` reaches them through.
mod publishing;
pub use publishing::publish_live_tables;
use publishing::{device_states, watch_fingerprint};

// ── The mirror ───────────────────────────────────────────────────────────────

/// A live view of the retained discovery tree, plus a client to publish with.
#[derive(Clone)]
pub struct Mirror {
    state: Arc<Mutex<State>>,
    client: rumqttc::Client,
    root: PathBuf,
    /// Raised by the eventloop thread on every live scan-state announcement;
    /// awaited by [`Mirror::rebuild_requested`]. A `Notify` coalesces: three
    /// announcements during one build are one more build, not three.
    rebuild: Arc<tokio::sync::Notify>,
    /// `{panel key: payload}` as last retained under
    /// `instruments::present::PANELS_TOPIC_ROOT`. `None` until the first
    /// build, which loads the keys a previous run left on the broker.
    presented: Arc<Mutex<Option<BTreeMap<String, String>>>>,
}

/// Only one watcher task may run, however many scans have finished.
///
/// The orchestrator asked for a watcher after EVERY scan, so the subprocess
/// version needed an flock to stop N copies republishing identical rows and
/// narrating every change N times. In-process this is the whole of that logic.
static WATCHER_RUNNING: AtomicBool = AtomicBool::new(false);

impl Mirror {
    /// Subscribe to every agent's discovery tree and keep mirroring it.
    ///
    /// The connection lives on its own OS thread because rumqttc's sync
    /// `Connection::iter()` blocks, and this is called from inside the tokio
    /// runtime.
    pub fn spawn(root: PathBuf, host: &str, port: u16) -> Self {
        let mut opts = rumqttc::MqttOptions::new("apkaudio-discovered-gui", host, port);
        opts.set_keep_alive(Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            opts.set_credentials(username, password);
        }
        // rumqttc defaults to a 10 KB incoming limit, and an oversized packet is
        // not skipped — it kills the connection. A single Discovered table on a
        // busy bench passes 10 KB easily (this bench's dnssd rows are 28 KB), so
        // the default turned one large retained payload into a mirror that
        // silently stopped receiving. Sized for the whole retained tree instead.
        opts.set_max_packet_size(4 * 1024 * 1024, 4 * 1024 * 1024);
        // Every retained device topic on a busy bench arrives in one burst on
        // subscribe; a small queue here drops them on the floor.
        let (client, mut connection) = rumqttc::Client::new(opts, 256);

        let state = Arc::new(Mutex::new(State::default()));
        if let Ok(mut g) = state.lock() {
            load_snapshots_from_disk(&root, &mut g);
        }
        let thread_state = state.clone();
        let sub_client = client.clone();
        let rebuild = Arc::new(tokio::sync::Notify::new());
        let thread_rebuild = rebuild.clone();
        std::thread::spawn(move || {
            for notification in connection.iter() {
                match notification {
                    // Subscribing on ConnAck rather than once at startup, because
                    // rumqttc restores the SESSION on reconnect but not the
                    // SUBSCRIPTIONS. Any blip — broker restart, oversized packet,
                    // a second process stealing the client id — otherwise leaves
                    // this connected and subscribed to nothing, still holding the
                    // devices it saw before the drop. That failure is invisible:
                    // the tables keep rendering, frozen, with no error anywhere.
                    Ok(rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_))) => {
                        // Forget what the live topics are believed to hold.
                        //
                        // The publish gate suppresses a table whose digest
                        // matches what that topic already carries — which is
                        // only true while the broker still HAS it. A broker
                        // restart drops the whole retained set, and a cache that
                        // survived it would suppress exactly the republish that
                        // would refill the tables, leaving every panel empty
                        // until some device happened to change. Cheap to clear,
                        // and the worst case is one redundant round of tables.
                        if let Ok(mut g) = thread_state.lock() {
                            g.live_table_digests.clear();
                        }
                        // ONE SubscribeFilter list, not a loop of subscribe()
                        // calls. This runs on the eventloop's own thread — the
                        // thread that drains the request queue — so a burst of
                        // individual requests queues against a drainer that
                        // cannot run until the burst finishes. Fifteen of them
                        // left the last five silently unsubscribed, which shows
                        // up as two permanently missing tabs (avb and ptp) with
                        // no error anywhere. One packet cannot half-arrive.
                        // QoS 0, and that is load-bearing rather than lazy. The
                        // broker QUEUES QoS>0 messages per subscriber and drops
                        // whatever exceeds `max_queued_messages` (mosquitto
                        // defaults to 1000); the retained replay on this bench is
                        // ~1400. Subscribing at QoS 1 therefore lost several
                        // hundred retained messages with no error on either side
                        // — and what it lost was, by definition, the protocols
                        // that only ever publish retained state and never
                        // republish it. MIDI's tab was empty for exactly this
                        // reason while chatty agents like Cast looked fine.
                        //
                        // QoS 0 costs nothing here: retained state is re-sent in
                        // full on every subscribe, so the recovery for a dropped
                        // message is the reconnect that was going to happen anyway.
                        let filters = SUBSCRIPTIONS.iter().map(|f| {
                            rumqttc::SubscribeFilter::new(f.to_string(), rumqttc::QoS::AtMostOnce)
                        });
                        if let Err(e) = sub_client.subscribe_many(filters) {
                            // Never swallowed: an unsubscribed mirror still
                            // renders, just frozen and empty, so a dropped
                            // subscribe is invisible unless it is said out loud.
                            println!("⚠️  [DISCOVERED-GUI] subscribe failed: {e}");
                        }
                    }
                    Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish))) => {
                        let payload = String::from_utf8_lossy(&publish.payload).to_string();
                        // Counted here, at the socket, before any parsing can
                        // drop it — this is what separates "the message never
                        // arrived" from "it arrived and ingest made nothing of
                        // it", which look identical from a missing tab.
                        // Presence documents count as one family: their third
                        // level is a device id, which would make a line per device.
                        let arrived = if publish.topic.starts_with(presence_status::PRESENCE_ROOT) {
                            "presence".to_string()
                        } else {
                            publish.topic.split('/').nth(3).unwrap_or("?").to_string()
                        };
                        if let Ok(mut guard) = thread_state.lock() {
                            *guard.arrived.entry(arrived).or_insert(0) += 1;
                            if publish.retain {
                                guard.retained_seen += 1;
                            }
                            ingest(&mut guard, &publish.topic, &payload, publish.retain);
                        }
                        // After the ingest, so the build this wakes already
                        // reads the state the announcement set.
                        if announces_a_rebuild(&publish.topic, publish.retain) {
                            thread_rebuild.notify_one();
                        }
                    }
                    Err(e) => {
                        // The eventloop reconnects on its own; log once per blip
                        // rather than spinning silently.
                        println!("⚠️  [DISCOVERED-GUI] mirror connection: {e}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                    _ => {}
                }
            }
        });

        Self { state, client, root, rebuild, presented: Arc::new(Mutex::new(None)) }
    }

    /// Wait for the next live scan-state announcement (see
    /// [`announces_a_rebuild`]). One that arrived while nobody was waiting is
    /// kept, so a build in progress does not lose the next request.
    pub async fn rebuild_requested(&self) {
        self.rebuild.notified().await;
    }

    /// A snapshot of the collected tree and the current scan state.
    fn snapshot(&self) -> (Collected, Agents, bool) {
        match self.state.lock() {
            Ok(g) => {
                let mut collected = g.collected.clone();
                presence_status::fold(&mut collected, &g);
                (collected, g.agents.clone(), g.scanning)
            }
            Err(_) => (Collected::new(), Agents::new(), false),
        }
    }

    /// `build()` off the async runtime.
    ///
    /// The build writes a tree of files and waits out an interpreter, which is
    /// long enough to matter: called directly from the scan task it would hold a
    /// tokio worker thread for the whole of it. Awaited rather than detached, so
    /// the two builds a scan performs cannot overlap and race on `Gui_Frames`.
    pub async fn build_async(&self) {
        let mirror = self.clone();
        let _ = tokio::task::spawn_blocking(move || mirror.build()).await;
    }

    /// Rebuild every panel file, then seed the live topics.
    ///
    /// Fire-and-forget by contract: a failed regeneration must never abort a
    /// scan, so every error is reported and swallowed.
    pub fn build(&self) {
        let (collected, agents, scanning) = self.snapshot();
        let devices: usize = collected.values().map(|b| b.len()).sum();

        // What the socket actually delivered, per protocol. Worth a line on every
        // build: a protocol missing from here has a subscription problem, one
        // present here but absent from the panels below has a parsing problem,
        // and without it those two look identical — a tab that is simply not
        // there. Diagnosing exactly that took considerably longer than printing
        // it would have.
        if let Ok(guard) = self.state.lock() {
            let arrived: Vec<String> =
                guard.arrived.iter().map(|(p, n)| format!("{p}={n}")).collect();
            println!("[discovered-gui] received by protocol: {}", arrived.join(" "));
        }

        let written = match write_panels(&self.root, &collected, &agents, scanning) {
            Ok(n) => n,
            Err(e) => {
                println!("⚠️  [DISCOVERED-GUI] panel write failed: {e}");
                return;
            }
        };
        if let Err(e) = write_scan_panel(&self.root, &collected, devices, scanning) {
            println!("⚠️  [DISCOVERED-GUI] scan panel write failed: {e}");
        }

        // One control surface per discovered instrument, stamped from the
        // backend template library. Runs from the map just collected rather than
        // re-reading the bus, and in-process rather than as a second writer, so
        // it cannot race the panel tree this just wrote.
        let instruments = crate::instruments::devices_from_collected(&self.root, &collected);
        let (panels, built) = crate::instruments::build(&self.root, &instruments);
        println!("[discovered-gui] instrument panels: {built} device(s), {panels} file(s)");

        // And each device presents it: the stamped folders are this node's
        // working copy, and the bus is how the panel reaches a browser. Only
        // what changed goes out; a device whose folder was pruned has its
        // retained panel emptied, so its tab leaves every shell at once.
        if let Ok(mut presented) = self.presented.lock() {
            let (sent, cleared) =
                crate::instruments::present::present(&self.client, &self.root, &mut presented);
            println!("[discovered-gui] presented {sent} panel(s), cleared {cleared} \
                      -> {}/<device>", crate::instruments::present::PANELS_TOPIC_ROOT);
        }

        // The static /api fallbacks are deliberately NOT refreshed here. They are
        // committed files — tree.json alone is 2.5 MB — so writing them on every
        // scan would leave the working tree permanently dirty and bury real edits
        // under a regenerated snapshot. `--write-api-snapshot` does it on demand.

        // Seed the live topics too, so a panel written now has rows the instant
        // it loads rather than waiting for the watcher's first change.
        publish_live_tables(&self.client, &self.root, &collected, &agents, scanning, &self.state);

        // Drop the retained `<category>/config` leftovers. MQTT deletes retained
        // state by publishing an empty payload to the exact topic.
        let stale: Vec<String> = self
            .state
            .lock()
            .map(|mut g| std::mem::take(&mut g.stale_gui_config).into_iter().collect())
            .unwrap_or_default();
        for topic in &stale {
            let _ = publishing::client_publish_empty(&self.client, topic);
        }
        if !stale.is_empty() {
            println!("[discovered-gui] cleared {} stale /config topic(s)", stale.len());
        }

        if written == 0 {
            println!("[discovered-gui] no retained discovery topics found — only the scan panel written");
        }
    }

    /// Republish rows whenever the retained tree changes.
    ///
    /// Publish-only on purpose. `build()` owns the panel FILES; two writers would
    /// race, and only a new category or column actually requires a file rewrite.
    /// Rows change constantly and are exactly what this keeps live.
    ///
    /// Republishing only on change keeps an idle bench quiet: PTP alone would
    /// otherwise put a full table on the bus every couple of seconds forever.
    pub fn spawn_watcher(&self) {
        if WATCHER_RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let mirror = self.clone();
        tokio::spawn(async move {
            println!("[discovered-gui] watching — live rows -> {LIVE_TABLE_PREFIX}/<category>");
            let mut last: Option<String> = None;
            loop {
                // Ten seconds, not two. The tables are retained state, not a
                // stream: the cost of noticing a change late is one tick of
                // staleness, and the cost of looking constantly was five passes
                // a second-and-a-half over a bench where 1,047 of 1,066 topics
                // had nothing to say for a full minute.
                tokio::time::sleep(Duration::from_secs(10)).await;
                let (collected, agents, scanning) = mirror.snapshot();
                // Row STATE is time-dependent, not just content-dependent: a
                // device goes stale because the clock moved, with no new message
                // to change the fingerprint. Folding the states in is what makes
                // the table turn amber on its own.
                let current = device_states(&collected, scanning);
                let fingerprint = watch_fingerprint(&collected, &agents, &current);
                if fingerprint.is_some() && fingerprint == last {
                    continue;
                }
                last = fingerprint;
                let n = publish_live_tables(&mirror.client, &mirror.root, &collected, &agents, scanning, &mirror.state);
                println!("[discovered-gui] live update: {n} table(s)");
            }
        });
    }

    /// Wait for the broker's retained replay to finish.
    ///
    /// Not a fixed sleep. Retained state arrives as one burst on subscribe, and
    /// on a populated bench that burst is thousands of messages — the five
    /// seconds this replaces covered maybe half of it. Building against half a
    /// mirror does not merely write partial tables: `prune` deletes every
    /// category that has not arrived yet, so a short wait silently destroys
    /// tabs for hardware that is sitting right there.
    ///
    /// Quiescence is measured on RETAINED publishes only. Live traffic never
    /// stops — this bench pushes thousands of Cast and DNS-SD updates a minute —
    /// so waiting for the socket as a whole to go quiet would always run to the
    /// cap. The replay, by contrast, ends.
    pub async fn settle(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(MAX_SETTLE_SECONDS);
        let mut last = usize::MAX;
        loop {
            tokio::time::sleep(Duration::from_millis(QUIET_MS)).await;
            let seen = self.state.lock().map(|g| g.retained_seen).unwrap_or(0);
            if seen == last {
                return;
            }
            if std::time::Instant::now() >= deadline {
                println!(
                    "⚠️  [DISCOVERED-GUI] retained replay still arriving after {MAX_SETTLE_SECONDS}s ({seen} messages) — building anyway"
                );
                return;
            }
            last = seen;
        }
    }
}

#[cfg(test)]
#[path = "discovered_tests.rs"]
mod tests;
