// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The three cross-family tables: the connection map (every device, one
//! shape), the hunters (one row per agent) and the controllable set (one row per
//! device a console drives).

use std::path::Path;

use apkaudio_contracts::agent_state::{
    AgentState, AGENT_LEAF_DETAIL, AGENT_LEAF_INTERFACE, AGENT_LEAF_STATE,
};

use super::rows::rows_for;
use super::state::{Agents, Collected, Fields};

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
pub(super) fn build_hunter_rows(agents: &Agents) -> Vec<Fields> {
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
pub(super) fn build_controllable_rows(root: &Path, collected: &Collected, scanning: bool) -> Vec<Fields> {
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

#[cfg(test)]
#[path = "hunters_tests.rs"]
mod hunters_tests;

#[cfg(test)]
#[path = "controllable_tests.rs"]
mod controllable_tests;
