// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `panel_template.rs` — substitution, channel repetition, chunking, bind_control / bind_state.

use super::*;
use serde_json::json;
use crate::instruments::fixtures::{device, cast_device};

#[test]
fn a_control_is_pointed_at_the_topic_its_own_agent_listens_on() {
    let device = cast_device();
    let mut panel = json!({
        "blocks": {
            "Level": {"fields": {
                "volume": {"type": "_CustomFader", "device_control": "Volume"},
                "mute":   {"type": "_HighVisButton", "device_control": "Mute"},
                "name":   {"type": "_TextInput", "device_state": "friendly_name"},
                // Carries neither marker: it must keep the folder-derived
                // topic the renderer gives it, not be captured by either binder.
                "plain":  {"type": "_GuiLabel"},
            }},
        }
    });
    let base = device.write_topic.strip_suffix("/Write").unwrap();
    assert_eq!(bind_control(&mut panel, base), 2);
    assert_eq!(bind_state(&mut panel, base), 1);

    let f = &panel["blocks"]["Level"]["fields"];
    assert_eq!(
        f["volume"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Volume")
    );
    assert_eq!(
        f["mute"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Mute")
    );
    // A readout reads the very topic the browse agent already retained —
    // nothing new is published for a console to show what a device IS.
    assert_eq!(
        f["name"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/friendly_name")
    );
    assert_eq!(f["plain"].get("topic"), None);
    // Leaf-publishing agents get no `field`: the leaf IS the value.
    assert_eq!(f["name"].get("field"), None);
}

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

#[test]
fn substitution_rewrites_key_names_as_well_as_values() {
    // The key is the panel's identity in the frontend tree, so eight copies
    // named `PSU_Module_${n}` must become eight DIFFERENT names.
    let mut tokens = BTreeMap::new();
    tokens.insert("n".to_string(), "3".to_string());
    let doc = json!({ "PSU_Module_${n}": { "label": "Module ${n}" } });
    let out = substitute(&doc, &tokens);
    assert!(out.get("PSU_Module_3").is_some());
    assert_eq!(out["PSU_Module_3"]["label"], "Module 3");

    // An unknown token is left alone rather than blanked — a `<value>` SCPI
    // placeholder must survive to KOMAND's own substitution pass.
    let out = substitute(&json!({"cmd": "VOLT ${unknown}"}), &tokens);
    assert_eq!(out["cmd"], "VOLT ${unknown}");
}

#[test]
fn a_marked_block_becomes_one_strip_per_channel() {
    // The scope's amplitude tab is ONE channel strip in the panel file. The
    // 4-channel Rigol must get four of them, each driving its own channel.
    let mut doc = json!({ "AMPLITUDE": { "blocks": {
        "Trigger": { "label": "Trigger" },
        "Channel_${n}": {
            "label": "${label}",
            "fields": { "scale": {
                "color": "${color}",
                "komand_handler": { "command": "Set_Channel_Scale" },
            } },
        },
    }}});
    repeat_channels(&mut doc, "DS1104Z", Some(4));
    let blocks = &doc["AMPLITUDE"]["blocks"];

    for i in 1..=4 {
        let strip = &blocks[format!("Channel_{i}")];
        assert_eq!(strip["label"], format!("CH{i}"));
        // The index is what turns `:CHANnel<n>:SCALe` into this channel's
        // knob; without it all four strips drive channel one.
        let params = &strip["fields"]["scale"]["komand_handler"]["params"];
        assert_eq!(params["n"], i.to_string());
        assert_eq!(params["chan"], i.to_string());
    }
    // Distinct colours, and the unmarked block untouched.
    assert_ne!(blocks["Channel_1"]["fields"]["scale"]["color"],
               blocks["Channel_2"]["fields"]["scale"]["color"]);
    assert_eq!(blocks["Trigger"]["label"], "Trigger");
    assert!(blocks.get("Channel_${n}").is_none());
}

#[test]
fn a_marked_array_entry_repeats_too_and_a_two_channel_scope_gets_two() {
    // The DATASET graph names one series per channel, and an array entry has
    // no key to carry the mark — so the mark is inside it.
    let mut doc = json!({ "DATASET": { "blocks": { "G": { "fields": { "g": {
        "traces": [{ "id": "CH${n}", "komand_listen": "waveform_${n}/samples" }],
    }}}}}});
    repeat_channels(&mut doc, "54641D", Some(2));
    let traces = doc["DATASET"]["blocks"]["G"]["fields"]["g"]["traces"]
        .as_array()
        .expect("still an array");
    assert_eq!(traces.len(), 2);
    assert_eq!(traces[0]["komand_listen"], "waveform_1/samples");
    assert_eq!(traces[1]["id"], "CH2");
}

#[test]
fn a_model_with_no_channel_count_loses_the_strip_rather_than_showing_a_token() {
    // `${n}` left on screen is a widget that lies about which channel it
    // drives, and a knob that writes `:CHANnel${n}:SCALe` writes nothing.
    let mut doc = json!({ "AMPLITUDE": { "blocks": {
        "Trigger": { "label": "Trigger" },
        "Channel_${n}": { "label": "${label}" },
    }}});
    repeat_channels(&mut doc, "TBS2000B", None);
    let blocks = &doc["AMPLITUDE"]["blocks"];
    assert!(blocks.get("Trigger").is_some());
    assert_eq!(blocks.as_object().unwrap().len(), 1);
}

#[test]
fn chunking_splits_banks_and_all_means_one_group() {
    let items = vec![1, 2, 3, 4, 5];
    assert_eq!(chunk(&items, &json!("all")), vec![vec![1, 2, 3, 4, 5]]);
    assert_eq!(chunk(&items, &json!(2)), vec![vec![1, 2], vec![3, 4], vec![5]]);
    let empty: Vec<i32> = vec![];
    assert!(chunk(&empty, &json!("all")).is_empty());
}
