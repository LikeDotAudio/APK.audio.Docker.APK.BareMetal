// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The data-file law, asserted: adding a device family is an entry in
//! `families.json` and nothing else.
//!
//! These run against a `Registry` parsed from text rather than the installed
//! global, which is the point — a test that had to install a registry could not
//! then install a second one, and the law is precisely that a *different* file
//! gives different behaviour with no Rust changed.

use super::*;

fn parse(body: &str) -> Registry {
    serde_json::from_str(body).expect("test fixture must parse")
}

fn shipped() -> Registry {
    built_in()
}

#[test]
fn a_new_family_needs_no_rust() {
    // Nothing below names `soundgrid`. It is reachable because it has columns.
    let registry = parse(
        r#"{
          "default_family": "visa",
          "default_group": "1_Lab_Instruments",
          "prefixes": [],
          "families": {
            "visa": { "columns": ["port", "model"] },
            "soundgrid": {
              "columns": ["node", "sample_rate", "last_seen"],
              "group": "4_Audio_Over_IP",
              "always_present": true
            }
          }
        }"#,
    );
    assert_eq!(registry.family_of("soundgrid"), "soundgrid");
    assert_eq!(registry.columns_for("soundgrid").first().map(String::as_str), Some("node"));
    assert_eq!(registry.group_for("soundgrid"), "4_Audio_Over_IP");
    assert!(registry.always_present_protocols().contains("soundgrid"));
}

#[test]
fn a_family_with_columns_can_never_be_unreachable() {
    // The bug this registry was built out of: a column order defined and a
    // routing list that did not mention it, so the table fell back to VISA.
    // Routing is derived now, so the two cannot disagree — for every family in
    // the shipped file, having columns and being routed to itself are the same
    // fact.
    let registry = shipped();
    for (name, family) in &registry.families {
        let reached_another_way =
            *name == registry.default_family || registry.prefixes.iter().any(|p| p.family == *name);
        if family.columns.is_empty() || reached_another_way {
            continue;
        }
        assert_eq!(
            registry.family_of(name),
            name,
            "{name} declares columns and is not routed to them"
        );
    }
}

#[test]
fn the_shipped_file_says_what_the_hand_written_tables_said() {
    // The transcription check. These are the four tables as they stood in
    // discovered.rs before they became data, asserted against the file that
    // replaced them — so the port is provable rather than reviewed.
    let registry = shipped();

    for category in [
        "midi", "dnssd", "ravenna", "sap", "avb", "ptp", "appletv", "nmos", "printers", "dante",
        "dante_channels",
    ] {
        assert_eq!(registry.family_of(category), category, "{category} lost its own columns");
    }
    assert_eq!(registry.family_of("DMM"), "visa");
    assert_eq!(registry.family_of("all_discovered"), "visa");
    assert_eq!(registry.family_of("cast_Speaker"), "chromecast");

    assert_eq!(registry.group_for("all_discovered"), "0_All_Discovered");
    for category in ["ravenna", "sap", "midi", "dante", "dante_channels", "avb"] {
        assert_eq!(registry.group_for(category), "4_Audio_Over_IP", "{category} left Audio_Over_IP");
    }
    assert_eq!(registry.group_for("appletv"), "10_Google and Apple");
    assert_eq!(registry.group_for("cast_Speaker"), "10_Google and Apple");
    for category in ["printers", "dnssd"] {
        assert_eq!(registry.group_for(category), "12_Other", "{category} left Other");
    }
    assert_eq!(registry.group_for("SomeNewInstrumentType"), "1_Lab_Instruments");

    assert_eq!(registry.top_level_tab("ptp"), Some(("5_PTP", "PTP")));
    // Promoted out of Audio_Over_IP on 2026-09-05: this tab is the bench's
    // device catalogue, not one more protocol beside Dante. `0_NMOS` puts it
    // next to `0_All_Discovered`, the other whole-bench view.
    assert_eq!(registry.top_level_tab("nmos"), Some(("0_NMOS", "NMOS")));
    assert_eq!(registry.top_level_tab("DMM"), None);
    assert_eq!(registry.top_level_tab("ravenna"), None);

    let always = registry.always_present_protocols();
    let expected = [
        "midi", "dnssd", "ravenna", "sap", "dante", "dante_channels", "avb", "ptp", "printers",
        "appletv", "nmos", "all_discovered",
    ];
    assert_eq!(always.len(), expected.len(), "the always-present set changed size: {always:?}");
    for category in expected {
        assert!(always.contains(category), "{category} is no longer always present");
    }
    // Open-ended by design: a cast category comes from the device's own TXT
    // record, so it cannot be listed ahead of time.
    assert!(!always.iter().any(|c| c.starts_with("cast_")));
}

#[test]
fn a_malformed_override_is_not_fatal() {
    // The posture the instrument manifest already takes: a broken data file
    // leaves the shipped defaults standing rather than an empty GUI.
    assert!(serde_json::from_str::<Registry>("{ not json").is_err());
    assert_eq!(shipped().family_of("printers"), "printers");
}
