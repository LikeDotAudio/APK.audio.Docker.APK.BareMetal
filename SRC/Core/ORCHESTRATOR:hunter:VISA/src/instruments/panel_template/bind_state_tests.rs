// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `bind_state.rs` — a VISA readout reads one key of the device object.

use super::*;
use serde_json::json;
use crate::instruments::fixtures::device;

#[test]
fn a_visa_readout_reads_one_key_of_the_device_object() {
    // A VISA device is one retained JSON object at its node, with no leaf per
    // field, so the readout binds the node and names the key it shows.
    let device = device("34401A", "TCPIP::44.44.44.222::gpib7,5::INSTR");
    let mut panel = json!({
        "fields": {
            "model":  {"type": "_TextInput", "device_state": "model"},
            "online": {"type": "_SmartLight", "device_state": "connected"},
        }
    });
    let base = device.write_topic.strip_suffix("/Write").unwrap();
    assert_eq!(bind_state(&mut panel, base), 2);

    let node = "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0";
    let f = &panel["fields"];
    assert_eq!(f["model"]["topic"], json!(node));
    assert_eq!(f["model"]["field"], json!("model"));
    assert_eq!(f["online"]["topic"], json!(node));
    assert_eq!(f["online"]["field"], json!("connected"));
}
