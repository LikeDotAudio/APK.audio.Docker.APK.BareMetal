// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `ingest::documents`: one-document-per-device ingest (avb, sap, visa).

use super::*;
use crate::discovered::ingest;

/// AVB and SAP each say a device as ONE JSON document at `…/Device/{id}`.
/// AVB is one row per entity; SAP one row per session inside the device. The
/// topic is the row's prefix, the presence link comes out of the document, and
/// a document replaces the rows the same topic filed before.
#[test]
fn a_device_document_becomes_its_rows() {
    let mut state = State::default();
    let avb = "APK.audio/System/Protocols/avb/Device/00_0A_92_FF_FE_01_56_A3";
    ingest(
        &mut state,
        avb,
        r#"{"entity_id":"00:0A:92:FF:FE:01:56:A3","talker_sources":2,"supports_aem":true,
            "last_online":"-1","presence_topic":"APK.audio/Discovery/avb/x"}"#,
        false,
    );
    let row = &state.collected["avb"]["00_0A_92_FF_FE_01_56_A3"];
    assert_eq!(row["talker_sources"], "2");
    assert_eq!(row["supports_aem"], "true");
    assert_eq!(row["_topic_prefix"], avb);
    assert!(!row.contains_key("presence_topic"));
    assert_eq!(state.presence_links[avb], "APK.audio/Discovery/avb/x");

    let sap = "APK.audio/System/Protocols/sap/Device/44_44_44_173";
    let two = r#"{"origin":"44.44.44.173","announced_via":"SAP","sessions":{
        "In 1-2":{"session":"In 1-2","destination":"239.5.44.173","sdp":"v=0","attributes":["ptime:1"]},
        "In 3-4":{"session":"In 3-4","destination":"239.5.44.174"}}}"#;
    ingest(&mut state, sap, two, false);
    let row = &state.collected["sap"]["In 1-2 @ 44_44_44_173"];
    assert_eq!(row["stream"], "In 1-2");
    assert_eq!(row["source"], "44.44.44.173");
    assert_eq!(row["announced_via"], "SAP");
    assert!(!row.contains_key("sdp") && !row.contains_key("attributes"));
    assert_eq!(state.collected["sap"].len(), 2);

    let one = r#"{"origin":"44.44.44.173","sessions":{"In 1-2":{"session":"In 1-2"}}}"#;
    ingest(&mut state, sap, one, false);
    assert_eq!(state.collected["sap"].len(), 1, "a session the device stopped announcing leaves");
}

/// ONE DOCUMENT PER INSTRUMENT: the object at the device node becomes the row,
/// with its presence link taken from inside it and the port label derived.
#[test]
fn a_visa_device_document_is_one_row() {
    let mut state = State::default();
    let node = "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0";
    ingest(&mut state, node, r#"{"manufacturer":"HEWLETT-PACKARD","model":"34401A","serial":"0",
        "resource":"TCPIP::44.44.44.222::gpib7,5::INSTR","connected":1,"reachable":1,"last_online":"-1",
        "presence_topic":"APK.audio/Discovery/visa/visa:x"}"#, true);
    let row = &state.collected["DMM"]["34401A (Dev0)"];
    assert_eq!(row["manufacturer"], "HEWLETT-PACKARD");
    assert_eq!(row["connected"], "1");
    assert_eq!(row["port"], "TCP :gpib7,5");
    assert_eq!(row["_topic_prefix"], node);
    assert!(!row.contains_key("presence_topic"), "a link is not a field");
    assert_eq!(state.presence_links[node], "APK.audio/Discovery/visa/visa:x");
}

/// A document REPLACES the row, and an empty payload is the instrument wiped.
#[test]
fn a_visa_document_replaces_and_an_empty_one_removes() {
    let mut state = State::default();
    let node = "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0";
    ingest(&mut state, node, r#"{"model":"34401A","error":"-113","presence_topic":"p"}"#, true);
    ingest(&mut state, node, r#"{"model":"34401A"}"#, true);
    assert!(!state.collected["DMM"]["34401A (Dev0)"].contains_key("error"));
    assert!(!state.presence_links.contains_key(node));
    ingest(&mut state, node, "", true);
    assert!(!state.collected.contains_key("DMM"));
}
