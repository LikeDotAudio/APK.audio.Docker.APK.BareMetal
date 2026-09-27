// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `roster.rs` — two boxes never share a Dev name; one box never gets two.

use super::*;

/// Two boxes of one model, found by two sweeps, must not land on one topic.
///
/// `Protocol-visa`'s `resource_manager.rs` counts `Dev<n>` per `(category,
/// model)` over ONE sweep's enumeration order, so the meter behind the GPIB
/// gateway and the meter on the local card BOTH arrive as `Dev0`. Appending
/// that verbatim is how 8 of the 28 Write topics under `7_Device_Consoles`
/// came to be claimed by two or three consoles — every button on the losing
/// panel driving the winning instrument. PLAN-519.01.
///
/// `Dev<id>` is now read off the instrument (`apkaudio_bench::dev_id`), so there
/// is no index to hand out or to collide over — but the guarantee is the same.
/// Three things are asserted, and the third is the one that makes the first two
/// safe: the newcomer is named for ITS OWN address, the listed row is named for
/// its own (the old counter migrated), and a serial shared by two addresses is
/// ONE identity, so the 33210A answering at three addresses still holds a single
/// `Dev<serial>` between them.
#[test]
fn a_second_box_of_the_same_model_never_shares_a_write_topic() {
    let temporary = std::env::temp_dir()
        .join(format!("apkaudio-roster-collide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // A NODE, not a bare directory — `roster_path` resolves through
    // `broker::node_directory`, which takes a candidate only when it holds a
    // module crate. Same fixture as `the_roster_keeps_a_bench_that_a_scan_missed`.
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
                // One generator, three addresses, one serial — see the header.
                {"resource": "TCPIP::1.1.1.1::160::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
                {"resource": "TCPIP::1.1.1.1::171::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
            ]
        })).unwrap(),
    ).unwrap();

    // A DIFFERENT meter, on the local GPIB card, whose own sweep called it Dev0.
    let newcomer = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "GPIB0::22::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];
    let merged = merge_roster(&temporary, &newcomer);

    let listed = merged.iter().find(|d| d.resource.ends_with("gpib7,4::INSTR")).unwrap();
    assert!(listed.write_topic.ends_with("/DMM/34401A/Dev74/Write"),
            "a listed row must be named for its own address: {}", listed.write_topic);
    let fresh = merged.iter().find(|d| d.resource == "GPIB0::22::INSTR").unwrap();
    assert!(fresh.write_topic.ends_with("/DMM/34401A/Dev022/Write"),
            "the newcomer is not named for its own address: {}", fresh.write_topic);
    assert_ne!(listed.write_topic, fresh.write_topic,
               "two boxes of one model share one Write topic");

    // Not just in memory — the record has to carry it, and the listed row's old
    // counter (`"dev": 0`) is migrated to the name, not left to disagree.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    let row = rows.iter().find(|r| r["resource"] == json!("GPIB0::22::INSTR")).unwrap();
    assert_eq!(row["dev"], json!("Dev022"), "the newcomer's name was not written down");
    let old = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,4::INSTR")).unwrap();
    assert_eq!(old["dev"], json!("Dev74"), "the old counter was not migrated");

    // The two addresses on one serial are one identity and hold one name —
    // naming by address must not split a box that is deliberately shared.
    // And since identity is the serial, they are ONE device, not two consoles.
    let generators: Vec<&Device> = merged.iter().filter(|d| d.dtype == "Generator").collect();
    assert_eq!(generators.len(), 1, "one serial, one instrument");
    for g in &generators {
        assert!(g.write_topic.ends_with("/Generator/33210A/DevMY48000299/Write"),
                "one instrument at two addresses was split: {}", g.write_topic);
    }

    let _ = std::fs::remove_dir_all(&temporary);
}

/// One resource named twice in ONE sweep is one row, and two are still two.
///
/// `merge_roster`'s append loop de-duplicates against `listed`, and `listed`
/// has to GROW as that loop runs — it used to be filled only from the rows
/// already on disk, so a resource the record had never seen that appeared twice
/// in a single sweep was appended twice, each append taking a free index, which
/// is two `Dev<n>` and two consoles for one box. 14 of the 52 rows in
/// `bench.json` were one interface address written over and over. PLAN-650.01.
///
/// The line that fixes it reads naturally as a de-duplication against the FILE,
/// which is what it used to be, so a refactor puts the old spelling back
/// without anything going red. This is that red. PLAN-878.01.
///
/// ASSERTED ON THE WRITTEN ROSTER, not only on the returned vector: the file is
/// what the next scan reads, and a merge that answered cleanly in memory while
/// writing the repeat down would leave the collision for tomorrow. The negative
/// is asserted beside it — two genuinely different addresses in one sweep are
/// still two rows — so the guard cannot be satisfied by dropping the append.
#[test]
fn one_resource_twice_in_one_sweep_is_one_row_and_two_addresses_are_two() {
    let temporary = std::env::temp_dir()
        .join(format!("apkaudio-roster-repeat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // The node fixture — `roster_path` resolves through `broker::node_directory`,
    // which takes a candidate only when it holds a module crate.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    // No roster on disk at all: every row below is one the record has never
    // seen, which is the only case the append loop's own de-duplication can be
    // measured in. A row already on file is caught by the earlier pass.
    let sweep = |resource: &str| Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: resource.to_string(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    };
    // The repeat is not adjacent to itself on purpose: a guard that only
    // compared each row with the one before it would pass on a sorted sweep and
    // fail on the enumeration order a real scan produces.
    let found = vec![
        sweep("TCPIP::44.44.44.222::gpib7"),
        sweep("GPIB0::22::INSTR"),
        sweep("TCPIP::44.44.44.222::gpib7"),
    ];
    let merged = merge_roster(&temporary, &found);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    let repeats: Vec<&Value> = rows
        .iter()
        .filter(|r| r["resource"] == json!("TCPIP::44.44.44.222::gpib7"))
        .collect();
    assert_eq!(repeats.len(), 1,
               "one resource was written down {} times: {rows:#?}", repeats.len());

    // The negative. Two addresses that are genuinely two boxes stay two rows,
    // and they hold two different names — one row each is not enough if both
    // rows claim one `Dev<id>`.
    assert_eq!(rows.len(), 2, "the two distinct addresses did not both survive: {rows:#?}");
    let names: BTreeSet<&str> = rows
        .iter()
        .filter_map(|r| r["dev"].as_str())
        .collect();
    assert_eq!(names.len(), 2, "two boxes share one Dev name: {rows:#?}");

    // And the same shape in the returned vector, which is what `build` stamps
    // consoles from — one folder per row.
    let addresses: BTreeSet<&str> = merged.iter().map(|d| d.resource.as_str()).collect();
    assert_eq!(merged.len(), addresses.len(), "the merge returned a resource twice");

    let _ = std::fs::remove_dir_all(&temporary);
}

/// A second address for a box the bench already knows is not a second box.
///
/// PLAN-519.01 made the sweep's `Dev<n>` a suggestion, so a colliding newcomer
/// takes a free index. That is right for two boxes and WRONG for one box at two
/// addresses — the 33210A answers at `.160`, `.162` and `.171` and is one
/// instrument, so a fourth address for it must be the same device (today one
/// `Dev<serial>`) the other three already are rather than become a fifth generator. Until PLAN-787.01 `Device`
/// carried no serial, so the roster could not tell those two cases apart and the
/// operator joined them by typing `MY48000299` into two rows by hand.
///
/// The placeholder half is asserted here too, and it is the half that makes the
/// join safe: this bench has eight 34401As all answering serial `0`, and a join
/// that trusted the field would make them one meter with seven dead panels.
#[test]
fn one_box_at_a_second_address_is_one_device_and_a_placeholder_serial_joins_nothing() {
    let temporary = std::env::temp_dir()
        .join(format!("apkaudio-roster-serial-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // A NODE, not a bare directory — `roster_path` resolves through
    // `broker::node_directory`, which takes a candidate only when it holds a
    // module crate. Same fixture as the two roster tests above.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::160::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
                {"resource": "TCPIP::1.1.1.1::171::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
                // A meter with no serial of its own, holding Dev0.
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR", "type": "DMM",
                 "model": "34401A", "dev": 0},
            ]
        })).unwrap(),
    ).unwrap();

    let found = vec![
        // The SAME generator, on a third address this record has never seen,
        // and its own sweep counted it out as Dev0 — which is also the index
        // its own serial already holds.
        Device {
            dtype: "Generator".into(), model: "33210A".into(),
            resource: "TCPIP::1.1.1.1::162::INSTR".into(),
            serial: "MY48000299".into(),
            write_topic:
                "APK.audio/System/Protocols/visa/Device/Generator/33210A/Dev0/Write".into(),
        },
        // A DIFFERENT meter, whose *IDN? answered `0` in the serial field.
        // `0` is the query failing politely, and joining on it would put this
        // box onto gpib7,4's console.
        Device {
            dtype: "DMM".into(), model: "34401A".into(),
            resource: "GPIB0::22::INSTR".into(),
            serial: "0".into(),
            write_topic:
                "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
        },
    ];
    let merged = merge_roster(&temporary, &found);

    // One generator, ONE device, at the address it answered at — with no hand
    // edit. Identity is the serial, so the three addresses are one console.
    let generators: Vec<&Device> = merged.iter().filter(|d| d.dtype == "Generator").collect();
    assert_eq!(generators.len(), 1, "one serial is one instrument");
    assert_eq!(generators[0].resource, "TCPIP::1.1.1.1::162::INSTR",
               "the device is where it answered, not where it used to be");
    for g in &generators {
        assert!(g.write_topic.ends_with("/Generator/33210A/DevMY48000299/Write"),
                "one instrument at three addresses was split: {}", g.write_topic);
    }

    // And the placeholder did NOT join: two meters, two names.
    let meters: Vec<&Device> = merged.iter().filter(|d| d.dtype == "DMM").collect();
    assert_eq!(meters.len(), 2);
    let fresh = meters.iter().find(|d| d.resource == "GPIB0::22::INSTR").unwrap();
    assert!(fresh.write_topic.ends_with("/DMM/34401A/Dev022/Write"),
            "serial '0' was believed and two meters became one: {}", fresh.write_topic);
    assert_ne!(meters[0].write_topic, meters[1].write_topic,
               "two meters share one Write topic");

    // The record has to carry the join, or the next scan allocates over it.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    let third = rows.iter()
        .find(|r| r["resource"] == json!("TCPIP::1.1.1.1::162::INSTR")).unwrap();
    assert_eq!(third["dev"], json!("DevMY48000299"),
               "the joined address was not written down under its serial's name");
    assert_eq!(third["serial"], json!("MY48000299"), "the serial did not reach the record");
    // A placeholder is never written down as if it were an identity.
    let meter = rows.iter().find(|r| r["resource"] == json!("GPIB0::22::INSTR")).unwrap();
    assert!(meter.get("serial").is_none(), "'0' was recorded as a serial: {meter}");

    let _ = std::fs::remove_dir_all(&temporary);
}
