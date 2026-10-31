// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! ESP32 boards present a panel built from the DATA.ESP32 manifests.

use super::*;

const ONLINE: &str = r#"[{"node":"A0B1C2D3E4F5","key":"status","value":"online","unit":"","quality":"good","last_seen":"2026-10-31T00:00:00Z"},{"node":"A0B1C2D3E4F5","key":"firmware","value":"0.3.0"}]"#;
const WILL: &str = r#"[{"node":"A0B1C2D3E4F5","key":"status","value":"offline","quality":"last_will"}]"#;

fn heartbeat(node: &str) -> String {
    format!("{}/{node}/{HEARTBEAT_MODULE}", *ROOT)
}

#[test]
fn the_heartbeat_topic_names_the_node_and_nothing_else_does() {
    assert_eq!(ROOT.as_str(), "APK.audio/System/BareMetal/ESP32");
    assert_eq!(heartbeat_node(&heartbeat("A0B1C2D3E4F5")), Some("A0B1C2D3E4F5"));
    assert_eq!(heartbeat_node(&format!("{}/A0B1C2D3E4F5/time/uptime", *ROOT)), None);
    assert_eq!(heartbeat_node("APK.audio/System/BareMetal/PI/x/identity/heartbeat"), None);
    assert_eq!(HEARTBEAT_SUBSCRIPTION.as_str(), "APK.audio/System/BareMetal/ESP32/+/identity/heartbeat");
}

#[test]
fn online_offline_and_a_retraction_are_read_off_the_status_row() {
    assert_eq!(heartbeat_online(ONLINE), Some(true));
    assert_eq!(heartbeat_online(WILL), Some(false));
    assert_eq!(heartbeat_online(""), Some(false), "an emptied retained topic is a board gone");
    assert_eq!(heartbeat_online(r#"[{"key":"firmware","value":"0.3.0"}]"#), None);
    assert_eq!(heartbeat_online("not json"), None);
}

#[test]
fn only_a_change_of_liveness_asks_for_a_rebuild() {
    let topic = heartbeat("0011TESTNODE");
    assert!(observe(&topic, ONLINE), "first sighting");
    assert!(!observe(&topic, ONLINE), "a repeat beat changes nothing");
    assert!(online_nodes().contains(&"0011TESTNODE".to_string()));
    assert!(observe(&topic, WILL), "the Last Will");
    assert!(!online_nodes().contains(&"0011TESTNODE".to_string()));
    assert!(!observe("APK.audio/System/Protocols/visa/x", ONLINE));
}

#[test]
fn the_panel_fills_the_node_into_every_topic_and_keeps_the_frame_paths() {
    let manifests = vec![
        ("ESP32.json".to_string(), r#"{"ESP32":{"type":"OcaBin","phase":"planned","topic":"APK.audio/System/BareMetal/ESP32/{node}"}}"#.to_string()),
        ("IDENTITY/Heartbeat/Heartbeat.json".to_string(),
         r#"{"Heartbeat":{"type":"OcaBin","phase":"live","blocks":{"Telemetry":{"type":"OcaTable","topic":"APK.audio/System/BareMetal/ESP32/{node}/identity/heartbeat"}}}}"#.to_string()),
    ];
    let doc = panel_document("A0B1C2D3E4F5", &manifests);
    assert_eq!(doc["key"], "ESP32-A0B1C2D3E4F5");
    assert_eq!(doc["device"]["topic"], "APK.audio/System/BareMetal/ESP32/A0B1C2D3E4F5");
    let frames = doc["placements"][0]["frames"].as_array().unwrap();
    assert_eq!(doc["placements"][0]["at"], "Device_Consoles");
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[1]["path"], "IDENTITY/Heartbeat/Heartbeat.json");
    assert_eq!(frames[1]["content"]["Heartbeat"]["blocks"]["Telemetry"]["topic"],
               "APK.audio/System/BareMetal/ESP32/A0B1C2D3E4F5/identity/heartbeat");
    assert!(!doc.to_string().contains("{node}"));
}

#[test]
fn only_live_modules_and_the_overview_are_presented() {
    let base = std::env::temp_dir().join(format!("apk-esp32-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for (rel, phase) in [("ESP32.json", "planned"), ("A/Live/Live.json", "live"),
                         ("A/Planned/Planned.json", "planned"), ("target/x/Live.json", "live")] {
        let path = base.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!(r#"{{"M":{{"type":"OcaBin","phase":"{phase}"}}}}"#)).unwrap();
    }
    let paths: Vec<String> = live_manifests(&base).into_iter().map(|(p, _)| p).collect();
    assert_eq!(paths, vec!["A/Live/Live.json".to_string(), "ESP32.json".to_string()]);
    let _ = std::fs::remove_dir_all(&base);
}

/// The real DATA.ESP32 tree: every module the firmware publishes (its
/// `bus_topics.h` modules) is in the panel. Reads another repository, so opt-in.
#[cfg(feature = "monorepo-parity")]
#[test]
fn the_shipped_manifests_cover_what_the_firmware_publishes() {
    let dir = crate::compiled_repository_root().unwrap().join("PODS/POD.THICK/DATA/DATA.ESP32/SRC");
    let doc = panel_document("A0B1C2D3E4F5", &live_manifests(&dir));
    let text = doc.to_string();
    for module in ["identity/heartbeat", "time/uptime", "network/wifi_station", "diagnostics/heap_and_task_monitor"] {
        assert!(text.contains(&format!("ESP32/A0B1C2D3E4F5/{module}")), "{module} has no table in the panel");
    }
}
