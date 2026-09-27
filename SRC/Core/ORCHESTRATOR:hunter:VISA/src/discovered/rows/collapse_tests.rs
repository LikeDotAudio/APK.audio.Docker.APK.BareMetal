// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `rows::collapse`: one box, one row.

use super::*;
use crate::discovered::fixtures::fields;
use crate::discovered::rows::{rows_for, status::unix_now};
use crate::discovered::Blocks;

/// A live row must beat a ghost, and `-1` sorts BELOW every real timestamp.
///
/// The ghost is by definition the spelling that stopped being updated, so it is
/// the one still carrying a big number. Comparing the raw field would hand the
/// seat to exactly the row this function exists to drop.
#[test]
fn a_present_tense_row_outranks_a_stale_stamp_of_the_same_device() {
    let identity = |last_online: &str, since: &str, note: &str| {
        fields(&[
            ("addresses", "44.44.44.150"),
            ("model_id", "AppleTV6,2"),
            ("last_online", last_online),
            ("online_since", since),
            ("notes", note),
        ])
    };
    // Ghost first in block order, so keeping it would be the silent default.
    let rows = vec![
        identity("9999999999", "", "ghost"),
        identity("-1", "1788436572", "live"),
    ];
    let kept = collapse_by_identity(rows);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].get("notes").map(String::as_str), Some("live"));

    // Two live rows for one box fall back to which spell started later.
    let both_live = vec![
        identity("-1", "1000", "older spell"),
        identity("-1", "2000", "newer spell"),
    ];
    let kept = collapse_by_identity(both_live);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].get("notes").map(String::as_str), Some("newer spell"));
}

/// One Apple TV that the broker still holds under two names is one row.
///
/// The measured case, not an invented one: this bench's `appletv` snapshot
/// carries `…/Device/Living_Room` (last online 2026-08-27) beside
/// `…/Device/Living-Room_local` (2026-08-29), same `44.44.44.150`, same
/// `AppleTV5,3`. The retained key the agent no longer writes is the one
/// that has to go, and the row that survives has to be the live one, or
/// `GO` opens a console whose topics nothing publishes to any more.
#[test]
fn one_apple_tv_under_two_retained_names_is_one_row() {
    let now = unix_now();
    let mut blocks = Blocks::new();
    blocks.insert(
        "Living Room".to_string(),
        fields(&[
            ("device", "Living Room"),
            ("addresses", "44.44.44.150"),
            ("model_id", "AppleTV5,3"),
            ("_topic_prefix", "APK.audio/System/Protocols/appletv/Device/Living_Room"),
            ("last_online", &format!("{}", now - 172_800.0)),
        ]),
    );
    blocks.insert(
        "Living-Room local".to_string(),
        fields(&[
            ("device", "Living Room"),
            ("addresses", "44.44.44.150"),
            ("model_id", "AppleTV5,3"),
            ("_topic_prefix", "APK.audio/System/Protocols/appletv/Device/Living-Room_local"),
            ("last_online", &format!("{now}")),
        ]),
    );
    // A second, real box on the same model must NOT be swallowed with it.
    blocks.insert(
        "Bedroom".to_string(),
        fields(&[
            ("device", "Bedroom"),
            ("addresses", "44.44.44.151"),
            ("model_id", "AppleTV5,3"),
            ("last_online", &format!("{now}")),
        ]),
    );

    let (_headers, rows) = rows_for("appletv", &blocks, false);
    assert_eq!(rows.len(), 2, "one Apple TV per box, not one per retained name");

    let living = rows.iter().find(|r| r["device"] == "Living Room").unwrap();
    assert_eq!(
        living["_topic_prefix"],
        "APK.audio/System/Protocols/appletv/Device/Living-Room_local",
        "the row that survives is the one still being written to"
    );
    assert_eq!(living["_row_state"], "online");
    assert!(rows.iter().any(|r| r["device"] == "Bedroom"));

    // A row with no identity to compare on is never merged on a guess.
    let mut nameless = Blocks::new();
    nameless.insert("a".to_string(), fields(&[("device", "one")]));
    nameless.insert("b".to_string(), fields(&[("device", "two")]));
    let (_h, kept) = rows_for("appletv", &nameless, false);
    assert_eq!(kept.len(), 2);

    // And no other category is touched by the rule.
    let (_h, dmms) = rows_for("DMM", &blocks, false);
    assert_eq!(dmms.len(), 3);
}
