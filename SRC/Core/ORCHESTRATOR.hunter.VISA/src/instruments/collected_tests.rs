// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `collected.rs` — the mirror → device adapter.

use super::*;
use crate::instruments::fixtures::repository_root;

#[test]
fn a_cast_tab_reaches_the_console_authored_for_its_family() {
    // The four `cast_*` categories are one protocol family, so one authored
    // console serves them all — otherwise every Cast tab would need its own
    // copy of the same panel.
    let mut collected = Collected::new();
    collected
        .entry("cast_Video_Cast".to_string())
        .or_default()
        .entry("Living Room".to_string())
        .or_default()
        .extend([
            ("friendly_name".to_string(), "Living Room".to_string()),
            ("model".to_string(), "Chromecast".to_string()),
            ("addresses".to_string(), "44.44.44.50, fe80::1%eth0".to_string()),
            (
                "_topic_prefix".to_string(),
                "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room".to_string(),
            ),
        ]);
    // A family nobody has authored a console for is skipped, not guessed at.
    collected
        .entry("ember".to_string())
        .or_default()
        .entry("Node 1".to_string())
        .or_default()
        .insert("_topic_prefix".to_string(), "APK.audio/System/Protocols/ember/Device/N1".into());

    let found = devices_from_collected(&repository_root(), &collected);
    assert_eq!(found.len(), 1, "only the authored family produces a device");
    let cast = &found[0];
    assert_eq!(cast.dtype, "chromecast", "the family names the template");
    assert_eq!(cast.model, "Chromecast");
    // `addresses` is a list; a folder named for all of it helps nobody.
    assert_eq!(cast.resource, "44.44.44.50");
    assert!(cast.write_topic.ends_with("/Living_Room/Write"));
}

/// ROAD-3542: why the two 6060B loads never reached the bench roster. The
/// document below is the one the VISA plugin last published for gpib7,22, as the
/// capture store kept it (2026-11-05 03:25:52 UTC); its 66101A neighbour on the
/// same gateway published the same shape at the same second. Fed as recorded,
/// and fresh, the 6060B is admitted exactly like the supply — the Load template,
/// the plugin's prefix, serial "0" read as none. Fed with its recorded
/// `verified_at` it is dropped, and that is the whole story: after 05:22 UTC the
/// 6060Bs were never verified again (their Discovery presence has no
/// `/verified`, every KOMAND ask bounced "no connected resource"), and this node
/// started at 15:01. Unreachable is dead; the gate is right.
#[test]
fn a_6060b_as_recorded_is_admitted_when_fresh_and_dropped_when_stale() {
    let recorded = |verified_at: u64| -> Collected {
        let mut collected = Collected::new();
        let row = collected.entry("Load".to_string()).or_default().entry("Dev722".to_string()).or_default();
        for (k, v) in [
            ("connected", "1"), ("device_type", "Load"), ("firmware", "A.04.00"), ("last_online", "-1"),
            ("manufacturer", "HEWLETT-PACKARD"), ("model", "6060B"), ("notes", "DC Electronic Load (300W, 60V, 60A)"),
            ("online_since", "1793849152"), ("raw_idn", "HEWLETT-PACKARD,6060B,0,A.04.00"), ("reachable", "1"),
            ("resource", "TCPIP::44.44.44.222::gpib7,22::INSTR"), ("serial", "0"), ("status", "identified"),
            ("presence_topic", "APK.audio/Discovery/visa/visa:TCPIP::44.44.44.222::gpib7-22::INSTR"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/Load/6060B/Dev722"),
        ] {
            row.insert(k.to_string(), v.to_string());
        }
        row.insert("verified_at".to_string(), verified_at.to_string());
        collected
    };
    let now = apkaudio_bench::device_doc::now_secs() as u64;

    let fresh = devices_from_collected(&repository_root(), &recorded(now));
    assert_eq!(fresh.len(), 1, "a verified 6060B is a device: {fresh:?}");
    assert_eq!(fresh[0].dtype, "Load", "the Load template is authored");
    assert_eq!(fresh[0].model, "6060B");
    assert_eq!(fresh[0].resource, "TCPIP::44.44.44.222::gpib7,22::INSTR");
    assert_eq!(fresh[0].serial, "", "serial 0 is no serial");
    assert_eq!(fresh[0].write_topic, "APK.audio/System/Protocols/visa/Device/Load/6060B/Dev722/Write");

    let stale = devices_from_collected(&repository_root(), &recorded(1_793_849_152));
    assert!(stale.is_empty(), "the recorded verification is long past the trust window: {stale:?}");
}
