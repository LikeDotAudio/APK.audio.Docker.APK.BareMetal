// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `identity.rs` — slot, chassis, host, group key and both slug rules.

use super::*;
use crate::instruments::fixtures::generator;

#[test]
fn a_secondary_address_is_a_slot_but_a_primary_one_is_not() {
    // board 7, primary 30, SECONDARY 4 -> slot 4.
    assert_eq!(slot_of("TCPIP::44.44.44.111::gpib7,30,4::INSTR"), Some(4));
    // The scope's `6` is its own primary address, not a slot. Reading it as
    // one would stamp INST:NSEL 6 onto an instrument that has no slots.
    assert_eq!(slot_of("TCPIP::44.44.44.111::gpib7,6::INSTR"), None);
    assert_eq!(slot_of("TCPIP::44.44.44.66::INSTR"), None);
}

#[test]
fn modules_of_one_mainframe_share_a_chassis_key() {
    let a = chassis_of("TCPIP::44.44.44.111::gpib7,30,0::INSTR");
    let h = chassis_of("TCPIP::44.44.44.111::gpib7,30,7::INSTR");
    assert_eq!(a, h);
    // A standalone instrument is its own chassis of one.
    assert_ne!(a, chassis_of("TCPIP::44.44.44.111::gpib7,6::INSTR"));
    // Eight meters behind one gateway group by host instead.
    assert_eq!(host_of("TCPIP::44.44.44.111::gpib7,4::INSTR"), "44.44.44.111");
}

#[test]
fn two_generators_at_two_addresses_group_by_type() {
    let a = "TCPIP::44.44.44.162::INSTR";
    let b = "TCPIP::44.44.44.33::INSTR";
    // Neither shares a box nor a gateway, so both of the older axes put
    // each one in a group of one — and a group of one is dropped.
    assert_ne!(group_key("chassis", "Generator", a), group_key("chassis", "Generator", b));
    assert_ne!(group_key("host", "Generator", a), group_key("host", "Generator", b));
    // The LINK page is a view over the bench, and there they meet.
    assert_eq!(group_key("type", "Generator", a), group_key("type", "Generator", b));
    // …but only with instruments of their own type.
    assert_ne!(group_key("type", "Generator", a), group_key("type", "DMM", b));
}

#[test]
fn the_slug_distinguishes_identical_models() {
    // This bench has eight 34401As all reporting serial "0", so the model
    // alone would name all eight the same thing.
    let a = device_slug("34401A", "TCPIP::44.44.44.111::gpib7,4::INSTR");
    let b = device_slug("34401A", "TCPIP::44.44.44.111::gpib7,11::INSTR");
    assert_ne!(a, b);
    // Everything non-alphanumeric in the resource tail collapses to a dash;
    // only the model/tail join is an underscore. (The Python docstring
    // renders this as `34401A_44-44-44-111_gpib7-4`, which its own code does
    // not produce — the generated folders on disk carry the dash.)
    assert_eq!(a, "34401A_44-44-44-111-gpib7-4");
    // No resource at all falls back to the bare model.
    assert_eq!(device_slug("N9340B", ""), "N9340B");
}

#[test]
fn a_visa_folder_is_named_for_its_serial_and_a_serial_less_one_for_its_address() {
    let mut d = generator("TCPIP::44.44.44.152::INSTR", "MY48000299");
    assert_eq!(device_folder_slug(&d), "33210A_MY48000299");
    d.serial = String::new();
    assert_eq!(device_folder_slug(&d), device_slug("33210A", "TCPIP::44.44.44.152::INSTR"));
    // Not a VISA device: unchanged, whatever its serial.
    let cast = Device {
        dtype: "Speaker".into(), model: "Google_Home_Mini".into(), resource: "44.44.44.160".into(),
        serial: "abc123".into(), write_topic: "APK.audio/System/Protocols/cast/x/Write".into(),
    };
    assert_eq!(device_folder_slug(&cast), device_slug("Google_Home_Mini", "44.44.44.160"));
}
