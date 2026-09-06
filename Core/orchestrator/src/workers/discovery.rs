//! Protocol discovery workers launcher.

use std::path::PathBuf;

/// Spawn all background protocol discovery workers.
pub fn spawn_all(mqtt_host: String, mqtt_port: u16, root: PathBuf) {
    // Chromecast discovery
    let (cast_host, cast_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_chromecast::run_browse_agent(&cast_host, cast_port);
    });

    let (cast_ctl_host, cast_ctl_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_chromecast::run_control_agent(&cast_ctl_host, cast_ctl_port);
    });

    // RAVENNA / AES67
    let (rav_host, rav_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_ravenna::run_browse_agent(&rav_host, rav_port);
    });

    // SAP
    let (sap_host, sap_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        println!("🚀 [AGENT] Launching Native SAP Agent (passive multicast listen)...");
        apkaudio_sap::run_listen_agent(&sap_host, sap_port);
    });

    // SQL capture
    let (sql_host, sql_port) = (mqtt_host.clone(), mqtt_port);
    let sql_root = root.clone();
    std::thread::spawn(move || {
        let database = match apkaudio_sql::mariadb::DatabaseConfig::from_env() {
            Ok(database) => database,
            Err(missing) if missing.len() == 4 => return,
            Err(missing) => {
                eprintln!("🛑 [SQL] capture not started — missing: {}", missing.join(", "));
                return;
            }
        };
        let Some(ini) =
            crate::broker::protocol_crate_dir(&sql_root, "sql").map(|d| d.join("config.ini"))
        else {
            eprintln!("\u{1F6D1} [SQL] no sql crate under ComProtocols; capture not started.");
            return;
        };
        let configuration = apkaudio_sql::agent::CaptureConfig::from_ini(&ini);
        if !configuration.enabled {
            println!("⏭️  [SQL] capture disabled in config.ini.");
            return;
        }
        println!("🚀 [AGENT] Launching SQL timeline delta capture...");
        if let Err(e) = apkaudio_sql::agent::run_capture_agent(
            &configuration, &database, &sql_host, sql_port, "local", None,
        ) {
            eprintln!("🛑 [SQL] {e}");
        }
    });

    // Dante
    let (dante_host, dante_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_dante::run_browse_agent(&dante_host, dante_port);
    });

    // PTP / gPTP
    let (ptp_host, ptp_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        println!("🚀 [AGENT] Launching Native PTP Agent (v1 + v2 + gPTP)...");
        apkaudio_ptp::run_listen_agent(&ptp_host, ptp_port);
    });

    // AVB / Milan
    let (avb_host, avb_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        println!("🚀 [AGENT] Launching Native AVB/Milan Agent (AVDECC ADP listen)...");
        apkaudio_avb_milan::run_listen_agent(&avb_host, avb_port);
    });

    // Printers
    let (prn_host, prn_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_printers::run_browse_agent(&prn_host, prn_port);
    });

    // AppleTV
    let (atv_host, atv_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_appletv::run_browse_agent(&atv_host, atv_port);
    });

    let (atv_ctl_host, atv_ctl_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_appletv::run_control_agent(&atv_ctl_host, atv_ctl_port);
    });

    // PlayStation — the odd one out on this list. Every other agent above
    // listens: it joins a multicast group and waits to be told. A PS5 announces
    // itself on nothing at all — not mDNS, not SSDP — and does not answer a
    // broadcast on this class of network either, so this one goes and asks, one
    // unicast datagram per address. See `apkaudio_playstation::probe`.
    let (ps_host, ps_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_playstation::run_browse_agent(&ps_host, ps_port);
    });

    let (ps_ctl_host, ps_ctl_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_playstation::run_control_agent(&ps_ctl_host, ps_ctl_port);
    });

    // NMOS — mDNS, which finds the APIs
    let (nmos_host, nmos_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_nmos::run_browse_agent(&nmos_host, nmos_port);
    });

    // NMOS — IS-04, which finds what is registered INSIDE those APIs. The two
    // are one finding at two depths and publish into the same table; `role`
    // separates them. Without this thread the DataBus bridge's devices exist
    // only to a controller on the NMOS network and never reach the panel that
    // is named after them.
    let (nmosr_host, nmosr_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        apkaudio_nmos_control::run_registry_agent(&nmosr_host, nmosr_port);
    });

    // DNS-SD
    let (dnssd_host, dnssd_port) = (mqtt_host.clone(), mqtt_port);
    std::thread::spawn(move || {
        println!("🚀 [AGENT] Launching Native DNS-SD Agent (continuous browse)...");
        apkaudio_dnssd::run_browse_agent(&dnssd_host, dnssd_port);
    });
}
