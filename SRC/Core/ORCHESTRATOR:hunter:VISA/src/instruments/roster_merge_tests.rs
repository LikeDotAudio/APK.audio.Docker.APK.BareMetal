// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `roster.rs` — a scan that misses a device is a fact about the scan.

use super::*;

#[test]
fn the_roster_keeps_a_bench_that_a_scan_missed() {
    let temporary = std::env::temp_dir().join(format!("oa-roster-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // A NODE, not a bare directory: `roster_path` resolves through
    // `broker::node_directory`, which accepts a candidate only when it actually holds
    // a module crate. The fixture used to build `APK:BareMetal/backend/Core`,
    // the level that dissolved on 2026-09-04 -- so it agreed with a resolver
    // that was answering with a path nothing was under.
    // That sentence quotes the dead level DELIBERATELY -- it is the whole point
    // of the sentence -- and stays counted by `check_baremetal_stale_paths.py`,
    // declared here rather than exempted in the pattern. The fixture BELOW
    // builds the live shape; do not repoint the two at each other. PLAN-861.02.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                // Two meters the bench owns. Only one answers today.
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR",  "type": "DMM", "model": "34401A", "dev": 0},
                {"resource": "TCPIP::1.1.1.1::gpib7,11::INSTR", "type": "DMM", "model": "34401A", "dev": 1},
            ]
        })).unwrap(),
    ).unwrap();

    let live = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "TCPIP::1.1.1.1::gpib7,11::INSTR".into(),
        // A scan that found only this one would have called it Dev0.
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];

    let merged = merge_roster(&temporary, &live);

    // The meter that stayed silent is still on the bench.
    assert_eq!(merged.len(), 2, "a scan missing a device must not drop it");
    let quiet = merged.iter().find(|d| d.resource.ends_with("gpib7,4::INSTR")).unwrap();
    assert!(quiet.write_topic.ends_with("/Dev74/Write"), "{}", quiet.write_topic);

    // And the one that answered is named for its address, NOT for the order
    // this scan heard it in — otherwise every panel bound to Dev711 would
    // quietly start reading Dev74's meter.
    let loud = merged.iter().find(|d| d.resource.ends_with("gpib7,11::INSTR")).unwrap();
    assert!(loud.write_topic.ends_with("/Dev711/Write"),
            "address-derived name lost: {}", loud.write_topic);

    // A device nobody listed is adopted, and written down.
    let newcomer = vec![Device {
        serial: String::new(),
        dtype: "Load".into(), model: "6060B".into(),
        resource: "TCPIP::1.1.1.1::gpib7,22::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Load/6060B/Dev0/Write".into(),
    }];
    let merged = merge_roster(&temporary, &newcomer);
    assert_eq!(merged.len(), 3);
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "a newly found instrument is recorded");
    assert!(rows.iter().any(|r| r["model"] == json!("6060B")));

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn a_roster_row_with_no_address_is_refused_rather_than_carried() {
    // THE ROW THAT GREW A CONSOLE. `bench.json` carried
    // `{"resource": "", "type": "Spectrum", "model": "unknown", "host": ""}`
    // and every check was blind to it: the resource gate matches VISA-shaped
    // strings and an empty string is not one, and the inventory rule is "a row
    // WITH an address declares a network". It built a tab for a spectrum
    // analyser, model unknown, at no address, whose Write topic nothing could
    // be listening on -- there is no instrument for an agent to bind.
    // PLAN-879.01.
    let temporary = std::env::temp_dir()
        .join(format!("oa-roster-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR", "type": "DMM",
                 "model": "34401A", "dev": 0},
                // No address, no host. Not the same thing as `addressable:
                // false`, which says the address is known and unreachable.
                {"resource": "", "type": "Spectrum", "model": "unknown",
                 "dev": 0, "host": ""},
            ]
        })).unwrap(),
    ).unwrap();

    let merged = merge_roster(&temporary, &[]);

    assert_eq!(merged.len(), 1, "the addressless row must not become a device");
    assert!(merged.iter().all(|d| !d.resource.is_empty()));
    assert!(merged.iter().all(|d| d.model != "unknown"),
            "a console was about to be built for an instrument at no address");

    // AND THE MEASURING ROW BESIDE IT IS UNTOUCHED. A gate that drops the bad
    // row by dropping the pass is not a gate, it is an outage.
    let kept = &merged[0];
    assert_eq!(kept.model, "34401A");
    assert!(kept.write_topic.ends_with("/Dev74/Write"), "{}", kept.write_topic);

    let _ = std::fs::remove_dir_all(&temporary);
}
