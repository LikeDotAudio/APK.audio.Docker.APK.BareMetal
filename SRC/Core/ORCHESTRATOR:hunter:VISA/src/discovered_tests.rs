// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit tests for `discovered.rs` — the mirror, the panels and the snapshot round-trip.
//!
//! Lives beside its subject rather than inside it: `discovered.rs` is one of the
//! seven files the line-count ratchet holds shut, and a test module is not the
//! thing that ratchet exists to measure. Attached with `#[path]`, so this is
//! still `discovered::tests` and `use super::*` resolves exactly as before.

use super::*;

fn fields(pairs: &[(&str, &str)]) -> Fields {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[test]
fn visa_topic_becomes_a_row_with_its_write_prefix() {
    let mut state = State::default();
    for (topic, payload) in [
        ("APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/model", "34401A"),
        ("APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/serial", "MY123"),
        // Write/Read are command topics, not fields.
        ("APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write", "MEAS?"),
    ] {
        ingest(&mut state, topic, payload, true);
    }
    let row = &state.collected["DMM"]["34401A (Dev0)"];
    assert_eq!(row["model"], "34401A");
    assert_eq!(row["serial"], "MY123");
    assert!(!row.contains_key("Write"));
    assert_eq!(
        row["_topic_prefix"],
        "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0"
    );
}

/// A PlayStation reaches the Discovered table and can therefore have a console.
///
/// THE REGRESSION THIS EXISTS FOR: `ingest`'s protocol match ends in `_ => {}`,
/// so a family it does not name is dropped in total silence — no row, no
/// `_topic_prefix`, and so nothing for `devices_from_collected` to build a
/// console out of. `playstation` was missing from the passthrough arm while its
/// agent published all 29 fields correctly and its panel was authored and
/// declared. Measured on the bench: 184 discovered rows across 25 families and
/// not one of them the PS5 that was sitting there answering every poll.
///
/// The topic shape below is verbatim from the live broker.
#[test]
fn a_playstation_becomes_a_row_with_its_topic_prefix() {
    let mut state = State::default();
    for (topic, payload) in [
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/device", "PS5-760"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/model", "PlayStation 5"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/address", "44.44.44.157"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/power", "on"),
        ("APK.audio/System/Protocols/playstation/Device/B41F4D477C99/remote_play", "ready (RP 1.0)"),
    ] {
        ingest(&mut state, topic, payload, true);
    }

    let row = &state.collected["playstation"]["B41F4D477C99"];
    assert_eq!(row["device"], "PS5-760");
    assert_eq!(row["model"], "PlayStation 5");
    assert_eq!(row["power"], "on");
    // The field that decides whether it can have a console at all.
    assert_eq!(
        row["_topic_prefix"],
        "APK.audio/System/Protocols/playstation/Device/B41F4D477C99"
    );
}

#[test]
fn ptp_segment_splits_from_the_right() {
    let mut state = State::default();
    // The clock id contains both colons and dashes, which is why this splits
    // from the right rather than the left.
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Device/00:1d:c1:ff-fe-02-3/role", "master", true);
    assert!(state.collected["ptp"].contains_key("00:1d:c1:ff-fe-02 port 3 (domain 3)") == false);
    // Only a trailing `d<domain>` segment is treated as structured.
    assert!(state.collected["ptp"].contains_key("00:1d:c1:ff-fe-02-3"));

    ingest(&mut state, "APK.audio/System/Protocols/ptp/Device/00:1d:c1:ff-fe-02-1-d0/role", "slave", true);
    assert!(state.collected["ptp"].contains_key("00:1d:c1:ff-fe-02 port 1 (domain 0)"));
}

#[test]
fn missing_connected_is_not_offline() {
    // A DNS-SD row has no `connected` field at all; treating absence as false
    // marked every live service red.
    let now = 1_000_000.0;
    let fresh = fields(&[("last_online", &format!("{}", now - 10.0))]);
    assert_eq!(row_state(&fresh, now), "online");

    let stale = fields(&[("last_online", &format!("{}", now - 3600.0))]);
    assert_eq!(row_state(&stale, now), "offline");

    // No timestamp is 'unknown', not 'offline' — colouring it red would
    // assert more than we know.
    assert_eq!(row_state(&fields(&[("model", "x")]), now), "unknown");

    // An explicit negative overrides a fresh timestamp.
    let mut probed = fields(&[("last_online", &format!("{}", now))]);
    probed.insert("connected".into(), "0".into());
    assert_eq!(row_state(&probed, now), "offline");

    // As does the heartbeat's verdict.
    let mut unreachable = fields(&[("last_online", &format!("{}", now))]);
    unreachable.insert("reachable".into(), "false".into());
    assert_eq!(row_state(&unreachable, now), "offline");
}

/// The agent's own present-tense claim outranks every age calculation.
///
/// This is the whole point of the sentinel: an agent holds the device's
/// `valid_time`, its mDNS lease or its probe result first-hand and retracts the
/// subtree when that lapses, so a `-1` still on the broker means a device
/// somebody can currently see. Inferring the same thing from a timestamp's age
/// forced every hunter to restamp `last_online` on every announcement, which is
/// what made them republish their whole attribute set every few seconds.
#[test]
fn the_online_sentinel_beats_the_age_window() {
    let now = 1_000_000.0;
    // No amount of elapsed time makes a present-tense claim stale — there is no
    // timestamp in it to go stale.
    let here = fields(&[("last_online", "-1"), ("online_since", "1")]);
    assert_eq!(row_state(&here, now), "online");

    // The spellings a retained topic can hand back all read the same way.
    assert_eq!(row_state(&fields(&[("last_online", "-1.0")]), now), "online");
    assert_eq!(row_state(&fields(&[("last_online", " -1 ")]), now), "online");

    // But an explicit negative from something that MEASURES still wins: VISA
    // keeps the row and flips `reachable`, and that is a fact, not an age.
    let mut unreachable = fields(&[("last_online", "-1")]);
    unreachable.insert("reachable".into(), "0".into());
    assert_eq!(row_state(&unreachable, now), "offline");

    let mut disconnected = fields(&[("last_online", "-1")]);
    disconnected.insert("connected".into(), "0".into());
    assert_eq!(row_state(&disconnected, now), "offline");

    // And an unreadable payload is still `unknown`, not presence.
    assert_eq!(row_state(&fields(&[("last_online", "-")]), now), "unknown");
}

/// A live row must beat a ghost, and `-1` sorts BELOW every real timestamp.
///
/// The ghost is by definition the spelling that stopped being updated, so it is
/// the one still carrying a big number. Comparing the raw field would hand the
/// seat to exactly the row this function exists to drop.
#[test]
fn a_present_tense_row_outranks_a_stale_stamp_of_the_same_device() {
    let identity = |last_online: &str, since: &str, note: &str| {
        fields(&[
            ("addresses", "44.44.44.150"),
            ("model_id", "AppleTV6,2"),
            ("last_online", last_online),
            ("online_since", since),
            ("notes", note),
        ])
    };
    // Ghost first in block order, so keeping it would be the silent default.
    let rows = vec![
        identity("9999999999", "", "ghost"),
        identity("-1", "1788436572", "live"),
    ];
    let kept = collapse_by_identity(rows);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].get("notes").map(String::as_str), Some("live"));

    // Two live rows for one box fall back to which spell started later.
    let both_live = vec![
        identity("-1", "1000", "older spell"),
        identity("-1", "2000", "newer spell"),
    ];
    let kept = collapse_by_identity(both_live);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].get("notes").map(String::as_str), Some("newer spell"));
}

/// `last_seen` for a device that never stopped being seen is not a date.
#[test]
fn last_seen_says_since_when_for_a_device_that_is_still_here() {
    let now = unix_now();
    let mut blocks = Blocks::new();
    blocks.insert(
        "avb-1".to_string(),
        fields(&[
            ("entity_id", "00:0A:92:FF:FE:01:56:A3"),
            ("last_online", "-1"),
            ("online_since", &format!("{}", now as u64 - 15_120)),
        ]),
    );
    let (_headers, rows) = rows_for("avb", &blocks, false);
    let seen = rows[0].get("last_seen").expect("last_seen is derived");
    assert!(seen.starts_with("since "), "got {seen}");
    assert!(seen.ends_with("(4h 12m)"), "got {seen}");
    assert_eq!(rows[0].get("_row_state").map(String::as_str), Some("online"));

    // Presence with no readable arrival is still honest rather than blank.
    let mut bare = Blocks::new();
    bare.insert("avb-2".to_string(), fields(&[("last_online", "-1")]));
    let (_h, rows) = rows_for("avb", &bare, false);
    assert_eq!(rows[0].get("last_seen").map(String::as_str), Some("online now"));

    // A real stamp still renders as the date it always did.
    let mut stamped = Blocks::new();
    stamped.insert("visa-1".to_string(), fields(&[("last_online", "1785199667")]));
    let (_h, rows) = rows_for("visa", &stamped, false);
    let seen = rows[0].get("last_seen").expect("last_seen is derived");
    assert!(seen.starts_with("2026-"), "got {seen}");
}

#[test]
fn preferred_columns_lead_and_hidden_ones_never_appear() {
    let mut blocks = Blocks::new();
    // Stamped from the current clock, not a literal: `rows_for` classifies
    // against wall-clock now, so a baked-in timestamp makes the row's state
    // depend on the date the test is run.
    let now = unix_now();
    blocks.insert(
        "34401A (Dev0)".to_string(),
        fields(&[
            ("serial", "MY123"),
            ("model", "34401A"),
            ("zzz_extra", "1"),
            ("_topic_prefix", "x"),
            ("connected", "1"),
            ("last_online", &format!("{now}")),
        ]),
    );
    let (headers, rows) = rows_for("DMM", &blocks, false);

    // Preferred order first, then whatever is left alphabetically.
    assert_eq!(headers[0], "model");
    assert_eq!(headers[1], "serial");
    assert_eq!(headers.last().unwrap(), "zzz_extra");
    // last_seen is derived from last_online and IS a column.
    assert!(headers.contains(&"last_seen".to_string()));
    // The hidden set never becomes a column…
    for hidden in HIDDEN_COLUMNS {
        assert!(!headers.contains(&hidden.to_string()), "{hidden} leaked into headers");
    }
    // …but is still carried in the row for the widget's own use.
    assert_eq!(rows[0]["_topic_prefix"], "x");
    assert_eq!(rows[0]["_row_state"], "online");
}

/// One Apple TV that the broker still holds under two names is one row.
///
/// The measured case, not an invented one: this bench's `appletv` snapshot
/// carries `…/Device/Living_Room` (last online 2026-08-27) beside
/// `…/Device/Living-Room_local` (2026-08-29), same `44.44.44.150`, same
/// `AppleTV5,3`. The retained key the agent no longer writes is the one
/// that has to go, and the row that survives has to be the live one, or
/// `GO` opens a console whose topics nothing publishes to any more.
#[test]
fn one_apple_tv_under_two_retained_names_is_one_row() {
    let now = unix_now();
    let mut blocks = Blocks::new();
    blocks.insert(
        "Living Room".to_string(),
        fields(&[
            ("device", "Living Room"),
            ("addresses", "44.44.44.150"),
            ("model_id", "AppleTV5,3"),
            ("_topic_prefix", "APK.audio/System/Protocols/appletv/Device/Living_Room"),
            ("last_online", &format!("{}", now - 172_800.0)),
        ]),
    );
    blocks.insert(
        "Living-Room local".to_string(),
        fields(&[
            ("device", "Living Room"),
            ("addresses", "44.44.44.150"),
            ("model_id", "AppleTV5,3"),
            ("_topic_prefix", "APK.audio/System/Protocols/appletv/Device/Living-Room_local"),
            ("last_online", &format!("{now}")),
        ]),
    );
    // A second, real box on the same model must NOT be swallowed with it.
    blocks.insert(
        "Bedroom".to_string(),
        fields(&[
            ("device", "Bedroom"),
            ("addresses", "44.44.44.151"),
            ("model_id", "AppleTV5,3"),
            ("last_online", &format!("{now}")),
        ]),
    );

    let (_headers, rows) = rows_for("appletv", &blocks, false);
    assert_eq!(rows.len(), 2, "one Apple TV per box, not one per retained name");

    let living = rows.iter().find(|r| r["device"] == "Living Room").unwrap();
    assert_eq!(
        living["_topic_prefix"],
        "APK.audio/System/Protocols/appletv/Device/Living-Room_local",
        "the row that survives is the one still being written to"
    );
    assert_eq!(living["_row_state"], "online");
    assert!(rows.iter().any(|r| r["device"] == "Bedroom"));

    // A row with no identity to compare on is never merged on a guess.
    let mut nameless = Blocks::new();
    nameless.insert("a".to_string(), fields(&[("device", "one")]));
    nameless.insert("b".to_string(), fields(&[("device", "two")]));
    let (_h, kept) = rows_for("appletv", &nameless, false);
    assert_eq!(kept.len(), 2);

    // And no other category is touched by the rule.
    let (_h, dmms) = rows_for("DMM", &blocks, false);
    assert_eq!(dmms.len(), 3);
}

/// The watcher republishes on a CHANGED fingerprint, so a fingerprint that
/// cannot change is a watcher that never publishes again.
///
/// It regressed to exactly that: the states map is tuple-keyed, serde_json
/// refuses tuple keys, and the error was swallowed into an empty string. The
/// symptom was not an error anywhere — it was Discovered tables frozen at the
/// moment the orchestrator started, showing instruments as `identified` with
/// a days-old `last_seen` long after they had been switched off.
#[test]
fn the_watch_fingerprint_moves_when_a_device_does() {
    let mut collected = Collected::new();
    let mut blocks = Blocks::new();
    blocks.insert("34401A (Dev0)".to_string(), fields(&[("model", "34401A")]));
    collected.insert("DMM".to_string(), blocks);

    let online = device_states(&collected, false);
    let mut offline = online.clone();
    for state in offline.values_mut() {
        *state = "offline";
    }

    // No agents in this fixture: this test is about a DEVICE going offline, and
    // the hunters half has its own.
    let no_agents = Agents::new();
    let a = watch_fingerprint(&collected, &no_agents, &online).expect("fingerprint must compute");
    let b = watch_fingerprint(&collected, &no_agents, &offline).expect("fingerprint must compute");

    // An empty token compares equal to every other empty token, which is the
    // precise shape of the freeze — assert against it by name.
    assert!(!a.is_empty(), "fingerprint collapsed to the empty string");
    assert_eq!(a, watch_fingerprint(&collected, &no_agents, &online).unwrap(), "unstable when nothing moved");
    assert_ne!(a, b, "a device going offline must change the fingerprint");
}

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

#[test]
fn a_scan_in_progress_makes_every_row_provisional() {
    let mut blocks = Blocks::new();
    blocks.insert("a".to_string(), fields(&[("last_online", "99999999999")]));
    let (_, rows) = rows_for("DMM", &blocks, true);
    assert_eq!(rows[0]["_row_state"], "unknown");
}

#[test]
fn the_manufacturer_sits_next_to_the_address_it_decodes() {
    // A PTP clock id IS a MAC (EUI-64), and `vendor` is the OUI decoded. A
    // manufacturer name that sorts into the alphabetical tail lands three
    // screens right of the address it explains, which is how it went
    // unnoticed for as long as it did.
    let mut blocks = Blocks::new();
    blocks.insert(
        "a".to_string(),
        fields(&[
            ("clock_id", "00:07:F5:FF:FE:00:54:72"),
            ("vendor", "Bosch Security Systems"),
            ("port", "1"),
            ("role", "grandmaster"),
        ]),
    );
    let (headers, _) = rows_for("ptp", &blocks, false);
    assert_eq!(headers[0], "clock_id");
    assert_eq!(headers[1], "vendor");
}

#[test]
fn every_family_with_its_own_columns_is_routed_to_them() {
    // These five were defined but unreachable: family_of sent them to the
    // VISA list, which names none of their fields, so every column fell
    // through to the alphabetical tail.
    for (category, first) in [
        ("printers", "printer"),
        ("appletv", "device"),
        ("nmos", "service"),
        ("dante", "device"),
        ("dante_channels", "channel"),
    ] {
        assert_eq!(family_of(category), category, "{category} was not routed to itself");
        assert_eq!(
            super::families::columns_for(category).first().map(String::as_str),
            Some(first),
            "{category} has no column order of its own"
        );
    }
    // Anything unrecognised is a bench instrument, and gets the VISA order.
    assert_eq!(family_of("DMM"), "visa");
    assert_eq!(family_of("cast_Speaker"), "chromecast");
}

#[test]
fn categories_land_in_the_right_tab_group() {
    // Network discoveries are named explicitly…
    assert_eq!(group_for("ravenna"), "4_Audio_Over_IP");
    assert_eq!(group_for("printers"), "12_Other");
    assert_eq!(group_for("cast_Speaker"), "10_Google and Apple");
    // …and anything left came off the bench, including instrument types
    // nobody has added to a list yet.
    assert_eq!(group_for("DMM"), "1_Lab_Instruments");
    assert_eq!(group_for("SomeNewInstrumentType"), "1_Lab_Instruments");
    // PTP is promoted out of the groups entirely.
    assert_eq!(top_level_tab("ptp"), Some(("5_PTP", "PTP")));
    assert_eq!(top_level_tab("DMM"), None);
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

#[test]
fn only_a_live_truthy_clear_empties_the_mirror() {
    let seeded = || {
        let mut state = State::default();
        ingest(
            &mut state,
            "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/model",
            "34401A",
            true,
        );
        assert!(!state.collected.is_empty());
        state
    };

    // A live press wipes it.
    let mut state = seeded();
    ingest(&mut state, CLEAR_TOPIC, "1", false);
    assert!(state.collected.is_empty());

    // A RETAINED replay must not. The browser leaves one on this topic, so
    // every reconnect would otherwise empty the mirror — and an empty mirror
    // prunes every tab off disk.
    let mut state = seeded();
    ingest(&mut state, CLEAR_TOPIC, "1", true);
    assert!(!state.collected.is_empty(), "retained Clear wiped the mirror");

    // Nor may a falsey payload. `{"value":0}` is the button at rest — and is
    // exactly what sits retained on this bench's broker.
    let mut state = seeded();
    ingest(&mut state, CLEAR_TOPIC, r#"{"value":0}"#, false);
    assert!(!state.collected.is_empty(), "falsey Clear wiped the mirror");
}

#[test]
fn an_address_less_snapshot_row_is_dropped_rather_than_named_after_its_index() {
    // The loader used to key a row on `cat_entry.len()` when it carried none of
    // `IDENTITY_FIELDS`. `dev_10` means "the tenth thing in this category last
    // time": it is not an address, was never on a bus, and it travelled
    // downstream as a `resource` into `Core/Database/bench.json`, which put 54
    // invented instruments on the bench roster (PLAN-207.01).
    let root = std::env::temp_dir().join(format!("apkaudio-addressless-{}", std::process::id()));
    let directory = root.join("FrontEnd/Gui_Frames/0_discovered/1_Lab_Instruments/DMM");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&directory).expect("snapshot directory");
    std::fs::write(
        directory.join("DMM.json"),
        r#"{"DMM":{"blocks":{
            "Devices":{"data":[
                {"resource":"TCPIP::44.44.44.111::INSTR","model":"34401A"},
                {"_row_state":"online","reading":"1.0"}
            ]},
            "Agent":{"data":[{"property":"state","value":"idle"}]}
        }}}"#,
    )
    .expect("snapshot written");

    let mut state = State::default();
    load_snapshots_from_disk(&root, &mut state);
    let _ = std::fs::remove_dir_all(&root);

    let dmm = &state.collected["DMM"];
    assert_eq!(dmm.len(), 1, "only the addressable row is admitted");
    assert!(dmm.contains_key("TCPIP::44.44.44.111::INSTR"));
    assert!(
        !dmm.keys().any(|k| k.starts_with("dev_")),
        "a synthesised key reached the mirror: {:?}",
        dmm.keys().collect::<Vec<_>>()
    );
}

// ── The hunters fleet table ──────────────────────────────────────────────────

/// The frame the Hunters panel is drawn from, read at COMPILE TIME rather than
/// resolved at run time.
///
/// Five tests in this crate reach a sibling tree by counting `..` from
/// `CARGO_MANIFEST_DIR`, and all five fail today: the move under `APK:DOCKERS/`
/// put `APK:FrontEnd` and `APK:Softapps` beneath a different container root, so
/// four-parents-up stopped naming the repository and started naming
/// `APK:BareMetal`. `include_str!` cannot rot that way — the next folder
/// rename is a build error here rather than a panic on somebody's full run.
const HUNTERS_FRAME: &str = include_str!(
    "../../../../../../POD:THIN/web:Frontend-Assets/SRC/FrontEnd/Gui_Frames/5_Protocols/0_Hunters/hunters.json"
);

/// The cold-start copy the shell serves before the bus answers.
///
/// `build_os_manifests.py` inlines every frame's text into a tree snapshot, and
/// its content half is ADVISORY BY DESIGN — some inlines are stale through no
/// pushed commit, and blocking thirteen sessions on that is a check nobody
/// would keep. This one table is held to it anyway, because a stale inline here
/// is what the panel shows for the second before the retained value lands.
const PROTOCOLS_TREE: &str =
    include_str!("../../../../../../POD:THIN/OS/system/trees/Protocols.json");

/// The `content` the frame tree inlined for one frame, found by the path it
/// filed it under rather than by position — the tree is regenerated from a walk
/// and its ordering is not a contract.
fn inlined_frame<'a>(node: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    if node["path"] == path {
        return node.get("content");
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| inlined_frame(child, path))
}

/// One table, four statements of it, held together in both directions.
///
/// `OcaTable` resolves a header to a row key by exact match and draws a header
/// it has no key for as an EMPTY CELL — no error, no log line, and it reads as
/// an agent that did not report. So a renamed column is shipped, not caught,
/// and the four places that name these columns can each drift alone:
///
///   PIVOT     `build_hunter_rows` — the keys the bus actually carries.
///   FRAME     `hunters.json` `headers` — the columns the panel draws.
///   TOPIC     `hunters.json` `topic` vs `HUNTERS_TOPIC` — the frame must
///             subscribe to what `publish_live_tables` retains, or the table is
///             permanently empty and nothing anywhere says why.
///   SNAPSHOT  `APK:OS/system/trees/Protocols.json` — the inlined cold-start
///             copy of the frame.
///
/// Both directions, because they are different failures: a header with no key
/// is a column that can only ever be blank, and a key with no header is a fact
/// the pivot computes that nothing ever shows.
///
/// The column is `finding` rather than `detail`: it answers what the agent
/// FOUND or why it found nothing, and `detail` is the leaf's name on the bus,
/// not the question. That is a naming decision this test now pins on all four.
#[test]
fn the_hunters_frame_topic_snapshot_and_pivot_agree_on_every_column() {
    let frame: serde_json::Value =
        serde_json::from_str(HUNTERS_FRAME).expect("hunters.json is not valid JSON");
    let table = &frame["Hunters"]["blocks"]["Hunters"];
    assert_eq!(
        table["type"], "OcaTable",
        "hunters.json no longer holds the table this test ties the pivot to"
    );

    assert_eq!(
        table["topic"].as_str(),
        Some(HUNTERS_TOPIC),
        "the frame subscribes to a topic the orchestrator does not publish"
    );

    let headers: Vec<&str> = table["headers"]
        .as_array()
        .expect("the table declares no `headers` array")
        .iter()
        .map(|header| header.as_str().expect("a header is not a string"))
        .collect();
    assert!(!headers.is_empty(), "a table with no headers draws nothing");

    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/state", "listening", true);
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/detail", "2 UDP port(s), L2 yes", true);
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/interface", "enp5s0f0", true);

    let rows = build_hunter_rows(&state.agents);
    assert_eq!(rows.len(), 1, "one row per agent, not one per fact");

    for header in &headers {
        assert!(
            rows[0].contains_key(*header),
            "column `{header}` has no key in the row the pivot builds — it can only draw blank"
        );
    }
    // `_row_state` is the widget's three-value colour, derived here and
    // deliberately not a column. Everything else must be one.
    for key in rows[0].keys() {
        assert!(
            headers.contains(&key.as_str()) || key == "_row_state",
            "the pivot writes `{key}`, which hunters.json declares no column for"
        );
    }

    assert_eq!(rows[0]["agent"], "ptp");
    assert_eq!(rows[0]["state"], "listening");
    assert_eq!(rows[0]["interface"], "enp5s0f0");
    assert_eq!(rows[0]["finding"], "2 UDP port(s), L2 yes");

    let tree: serde_json::Value =
        serde_json::from_str(PROTOCOLS_TREE).expect("Protocols.json is not valid JSON");
    let inlined = inlined_frame(&tree, "Protocols/0_Hunters/hunters.json")
        .expect("the frame tree carries no node for hunters.json");
    assert_eq!(
        inlined, &frame,
        "APK:OS/system/trees/Protocols.json inlines a stale copy of hunters.json — \
         rebuild it with `python3 .apk.scripts/build_os_manifests.py`"
    );
}

/// One row per AGENT — the pivot the per-family `Agent` block cannot do.
///
/// The property/value block answers "what did the ptp agent say"; this answers
/// "which agents are hunting". The distinction is the whole reason the table
/// exists, and it is one `.map()` away from silently becoming the other.
#[test]
fn the_fleet_table_is_one_row_per_agent_not_one_per_fact() {
    let mut state = State::default();
    for (proto, word) in [("ptp", "listening"), ("avb", "listening"), ("dnssd", "unavailable")] {
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/state"), word, true);
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/detail"), "x", true);
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/interface"), "eth0", true);
    }
    let rows = build_hunter_rows(&state.agents);
    assert_eq!(rows.len(), 3, "three agents, nine facts, three rows");
    let agents: Vec<&str> = rows.iter().map(|r| r["agent"].as_str()).collect();
    assert_eq!(agents, ["avb", "dnssd", "ptp"], "BTreeMap order, so the table does not churn");
}

/// The colour is derived from the contract's vocabulary, and `partial` is amber.
///
/// `partial` was added to `AgentState` precisely because a half-open capture is
/// neither of the other two; collapsing it to `online` or `offline` here would
/// undo that at the only place a reader sees it.
#[test]
fn partial_is_amber_and_an_unadmitted_word_is_shown_as_itself() {
    let mut state = State::default();
    for (proto, word) in [
        ("ptp", "listening"),
        ("avb", "partial"),
        ("dnssd", "unavailable"),
        // A publisher that did not go through `agent_state.rs`.
        ("rogue", "up"),
    ] {
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/state"), word, true);
    }
    let rows = build_hunter_rows(&state.agents);
    let by_agent: std::collections::BTreeMap<&str, &Fields> =
        rows.iter().map(|r| (r["agent"].as_str(), r)).collect();

    assert_eq!(by_agent["ptp"]["_row_state"], "online");
    assert_eq!(by_agent["avb"]["_row_state"], "unknown", "partial is amber, not green");
    assert_eq!(by_agent["dnssd"]["_row_state"], "offline");

    // The word itself is never rewritten, so an undeclared publisher is visible
    // as an undeclared publisher rather than as ordinary bad news.
    assert_eq!(by_agent["rogue"]["state"], "up");
    assert_eq!(by_agent["rogue"]["_row_state"], "unknown");
}

/// An agent that names no interface leaves the cell EMPTY, never stale.
///
/// `agent_state.rs` clears the retained `interface` topic by publishing an
/// empty payload; the pivot must reproduce that as an empty cell rather than
/// omitting the key, or `OcaTable` has nothing to overwrite the previous row
/// with. `dnssd` is the real case: `mdns_sd` browses whatever it can join and
/// does not report which.
#[test]
fn an_agent_that_names_no_interface_gets_an_empty_cell() {
    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/dnssd/Agent/state", "listening", true);
    ingest(&mut state, "APK.audio/System/Protocols/dnssd/Agent/detail",
           "browsing _services._dns-sd._udp.local.", true);

    let rows = build_hunter_rows(&state.agents);
    assert_eq!(rows[0]["interface"], "", "absent, not missing");
    assert!(rows[0].contains_key("interface"));
}

/// A hunter changing state alone must move the watcher's fingerprint.
///
/// The watcher republishes only when the fingerprint changes, and until the
/// hunters table existed the token covered devices only. On a steady bench —
/// the normal case — an agent could go from `listening` to `unavailable` and
/// the one table whose purpose is to say so would never be republished.
#[test]
fn an_agent_state_change_alone_moves_the_watch_fingerprint() {
    let devices = Collected::new();
    let states = BTreeMap::new();

    let mut before = Agents::new();
    before.insert("ptp".to_string(), fields(&[("state", "listening")]));
    let mut after = Agents::new();
    after.insert("ptp".to_string(), fields(&[("state", "unavailable")]));

    assert_ne!(
        watch_fingerprint(&devices, &before, &states),
        watch_fingerprint(&devices, &after, &states),
        "no devices moved, and the table still has to be republished"
    );
}

/// The hunters table publishes where the AUTHORED live tables publish.
///
/// `System/Gui/Discovered` is not admitted by the topic grammar — every one of
/// its live topics classifies as `unknown` — and it has survived only because
/// every frame naming it is generated and untracked, so the layout validator
/// never read one. `hunters.json` is tracked and authored, so it is read, and
/// the first thing it would have been told is that its topic does not parse.
/// Moving this constant back under `LIVE_TABLE_PREFIX` fails the contracts
/// lane, not this test — this test is here so the reason is not re-discovered.
#[test]
fn the_hunters_table_is_not_published_under_the_undeclared_root() {
    assert_eq!(HUNTERS_TOPIC, "APK.audio/Gui/Hunters");
    assert!(
        !HUNTERS_TOPIC.starts_with(LIVE_TABLE_PREFIX),
        "the grammar does not admit {LIVE_TABLE_PREFIX}, and this table is read by a tracked frame"
    );
    // Its digest key cannot collide with a protocol category, which shares the
    // map: no category name can contain a NUL.
    assert!(HUNTERS_DIGEST_KEY.contains('\0'));
}

// ── The controllable set ─────────────────────────────────────────────────────

/// The frame the `Controllable` tab is drawn from. `include_str!` for the same
/// reason `HUNTERS_FRAME` is: a folder rename becomes a build error here rather
/// than a panic on somebody's full run.
const CONTROLLABLE_FRAME: &str = include_str!(
    "../../../../../../POD:THIN/web:Frontend-Assets/SRC/FrontEnd/Gui_Frames/5_Protocols/65_Controllable/controllable.json"
);

/// The same four-way tie the hunters table has, for the same reason.
///
///   PIVOT     `build_controllable_rows` — the keys the bus carries.
///   FRAME     `controllable.json` `headers` — the columns the panel draws.
///   TOPIC     frame `topic` vs `CONTROLLABLE_TOPIC`.
///   SNAPSHOT  `APK:OS/system/trees/Protocols.json` — the inlined cold-start copy.
///
/// `OcaTable` draws a header it has no key for as an empty cell and says
/// nothing, so a renamed column ships rather than failing — which on THIS table
/// would read as a device whose console could not be named.
///
/// Run against the shipped console library rather than a fixture: the whole
/// claim of this table is that a listed device has a panel that was actually
/// generated, and a fixture manifest could satisfy the column contract while
/// the shipped one lists a family nobody authored.
#[test]
fn the_controllable_frame_topic_snapshot_and_pivot_agree_on_every_column() {
    let frame: serde_json::Value =
        serde_json::from_str(CONTROLLABLE_FRAME).expect("controllable.json is not valid JSON");
    let table = &frame["Controllable"]["blocks"]["Controllable"];
    assert_eq!(
        table["type"], "OcaTable",
        "controllable.json no longer holds the table this test ties the pivot to"
    );
    assert_eq!(
        table["topic"].as_str(),
        Some(CONTROLLABLE_TOPIC),
        "the frame subscribes to a topic the orchestrator does not publish"
    );

    let headers: Vec<&str> = table["headers"]
        .as_array()
        .expect("the table declares no `headers` array")
        .iter()
        .map(|header| header.as_str().expect("a header is not a string"))
        .collect();
    assert!(!headers.is_empty(), "a table with no headers draws nothing");

    let root = crate::compiled_repository_root()
        .expect("this test reads the repository the crate was compiled out of");

    // One family with an authored console, one without. DMM because there are
    // eight of them on this bench and it is the family the request came in
    // about; `ember` because nobody has drawn one.
    let mut collected = Collected::new();
    collected.entry("DMM".to_string()).or_default().insert(
        "TCPIP::44.44.44.111::gpib7,4::INSTR".to_string(),
        fields(&[
            ("model", "34401A"),
            ("resource", "TCPIP::44.44.44.111::gpib7,4::INSTR"),
            ("connected", "1"),
            ("last_online", "-1"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/DMM/Dev4"),
        ]),
    );
    collected.entry("ember".to_string()).or_default().insert(
        "Node 1".to_string(),
        fields(&[("_topic_prefix", "APK.audio/System/Protocols/ember/Device/N1")]),
    );

    let rows = build_controllable_rows(&root, &collected, false);
    assert_eq!(
        rows.len(),
        1,
        "a family with no authored console is not controllable and must not be listed"
    );

    for header in &headers {
        assert!(
            rows[0].contains_key(*header),
            "column `{header}` has no key in the row the pivot builds — it can only draw blank"
        );
    }
    // `_row_state` is the widget's colour and `_topic_prefix` is what GO joins
    // on. Both are read by OcaTable and neither is a column.
    for key in rows[0].keys() {
        assert!(
            headers.contains(&key.as_str()) || key == "_row_state" || key == "_topic_prefix",
            "the pivot writes `{key}`, which controllable.json declares no column for"
        );
    }

    assert_eq!(rows[0]["device"], "34401A");
    assert_eq!(rows[0]["console"], "DMM", "the console that will open, not the tab it was found on");
    assert_eq!(rows[0]["family"], "DMM");
    assert_eq!(rows[0]["address"], "TCPIP::44.44.44.111::gpib7,4::INSTR");

    let tree: serde_json::Value =
        serde_json::from_str(PROTOCOLS_TREE).expect("Protocols.json is not valid JSON");
    let inlined = inlined_frame(&tree, "Protocols/65_Controllable/controllable.json")
        .expect("the frame tree carries no node for controllable.json");
    assert_eq!(
        inlined, &frame,
        "APK:OS/system/trees/Protocols.json inlines a stale copy of controllable.json — \
         rebuild it with `python3 .apk.scripts/build_os_manifests.py`"
    );
}

/// Every row carries the prefix GO joins on, or it is not a row.
///
/// The table's claim is "you can open this". A row whose device recorded no
/// `_topic_prefix` has no topic for a console to bind and would draw a button
/// that could never do anything — which is worse than being absent, because the
/// absence is honest and the button is a promise.
#[test]
fn a_device_with_no_topic_prefix_is_not_called_controllable() {
    let root = crate::compiled_repository_root().expect("the repository this crate compiled from");

    let mut collected = Collected::new();
    let dmms = collected.entry("DMM".to_string()).or_default();
    dmms.insert(
        "with".to_string(),
        fields(&[
            ("model", "34401A"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/DMM/Dev4"),
        ]),
    );
    dmms.insert("without".to_string(), fields(&[("model", "34401A")]));

    let rows = build_controllable_rows(&root, &collected, false);
    assert_eq!(rows.len(), 1, "the row with nothing for GO to open was listed anyway");
    assert!(rows[0].contains_key("_topic_prefix"));
}

/// The All_Discovered pivot keeps the prefix, so its GO column exists at all.
///
/// `build_connection_map_rows` names seven columns and used to drop everything
/// else, underscore keys included — so the one table listing every discovered
/// device was the one table from which none of them could be opened. The seven
/// named columns are still the seven; this asserts the eighth, unnamed key
/// survives the pivot.
#[test]
fn the_all_discovered_pivot_carries_the_prefix_go_joins_on() {
    let mut collected = Collected::new();
    collected.entry("DMM".to_string()).or_default().insert(
        "one".to_string(),
        fields(&[
            ("model", "34401A"),
            ("resource", "TCPIP::44.44.44.111::gpib7,4::INSTR"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/DMM/Dev4"),
        ]),
    );
    // A capture point or a MIDI port has none, and must not acquire one here.
    collected
        .entry("midi".to_string())
        .or_default()
        .insert("Port 1".to_string(), fields(&[("device", "Input Dev0")]));

    let rows = build_connection_map_rows(&collected, false);
    let dmm = rows.iter().find(|r| r["device"] == "34401A").expect("the meter row");
    assert_eq!(
        dmm["_topic_prefix"], "APK.audio/System/Protocols/visa/Device/DMM/Dev4",
        "the prefix was dropped and GO has nothing to open"
    );
    let midi = rows.iter().find(|r| r["device"] == "Input Dev0").expect("the port row");
    assert!(
        !midi.contains_key("_topic_prefix"),
        "a prefix was invented for a row that never had one"
    );
}

/// A promoted category must not leave a second tab behind.
///
/// `prune` is a no-op by design, so nothing else clears the folder a category
/// used to live in — and `nmos` had one under `4_Audio_Over_IP/` on the bench
/// where it was promoted. Both tabs then draw the same live topic, which reads
/// as two devices tables that disagree only in where they sit.
#[test]
fn promoting_a_category_removes_the_folder_it_was_grouped_in() {
    let root = std::env::temp_dir().join(format!("apkaudio-promote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let discovered = root.join("FrontEnd/Gui_Frames/0_discovered");
    let stale = discovered.join("4_Audio_Over_IP/nmos");
    std::fs::create_dir_all(&stale).expect("a leftover grouped folder");
    std::fs::write(stale.join("nmos.json"), "{}").expect("with a panel in it");

    write_panels(&root, &Collected::new(), &Agents::new(), false).expect("panels written");

    let promoted = discovered.join("0_NMOS/NMOS.json");
    let survived = stale.exists();
    let sibling_kept = discovered.join("4_Audio_Over_IP").exists();
    let promoted_exists = promoted.exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(promoted_exists, "the promoted tab was not written");
    assert!(!survived, "the grouped folder is still there and the tab is drawn twice");
    // The GROUP survives — Dante and RAVENNA still live in it.
    assert!(sibling_kept, "the whole group folder was removed, not just the category");
}

/// The leftover named after the TAB, not after the category — PLAN-789.01.
///
/// `promoting_a_category_removes_the_folder_it_was_grouped_in` above proves the
/// folder called `nmos`. This bench had the OTHER one: a boot that read the
/// promoted document's key back as a category name wrote
/// `1_Lab_Instruments/NMOS/NMOS.json`, and it sat there with FOUR ROWS in it
/// while `0_NMOS/NMOS.json` drew the same four. `category_for_document` refuses
/// to make new ones; `clear_grouped_leftover` is what clears the ones already
/// on a bench, and nothing proved that half.
///
/// A ROW IS WHY THIS MATTERS AND WHY IT IS SEEDED HERE. The sibling test's
/// leftover is `{}` — empty, and an empty stale panel draws an empty duplicate
/// tab. This one holds rows, so before it was cleared the same four devices
/// were drawn twice under two different tabs, which reads as two tables that
/// disagree only in where they sit.
#[test]
fn a_leftover_named_after_the_promoted_tab_is_cleared_too() {
    let root = std::env::temp_dir().join(format!("apkaudio-promote-tab-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let discovered = root.join("FrontEnd/Gui_Frames/0_discovered");
    let stale = discovered.join("1_Lab_Instruments/NMOS");
    std::fs::create_dir_all(&stale).expect("a leftover named after the tab");
    std::fs::write(
        stale.join("NMOS.json"),
        r#"{"NMOS":{"blocks":{"Devices":{"rows":[[1],[2],[3],[4]]}}}}"#,
    )
    .expect("with four rows in it");

    write_panels(&root, &Collected::new(), &Agents::new(), false).expect("panels written");

    let survived = stale.exists();
    let promoted_exists = discovered.join("0_NMOS/NMOS.json").exists();
    let group_kept = discovered.join("1_Lab_Instruments").exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(promoted_exists, "the promoted tab was not written");
    assert!(
        !survived,
        "the tab-named leftover is still there and its four rows are drawn twice"
    );
    assert!(group_kept, "the whole group folder was removed, not just the leftover");
}

/// A tab name that is ALSO a live category is somebody's tab and is left alone.
///
/// This is the guard `clear_grouped_leftover` states and the reason PLAN-789.01
/// step 2 refuses a name-cased lookup: `1_Lab_Instruments/PTP` is a leftover on
/// a bench where nothing reports a `PTP` type, and is a real instrument tab on
/// a bench where something does. The two are told apart by whether the name is
/// in the live category set THIS pass, never by how it is spelled.
#[test]
fn a_tab_name_that_is_a_live_category_survives_the_sweep() {
    let root = std::env::temp_dir().join(format!("apkaudio-promote-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let discovered = root.join("FrontEnd/Gui_Frames/0_discovered");
    let claimed = discovered.join("1_Lab_Instruments/PTP");
    std::fs::create_dir_all(&claimed).expect("a folder named like the promoted tab");
    std::fs::write(claimed.join("PTP.json"), "{}").expect("with a panel in it");

    // `PTP` is a category this pass, so the folder called `PTP` is its own.
    let mut collected = Collected::new();
    collected.insert("PTP".to_string(), Blocks::new());

    write_panels(&root, &collected, &Agents::new(), false).expect("panels written");

    let survived = claimed.exists();
    let _ = std::fs::remove_dir_all(&root);

    assert!(survived, "a live category's own folder was swept as a leftover");
}

// ── Presence (PLAN-3318.01) ─────────────────────────────────────────────────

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

/// The command channels under the node are not the device.
#[test]
fn write_and_read_under_a_visa_node_are_not_rows() {
    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write", "*IDN?", false);
    ingest(&mut state, "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Read", "x", true);
    assert!(state.collected.is_empty());
}

/// The panel builder rebuilds on a LIVE scan-state announcement and on nothing
/// else (PLAN-3316.01 step 6.6): the VISA scan asks for a redraw by announcing,
/// so a reconnect's retained replay of the same topic must not redraw, and no
/// other topic may.
#[test]
fn only_a_live_scan_state_announcement_asks_for_a_rebuild() {
    const STATE: &str = "APK.audio/System/Protocols/visa/Scan/State";
    assert!(super::announces_a_rebuild(STATE, false));
    assert!(!super::announces_a_rebuild(STATE, true), "a retained replay is state, not a request");
    assert!(!super::announces_a_rebuild("APK.audio/System/Protocols/visa/Scan/Log", false));
    assert!(!super::announces_a_rebuild("APK.audio/System/Protocols/visa/Device/Rescan", false));
}
