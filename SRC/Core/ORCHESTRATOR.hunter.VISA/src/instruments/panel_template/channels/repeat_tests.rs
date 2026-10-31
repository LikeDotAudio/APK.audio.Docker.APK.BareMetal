// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `channels/repeat.rs` — a marked block or array entry becomes one per channel.

use super::*;
use serde_json::json;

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
