// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `roster.rs` — the route table and the `network` column.

use super::*;

#[test]
fn the_route_table_becomes_the_networks_this_host_is_on() {
    // A fixture `/proc/net/route`, byte-for-byte as the kernel prints it on a
    // little-endian host: the address fields are network byte order read back
    // as a native word, so `00002C2C` is 44.44.0.0. A build host's real table
    // says nothing about the bench, which is why the parse is split out.
    const TABLE: &str = concat!(
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n",
        "enp12s0\t00000000\t012C2C2C\t0003\t0\t0\t100\t00000000\t0\t0\t0\n",
        "enp12s0\t00002C2C\t00000000\t0001\t0\t0\t100\t0000FFFF\t0\t0\t0\n",
        "docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n",
        "enp12s0\t0000A8C0\t00000000\t0001\t0\t0\t100\t0000FFFF\t0\t0\t0\n",
        "enp12s0\t0064A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n",
    );

    let networks = parse_routes(TABLE);
    // Four, not five: the first row is the DEFAULT route — RTF_GATEWAY, zero
    // mask — and a network this host can reach is not a network it is on.
    assert_eq!(networks.len(), 4, "{networks:?}");

    // The bench, and the CIDR every addressed row in `bench.json` declares.
    assert_eq!(network_for("44.44.44.111", &networks).as_deref(), Some("44.44.0.0/16"));
    assert_eq!(network_for("172.17.0.9", &networks).as_deref(), Some("172.17.0.0/16"));

    // LONGEST PREFIX WINS. 192.168.100.7 is inside both the /16 and the /24,
    // and the /24 is the one a person would have written down.
    assert_eq!(network_for("192.168.100.7", &networks).as_deref(), Some("192.168.100.0/24"));
    assert_eq!(network_for("192.168.7.7", &networks).as_deref(), Some("192.168.0.0/16"));

    // Reached through a gateway, or not an address at all: no answer, and the
    // caller writes no `network` rather than a guessed one.
    assert_eq!(network_for("10.0.0.1", &networks), None);
    assert_eq!(network_for("bench-gpib.local", &networks), None);
    assert_eq!(network_for("GPIB0", &networks), None);
    assert_eq!(network_for("44.44.44", &networks), None);
    assert_eq!(network_for("44.44.44.256", &networks), None);
}

#[test]
fn an_appended_row_declares_its_network_or_honestly_declares_none() {
    let temporary = std::env::temp_dir().join(format!("oa-roster-net-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]
").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({ "schemaVersion": 1, "devices": [] })).unwrap(),
    ).unwrap();

    let found = vec![
        // A resource whose second `::` field is not an address at all.
        Device {
            serial: String::new(),
            dtype: "DMM".into(), model: "34401A".into(),
            resource: "GPIB0::22::INSTR".into(),
            write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
        },
        // ...and one reached through a gateway rather than off an interface.
        Device {
            serial: String::new(),
            dtype: "Load".into(), model: "6060B".into(),
            resource: "TCPIP::203.0.113.9::gpib7,22::INSTR".into(),
            write_topic: "APK.audio/System/Protocols/visa/Device/Load/6060B/Dev0/Write".into(),
        },
    ];
    merge_roster(&temporary, &found);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in rows {
        // TEST-NET-3 and a bare `GPIB0`: no interface on any host contains
        // either, so the column is ABSENT. Never `null`, never a guess — a
        // wrong CIDR passes "an addressed row declares a network" and fails
        // "the network contains the host", which is the harder failure to read.
        assert!(row.get("network").is_none(), "guessed a network: {row}");
    }

    // The other half, and it has to be asked of this host rather than of a
    // fixture: the wiring. An address inside one of this host's own interface
    // ranges must come back written down, under the key `bench.json` uses.
    // Skipped where there is no such range — a container with no route table
    // is the ordinary case for the orchestrator, and it is the case the
    // assertions above already cover.
    let networks = local_networks();
    // A range with room in it: a /31 or a host route has no address to build
    // that is not the base itself, and this half of the test would then be
    // asserting about an address outside every range — which is the other half.
    let roomy = networks.iter().copied().find(|(_, mask)| mask.count_ones() <= 30);
    if let Some((base, mask)) = roomy {
        let inside = base | (!mask & 0xff).max(1);
        let host = format!("{}.{}.{}.{}", inside >> 24 & 255, inside >> 16 & 255,
                           inside >> 8 & 255, inside & 255);
        let expected = network_for(&host, &networks)
            .expect("an address built inside a local range is inside it");
        let near = vec![Device {
            serial: String::new(),
            dtype: "Scope".into(), model: "DSOX1204G".into(),
            resource: format!("TCPIP::{host}::INSTR"),
            write_topic: "APK.audio/System/Protocols/visa/Device/Scope/DSOX1204G/Dev0/Write".into(),
        }];
        merge_roster(&temporary, &near);
        let saved: Value = serde_json::from_str(
            &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
        let row = saved["devices"].as_array().unwrap().iter()
            .find(|r| r["model"] == json!("DSOX1204G")).expect("the scope was appended");
        assert_eq!(row["network"], json!(expected), "{row}");
    }

    let _ = std::fs::remove_dir_all(&temporary);
}
