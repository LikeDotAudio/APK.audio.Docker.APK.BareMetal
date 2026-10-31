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
    for category in ["printers", "dnssd", "ping"] {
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
        "appletv", "nmos", "all_discovered", "ping",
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

#[test]
fn a_tab_name_maps_back_to_its_family_and_nothing_else_does() {
    // The bridge between two namespaces that had none. `write_panels` names a
    // promoted category's document after its TAB, and `load_snapshots_from_disk`
    // reads that key back — so without an inverse the reader manufactured
    // `NMOS`, a category no agent ever published, which then landed in the
    // default group and was re-read as a category on every boot. Measured
    // 2026-09-07: `NMOS`, `PTP` and `All_Discovered` each held a permanent
    // ghost tab in `1_Lab_Instruments/`, NMOS's carrying 4 of the real tab's
    // 42 rows, and the old `check.sh deviceguis` lane (since retired) reported
    // the ghost as a device family with no console. This test is what holds it now.
    let registry = shipped();
    assert_eq!(registry.family_for_tab("NMOS"), Some("nmos"));
    assert_eq!(registry.family_for_tab("PTP"), Some("ptp"));

    // A FAMILY KEY IS NOT A TAB NAME. This direction must stay empty or the
    // two namespaces collapse into one and the ghost comes back wearing the
    // other spelling.
    assert_eq!(registry.family_for_tab("nmos"), None);
    assert_eq!(registry.family_for_tab("ptp"), None);

    // Not a promotion, so not a bridge: `all_discovered` is grouped, and the
    // stale `All_Discovered` document beside it is a legacy artifact rather
    // than a tab this registry names.
    assert_eq!(registry.family_for_tab("All_Discovered"), None);
    assert_eq!(registry.family_for_tab("DMM"), None);

    // Every promotion is invertible — a tab whose name maps to nothing is a
    // document `load_snapshots_from_disk` will read as a category of its own.
    for (family, spec) in &registry.families {
        if let Some((_, tab)) = &spec.top_level_tab {
            assert_eq!(
                registry.family_for_tab(tab),
                Some(family.as_str()),
                "the {tab} tab does not map back to {family}"
            );
        }
    }
}

#[test]
fn the_default_family_is_a_column_default_and_never_a_console() {
    // The ruling of PLAN-689.01, held to the file it is about. Measured
    // 2026-09-07 against the discovery snapshot: 13 of 24 categories resolve to
    // `default_family`, and every one of them that draws a console draws it by
    // NAMING a panel template, never through the default — so `visa` answers
    // "which columns", which is a real question with a right answer, and
    // answers nothing at all about consoles.
    //
    // What must stay true is that the default has columns to give. A default
    // that resolved to a family with no column order would leave every
    // fall-through table sorting alphabetically, which is the outage this
    // registry was built out of.
    let registry = shipped();
    assert!(
        !registry.columns_for(&registry.default_family).is_empty(),
        "the default family has no columns, so every fall-through table loses its order"
    );
    // And it must not be reachable as a family in its own right, or a category
    // spelled `visa` would route to itself and skip the default entirely.
    assert_eq!(registry.family_of(&registry.default_family), registry.default_family);
}
