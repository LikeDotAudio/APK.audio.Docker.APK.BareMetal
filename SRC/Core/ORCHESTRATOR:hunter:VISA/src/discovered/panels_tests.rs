// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `panels`: the written panel files (snapshot stamp, Agent block, golden Spectrum).

use super::*;
use crate::discovered::{ingest, State};

/// Every table carries the moment its rows were true.
///
/// Without it the browser cannot age out a snapshot's baked `_row_state`,
/// which is how `FrontEnd/api/tree.json` — a COMMITTED file — went on showing
/// a bench of instruments as green and `identified` for twelve days after
/// they were switched off.
#[test]
fn a_snapshot_is_stamped_with_when_it_was_taken() {
    let mut state = State::default();
    ingest(
        &mut state,
        "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/model",
        "34401A",
        true,
    );

    let root = std::env::temp_dir().join(format!("apkaudio-stamp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write_panels(&root, &state.collected, &state.agents, false).expect("panels written");
    let written = std::fs::read_to_string(
        root.join("FrontEnd/Gui_Frames/0_discovered/1_Lab_Instruments/DMM/DMM.json"),
    )
    .expect("DMM panel exists");
    let _ = std::fs::remove_dir_all(&root);

    let document: serde_json::Value = serde_json::from_str(&written).unwrap();
    let stamp = document["DMM"]["blocks"]["Devices"]["snapshot_at"]
        .as_u64()
        .expect("snapshot_at is a unix timestamp");

    // Written seconds ago, so it must sit inside the window the widget uses
    // to decide the rows still describe now. A zero or absent stamp is the
    // failure that matters: it reads as 1970 and ages out everything.
    let age = unix_now() - stamp as f64;
    assert!((0.0..60.0).contains(&age), "stamp is {age}s away from now");
}

/// A real panel, as the Python builder wrote it for this bench's N9340B.
///
/// Kept verbatim as the equivalence check for the port: same retained topics
/// in, same document out — including header order, which column names are
/// hidden, and how a unix `last_online` is rendered.
///
/// ONE DELIBERATE DIVERGENCE: the leading `port` column. The Rust side
/// derives a human label from the VISA resource string (`USB`, `TCP :5025`,
/// `VXI-11 (:111)`) and puts it first — see the `port_label` block above and
/// the `visa` header list. The Python builder never wrote it, so it is
/// recorded here rather than left to fail: the capture is older than the
/// column.
const GOLDEN_SPECTRUM: &str = r#"{
  "Spectrum": {
    "type": "OcaBin",
    "description": { "En": "Spectrum (scan snapshot)" },
    "behavior": { "overflow_ns": "auto" },
    "blocks": {
      "Devices": {
        "type": "OcaTable",
        "description": { "En": "Spectrum devices" },
        "topic": "APK.audio/System/Gui/Discovered/Spectrum",
        "headers": ["port", "model", "manufacturer", "serial", "firmware",
                    "resource", "status", "notes", "last_seen"],
        "data": [{
          "connected": "1",
          "port": "VXI-11 (:111)",
          "_topic_prefix": "APK.audio/System/Protocols/visa/Device/Spectrum/N9340B/Dev0",
          "device_type": "Spectrum",
          "firmware": "A.02.07",
          "last_online": "1785199667",
          "manufacturer": "Keysight Technologies",
          "model": "N9340B",
          "notes": "Handheld (100 kHz - 3 GHz)",
          "raw_idn": "Keysight Technologies,N9340B,CN03480580,A.02.07",
          "resource": "TCPIP::44.44.44.66::INSTR",
          "serial": "CN03480580",
          "status": "offline",
          "reachable": "1",
          "last_seen": "2026-07-27 20:47:47"
        }],
        "Sort": true
      }
    }
  }
}"#;

/// The two empty tables that used to look the same.
///
/// `apkaudio-ptp` has always published `Agent/state` — `unavailable` with
/// the permission error in `detail` when it could not open a socket,
/// `listening` when it opened one and heard nothing. `ingest` dropped both
/// on the floor because they are not `.../Device/...`, so the panel got an
/// empty `Devices` table either way and the Clock window had no choice but
/// to guess. It guessed "a fact about the network", and on this bench that
/// was false.
#[test]
fn an_agent_that_could_not_look_is_not_a_network_that_is_quiet() {
    let unable = {
        let mut state = State::default();
        ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/state",
               "unavailable", true);
        ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/detail",
               "UDP port 319 unavailable (permission denied)", true);
        state
    };
    let quiet = {
        let mut state = State::default();
        ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/state",
               "listening", true);
        ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/detail",
               "2 UDP port(s), L2 yes", true);
        ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/udp_blocked",
               "false", true);
        state
    };

    // Both found nothing: the device table is empty on both sides.
    assert!(unable.collected.get("ptp").is_none());
    assert!(quiet.collected.get("ptp").is_none());

    // The agent report is what tells them apart, and it survived ingest.
    assert_eq!(unable.agents["ptp"]["state"], "unavailable");
    assert!(unable.agents["ptp"]["detail"].contains("permission denied"));
    assert_eq!(quiet.agents["ptp"]["state"], "listening");
    assert_eq!(quiet.agents["ptp"]["udp_blocked"], "false");

    // And it survives all the way to the file the Clock window reads.
    let root = std::env::temp_dir()
        .join(format!("apkaudio-agent-block-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write_panels(&root, &unable.collected, &unable.agents, false)
        .expect("panels written");
    let document: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("FrontEnd/Gui_Frames/0_discovered/5_PTP/PTP.json"))
            .expect("PTP panel written"),
    )
    .expect("valid JSON");
    let _ = std::fs::remove_dir_all(&root);

    let blocks = &document["PTP"]["blocks"];
    assert!(blocks["Devices"]["data"].as_array().unwrap().is_empty(),
            "no clocks were heard, so the device table stays empty");
    let agent = blocks["Agent"]["data"].as_array().expect("an Agent block");
    let said: std::collections::BTreeMap<&str, &str> = agent
        .iter()
        .map(|row| (row["property"].as_str().unwrap(), row["value"].as_str().unwrap()))
        .collect();
    assert_eq!(said["state"], "unavailable");
    assert!(said["detail"].contains("permission denied"),
            "the reason must reach the panel, not just the verdict");
}

/// An agent that has never reported gets no block at all — the third state.
///
/// Absent, `unavailable` and `listening` are three different answers and the
/// panel is entitled to say which one it has.
#[test]
fn a_silent_agent_leaves_no_block_to_misread() {
    let root = std::env::temp_dir()
        .join(format!("apkaudio-silent-agent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write_panels(&root, &Collected::new(), &Agents::new(), false)
        .expect("panels written");
    let document: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("FrontEnd/Gui_Frames/0_discovered/5_PTP/PTP.json"))
            .expect("PTP panel written"),
    )
    .expect("valid JSON");
    let _ = std::fs::remove_dir_all(&root);
    assert!(document["PTP"]["blocks"]["Devices"].is_object());
    assert!(document["PTP"]["blocks"]["Agent"].is_null(),
            "no report is not the same as a report saying nothing");
}

#[test]
fn matches_the_panel_the_python_builder_wrote() {
    let mut state = State::default();
    let prefix = "APK.audio/System/Protocols/visa/Device/Spectrum/N9340B/Dev0";
    for (key, value) in [
        ("connected", "1"),
        ("device_type", "Spectrum"),
        ("firmware", "A.02.07"),
        ("last_online", "1785199667"),
        ("manufacturer", "Keysight Technologies"),
        ("model", "N9340B"),
        ("notes", "Handheld (100 kHz - 3 GHz)"),
        ("raw_idn", "Keysight Technologies,N9340B,CN03480580,A.02.07"),
        ("resource", "TCPIP::44.44.44.66::INSTR"),
        ("serial", "CN03480580"),
        ("status", "identified"),
        ("reachable", "1"),
    ] {
        ingest(&mut state, &format!("{prefix}/{key}"), value, true);
    }

    let root = std::env::temp_dir().join(format!("apkaudio-discovered-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write_panels(&root, &state.collected, &state.agents, false).expect("panels written");

    let written = std::fs::read_to_string(
        root.join("FrontEnd/Gui_Frames/0_discovered/1_Lab_Instruments/Spectrum/Spectrum.json"),
    )
    .expect("Spectrum panel exists at the grouped path");
    let _ = std::fs::remove_dir_all(&root);

    let mut ours: serde_json::Value = serde_json::from_str(&written).unwrap();
    let mut golden: serde_json::Value = serde_json::from_str(GOLDEN_SPECTRUM).unwrap();

    // `snapshot_at` is when this ran, so it can only be asserted as a
    // property — see `a_snapshot_is_stamped_with_when_it_was_taken`.
    ours["Spectrum"]["blocks"]["Devices"]
        .as_object_mut()
        .unwrap()
        .remove("snapshot_at");

    // `_row_state` is the one field that depends on the wall clock rather
    // than the input, so it is asserted by its own tests instead.
    // `last_seen` depends on the local timezone, which fails on UTC CI runners.
    ours["Spectrum"]["blocks"]["Devices"]["data"][0]
        .as_object_mut()
        .unwrap()
        .remove("_row_state");
    ours["Spectrum"]["blocks"]["Devices"]["data"][0]
        .as_object_mut()
        .unwrap()
        .remove("last_seen");
    golden["Spectrum"]["blocks"]["Devices"]["data"][0]
        .as_object_mut()
        .unwrap()
        .remove("last_seen");

    assert_eq!(ours, golden);
}

/// PLAN-3391.01: pointed at another tree, the write lands THERE and nothing
/// is written under the root it reads from — that root is a checkout's
/// thin-client source when the orchestrator runs from one.
#[test]
fn panels_written_into_another_tree_leave_the_read_root_alone() {
    let base = std::env::temp_dir()
        .join(format!("apkaudio-panels-into-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, into) = (base.join("checkout"), base.join("scratch"));
    std::fs::create_dir_all(&root).unwrap();

    write_panels_into(&root, &into, &Collected::new(), &Agents::new(), false)
        .expect("panels written");
    write_scan_panel(&into, &Collected::new(), 0, false).expect("scan panel written");

    let wrote_into = into.join("FrontEnd/Gui_Frames/0_discovered/5_PTP/PTP.json").is_file();
    let scan_into = into.join("FrontEnd/Gui_Frames/0_discovered/0_Scan").is_dir();
    let root_untouched = std::fs::read_dir(&root).map(|mut d| d.next().is_none()).unwrap_or(false);
    let _ = std::fs::remove_dir_all(&base);
    assert!(wrote_into, "the tables land in the named tree");
    assert!(scan_into, "and the scan panel with them");
    assert!(root_untouched, "nothing is written under the root that is only read");
}
