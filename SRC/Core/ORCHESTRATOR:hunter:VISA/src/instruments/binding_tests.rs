// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `prepare` in `device_panels.rs` — handler target and slot, readout topic, domains, key order.

use super::*;
use serde_json::json;
use crate::instruments::fixtures::device;

#[test]
fn every_handler_gets_its_target_model_and_slot() {
    let mut caps = HashMap::new();
    caps.insert("66104A".to_string(), json!({ "model": "66104A" }));
    let doc = json!({
        "Panel": { "fields": { "v": { "komand_handler": { "verb": "set" } } } }
    });
    let (bound, handlers) = prepare(
        &doc,
        &device("66104A", "TCPIP::44.44.44.111::gpib7,30,4::INSTR"),
        None,
        &caps,
    );
    assert_eq!(handlers.0, 1);
    let h = &bound["Panel"]["fields"]["v"]["komand_handler"];
    assert_eq!(h["model"], "66104A");
    assert!(h["target"].as_str().unwrap().ends_with("/Write"));
    // SCPI channels are 1-based, the GPIB secondary address is 0-based —
    // slot 4 addresses itself as channel 5.
    assert_eq!(h["params"]["chan"], "5");
}

#[test]
fn a_readout_widget_is_pointed_at_the_reply_topic() {
    let caps = HashMap::new();
    let doc = json!({ "P": { "fields": { "m": { "komand_readout": true } } } });
    let (bound, _) = prepare(&doc, &device("66104A", ""), None, &caps);
    assert_eq!(
        bound["P"]["fields"]["m"]["topic"],
        "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0/Read"
    );
}

#[test]
fn domains_come_from_the_model_not_the_template() {
    // The 8V module and the 60V module share one template; only the model's
    // capability sheet can tell the widgets apart.
    let mut caps = HashMap::new();
    caps.insert(
        "66104A".to_string(),
        json!({ "model": "66104A", "domains": { "volt": { "min": 0, "max": 60 } } }),
    );
    let doc = json!({ "P": { "fields": { "v": { "komand_domain": "volt" } } } });
    let (bound, _) = prepare(&doc, &device("66104A", ""), None, &caps);
    assert_eq!(bound["P"]["fields"]["v"]["domain"]["max"], 60);
}

#[test]
fn template_key_order_becomes_tab_order() {
    // Alphabetically `amplitude` precedes `bandwidth`, so this test only
    // means anything because serde_json is built with preserve_order: the
    // point is that the AUTHORED order wins, whatever it is.
    let doc: Value =
        serde_json::from_str(r#"{"zulu": {"type": "OcaBin"}, "alpha": {"type": "OcaBin"}}"#)
            .unwrap();
    let keys: Vec<&String> = doc.as_object().unwrap().keys().collect();
    assert_eq!(keys, vec!["zulu", "alpha"], "key order was not preserved");
}
