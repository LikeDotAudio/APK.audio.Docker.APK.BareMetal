// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Writing the panel files: one per category (its device table and, when the
//! agent has spoken, its `Agent` block) and the scan control panel.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::Local;

use super::panel_docs::{write_json, Behavior, En, TableBin, TableBlock};
use super::pivots::build_connection_map_rows;
use super::rows::{rows_for, status::unix_now};
use super::state::{Agents, Blocks, Collected, Fields};
use super::tabs::{always_present, clear_grouped_leftover, group_for, out_dir, top_level_tab};
use super::topics::{CLEAR_TOPIC, LIVE_TABLE_PREFIX, RESCAN_TOPIC};

/// The Discovered tab's control panel: RESCAN and CLEAR actuators, Subnet Connection Map table, and activity feed.
pub(super) fn write_scan_panel(root: &Path, collected: &Collected, device_count: usize, scanning: bool) -> std::io::Result<()> {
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
                            "topic": *RESCAN_TOPIC,
                            "label": {
                                "active": { "text": { "En": "RESCANNING..." } },
                                "inactive": { "text": { "En": "RESCAN DEVICES" } }
                            },
                            "layout": { "height": 50, "width": 250 }
                        },
                        "clear": {
                            "type": "_GuiActuator",
                            "topic": *CLEAR_TOPIC,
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
                    "topic": format!("{}/ConnectionMap", *LIVE_TABLE_PREFIX),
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

/// The qualifier that must survive any rewording of these panel headers: it is
/// what tells a reader the table is a measurement of a network at a moment
/// rather than a live list. One constant, so the two sites cannot drift apart.
const SCAN_SNAPSHOT: &str = "scan snapshot";

/// The headers of the `Agent` block — one row per fact the agent published.
///
/// A property table rather than columns, because the keys differ per protocol
/// (`udp_blocked` is a PTP concept and means nothing to Dante) and a fixed
/// column set would either invent blanks or silently drop the interesting one.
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
// The read root and the written one are the same tree: the tests' spelling.
// The mirror calls `write_panels_into` (PLAN-3391.01).
#[cfg_attr(not(test), allow(dead_code))]
pub fn write_panels(
    root: &Path,
    collected: &Collected,
    agents: &Agents,
    scanning: bool,
) -> std::io::Result<usize> {
    write_panels_into(root, root, collected, agents, scanning)
}

/// The same write, into another tree: `root` is READ (the template manifest
/// that names the always-present tabs), `into` is WRITTEN (every table and the
/// leftover sweep). Same directory on the node; a scratch directory on a
/// checkout run, whose own frame tree belongs to the thin client — PLAN-3391.01.
pub fn write_panels_into(
    root: &Path,
    into: &Path,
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
                clear_grouped_leftover(into, category, doc_name, &categories);
                (folder, doc_name.to_string(), out_dir(into).join(folder))
            }
            None => {
                let folder = group_for(category);
                (folder, category.to_string(), out_dir(into).join(folder).join(category))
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
            let topic = format!("{}/ConnectionMap", *LIVE_TABLE_PREFIX);
            (headers, rows, topic)
        } else {
            let (h, r) = rows_for(category, blocks, scanning);
            let t = format!("{}/{category}", *LIVE_TABLE_PREFIX);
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
                    // The contract's builder; a category that is not a legal
                    // segment gets no subscription rather than a bad one.
                    topic: apkaudio_contracts::topics::protocols(category, &["Agent"]).unwrap_or_default(),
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

#[cfg(test)]
#[path = "panels_tests.rs"]
mod tests;
