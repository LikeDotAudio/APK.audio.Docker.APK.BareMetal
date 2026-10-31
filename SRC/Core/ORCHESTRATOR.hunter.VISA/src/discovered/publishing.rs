// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Everything `discovered.rs` puts ON the bus — live table rows, the narration
//! feed, and the change token that decides whether either is worth sending.
//!
//! A child module of `discovered`. It names what it publishes from — the row
//! builders in `rows` and `pivots`, the topics in `topics` — rather than
//! reaching them through a glob.
//!
//! Nothing here decides WHAT a row says; `rows_for`, `build_connection_map_rows`
//! and `build_hunter_rows` do. This decides what reaches the bus
//! and when, and its one rule is that the state lock is never held across a
//! publish. How a publish reaches the queue without parking the thread that
//! asked is `send`'s (PLAN-3369.01).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::pivots::{build_connection_map_rows, build_controllable_rows, build_hunter_rows};
use super::rows::{row_state, rows_for, status::unix_now};
use super::send::send_retained;
use super::state::{Agents, Collected, State};
use super::topics::{
    CONTROLLABLE_DIGEST_KEY, CONTROLLABLE_TOPIC, HUNTERS_DIGEST_KEY, HUNTERS_TOPIC, LIVE_TABLE_PREFIX,
};

/// Publish each category's rows to its live topic. Returns categories sent.
///
/// Called from the watcher's `tokio::spawn` task as well as from `build()`,
/// so every send goes through [`send_retained`]: a full queue waits off the
/// runtime worker, never on it. A table that could not be queued at all keeps
/// its old digest, so the next pass sends it again instead of believing the
/// bus has it.
///
/// `root` is here for the Controllable table alone: whether a device can be
/// driven is settled by an authored console on disk, so that one table cannot
/// be built from the bus mirror by itself.
pub fn publish_live_tables(
    client: &rumqttc::Client,
    root: &Path,
    collected: &Collected,
    agents: &Agents,
    scanning: bool,
    state: &Arc<Mutex<State>>,
) -> usize {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    // BUILT BEFORE THE LOCK, because this one reads the console manifest off
    // disk. The three phases below exist to keep the state lock off the publish
    // path; putting a file read under it would be the same fault with a slower
    // hold, and the eventloop thread takes that lock on every incoming publish.
    let controllable_rows = build_controllable_rows(root, collected, scanning);

    // Decide, publish, then record — three short phases rather than one long
    // one, so the state lock is never held across `client.publish`. The lock is
    // also taken by the eventloop thread on every incoming publish; holding it
    // while pushing onto a request queue that thread drains is how a bus this
    // busy would find a deadlock nobody could reproduce.
    // `(digest key, full topic, payload, digest)`. The topic is carried rather
    // than rebuilt at the publish site: this function now writes to two
    // different roots, and a format string at the bottom could only know one.
    let mut pending: Vec<(String, String, Vec<u8>, u64)> = Vec::new();
    {
        let Ok(guard) = state.lock() else { return 0 };
        for (category, blocks) in collected.iter() {
            let (_headers, rows) = rows_for(category, blocks, scanning);
            let Ok(payload) = serde_json::to_vec(&rows) else { continue };

            let mut hasher = DefaultHasher::new();
            payload.hash(&mut hasher);
            let digest = hasher.finish();

            if guard.live_table_digests.get(category) == Some(&digest) {
                continue;
            }
            pending.push((
                category.clone(),
                format!("{}/{category}", *LIVE_TABLE_PREFIX),
                payload,
                digest,
            ));
        }

        // ConnectionMap / All_Discovered live table
        let cmap_rows = build_connection_map_rows(collected, scanning);
        if let Ok(payload) = serde_json::to_vec(&cmap_rows) {
            let mut hasher = DefaultHasher::new();
            payload.hash(&mut hasher);
            let digest = hasher.finish();
            if guard.live_table_digests.get("ConnectionMap") != Some(&digest) {
                pending.push((
                    "ConnectionMap".to_string(),
                    format!("{}/ConnectionMap", *LIVE_TABLE_PREFIX),
                    payload,
                    digest,
                ));
            }
        }

        // The hunters. Published even when `agents` is EMPTY, and that is the
        // point rather than an oversight: an empty array is a table that says
        // "nothing has reported", which is a different and more useful answer
        // than the topic being absent, where the panel would show whatever was
        // retained before this orchestrator started.
        let hunter_rows = build_hunter_rows(agents);
        if let Ok(payload) = serde_json::to_vec(&hunter_rows) {
            let mut hasher = DefaultHasher::new();
            payload.hash(&mut hasher);
            let digest = hasher.finish();
            if guard.live_table_digests.get(HUNTERS_DIGEST_KEY) != Some(&digest) {
                pending.push((
                    HUNTERS_DIGEST_KEY.to_string(),
                    HUNTERS_TOPIC.to_string(),
                    payload,
                    digest,
                ));
            }
        }

        // The controllable set. Published empty for the same reason the hunters
        // are: an empty array says "nothing here can be driven", which is a
        // finding, where an absent topic leaves the panel showing whatever was
        // retained before this orchestrator started.
        if let Ok(payload) = serde_json::to_vec(&controllable_rows) {
            let mut hasher = DefaultHasher::new();
            payload.hash(&mut hasher);
            let digest = hasher.finish();
            if guard.live_table_digests.get(CONTROLLABLE_DIGEST_KEY) != Some(&digest) {
                pending.push((
                    CONTROLLABLE_DIGEST_KEY.to_string(),
                    CONTROLLABLE_TOPIC.to_string(),
                    payload,
                    digest,
                ));
            }
        }
    }

    let mut sent = 0;
    let mut published: Vec<(String, u64)> = Vec::new();
    for (key, topic, payload, digest) in pending {
        if send_retained(client, &topic, payload) {
            published.push((key, digest));
            sent += 1;
        }
    }

    if let Ok(mut guard) = state.lock() {
        for (category, digest) in published {
            guard.live_table_digests.insert(category, digest);
        }
    }
    sent
}

/// A change token over `(the collected tree, every device's liveness)`.
///
/// `None` means the token could not be computed. The caller republishes in that
/// case rather than assuming nothing moved: a fingerprint that cannot report its
/// own failure must at least fail towards sending a table nobody needed, not
/// towards withholding one everybody does.
///
/// The states go through a Vec of pairs because they are keyed by a TUPLE, and
/// serde_json cannot write a tuple as a JSON object key — serializing that map
/// directly fails outright, whatever it contains. This function exists because
/// that failure used to be swallowed by an `unwrap_or_default()` at the call
/// site: the token was the empty string on EVERY pass, so the watcher compared
/// "" against "", concluded nothing had changed, and published exactly once per
/// process start. Every Discovered table then froze at boot for the life of the
/// container — an instrument that was unplugged kept its green row and its
/// boot-time `last_seen` indefinitely, because the pass that would have turned
/// it red never made it as far as publishing. Pairs serialize as JSON arrays,
/// which have no such restriction.
pub(super) fn watch_fingerprint(
    collected: &Collected,
    agents: &Agents,
    states: &BTreeMap<(String, String), &'static str>,
) -> Option<String> {
    // `agents` is in the token because the hunters table is published from it
    // and from nothing else. Without it a bench whose devices are all steady --
    // which is the normal case -- would hold the same fingerprint while an agent
    // went from `listening` to `unavailable`, and the one table whose whole
    // purpose is to say so would be the last thing on the bus to change.
    serde_json::to_string(&(collected, agents, states.iter().collect::<Vec<_>>())).ok()
}

/// `{(category, block): row_state}` for everything currently collected.
pub(super) fn device_states(collected: &Collected, scanning: bool) -> BTreeMap<(String, String), &'static str> {
    let now = unix_now();
    collected
        .iter()
        .flat_map(|(category, blocks)| {
            blocks.iter().map(move |(name, fields)| {
                let state = if scanning { "unknown" } else { row_state(fields, now) };
                ((category.clone(), name.clone()), state)
            })
        })
        .collect()
}

/// Delete a retained topic: MQTT does this with an empty retained payload.
///
/// Here rather than in `mirror` because this file is where this module
/// publishes; PLAN-343.01 moved it, and it is `pub(super)` so its reach is what
/// it was. Through [`send_retained`] like every other send here (PLAN-3369.01).
/// Returns whether the delete was queued.
pub(super) fn client_publish_empty(client: &rumqttc::Client, topic: &str) -> bool {
    send_retained(client, topic, Vec::new())
}

#[cfg(test)]
#[path = "publishing_tests.rs"]
mod tests;
