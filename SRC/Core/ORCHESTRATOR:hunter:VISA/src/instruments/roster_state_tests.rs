// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `roster.rs` — state.json and the probe's finer verdict.

use super::*;

#[test]
fn the_merge_writes_state_json_beside_the_roster() {
    // `bench.json`'s own `_comment` names `state.json` and, until PLAN-947.01,
    // nothing wrote one — `ls` on the fixture's Database/ directory held only
    // the roster. This is the merge becoming the writer that comment promised.
    let temporary = std::env::temp_dir().join(format!("oa-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR",  "type": "DMM", "model": "34401A", "dev": 0},
                {"resource": "TCPIP::1.1.1.1::gpib7,11::INSTR", "type": "DMM", "model": "34401A", "dev": 1},
            ]
        })).unwrap(),
    ).unwrap();

    let live = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "TCPIP::1.1.1.1::gpib7,11::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];
    merge_roster(&temporary, &live);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(state_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "one row per resource the roster knows, not per answer");

    // The one this scan found: a live word, from the token, never "offline".
    let loud = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,11::INSTR")).unwrap();
    assert_eq!(loud["status"], json!("identified"));
    assert!(loud["checked"].as_str().is_some_and(|s| !s.is_empty()));

    // The one this scan missed: unconfirmed, not a tested absence — the
    // scan's own doc comment rules out calling a miss "offline" here.
    let quiet = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,4::INSTR")).unwrap();
    assert_eq!(quiet["status"], json!("unknown"));

    // No probe in this fixture, which is the ordinary case (a container with no
    // checkout mounted). The row carries no `detail` at all rather than a
    // placeholder word — absence is the honest form of "nobody measured".
    assert!(quiet.get("detail").is_none(), "no probe, no detail: {quiet}");

    let _ = std::fs::remove_dir_all(&temporary);
}

/// `unknown` was five situations wearing one word. The probe can tell four of
/// them apart, and this is that verdict reaching the file — PLAN-1025.01.
///
/// The stub stands in for `probe_bench_addresses.py` on purpose: the real one
/// pings the bench, so a test that ran it would assert about tonight's LAN
/// instead of about the fold. What IS asserted is the whole contract between
/// them — the script is found at the path the merge looks in, executed rather
/// than interpreted (so `and is executable` means something), its `instruments`
/// array is joined to the roster on `resource`, the verdict lands verbatim in
/// its own vocabulary, and an `identified` row is left alone.
#[test]
fn an_unknown_row_carries_the_probe_s_finer_verdict_when_the_probe_can_run() {
    let temporary = std::env::temp_dir().join(format!("oa-detail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::create_dir_all(temporary.join(".apk.scripts")).unwrap();

    // Shell, not Python: the merge EXECUTES the file, so the shebang is the
    // interpreter and the test needs no interpreter of its own.
    let probe = temporary.join(".apk.scripts/probe_bench_addresses.py");
    std::fs::write(
        &probe,
        "#!/bin/sh\ncat <<'JSON'\n{\"networks\": [\"lo:1.1.1.0/24\"], \"instruments\": [\n\
         {\"folder\": \"4_DMM/34401A_1-1-1-1-gpib7-4\", \"resource\": \"TCPIP::1.1.1.1::gpib7,4::INSTR\", \"verdict\": \"gateway-only\"},\n\
         {\"folder\": \"4_DMM/34401A_1-1-1-1-gpib7-11\", \"resource\": \"TCPIP::1.1.1.1::gpib7,11::INSTR\", \"verdict\": \"absent\"}\n]}\nJSON\n",
    ).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR",  "type": "DMM", "model": "34401A", "dev": 0},
                {"resource": "TCPIP::1.1.1.1::gpib7,11::INSTR", "type": "DMM", "model": "34401A", "dev": 1},
            ]
        })).unwrap(),
    ).unwrap();

    let live = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "TCPIP::1.1.1.1::gpib7,11::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];
    merge_roster(&temporary, &live);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(state_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();

    // The sweep missed it, and now the file says WHICH kind of miss: the
    // gateway in front of it answered and the instrument behind it did not.
    // That is a different next action from `absent`, and telling those two
    // apart is the whole of this plan.
    let quiet = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,4::INSTR")).unwrap();
    assert_eq!(quiet["status"], json!("unknown"), "status stays the token's word");
    assert_eq!(quiet["detail"], json!("gateway-only"), "the probe's verdict, verbatim");

    // Answered by a VISA transaction this pass. The probe's `absent` for the
    // same resource is the weaker measurement and must not be written beside a
    // stronger one it contradicts.
    let loud = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,11::INSTR")).unwrap();
    assert_eq!(loud["status"], json!("identified"));
    assert!(loud.get("detail").is_none(), "an identified row takes no second verdict: {loud}");

    let _ = std::fs::remove_dir_all(&temporary);
}
