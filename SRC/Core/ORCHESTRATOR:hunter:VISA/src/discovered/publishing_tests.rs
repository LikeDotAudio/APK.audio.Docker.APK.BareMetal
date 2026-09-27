// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `publishing`: the watch fingerprint.

use super::*;
use crate::discovered::fixtures::fields;
use crate::discovered::Blocks;

/// The watcher republishes on a CHANGED fingerprint, so a fingerprint that
/// cannot change is a watcher that never publishes again.
///
/// It regressed to exactly that: the states map is tuple-keyed, serde_json
/// refuses tuple keys, and the error was swallowed into an empty string. The
/// symptom was not an error anywhere — it was Discovered tables frozen at the
/// moment the orchestrator started, showing instruments as `identified` with
/// a days-old `last_seen` long after they had been switched off.
#[test]
fn the_watch_fingerprint_moves_when_a_device_does() {
    let mut collected = Collected::new();
    let mut blocks = Blocks::new();
    blocks.insert("34401A (Dev0)".to_string(), fields(&[("model", "34401A")]));
    collected.insert("DMM".to_string(), blocks);

    let online = device_states(&collected, false);
    let mut offline = online.clone();
    for state in offline.values_mut() {
        *state = "offline";
    }

    // No agents in this fixture: this test is about a DEVICE going offline, and
    // the hunters half has its own.
    let no_agents = Agents::new();
    let a = watch_fingerprint(&collected, &no_agents, &online).expect("fingerprint must compute");
    let b = watch_fingerprint(&collected, &no_agents, &offline).expect("fingerprint must compute");

    // An empty token compares equal to every other empty token, which is the
    // precise shape of the freeze — assert against it by name.
    assert!(!a.is_empty(), "fingerprint collapsed to the empty string");
    assert_eq!(a, watch_fingerprint(&collected, &no_agents, &online).unwrap(), "unstable when nothing moved");
    assert_ne!(a, b, "a device going offline must change the fingerprint");
}

/// A hunter changing state alone must move the watcher's fingerprint.
///
/// The watcher republishes only when the fingerprint changes, and until the
/// hunters table existed the token covered devices only. On a steady bench —
/// the normal case — an agent could go from `listening` to `unavailable` and
/// the one table whose purpose is to say so would never be republished.
#[test]
fn an_agent_state_change_alone_moves_the_watch_fingerprint() {
    let devices = Collected::new();
    let states = BTreeMap::new();

    let mut before = Agents::new();
    before.insert("ptp".to_string(), fields(&[("state", "listening")]));
    let mut after = Agents::new();
    after.insert("ptp".to_string(), fields(&[("state", "unavailable")]));

    assert_ne!(
        watch_fingerprint(&devices, &before, &states),
        watch_fingerprint(&devices, &after, &states),
        "no devices moved, and the table still has to be republished"
    );
}
