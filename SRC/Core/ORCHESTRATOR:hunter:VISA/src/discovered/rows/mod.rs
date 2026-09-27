// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Blocks → table rows: which columns a category's table has, in which order,
//! which are hidden, and the per-row fields the widget reads.

use std::collections::BTreeSet;

use apkaudio_contracts::presence;
use chrono::{Local, TimeZone};

use super::{families, presence_status, Blocks, Fields};

pub(super) mod collapse;
pub(super) mod status;

pub use status::row_state;
use collapse::{collapse_by_identity, COLLAPSE_BY_IDENTITY};
use status::{render_online_for, unix_now};

/// Fields carried in each row for the widget's benefit but never shown as
/// columns — row colouring, the write-topic binding, raw identity strings.
///
/// `online_since` is hidden for the same reason `last_online` is: the column
/// the operator reads is `last_seen`, which `rows_for` writes out of both.
pub(super) const HIDDEN_COLUMNS: [&str; 12] = [
    "last_online",
    apkaudio_bench::device_doc::VERIFIED_AT,
    "online_since",
    "connected",
    "raw_idn",
    "device_type",
    "_row_state",
    "_topic_prefix",
    "reachable",
    presence_status::STATE_FIELD,
    presence_status::ONLINE_FIELD,
    presence_status::OFFLINE_FIELD,
];

/// Which column family a category's table follows.
///
/// The table itself lives in `families.json`; see `families::family_of` for why
/// the routing is derived from it rather than listed a second time.
pub(crate) fn family_of(category: &str) -> &'static str {
    families::family_of(category)
}

/// Device map -> table rows, with the unix `last_online` rendered readable.
pub fn rows_for(category: &str, blocks: &Blocks, scanning: bool) -> (Vec<String>, Vec<Fields>) {
    let now = unix_now();
    let mut rows: Vec<Fields> = Vec::new();

    for fields in blocks.values() {
        let mut row = fields.clone();
        if let Some(raw) = fields.get("last_online") {
            let readable = if presence::is_online_now(raw.trim()) {
                // Still here, so "when was it last seen" has no date to give:
                // the answer is that it never stopped. The column says when the
                // current spell began and how long it has run, and the elapsed
                // half is subtracted HERE rather than published — that is the
                // whole reason the device is silent between changes.
                render_online_for(fields.get("online_since").map(|v| v.trim()).unwrap_or(""), now)
            } else {
                raw.trim()
                    .parse::<f64>()
                    .ok()
                    .and_then(|secs| Local.timestamp_opt(secs as i64, 0).single())
                    .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
                    .unwrap_or_else(|| raw.clone())
            };
            row.insert("last_seen".to_string(), readable);
        }
        // Presence speaks for the row when it is linked: since when it has been
        // up, or since when it has been gone — both straight off the document.
        let stamp = |key: &str| fields.get(key).and_then(|v| presence_status::unix_secs(v));
        match fields.get(presence_status::STATE_FIELD).map(String::as_str) {
            Some("online") => {
                let since = stamp(presence_status::ONLINE_FIELD).map(|s| (s as i64).to_string()).unwrap_or_default();
                row.insert("last_seen".to_string(), render_online_for(&since, now));
            }
            Some("offline") => {
                let gone = stamp(presence_status::OFFLINE_FIELD)
                    .and_then(|secs| Local.timestamp_opt(secs as i64, 0).single())
                    .map(|dt| format!("offline since {}", dt.format("%Y-%m-%d %H:%M:%S")))
                    .unwrap_or_else(|| "offline".to_string());
                row.insert("last_seen".to_string(), gone);
            }
            _ => {}
        }
        // Consumed by OcaTable for row colouring; hidden from the columns.
        // While a scan is running every row is provisional — the instrument may
        // be gone and we simply have not re-probed it yet. Showing last scan's
        // green during a live scan asserts something we do not currently know.
        let state = if scanning { "unknown" } else { row_state(&row, now) };
        if state == "offline" {
            row.insert("status".to_string(), "offline".to_string());
        }
        row.insert("_row_state".to_string(), state.to_string());
        rows.push(row);
    }

    // Two retained keys for one box are still two blocks here — the mirror is
    // whatever the broker holds. Collapsed before the headers are worked out,
    // so a ghost cannot contribute a column of its own either.
    if COLLAPSE_BY_IDENTITY.contains(&category) {
        rows = collapse_by_identity(rows);
    }

    // An empty category still needs columns, or its tab renders as a bare box.
    // It gets the family's full preferred set: those are the columns a device of
    // this kind will have, so the table that appears before anything is found
    // has the same shape as the one that fills in afterwards — and filling it in
    // needs no reload, because the headers did not change.
    if rows.is_empty() {
        let headers = families::columns_for(family_of(category))
            .iter()
            .map(|c| c.to_string())
            .collect();
        return (headers, rows);
    }

    let keys: BTreeSet<&String> = rows.iter().flat_map(|r| r.keys()).collect();
    let preferred: Vec<String> = families::columns_for(family_of(category))
        .iter()
        .filter(|c| keys.contains(&c.to_string()))
        .map(|c| c.to_string())
        .collect();
    let rest: Vec<String> = keys
        .iter()
        .map(|k| (*k).clone())
        .filter(|k| !preferred.contains(k) && !HIDDEN_COLUMNS.contains(&k.as_str()))
        .collect();

    ([preferred, rest].concat(), rows)
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
