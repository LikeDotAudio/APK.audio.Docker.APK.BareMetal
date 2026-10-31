// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The translator, exercised against REAL SPOG payloads and against the real
//! JavaScript it must agree with. Boots neither app and needs no broker.
//!
//! The hex below is not a fixture written from the same reading as the code.
//! It was produced on 2026-08-30 by running the vendored encoder itself --
//! `vendor/spog/src/platform/mqtt/codec.ts encodePayload` under node, over the
//! payload object `client.ts publishValue` builds -- and pasted here. That is
//! why `seat` is 0 in every protobuf case and 300 in the JSON one: the encoder
//! drops the rank, which is the finding this bridge is built around.

use super::*;

/// The console topic a strip actually publishes on: SPOG's root, the room
/// lineage `roomTopic` builds, the twist, then the slugged param.
const CH1_HI: &str =
    "SPOG/destinations/primary/prod-7/twists/audio-mixer/params/ch1-eq-hi";
const CH3_LO: &str =
    "SPOG/destinations/primary/prod-7/twists/audio-mixer/params/ch3-eq-lo";

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("test hex"))
        .collect()
}

// --- captured from the vendored encoder ------------------------------------
/// `{value: 0.5, ts: 1756500000000, full_id: "a1b2c3d4:TWIST:…", seat: 300, label: "Director"}`
const FLAT: &str = "0a170a0909000000000000e03f2dd4c3b2a13080fabbbc8f33";
/// the same seat writing 1.0
const FULL_UP: &str = "0a170a0909000000000000f03f2dd4c3b2a13081fabbbc8f33";
/// the same seat writing 0.0
const FULL_DOWN: &str = "0a170a090900000000000000002dd4c3b2a13082fabbbc8f33";
/// a DIFFERENT origin (0f0e0d0c) writing 0.75
const OTHER_SEAT_075: &str = "0a170a0909000000000000e83f2d0c0d0e0f3083fabbbc8f33";
/// origin deadbeef writing 0.25, published with no seat at all
const NO_SEAT_025: &str = "0a170a0909000000000000d03f2defbeadde3087fabbbc8f33";
/// a boolean write -- a sentinel, not a literal
const BOOL_TRUE: &str = "0a100a0218012dd4c3b2a13084fabbbc8f33";

fn window() -> Duration {
    mapping().window()
}

// ---------------------------------------------------------------------------
// The envelope
// ---------------------------------------------------------------------------

#[test]
fn a_real_protobuf_write_decodes_to_the_value_the_console_sent() {
    let envelope = spog_envelope::decode_value(&bytes(FLAT)).expect("the encoder's own bytes");
    assert_eq!(envelope.value, json!(0.5));
    assert_eq!(envelope.ts, 1_756_500_000_000);
    // v2 sends only the 4-byte origin; the decoder rebuilds the hex8 so
    // `full_id.split(':')[0]` still yields it.
    assert_eq!(envelope.full_id, "a1b2c3d4");
    assert_eq!(envelope.origin(), "a1b2c3d4");
}

#[test]
fn the_protobuf_wire_carries_no_seat_and_that_is_measured_not_assumed() {
    // The whole reason arbitration had to be built rather than trusted.
    // encodePayload builds a ValueMsg, which schema.proto gives no seat field,
    // so the rank the console attached never leaves the browser.
    for hex in [FLAT, FULL_UP, OTHER_SEAT_075, NO_SEAT_025] {
        let envelope = spog_envelope::decode_value(&bytes(hex)).expect("captured");
        assert_eq!(envelope.seat, 0, "a seat appeared on the protobuf wire: {hex}");
        assert_eq!(envelope.label, None);
    }
}

#[test]
fn the_brokers_plaintext_mode_is_the_arm_that_does_carry_a_seat() {
    let json_payload = br#"{"value":0.5,"ts":1756500000000,"full_id":"a1b2c3d4:TWIST:1756400000000","seat":300,"label":"Director"}"#;
    let envelope = spog_envelope::decode_value(json_payload).expect("plaintext mode");
    assert_eq!(envelope.value, json!(0.5));
    assert_eq!(envelope.seat, 300);
    assert_eq!(envelope.label.as_deref(), Some("Director"));
    assert_eq!(envelope.origin(), "a1b2c3d4");
}

#[test]
fn a_boolean_and_a_label_survive_the_oneof() {
    let envelope = spog_envelope::decode_value(&bytes(BOOL_TRUE)).expect("captured");
    assert_eq!(envelope.value, json!(true));
    // "CAM 3" as a string_value, captured the same way.
    let text = spog_envelope::decode_value(&bytes("0a150a07120543414d20332dd4c3b2a13086fabbbc8f33"))
        .expect("captured");
    assert_eq!(text.value, json!("CAM 3"));
}

#[test]
fn a_payload_that_is_neither_form_is_refused_rather_than_guessed() {
    assert!(spog_envelope::decode_value(b"").is_none());
    assert!(spog_envelope::decode_value(b"not a payload").is_none());
    assert!(spog_envelope::decode_value(b"{ not json").is_none());
}

/// Presence and rate are valid wrappers with no value arm. They share the bus
/// with everything else, and a decoder that answered for them would put a
/// heartbeat's `true` on a gain control.
#[test]
fn presence_and_rate_are_wrappers_this_decoder_does_not_answer_for() {
    // Both captured from the same encoder as the value cases above.
    for hex in ["12100801190000d0ef788f794225d4c3b2a1",   // {active: true, …}
                "1a10082a110000d0ef788f794225d4c3b2a1"] { // {messagesPerMinute: 42, …}
        assert!(spog_envelope::decode_value(&bytes(hex)).is_none(),
                "{hex} is not a value write and must decode to nothing");
    }
}

// ---------------------------------------------------------------------------
// The mapping is data
// ---------------------------------------------------------------------------

#[test]
fn the_compiled_in_mapping_parses_and_covers_the_three_trims() {
    let map = mapping();
    assert_eq!(map.subscription(), "SPOG/#");
    for (topic, expected) in [
        (CH1_HI, "APK.audio/Gui/DrumKit/0/eq/hiGain"),
        (CH3_LO, "APK.audio/Gui/DrumKit/2/eq/loGain"),
        ("SPOG/x/twists/y/params/ch16-eq-mid", "APK.audio/Gui/DrumKit/15/eq/midGain"),
    ] {
        let destination = map.destination(topic).unwrap_or_else(|| panic!("{topic} did not map"));
        assert_eq!(destination.topic, expected);
    }
}

#[test]
fn everything_else_on_the_root_is_not_this_bridges_business() {
    let map = mapping();
    for topic in [
        "SPOG/system/presence/a1b2c3d4",
        "SPOG/destinations/primary/prod-7/twists/audio-mixer/params/ch1-gain",
        "SPOG/destinations/primary/prod-7/twists/audio-mixer/config",
        "SPOG/x/twists/y/params/ch99-eq-hi", // a strip the data file does not name
        "APK.audio/Gui/DrumKit/0/eq/hiGain", // our own output, never re-read
    ] {
        assert!(map.destination(topic).is_none(), "{topic} should not map");
    }
}

/// Adding a strip must be a data-file edit. Proven by making one: an override
/// mapping with a channel the shipped file does not have resolves.
#[test]
fn adding_a_strip_is_a_json_edit_and_not_rust() {
    let override_json = r#"{
        "root": "SPOG", "window_ms": 140,
        "strips": { "40": 24 },
        "params": { "eq-hi": { "topic": "APK.audio/Gui/DrumKit/{pad}/eq/hiGain",
                               "scale": { "in": [0, 1], "out": [-18, 18] } } }
    }"#;
    let map: Mapping = serde_json::from_str(override_json).expect("an operator's override");
    let destination = map
        .destination("SPOG/a/twists/b/params/ch40-eq-hi")
        .expect("channel 40 is in this mapping and in no Rust");
    assert_eq!(destination.topic, "APK.audio/Gui/DrumKit/24/eq/hiGain");
}

// ---------------------------------------------------------------------------
// The arithmetic has one home, and it is the JavaScript
// ---------------------------------------------------------------------------

/// The file the conversion is stated in. Read, not remembered.
///
/// PULLED IN AT COMPILE TIME, so the next move of this tree is a build error
/// rather than a panic on somebody's full run. It was four `..` from
/// `CARGO_MANIFEST_DIR`, which was the repository until `APK:DOCKERS/` was
/// introduced and the Soft Apps were filed under `APK:audio:WebPortal/`; the
/// path then named nothing and this test failed for a reason that had nothing
/// to do with the scale it exists to check (PLAN-302.01). Same road the Hunters
/// tie took in `discovered_tests.rs`.
///
/// The test build is the only build that reads it: of everything under
/// `APK:Softapps/`, the image's build stage copies `DataMigration/` alone —
/// `Core` has a path dependency on it — and this module is `#[cfg(test)]`, so
/// a release compile never resolves this path.
///
/// OPT-IN (`--features monorepo-parity`): the file is AUDIO.Sampler's, and the
/// default build of this repository reads no other repository's files.
#[cfg(feature = "monorepo-parity")]
const OA_EQ_JS: &str = include_str!(
    "../../../../../../../POD.THIN/Softapps/AUDIO/AUDIO.Sampler/libControl/Effects/Equalizer/oaEq.js"
);

#[cfg(feature = "monorepo-parity")]
#[test]
fn the_scale_in_the_mapping_still_agrees_with_oa_eq_from_trim() {
    let source = OA_EQ_JS;
    // The two halves of the statement, as oaEq.js:137-148 writes them.
    assert!(source.contains("return (v - 0.5) * 36;"),
            "oaEqFromTrim has changed shape — spog_bridge.json's scale is now a guess");
    assert!(source.contains("return Math.max(0, Math.min(1, v / 36 + 0.5));"),
            "oaEqToTrim has changed shape");
    // And the range the gains are declared over, which is what 36 is made of.
    assert!(source.contains("{ key: 'hiGain',  kind: 'continuous', label: 'High',   min: -18,  max: 18,"),
            "the gain range in OA_EQ_PARAMS moved; spog_bridge.json still says -18..18");

    // Now the same three anchors, through the data file.
    let destination = mapping().destination(CH1_HI).expect("ch1 hi");
    for (trim, decibels) in [(0.5, 0.0), (0.0, -18.0), (1.0, 18.0), (0.75, 9.0)] {
        let payload = destination.payload(&json!(trim)).expect("a number scales");
        let parsed: Value = serde_json::from_str(&payload).expect("json");
        let got = parsed["value"].as_f64().expect("a number");
        assert!((got - decibels).abs() < 1e-9,
                "trim {trim} mapped to {got} dB, not {decibels} — the bridge invented arithmetic");
    }
}

#[test]
fn a_trim_outside_the_range_is_clamped_the_way_the_javascript_clamps_it() {
    let destination = mapping().destination(CH1_HI).expect("ch1 hi");
    for (trim, decibels) in [(-4.0, -18.0), (9.0, 18.0)] {
        let parsed: Value = serde_json::from_str(&destination.payload(&json!(trim)).unwrap()).unwrap();
        assert!((parsed["value"].as_f64().unwrap() - decibels).abs() < 1e-9);
    }
}

#[test]
fn the_payload_is_the_shape_use_mqtt_state_stores() {
    // `{value: …}`, like APK.audio/Gui/Sequencer/<label>/masterVol -- not a
    // bare scalar, which every widget bound to the topic would read as
    // undefined.
    let destination = mapping().destination(CH1_HI).expect("ch1 hi");
    assert_eq!(destination.payload(&json!(0.5)).unwrap(), r#"{"value":0.0}"#);
}

#[test]
fn a_non_numeric_write_to_a_scaled_control_is_refused_not_forwarded() {
    let destination = mapping().destination(CH1_HI).expect("ch1 hi");
    assert!(destination.payload(&json!("loud")).is_none());
    assert!(destination.payload(&Value::Null).is_none());
}

// ---------------------------------------------------------------------------
// Arbitration
// ---------------------------------------------------------------------------

fn proposal(origin: &str, seat: i64, value: Value) -> Proposal {
    Proposal {
        origin: origin.to_string(),
        label: format!("seat {origin}"),
        value,
        seat,
        ts: 1,
        full_id: format!("{origin}:TWIST:1"),
    }
}

#[test]
fn the_higher_seat_wins_and_the_loser_is_not_what_goes_out() {
    let bucket = vec![
        proposal("aaaaaaaa", 100, json!(0.9)),   // Engineering
        proposal("bbbbbbbb", 300, json!(0.2)),   // Command
    ];
    let resolution = resolve_window(&bucket, &Value::Null);
    assert_eq!(resolution.resolved, json!(0.2));
    assert_eq!(resolution.winner.as_deref(), Some("bbbbbbbb:TWIST:1"));
    assert!(resolution.contested);
    // Order of arrival must not change the answer, or two consoles diverge.
    let reversed: Vec<Proposal> = bucket.into_iter().rev().collect();
    assert_eq!(resolve_window(&reversed, &Value::Null).resolved, json!(0.2));
}

#[test]
fn equal_seats_break_by_full_id_which_is_how_every_console_converges() {
    let bucket = vec![
        proposal("ffffffff", 0, json!(0.9)),
        proposal("00000001", 0, json!(0.1)),
    ];
    // Lowest full_id wins -- `a.fullId < b.fullId ? -1` in resolve.ts.
    assert_eq!(resolve_window(&bucket, &Value::Null).resolved, json!(0.1));
}

#[test]
fn the_sentinels_are_control_and_not_values() {
    let stored = json!(0.4);
    // null = no opinion -> keep stored
    assert_eq!(resolve_window(&[proposal("a", 0, Value::Null)], &stored).resolved, stored);
    // false = off, and it replaces
    assert_eq!(resolve_window(&[proposal("a", 0, json!(false))], &stored).resolved, json!(false));
    // true = render, and it YIELDS to a stored literal
    assert_eq!(resolve_window(&[proposal("a", 0, json!(true))], &stored).resolved, stored);
    assert_eq!(resolve_window(&[proposal("a", 0, json!(true))], &Value::Null).resolved, json!(true));
    // a literal beats a sentinel outright, whatever the seats say
    let bucket = vec![proposal("a", 900, json!(false)), proposal("b", 0, json!(0.7))];
    assert_eq!(resolve_window(&bucket, &stored).resolved, json!(0.7));
}

#[test]
fn two_seats_agreeing_is_concordant_and_not_a_fight() {
    let bucket = vec![proposal("a", 100, json!(0.3)), proposal("b", 300, json!(0.3))];
    let resolution = resolve_window(&bucket, &Value::Null);
    assert!(resolution.concordant && !resolution.contested);
}

// ---------------------------------------------------------------------------
// End to end, with no bus
// ---------------------------------------------------------------------------

#[test]
fn a_strips_high_trim_reaches_the_samplers_high_shelf() {
    let mut bridge = Bridge::new();
    let start = Instant::now();
    assert!(bridge.ingest(CH1_HI, &bytes(FULL_UP), start));
    let out = bridge.close_due(start + window(), window());
    assert_eq!(out.len(), 1, "one write in, one republish out");
    assert_eq!(out[0].topic, "APK.audio/Gui/DrumKit/0/eq/hiGain");
    assert_eq!(out[0].payload, r#"{"value":18.0}"#);
}

#[test]
fn nothing_leaves_before_the_window_closes() {
    let mut bridge = Bridge::new();
    let start = Instant::now();
    bridge.ingest(CH1_HI, &bytes(FULL_UP), start);
    assert!(bridge.close_due(start, window()).is_empty());
    assert!(bridge.close_due(start + window() / 2, window()).is_empty());
    assert_eq!(bridge.close_due(start + window(), window()).len(), 1);
}

/// The box this bridge exists for: a write that LOSES is not republished.
#[test]
fn a_write_that_loses_the_arbitration_never_reaches_the_sampler() {
    let mut bridge = Bridge::new();
    let start = Instant::now();
    // Two origins inside one window. Both carry seat 0 on the protobuf wire,
    // so the convergent full_id tie-break settles it: 0f0e0d0c < a1b2c3d4.
    bridge.ingest(CH1_HI, &bytes(FULL_UP), start);          // a1b2c3d4 -> 1.0
    bridge.ingest(CH1_HI, &bytes(OTHER_SEAT_075), start);   // 0f0e0d0c -> 0.75
    let out = bridge.close_due(start + window(), window());
    assert_eq!(out.len(), 1, "a window resolves to ONE value, not one per writer");
    let parsed: Value = serde_json::from_str(&out[0].payload).unwrap();
    assert!((parsed["value"].as_f64().unwrap() - 9.0).abs() < 1e-9,
            "0.75 (the winner) is 9 dB; the loser's 1.0 would have been 18 dB");
}

#[test]
fn a_console_dragging_a_fader_publishes_once_per_window_not_once_per_packet() {
    let mut bridge = Bridge::new();
    let start = Instant::now();
    for hex in [FULL_DOWN, FLAT, FULL_UP] {
        bridge.ingest(CH1_HI, &bytes(hex), start);
    }
    // Same origin every time: one bucket slot, so the last bid is the bid.
    let out = bridge.close_due(start + window(), window());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].payload, r#"{"value":18.0}"#);
}

#[test]
fn a_retained_topic_is_not_rewritten_with_the_value_already_on_it() {
    let mut bridge = Bridge::new();
    let mut now = Instant::now();
    bridge.ingest(CH1_HI, &bytes(FLAT), now);
    now += window();
    assert_eq!(bridge.close_due(now, window()).len(), 1);
    bridge.ingest(CH1_HI, &bytes(FLAT), now);
    now += window();
    assert!(bridge.close_due(now, window()).is_empty(), "same value, second publish");
}

/// A send refused on a full queue is handed back, and the same value written
/// again goes out instead of being skipped as already on the bus. PLAN-3317.01.
#[test]
fn a_refused_send_is_not_remembered_as_published() {
    let mut bridge = Bridge::new();
    let mut now = Instant::now();
    bridge.ingest(CH1_HI, &bytes(FLAT), now);
    now += window();
    let out = bridge.close_due(now, window());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].source, CH1_HI);
    bridge.not_published(&out[0].source, &out[0].payload);
    bridge.ingest(CH1_HI, &bytes(FLAT), now);
    now += window();
    assert_eq!(bridge.close_due(now, window()).len(), 1, "the refused value was skipped as a rewrite");
}

#[test]
fn traffic_this_bridge_does_not_answer_for_is_dropped_at_the_topic() {
    let mut bridge = Bridge::new();
    let now = Instant::now();
    assert!(!bridge.ingest("SPOG/system/presence/a1b2c3d4", &bytes(FLAT), now));
    assert!(!bridge.ingest("SPOG/x/twists/y/params/ch1-gain", &bytes(FLAT), now));
    // A mapped topic carrying something that is not a value write.
    assert!(!bridge.ingest(CH1_HI, b"not a payload", now));
    assert!(bridge.close_due(now + window(), window()).is_empty());
}

#[test]
fn two_strips_are_two_independent_windows() {
    let mut bridge = Bridge::new();
    let start = Instant::now();
    bridge.ingest(CH1_HI, &bytes(FULL_UP), start);
    bridge.ingest(CH3_LO, &bytes(FULL_DOWN), start);
    let mut out = bridge.close_due(start + window(), window());
    out.sort_by(|a, b| a.topic.cmp(&b.topic));
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].topic, "APK.audio/Gui/DrumKit/0/eq/hiGain");
    assert_eq!(out[1].topic, "APK.audio/Gui/DrumKit/2/eq/loGain");
    assert_eq!(out[1].payload, r#"{"value":-18.0}"#);
}
