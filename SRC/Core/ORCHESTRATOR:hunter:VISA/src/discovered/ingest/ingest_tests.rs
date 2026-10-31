// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `ingest`: leaf-message shapes per protocol and the Clear guard.

use super::*;

#[test]
fn visa_topic_becomes_a_row_with_its_write_prefix() {
    let mut state = State::default();
    for (topic, payload) in [
        ("APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/model", "34401A"),
        ("APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/serial", "MY123"),
        // Write/Read are command topics, not fields.
        ("APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write", "MEAS?"),
    ] {
        ingest(&mut state, topic, payload, true);
    }
    let row = &state.collected["DMM"]["34401A (Dev0)"];
    assert_eq!(row["model"], "34401A");
    assert_eq!(row["serial"], "MY123");
    assert!(!row.contains_key("Write"));
    assert_eq!(
        row["_topic_prefix"],
        "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0"
    );
}

/// A PlayStation reaches the Discovered table and can therefore have a console.
///
/// THE REGRESSION THIS EXISTS FOR: `ingest`'s protocol match ends in `_ => {}`,
/// so a family it does not name is dropped in total silence — no row, no
/// `_topic_prefix`, and so nothing for `devices_from_collected` to build a
/// console out of. `playstation` was missing from the passthrough arm while its
/// agent published all 29 fields correctly and its panel was authored and
/// declared. Measured on the bench: 184 discovered rows across 25 families and
/// not one of them the PS5 that was sitting there answering every poll.
///
/// The topic shape below is verbatim from the live broker.
#[test]
fn a_playstation_becomes_a_row_with_its_topic_prefix() {
    let mut state = State::default();
    for (topic, payload) in [
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/device", "PS5-760"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/model", "PlayStation 5"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/address", "44.44.44.157"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/power", "on"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/remote_play", "ready (RP 1.0)"),
    ] {
        ingest(&mut state, topic, payload, true);
    }

    let row = &state.collected["playstation"]["B41F4D477C99"];
    assert_eq!(row["device"], "PS5-760");
    assert_eq!(row["model"], "PlayStation 5");
    assert_eq!(row["power"], "on");
    // The field that decides whether it can have a console at all.
    assert_eq!(
        row["_topic_prefix"],
        "APK.audio/System/Protocols/playstation/Device/B41F4D477C99"
    );
}

#[test]
fn ptp_segment_splits_from_the_right() {
    let mut state = State::default();
    // The clock id contains both colons and dashes, which is why this splits
    // from the right rather than the left.
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Device/00:1d:c1:ff-fe-02-3/role", "master", true);
    assert!(state.collected["ptp"].contains_key("00:1d:c1:ff-fe-02 port 3 (domain 3)") == false);
    // Only a trailing `d<domain>` segment is treated as structured.
    assert!(state.collected["ptp"].contains_key("00:1d:c1:ff-fe-02-3"));

    ingest(&mut state, "APK.audio/System/Protocols/ptp/Device/00:1d:c1:ff-fe-02-1-d0/role", "slave", true);
    assert!(state.collected["ptp"].contains_key("00:1d:c1:ff-fe-02 port 1 (domain 0)"));
}

#[test]
fn only_a_live_truthy_clear_empties_the_mirror() {
    let seeded = || {
        let mut state = State::default();
        ingest(
            &mut state,
            "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/model",
            "34401A",
            true,
        );
        assert!(!state.collected.is_empty());
        state
    };

    // A live press wipes it.
    let mut state = seeded();
    ingest(&mut state, &CLEAR_TOPIC, "1", false);
    assert!(state.collected.is_empty());

    // A RETAINED replay must not. The browser leaves one on this topic, so
    // every reconnect would otherwise empty the mirror — and an empty mirror
    // prunes every tab off disk.
    let mut state = seeded();
    ingest(&mut state, &CLEAR_TOPIC, "1", true);
    assert!(!state.collected.is_empty(), "retained Clear wiped the mirror");

    // Nor may a falsey payload. `{"value":0}` is the button at rest — and is
    // exactly what sits retained on this bench's broker.
    let mut state = seeded();
    ingest(&mut state, &CLEAR_TOPIC, r#"{"value":0}"#, false);
    assert!(!state.collected.is_empty(), "falsey Clear wiped the mirror");
}

/// The command channels under the node are not the device.
#[test]
fn write_and_read_under_a_visa_node_are_not_rows() {
    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write", "*IDN?", false);
    ingest(&mut state, "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Read", "x", true);
    assert!(state.collected.is_empty());
}
