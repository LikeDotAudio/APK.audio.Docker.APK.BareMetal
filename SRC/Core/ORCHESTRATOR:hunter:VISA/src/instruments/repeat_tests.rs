// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `repeat.rs` — bank labels.

use super::*;

#[test]
fn a_bank_bar_is_named_for_its_slot_not_its_model_counter() {
    let mk = |model: &str, slot: u32, devn: u32| {
        let mut t = BTreeMap::new();
        t.insert("n".to_string(), (devn + 1).to_string());
        (t, Device {
            serial: String::new(),
            dtype: "Power".into(),
            model: model.into(),
            resource: format!("TCPIP::44.44.44.111::gpib7,30,{slot}::INSTR"),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/Power/{model}/Dev{devn}/Write"
            ),
        })
    };
    // One mainframe, three models, and slot 3 empty.
    let members = vec![mk("66101A", 0, 0), mk("66102A", 1, 0), mk("66102A", 2, 1),
                       mk("66104A", 4, 0), mk("66104A", 7, 3)];
    let names = bank_names(&members);
    // Keyed as BankBars parses a reading topic: "<model>/<device>".
    assert_eq!(names["66101A/Dev0"], json!("CH1 · 66101A"));
    // Two 66102As both counted from Dev0 by model — the slot tells them apart.
    assert_eq!(names["66102A/Dev0"], json!("CH2 · 66102A"));
    assert_eq!(names["66102A/Dev1"], json!("CH3 · 66102A"));
    // The empty slot is not closed up: nothing is called CH4 here.
    assert_eq!(names["66104A/Dev0"], json!("CH5 · 66104A"));
    assert_eq!(names["66104A/Dev3"], json!("CH8 · 66104A"));
    assert!(!names.values().any(|v| v == &json!("CH4 · 66104A")));

    // A STANDALONE instrument has no slot, so it is named for the address
    // it answers at. Eight meters on two gateways, and the label is the one
    // written on the front of each: gpib7,11 is gpib7,11 wherever it sorts.
    let meter = |host: &str, gpib: &str, devn: u32| {
        (BTreeMap::new(), Device {
            serial: String::new(),
            dtype: "DMM".into(),
            model: "34401A".into(),
            resource: format!("TCPIP::{host}::{gpib}::INSTR"),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev{devn}/Write"
            ),
        })
    };
    let meters = vec![meter("44.44.44.111", "gpib7,4", 0),
                      meter("44.44.44.111", "gpib7,11", 1),
                      meter("44.44.44.222", "gpib7,1", 4)];
    let m = bank_names(&meters);
    assert_eq!(m["34401A/Dev0"], json!("111 · gpib7,4"));
    assert_eq!(m["34401A/Dev1"], json!("111 · gpib7,11"));
    // Same GPIB number, different gateway — the host tail keeps them apart.
    assert_eq!(m["34401A/Dev4"], json!("222 · gpib7,1"));
    assert!(!m.values().any(|v| v.as_str().unwrap_or("").starts_with("CH")));
}
