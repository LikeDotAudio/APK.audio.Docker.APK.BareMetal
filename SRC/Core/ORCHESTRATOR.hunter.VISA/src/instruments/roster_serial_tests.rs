// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `roster.rs` — a row following its serial across addresses.

use super::*;
use crate::instruments::identity::device_folder_slug;
use crate::instruments::fixtures::generator;

/// A roster fixture node with `rows`, returning its root.
fn roster_fixture(tag: &str, rows: Value) -> PathBuf {
    let temporary = std::env::temp_dir().join(format!("apkaudio-roster-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({"schemaVersion": 1, "devices": rows})).unwrap(),
    ).unwrap();
    temporary
}

/// DHCP moved the 33210A from .155 to .152 and gave .155 to a Chromecast. The
/// roster follows the SERIAL: the row is rewritten to .152, keeps its name (a
/// LAN instrument is `Dev<serial>`, so the move does not rename it), and the
/// old address is not presented as current anywhere.
#[test]
fn a_roster_row_follows_its_serial_to_a_new_address() {
    let root = roster_fixture("relocate", json!([
        {"resource": "TCPIP::44.44.44.155::INSTR", "type": "Generator", "model": "33210A",
         "dev": 0, "host": "44.44.44.155", "serial": "MY48000299"},
    ]));
    let merged = merge_roster(&root, &[generator("TCPIP::44.44.44.152::INSTR", "MY48000299")]);

    assert_eq!(merged.len(), 1, "moved, not appended as a second generator");
    assert_eq!(merged[0].resource, "TCPIP::44.44.44.152::INSTR");
    assert!(merged[0].write_topic.ends_with("/Generator/33210A/DevMY48000299/Write"),
            "{}", merged[0].write_topic);

    let saved: Value = serde_json::from_str(&std::fs::read_to_string(roster_path(&root)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["resource"], json!("TCPIP::44.44.44.152::INSTR"));
    assert_eq!(rows[0]["host"], json!("44.44.44.152"));
    assert_eq!(rows[0]["dev"], json!("DevMY48000299"));

    let state: Value = serde_json::from_str(&std::fs::read_to_string(state_path(&root)).unwrap()).unwrap();
    let row = &state["devices"][0];
    assert_eq!(row["resource"], json!("TCPIP::44.44.44.152::INSTR"));
    assert_eq!(row["status"], json!("identified"));
    assert_eq!(row["resource_is_current"], json!(true));

    let _ = std::fs::remove_dir_all(&root);
}

/// The N9340B is not on the network at all. Its row stays (rows are never
/// deleted) but its address is the LAST KNOWN one, and nothing says otherwise:
/// state.json marks it not current, and its console folder is named for the
/// serial rather than an address it no longer has.
#[test]
fn an_absent_instrument_keeps_its_row_but_not_a_current_address() {
    let root = roster_fixture("absent", json!([
        {"resource": "TCPIP0::192.168.1.188::INSTR", "type": "Spectrum", "model": "N9340B",
         "dev": 1, "host": "192.168.1.188", "serial": "CN09004321"},
    ]));
    let merged = merge_roster(&root, &[]);
    assert_eq!(merged.len(), 1);
    let state: Value = serde_json::from_str(&std::fs::read_to_string(state_path(&root)).unwrap()).unwrap();
    assert_eq!(state["devices"][0]["status"], json!("unknown"));
    assert_eq!(state["devices"][0]["resource_is_current"], json!(false));
    assert_eq!(device_folder_slug(&merged[0]), "N9340B_CN09004321",
               "the folder must not carry an address the box no longer has");

    let _ = std::fs::remove_dir_all(&root);
}

/// A DIFFERENT box answering at a listed address is not the row's instrument:
/// it neither marks the row identified nor relabels it, and it is appended as
/// itself.
#[test]
fn another_box_at_a_listed_address_is_not_the_listed_instrument() {
    let root = roster_fixture("usurped", json!([
        {"resource": "TCPIP::44.44.44.33::INSTR", "type": "Generator", "model": "33210A",
         "dev": 0, "host": "44.44.44.33", "serial": "MY48000299"},
    ]));
    let merged = merge_roster(&root, &[generator("TCPIP::44.44.44.33::INSTR", "MY00000001")]);
    assert_eq!(merged.len(), 2, "the newcomer is its own instrument");
    let newcomer = merged.iter().find(|d| d.serial == "MY00000001").unwrap();
    assert!(newcomer.write_topic.ends_with("/DevMY00000001/Write"), "{}", newcomer.write_topic);
    let old = merged.iter().find(|d| d.serial == "MY48000299").unwrap();
    assert_ne!(old.write_topic, newcomer.write_topic, "two boxes share one Write topic");

    let state: Value = serde_json::from_str(&std::fs::read_to_string(state_path(&root)).unwrap()).unwrap();
    let rows = state["devices"].as_array().unwrap();
    let old = rows.iter().find(|r| r["serial"] == json!("MY48000299")).unwrap();
    assert_eq!(old["status"], json!("unknown"), "{old}");
    let new = rows.iter().find(|r| r["serial"] == json!("MY00000001")).unwrap();
    assert_eq!(new["status"], json!("identified"), "{new}");

    let _ = std::fs::remove_dir_all(&root);
}

/// A row that never recorded a serial learns it from the box answering at its
/// address — and from then on follows the serial.
#[test]
fn a_serial_less_row_learns_its_serial_and_then_follows_it() {
    let root = roster_fixture("learn", json!([
        {"resource": "TCPIP::44.44.44.66::INSTR", "type": "Spectrum", "model": "N9340B",
         "dev": 0, "host": "44.44.44.66"},
    ]));
    let analyser = |resource: &str| Device {
        dtype: "Spectrum".into(), model: "N9340B".into(), resource: resource.into(),
        serial: "CN03480580".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Spectrum/N9340B/Dev0/Write".into(),
    };
    merge_roster(&root, &[analyser("TCPIP::44.44.44.66::INSTR")]);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(roster_path(&root)).unwrap()).unwrap();
    assert_eq!(saved["devices"][0]["serial"], json!("CN03480580"));

    let merged = merge_roster(&root, &[analyser("TCPIP::44.44.44.70::INSTR")]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].resource, "TCPIP::44.44.44.70::INSTR");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(roster_path(&root)).unwrap()).unwrap();
    assert_eq!(saved["devices"][0]["resource"], json!("TCPIP::44.44.44.70::INSTR"));

    let _ = std::fs::remove_dir_all(&root);
}
