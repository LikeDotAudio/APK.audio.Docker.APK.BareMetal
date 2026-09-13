// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Everything `discovered.rs` puts ON the bus — live table rows, the narration
//! feed, and the change token that decides whether either is worth sending.
//!
//! A child module of `discovered`, attached with `#[path]` for the same reason
//! `discovered_tests.rs` is: that file is one of the seven the line-count ratchet
//! holds shut, and this is a whole concern rather than a god function's insides.
//! Child rather than sibling so `use super::*` still reaches the private
//! constants and row builders it publishes from — moving this out widened no
//! visibility, which is what makes it a move and not a redesign.
//!
//! Nothing here decides WHAT a row says; `rows_for`, `build_connection_map_rows`
//! and `build_hunter_rows` in the parent do. This decides what reaches the bus
//! and when, and its one rule is that the state lock is never held across a
//! `client.publish`.

use super::*;

/// Publish each category's rows to its live topic. Returns categories sent.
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
                format!("{LIVE_TABLE_PREFIX}/{category}"),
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
                    format!("{LIVE_TABLE_PREFIX}/ConnectionMap"),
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
        let _ = client.publish(topic, rumqttc::QoS::AtLeastOnce, true, payload);
        published.push((key, digest));
        sent += 1;
    }

    if let Ok(mut guard) = state.lock() {
        for (category, digest) in published {
            guard.live_table_digests.insert(category, digest);
        }
    }
    sent
}

/// Put one narration line on the bus for the browser's activity feed.
///
/// QoS 0, non-retained — same reasoning as the orchestrator's scan log: losing a
/// line of commentary under load is preferable to slowing discovery for it.
pub fn publish_activity(client: &rumqttc::Client, level: &str, message: impl AsRef<str>, source: &str) {
    let payload = serde_json::json!({
        "level": level,        // "info" | "ok" | "warn" | "error"
        "message": message.as_ref(),
        "source": source,      // which agent family the line is about
        "ts": unix_now(),
    });
    let _ = client.publish(ACTIVITY_TOPIC, rumqttc::QoS::AtMostOnce, false, payload.to_string());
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

/// Announce what changed between two device snapshots.
///
/// Only appearances, disappearances and online/offline transitions are narrated.
/// Field churn is deliberately silent: `last_online` moves on almost every pass,
/// and a feed that says "something changed" twice a second says nothing at all.
pub(super) fn narrate_changes(
    client: &rumqttc::Client,
    before: &BTreeMap<(String, String), &'static str>,
    after: &BTreeMap<(String, String), &'static str>,
) {
    let added: Vec<_> = after.keys().filter(|k| !before.contains_key(*k)).cloned().collect();
    let removed: Vec<_> = before.keys().filter(|k| !after.contains_key(*k)).cloned().collect();
    let flipped: Vec<_> = after
        .iter()
        .filter(|(k, v)| before.get(*k).map(|b| b != *v).unwrap_or(false))
        .map(|(k, _)| k.clone())
        .collect();

    // Per-category counts read better than 53 individual lines the first time a
    // watcher sees a populated bus.
    let summarize = |keys: &[(String, String)], verb: &str, level: &str| {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for (category, _) in keys {
            *counts.entry(category.as_str()).or_insert(0) += 1;
        }
        for (category, n) in counts {
            publish_activity(client, level, format!("{n} device(s) {verb}"), category);
        }
    };

    for (keys, verb, level) in [(&added, "appeared", "ok"), (&removed, "vanished", "warn")] {
        if keys.is_empty() {
            continue;
        }
        if keys.len() > ACTIVITY_DETAIL_LIMIT {
            summarize(keys, verb, level);
        } else {
            for (category, name) in keys {
                publish_activity(client, level, format!("{name} {verb}"), category);
            }
        }
    }

    // Liveness flips summarize by DESTINATION STATE, not as one lump. They arrive
    // in waves: every device an agent last touched at the same moment crosses the
    // staleness window together, so an agent restart turns the whole table amber
    // in one pass. One line per device is then ~80 lines that say one thing.
    let mut by_state: BTreeMap<&'static str, Vec<(String, String)>> = BTreeMap::new();
    for key in flipped {
        by_state.entry(after[&key]).or_default().push(key);
    }
    for (state, keys) in by_state {
        let level = match state {
            "online" => "ok",
            "offline" => "warn",
            _ => "info",
        };
        if keys.len() > ACTIVITY_DETAIL_LIMIT {
            summarize(&keys, &format!("went {state}"), level);
        } else {
            for (category, name) in &keys {
                publish_activity(client, level, format!("{name} is now {state}"), category);
            }
        }
    }
}

/// Delete a retained topic: MQTT does this with an empty retained payload.
///
/// Here rather than in `discovered.rs` because this file is where this module
/// publishes; PLAN-343.01 moved it, and it is `pub(super)` so its reach is what
/// it was.
pub(super) fn client_publish_empty(
    client: &rumqttc::Client,
    topic: &str,
) -> Result<(), rumqttc::ClientError> {
    client.publish(topic, rumqttc::QoS::AtLeastOnce, true, Vec::<u8>::new())
}
