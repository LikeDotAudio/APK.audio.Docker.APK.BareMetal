// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Payload-vector suite — consumes the SAME vectors/payloads and
//! vectors/identity.json as the TypeScript tests, but through the
//! typify-GENERATED types: this is the codegen-fidelity proof (step 3b).

use apkaudio_contracts::agent_counters::{rates_between, AgentCounters, Sampler};
use apkaudio_contracts::device_record::{map_v40_visa_record, DeviceRecord, LegacyVisaRecordV0};
use apkaudio_contracts::heartbeat::{AgentHeartbeat, LegacyFailoverHeartbeatV0};
use apkaudio_contracts::scan_log_line::ScanLogLine;
use apkaudio_contracts::{identity, time};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn vectors_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vectors")
}

fn docs_in(rel: &str) -> Vec<(String, String)> {
    let dir = vectors_dir().join("payloads").join(rel);
    let mut out = vec![];
    for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {dir:?}: {e}")) {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") {
            out.push((
                format!("{rel}/{}", path.file_name().unwrap().to_string_lossy()),
                fs::read_to_string(&path).unwrap(),
            ));
        }
    }
    assert!(!out.is_empty(), "no vectors under {rel}");
    out
}

#[test]
fn agent_heartbeat_valid() {
    for (name, json) in docs_in("AgentHeartbeat/valid") {
        serde_json::from_str::<AgentHeartbeat>(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn agent_heartbeat_invalid() {
    for (name, json) in docs_in("AgentHeartbeat/invalid") {
        assert!(serde_json::from_str::<AgentHeartbeat>(&json).is_err(), "{name} should fail");
    }
}

#[test]
fn agent_heartbeat_legacy_named_not_v1() {
    for (name, json) in docs_in("AgentHeartbeat/legacy-v0") {
        serde_json::from_str::<LegacyFailoverHeartbeatV0>(&json)
            .unwrap_or_else(|e| panic!("{name} as v0: {e}"));
        assert!(serde_json::from_str::<AgentHeartbeat>(&json).is_err(), "{name} must not pass v1");
    }
}

#[test]
fn device_record_valid() {
    for (name, json) in docs_in("DeviceRecord/valid") {
        serde_json::from_str::<DeviceRecord>(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn device_record_invalid() {
    for (name, json) in docs_in("DeviceRecord/invalid") {
        assert!(serde_json::from_str::<DeviceRecord>(&json).is_err(), "{name} should fail");
    }
}

#[test]
fn device_record_legacy_named_not_v1() {
    for (name, json) in docs_in("DeviceRecord/legacy-v0") {
        serde_json::from_str::<LegacyVisaRecordV0>(&json)
            .unwrap_or_else(|e| panic!("{name} as v0: {e}"));
        assert!(serde_json::from_str::<DeviceRecord>(&json).is_err(), "{name} must not pass v1");
    }
}

#[test]
fn map_v40_visa_record_vectors() {
    for (name, json) in docs_in("DeviceRecord/map") {
        let doc: Value = serde_json::from_str(&json).unwrap();
        let v0: LegacyVisaRecordV0 = serde_json::from_value(doc["input"].clone())
            .unwrap_or_else(|e| panic!("{name} input: {e}"));
        let expected: DeviceRecord = serde_json::from_value(doc["expected"].clone())
            .unwrap_or_else(|e| panic!("{name} expected: {e}"));
        let got = map_v40_visa_record(&v0).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(got, expected, "{name}");
    }
}

#[test]
fn identity_and_time_vectors() {
    let v: Value =
        serde_json::from_str(&fs::read_to_string(vectors_dir().join("identity.json")).unwrap())
            .unwrap();
    for case in v["deviceId"].as_array().unwrap() {
        let input = &case["input"];
        let got = identity::device_id_for(
            input["protocol"].as_str().unwrap(),
            input["serial"].as_str(),
            input["address"].as_str(),
            input["make"].as_str(),
            input["model"].as_str(),
        );
        assert_eq!(got, case["deviceId"].as_str().unwrap(), "case {case}");
    }
    for case in v["fnv1a64"].as_array().unwrap() {
        assert_eq!(
            identity::fnv1a64(case["input"].as_str().unwrap()),
            case["hex"].as_str().unwrap()
        );
    }
    for case in v["fromUnixSeconds"].as_array().unwrap() {
        assert_eq!(
            time::from_unix_seconds(case["seconds"].as_f64().unwrap()),
            case["iso"].as_str().unwrap()
        );
    }
    // Exact equality, not an epsilon. The conversion sums whole microhertz and
    // divides once precisely so that one double is reachable from both twins;
    // a tolerance would forgive the drift this file exists to catch.
    for case in v["timeOfDayHz"].as_array().unwrap() {
        let (ms, off) = (
            case["unixMs"].as_i64().unwrap(),
            case["utcOffsetMinutes"].as_i64().unwrap(),
        );
        assert_eq!(
            time::time_of_day_micro_hz(ms, off),
            case["microHz"].as_i64().unwrap(),
            "case {case}"
        );
        assert_eq!(
            time::time_of_day_hz(ms, off),
            case["hz"].as_f64().unwrap(),
            "case {case}"
        );
    }
}

#[test]
fn agent_counters_valid() {
    for (name, json) in docs_in("AgentCounters/valid") {
        serde_json::from_str::<AgentCounters>(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn agent_counters_invalid() {
    for (name, json) in docs_in("AgentCounters/invalid") {
        assert!(serde_json::from_str::<AgentCounters>(&json).is_err(), "{name} should fail");
    }
}

/// The differencing rule, against the same two samples the TypeScript suite
/// uses. `ratesBetween` and `rates_between` must agree on WHEN THEY REFUSE,
/// which is the half of this contract that carries the honesty.
#[test]
fn agent_counters_rates_between_agrees_with_ts() {
    let a: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-ptp","at":"2026-08-29T14:00:00.000Z",
            "startedAt":"2026-08-29T14:00:00.000Z","intervalMs":10000,
            "counters":{"udpSeen":100,"l2Seen":200}}"#,
    )
    .unwrap();
    let b: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-ptp","at":"2026-08-29T14:00:10.000Z",
            "startedAt":"2026-08-29T14:00:00.000Z","intervalMs":10000,
            "counters":{"udpSeen":150,"l2Seen":200}}"#,
    )
    .unwrap();

    let rates = rates_between(&a, &b).expect("two honest samples must difference");
    assert_eq!(rates["udpSeen"], 5.0, "50 over 10s");
    assert_eq!(rates["l2Seen"], 0.0, "flat is a rate, not an absence");

    // Refusals — each one a case where a number could be drawn and must not be.
    assert!(rates_between(&b, &a).is_none(), "out of order");
    assert!(rates_between(&a, &a).is_none(), "same instant");

    let restarted: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-ptp","at":"2026-08-29T14:00:10.000Z",
            "startedAt":"2026-08-29T14:00:05.000Z","intervalMs":10000,
            "counters":{"udpSeen":3}}"#,
    )
    .unwrap();
    assert!(rates_between(&a, &restarted).is_none(), "across a restart");

    let other_agent: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-AVB-Milan","at":"2026-08-29T14:00:10.000Z",
            "startedAt":"2026-08-29T14:00:00.000Z","intervalMs":10000,
            "counters":{"udpSeen":150}}"#,
    )
    .unwrap();
    assert!(rates_between(&a, &other_agent).is_none(), "two different agents");

    // A counter that went backwards without startedAt moving is a publisher
    // bug. It is DROPPED, not drawn — and the sample's other counters survive.
    let went_backwards: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-ptp","at":"2026-08-29T14:00:10.000Z",
            "startedAt":"2026-08-29T14:00:00.000Z","intervalMs":10000,
            "counters":{"udpSeen":50,"l2Seen":300}}"#,
    )
    .unwrap();
    let rates = rates_between(&a, &went_backwards).unwrap();
    assert!(!rates.contains_key("udpSeen"), "backwards counter must be dropped");
    assert_eq!(rates["l2Seen"], 10.0, "the rest of the sample still counts");
}

/// The publisher cannot construct a dishonest sample: counters are `u64` and
/// `add`-only, and `publication()` hands back `retain = false` rather than
/// leaving that bool to the call site.
#[test]
fn sampler_publishes_non_retained_and_monotonic() {
    let mut s = Sampler::new("apkaudio-ptp", 1_788_012_000_000, 10_000).unwrap();
    s.declare("udpSeen");
    s.declare("l2Seen");
    let (topic, bytes, retain) = s.publication(1_788_012_000_000).unwrap();
    assert_eq!(topic, "APK.audio/System/Counters/apkaudio-ptp");
    assert!(!retain, "a retained counter outlives its process and lies");

    // A declared-but-unmoved counter is present at zero, so "nothing yet" is
    // distinguishable from "this agent does not count that".
    let first: AgentCounters = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(first.counters.len(), 2);

    s.add("udpSeen", 50);
    s.inc("l2Seen");
    let second = s.sample(1_788_012_010_000).unwrap();
    assert_eq!(first.started_at, second.started_at, "startedAt never moves in one process");
    let rates = rates_between(&first, &second).unwrap();
    assert_eq!(rates["udpSeen"], 5.0);
}

/// A counter key the schema forbids must be refused at sample time rather
/// than published and rejected by the consumer.
#[test]
fn sampler_refuses_a_counter_name_the_schema_forbids() {
    let mut s = Sampler::new("apkaudio-ptp", 1_788_012_000_000, 10_000).unwrap();
    s.add("udp_seen", 1);
    assert!(s.sample(1_788_012_010_000).is_err(), "snake_case key must not reach the bus");
}

/// typify does not carry numeric bounds into Rust, so `minimum: 0` on a
/// counter is enforced by zod on the CONSUMER side and by `u64` on the
/// PUBLISHER side, but not by `serde` in between. `rates_between` therefore
/// refuses a sample carrying a negative rather than dividing by it — see the
/// module docs on `agent_counters`.
#[test]
fn rates_between_refuses_a_negative_counter_serde_let_through() {
    let a: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-ptp","at":"2026-08-29T14:00:00.000Z",
            "startedAt":"2026-08-29T14:00:00.000Z","intervalMs":10000,"counters":{"udpSeen":10}}"#,
    )
    .unwrap();
    let hostile: AgentCounters = serde_json::from_str(
        r#"{"schemaVersion":1,"agent":"apkaudio-ptp","at":"2026-08-29T14:00:10.000Z",
            "startedAt":"2026-08-29T14:00:00.000Z","intervalMs":10000,"counters":{"udpSeen":-5}}"#,
    )
    .unwrap();
    assert!(rates_between(&a, &hostile).is_none(), "a negative count is not a measurement");
}

/// `unix_ms_from_iso` is the inverse this contract's differencing rests on.
#[test]
fn iso_round_trips_through_unix_ms() {
    for ms in [0_i64, 1_788_012_000_000, 1_788_012_010_123, -86_400_000] {
        assert_eq!(time::unix_ms_from_iso(&time::iso_from_unix_ms(ms)), Some(ms), "{ms}");
    }
    assert_eq!(time::unix_ms_from_iso("2026-08-29T14:00:00Z"), Some(1_788_012_000_000));
    // Not ISO-8601 at large: an offset other than Z is refused, not read as UTC.
    assert_eq!(time::unix_ms_from_iso("2026-08-29T14:00:00+02:00"), None);
    assert_eq!(time::unix_ms_from_iso("yesterday"), None);
}

/// The scan narration line. Its `level` is the field PLAN-1040.01 found riding
/// in a payload with no vocabulary anywhere — the topic grammar's `LOG_LEVELS`
/// judges a topic SEGMENT of a different family and never looked at it. These
/// two tests are the generated Rust reader held to the same corpus the zod
/// reader is, so a level added on one side fails the other side's CI.
#[test]
fn scan_log_line_valid() {
    for (name, json) in docs_in("ScanLogLine/valid") {
        serde_json::from_str::<ScanLogLine>(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn scan_log_line_invalid() {
    for (name, json) in docs_in("ScanLogLine/invalid") {
        assert!(serde_json::from_str::<ScanLogLine>(&json).is_err(), "{name} should fail");
    }
}
