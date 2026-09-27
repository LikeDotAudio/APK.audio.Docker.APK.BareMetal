// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `rows::status`: online/offline/unknown and the `last_seen` wording.

use super::*;
use crate::discovered::fixtures::fields;
use crate::discovered::rows::rows_for;
use crate::discovered::Blocks;

#[test]
fn missing_connected_is_not_offline() {
    // A DNS-SD row has no `connected` field at all; treating absence as false
    // marked every live service red.
    let now = 1_000_000.0;
    let fresh = fields(&[("last_online", &format!("{}", now - 10.0))]);
    assert_eq!(row_state(&fresh, now), "online");

    let stale = fields(&[("last_online", &format!("{}", now - 3600.0))]);
    assert_eq!(row_state(&stale, now), "offline");

    // No timestamp is 'unknown', not 'offline' — colouring it red would
    // assert more than we know.
    assert_eq!(row_state(&fields(&[("model", "x")]), now), "unknown");

    // An explicit negative overrides a fresh timestamp.
    let mut probed = fields(&[("last_online", &format!("{}", now))]);
    probed.insert("connected".into(), "0".into());
    assert_eq!(row_state(&probed, now), "offline");

    // As does the heartbeat's verdict.
    let mut unreachable = fields(&[("last_online", &format!("{}", now))]);
    unreachable.insert("reachable".into(), "false".into());
    assert_eq!(row_state(&unreachable, now), "offline");
}

/// The agent's own present-tense claim outranks every age calculation.
///
/// This is the whole point of the sentinel: an agent holds the device's
/// `valid_time`, its mDNS lease or its probe result first-hand and retracts the
/// subtree when that lapses, so a `-1` still on the broker means a device
/// somebody can currently see. Inferring the same thing from a timestamp's age
/// forced every hunter to restamp `last_online` on every announcement, which is
/// what made them republish their whole attribute set every few seconds.
#[test]
fn the_online_sentinel_beats_the_age_window() {
    let now = 1_000_000.0;
    // No amount of elapsed time makes a present-tense claim stale — there is no
    // timestamp in it to go stale.
    let here = fields(&[("last_online", "-1"), ("online_since", "1")]);
    assert_eq!(row_state(&here, now), "online");

    // The spellings a retained topic can hand back all read the same way.
    assert_eq!(row_state(&fields(&[("last_online", "-1.0")]), now), "online");
    assert_eq!(row_state(&fields(&[("last_online", " -1 ")]), now), "online");

    // But an explicit negative from something that MEASURES still wins: VISA
    // keeps the row and flips `reachable`, and that is a fact, not an age.
    let mut unreachable = fields(&[("last_online", "-1")]);
    unreachable.insert("reachable".into(), "0".into());
    assert_eq!(row_state(&unreachable, now), "offline");

    let mut disconnected = fields(&[("last_online", "-1")]);
    disconnected.insert("connected".into(), "0".into());
    assert_eq!(row_state(&disconnected, now), "offline");

    // And an unreadable payload is still `unknown`, not presence.
    assert_eq!(row_state(&fields(&[("last_online", "-")]), now), "unknown");
}

/// `last_seen` for a device that never stopped being seen is not a date.
#[test]
fn last_seen_says_since_when_for_a_device_that_is_still_here() {
    let now = unix_now();
    let mut blocks = Blocks::new();
    blocks.insert(
        "avb-1".to_string(),
        fields(&[
            ("entity_id", "00:0A:92:FF:FE:01:56:A3"),
            ("last_online", "-1"),
            ("online_since", &format!("{}", now as u64 - 15_120)),
        ]),
    );
    let (_headers, rows) = rows_for("avb", &blocks, false);
    let seen = rows[0].get("last_seen").expect("last_seen is derived");
    assert!(seen.starts_with("since "), "got {seen}");
    assert!(seen.ends_with("(4h 12m)"), "got {seen}");
    assert_eq!(rows[0].get("_row_state").map(String::as_str), Some("online"));

    // Presence with no readable arrival is still honest rather than blank.
    let mut bare = Blocks::new();
    bare.insert("avb-2".to_string(), fields(&[("last_online", "-1")]));
    let (_h, rows) = rows_for("avb", &bare, false);
    assert_eq!(rows[0].get("last_seen").map(String::as_str), Some("online now"));

    // A real stamp still renders as the date it always did.
    let mut stamped = Blocks::new();
    stamped.insert("visa-1".to_string(), fields(&[("last_online", "1785199667")]));
    let (_h, rows) = rows_for("visa", &stamped, false);
    let seen = rows[0].get("last_seen").expect("last_seen is derived");
    assert!(seen.starts_with("2026-"), "got {seen}");
}
