// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit tests for `discovered.rs` — the mirror, the panels and the snapshot round-trip.
//!
//! Lives beside its subject rather than inside it: `discovered.rs` is one of the
//! seven files the line-count ratchet holds shut, and a test module is not the
//! thing that ratchet exists to measure. Attached with `#[path]`, so this is
//! still `discovered::tests` and `use super::*` resolves exactly as before.

use super::*;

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

const METRO: &str = "APK.audio/System/Protocols/dante/Device/Metro16";

const METRO_PRESENCE: &str = "APK.audio/Discovery/dante/dante:Metro16";

fn metro_state() -> State {
    let mut state = State::default();
    ingest(&mut state, &format!("{METRO}/name"), "Metro16", true);
    ingest(&mut state, &format!("{METRO}/last_online"), presence::ONLINE_NOW, true);
    ingest(&mut state, &format!("{METRO}/presence_topic"), METRO_PRESENCE, true);
    state
}

fn folded(state: &State) -> Collected {
    let mut collected = state.collected.clone();
    presence_status::fold(&mut collected, state);
    collected
}

/// The link is not a column, and the document is not a row.
#[test]
fn presence_link_and_document_are_not_device_fields() {
    let mut state = metro_state();
    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":null,"lastDiscovered":"2026-09-17T06:00:00.000Z"}"#,
        true,
    );
    let row = &state.collected["dante"]["Metro16"];
    assert!(!row.contains_key("presence_topic"));
    assert_eq!(state.collected.len(), 1, "no row for the Discovery topic itself");
    assert!(state.presence.contains_key(METRO_PRESENCE));
}

/// A hunter still asserting `-1` does not outvote the tracker's offline.
#[test]
fn presence_decides_row_state_over_the_hunters_own_fields() {
    let mut state = metro_state();
    let now = unix_now();
    assert_eq!(row_state(&folded(&state)["dante"]["Metro16"], now), "online", "no document yet: hunter's -1");

    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":"2026-09-17T09:00:05.000Z","lastDiscovered":"2026-09-17T08:58:35.000Z"}"#,
        true,
    );
    let collected = folded(&state);
    let row = &collected["dante"]["Metro16"];
    assert_eq!(row_state(row, now), "offline");
    let (_, rows) = rows_for("dante", &collected["dante"], false);
    assert!(rows[0]["last_seen"].starts_with("offline since "), "{}", rows[0]["last_seen"]);

    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T10:00:00.000Z","lastOffline":"2026-09-17T09:00:05.000Z","lastDiscovered":"2026-09-17T10:00:00.000Z"}"#,
        true,
    );
    assert_eq!(row_state(&folded(&state)["dante"]["Metro16"], now), "online");
}

/// A stream row finds the presence its HOST is kept under.
#[test]
fn presence_a_stream_row_reads_its_hosts_link() {
    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/ravenna/Device/node1/Stream_A/name", "Stream A", true);
    ingest(
        &mut state,
        "APK.audio/System/Protocols/ravenna/Device/node1/presence_topic",
        "APK.audio/Discovery/ravenna/ravenna:node1",
        true,
    );
    ingest(
        &mut state,
        "APK.audio/Discovery/ravenna/ravenna:node1",
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":"2026-09-17T07:00:00.000Z","lastDiscovered":null}"#,
        true,
    );
    let collected = folded(&state);
    let row = collected["ravenna"].values().next().unwrap();
    assert_eq!(row[presence_status::STATE_FIELD], "offline");
}

/// Hidden, so a table never grows a column for the join.
#[test]
fn presence_fields_are_hidden_columns() {
    let mut state = metro_state();
    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":null,"lastDiscovered":null}"#,
        true,
    );
    let collected = folded(&state);
    let (headers, _) = rows_for("dante", &collected["dante"], false);
    assert!(headers.iter().all(|h| !h.starts_with("_presence")), "{headers:?}");
}
