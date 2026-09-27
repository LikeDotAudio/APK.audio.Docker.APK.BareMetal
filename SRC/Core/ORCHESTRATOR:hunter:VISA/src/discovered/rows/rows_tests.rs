// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `rows`: column order, hidden columns, family routing and scan-in-progress.

use super::*;
use crate::discovered::fixtures::fields;

#[test]
fn preferred_columns_lead_and_hidden_ones_never_appear() {
    let mut blocks = Blocks::new();
    // Stamped from the current clock, not a literal: `rows_for` classifies
    // against wall-clock now, so a baked-in timestamp makes the row's state
    // depend on the date the test is run.
    let now = unix_now();
    blocks.insert(
        "34401A (Dev0)".to_string(),
        fields(&[
            ("serial", "MY123"),
            ("model", "34401A"),
            ("zzz_extra", "1"),
            ("_topic_prefix", "x"),
            ("connected", "1"),
            ("last_online", &format!("{now}")),
        ]),
    );
    let (headers, rows) = rows_for("DMM", &blocks, false);

    // Preferred order first, then whatever is left alphabetically.
    assert_eq!(headers[0], "model");
    assert_eq!(headers[1], "serial");
    assert_eq!(headers.last().unwrap(), "zzz_extra");
    // last_seen is derived from last_online and IS a column.
    assert!(headers.contains(&"last_seen".to_string()));
    // The hidden set never becomes a column…
    for hidden in HIDDEN_COLUMNS {
        assert!(!headers.contains(&hidden.to_string()), "{hidden} leaked into headers");
    }
    // …but is still carried in the row for the widget's own use.
    assert_eq!(rows[0]["_topic_prefix"], "x");
    assert_eq!(rows[0]["_row_state"], "online");
}

#[test]
fn a_scan_in_progress_makes_every_row_provisional() {
    let mut blocks = Blocks::new();
    blocks.insert("a".to_string(), fields(&[("last_online", "99999999999")]));
    let (_, rows) = rows_for("DMM", &blocks, true);
    assert_eq!(rows[0]["_row_state"], "unknown");
}

#[test]
fn the_manufacturer_sits_next_to_the_address_it_decodes() {
    // A PTP clock id IS a MAC (EUI-64), and `vendor` is the OUI decoded. A
    // manufacturer name that sorts into the alphabetical tail lands three
    // screens right of the address it explains, which is how it went
    // unnoticed for as long as it did.
    let mut blocks = Blocks::new();
    blocks.insert(
        "a".to_string(),
        fields(&[
            ("clock_id", "00:07:F5:FF:FE:00:54:72"),
            ("vendor", "Bosch Security Systems"),
            ("port", "1"),
            ("role", "grandmaster"),
        ]),
    );
    let (headers, _) = rows_for("ptp", &blocks, false);
    assert_eq!(headers[0], "clock_id");
    assert_eq!(headers[1], "vendor");
}

#[test]
fn every_family_with_its_own_columns_is_routed_to_them() {
    // These five were defined but unreachable: family_of sent them to the
    // VISA list, which names none of their fields, so every column fell
    // through to the alphabetical tail.
    for (category, first) in [
        ("printers", "printer"),
        ("appletv", "device"),
        ("nmos", "service"),
        ("dante", "device"),
        ("dante_channels", "channel"),
    ] {
        assert_eq!(family_of(category), category, "{category} was not routed to itself");
        assert_eq!(
            super::families::columns_for(category).first().map(String::as_str),
            Some(first),
            "{category} has no column order of its own"
        );
    }
    // Anything unrecognised is a bench instrument, and gets the VISA order.
    assert_eq!(family_of("DMM"), "visa");
    assert_eq!(family_of("cast_Speaker"), "chromecast");
}
