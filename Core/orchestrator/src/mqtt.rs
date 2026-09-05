use std::fs;
use std::path::Path;
use std::time::Duration;
use ini::Ini;
use rumqttc::{Client, MqttOptions, QoS};
use serde_json::json;

/// Publish every protocol crate's config to the broker THIS RUN SELECTED.
///
/// WHERE THAT BROKER CAME FROM IS NOT THIS FUNCTION'S BUSINESS ANY MORE.
///
/// It used to be, and that was the defect (PLAN-35.03): this function opened
/// its own connection out of `ComProtocols/Protocol-mqtt/config.ini` — which
/// said `host = test.mosquitto.org` — and never consulted `args.mqtt_host`, so
/// a run started with `MQTT_HOST=127.0.0.1`, explicitly, still published here.
/// The fix at the time was a locality check bolted on at the point of publish,
/// which stopped the leak and also made "publish to the broker we chose"
/// unreachable when the choice was deliberate.
///
/// Both halves now live in `broker.rs`, which decides ONCE, before anything is
/// published, and announces what it decided: the operator's flag wins, then a
/// declared public broker that answers, then the local one. A public address
/// reaching this function is therefore a choice somebody made and can read in
/// the boot log — not a config file quietly outvoting a command line.
///
/// WHAT GOES UP HERE, on whichever broker was chosen: 21 protocol configs, each
/// the contents of a `config.ini`, retained. On a public broker that is this
/// shop's hostnames, addresses and ports readable by anyone, indefinitely.
/// `broker.rs` says so on every boot and `--local-only` turns it off.
// Inline comment: Logic for publish_protocol_configs
///
/// `disclose_host` follows the same rule beat.rs and sys_monitor.rs already
/// follow, and for the same reason. A protocol agent is a THREAD inside this
/// process, not a process with a heartbeat of its own, so it has no
/// AgentHeartbeat to carry a machine name in — yet the roster in the DataBus
/// window is keyed by agent NAME, and agent names are only unique on one box.
/// Two benches both running an orchestrator publish the same twenty names to
/// the same broker and the roster silently folds them into one row. So the
/// machine is published as a retained sibling of `/status`, and withheld
/// wherever the hostname itself is: a broker this bench does not own.
pub fn publish_protocol_configs(
    root: &Path,
    no_mqtt: bool,
    broker: &crate::broker::Broker,
    disclose_host: bool,
) {
    if no_mqtt {
        println!("⏭️  [MQTT] --no-mqtt set; skipping protocol config publish.");
        return;
    }

    let com_protocols = crate::broker::backend_dir(root).join("ComProtocols");
    if !com_protocols.is_dir() {
        // Said out loud rather than returned in silence, and the line has now
        // named two different causes. The first was the `APK_BareMetal` ->
        // `APK:BareMetal` rename, which `backend_dir` has tried both spellings
        // for since. The second, which this line went on printing on every
        // boot, was `root` itself: it came from `current_dir()`, the launcher
        // starts the binary in the crate folder, and the path was therefore
        // four levels deep inside it (PLAN-285.01). Zero of the 21 configs,
        // zero statuses, on every run. A publisher that publishes nothing
        // should never look the same as a publisher with nothing to say --
        // which is the only reason either cause was ever findable.
        println!("🛑 [MQTT] {} is not a directory; nothing to publish.", com_protocols.display());
        return;
    }

    let (host, port) = (broker.host().to_string(), broker.port());

    let mut mqttoptions = MqttOptions::new("apkaudio-orchestrator", &host, port);
    mqttoptions.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        mqttoptions.set_credentials(username, password);
    }
    
    // Capacity must hold every queued publish: config/status per protocol
    // crate. rumqttc only puts packets on the wire while the
    // connection eventloop is driven; the drain thread below runs until the
    // disconnect (bottom of this fn) ends the iterator — the old
    // fixed-10-events drain silently dropped most of the 33 queued messages.
    // A thread (not inline) because Connection::iter() blocks internally and
    // this fn is called from within the tokio runtime.
    let (client, mut connection) = Client::new(mqttoptions, 64);
    let drain = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        for event in connection.iter() {
            if event.is_err() || std::time::Instant::now() > deadline {
                break;
            }
        }
    });

    // The orchestrator's heartbeat is NOT published here any more. This client
    // is ephemeral — it connects, speaks and disconnects inside the first
    // second — and a retained "online" from a client that has gone is the most
    // misleading message on an MQTT bus. `beat.rs` owns the pulse: a persistent
    // connection, a Last Will, and a beat every ten seconds for as long as this
    // process is alive.

    // Read once, not per protocol: twenty-one crates asking /proc the same
    // question would get the same answer twenty-one times.
    let host_name = machine_name();

    let mut published = Vec::new();
    
    if let Ok(entries) = fs::read_dir(&com_protocols) {
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if let Some(proto) = crate::broker::protocol_token(name) {
                        let ini_path = path.join("config.ini");
                        if ini_path.is_file() {
                            if let Ok(conf) = Ini::load_from_file(&ini_path) {
                                let mut config_map = serde_json::Map::new();
                                for (sec, prop) in conf.iter() {
                                    let sec_name = sec.as_deref().unwrap_or("").to_string();
                                    let mut prop_map = serde_json::Map::new();
                                    for (k, v) in prop.iter() {
                                        prop_map.insert(k.to_string(), json!(v));
                                    }
                                    config_map.insert(sec_name, json!(prop_map));
                                }
                                
                                let sect = conf.section(Some(proto));
                                let topic = sect.and_then(|s| s.get("topic")).unwrap_or(&format!("APK.audio/System/Protocols/{}", proto)).to_string();
                                
                                let rel_path = ini_path.strip_prefix(root).unwrap_or(&ini_path).to_string_lossy();
                                
                                let payload = json!({
                                    "value": config_map,
                                    "path": rel_path,
                                    "source": "backend"
                                });
                                
                                // Phase 0 item 4: stub crates must not claim health the
                                // system does not have (contracts H1 'stub' status).
                                // dnssd left the list 2026-07-18: real mdns-sd browse agent.
                                // sap left it the same day: real multicast SAP/SDP listener.
                                const STUB_PROTOCOLS: [&str; 4] =
                                    ["nmos", "rest", "mdns", "websocket"];
                                let status = if STUB_PROTOCOLS.contains(&proto) { "stub" } else { "online" };
                                let _ = client.publish(format!("{}/config", topic), QoS::AtLeastOnce, true, payload.to_string());
                                let _ = client.publish(format!("{}/status", topic), QoS::AtLeastOnce, true, status);
                                if let Some(machine) = host_name.as_deref().filter(|_| disclose_host) {
                                    let _ = client.publish(format!("{}/host", topic), QoS::AtLeastOnce, true, machine);
                                }

                                published.push((topic, status));
                            }
                        }
                    }
                }
            }
        }
    }
    
    if published.is_empty() {
        // The same rule as the `is_dir` guard above, one level in. The folder
        // prefix moved on 2026-09-02 and this loop matched none of the 23
        // crates -- it published nothing, said nothing, and looked identical to
        // a bench with no protocol crates on it. A publisher that publishes
        // nothing must never be silent about it.
        println!(
            "🛑 [MQTT] {} holds no readable protocol crate (expected `Protocol-<proto>/config.ini`); published nothing.",
            com_protocols.display()
        );
    } else {
        println!("📡 [MQTT] Published {} protocol configs (retained) to {}:{}:", published.len(), host, port);
        for (t, status) in published {
            println!("   • {}/config  (+ /status={})", t, status);
        }
    }

    // Flush: disconnect ends the drain thread's iterator once every queued
    // packet (and its QoS-1 ack) has been processed; the thread's own
    // deadline bounds a dead-broker hang.
    let _ = client.disconnect();
    let _ = drain.join();
}

/// This machine's name, as the kernel holds it.
///
/// Deliberately the same source beat.rs reads rather than a crate: the two
/// must agree, because one row in the roster can be fed by either — the
/// orchestrator's own heartbeat carries `host`, and its protocol threads get
/// theirs from the topic published above. A hostname that disagreed with
/// itself depending on which message arrived last would be worse than none.
fn machine_name() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// Is this broker address one the bench itself owns?
///
/// Asked before anything about THIS HOST goes on the wire. Device discovery
/// describes other people's equipment and is published regardless; host
/// telemetry — hostname, CPU, RAM, uptime, load — describes the operator's own
/// machine. Publishing a rolling 5-second profile of this bench to a broker
/// anyone can subscribe to is a disclosure, not a feature, so the publisher
/// asks first and stands down when the answer is no — unless
/// `--public-telemetry` says otherwise, which is a sentence somebody has to
/// type.
///
/// Still asked even though `broker.rs` now chooses the address deliberately:
/// the choice being deliberate is what makes CONFIGS publishable, and says
/// nothing about telemetry. Two different disclosures, two different answers.
///
/// Deliberately syntactic — no DNS. A resolver call here would block boot on a
/// nameserver, and a hostname that resolves to a private address today can
/// resolve elsewhere tomorrow. Anything not obviously ours is treated as
/// public, which is the safe direction to be wrong in.
pub fn broker_is_local(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');

    if host.eq_ignore_ascii_case("localhost")
        || host.eq_ignore_ascii_case("broker")
        || host.eq_ignore_ascii_case("localhost.localdomain")
        || host.ends_with(".local")
        || host.ends_with(".localhost")
    {
        return true;
    }

    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => {
            // RFC1918, loopback, and link-local. `is_private` covers 10/8,
            // 172.16/12 and 192.168/16; the other two are their own predicates.
            v4.is_loopback() || v4.is_private() || v4.is_link_local()
        }
        Ok(std::net::IpAddr::V6(v6)) => {
            // ::1, fe80::/10 and fc00::/7. The unique-local test is written out
            // because `is_unique_local` is still unstable on stable Rust.
            v6.is_loopback()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
        // Not an address at all — a hostname we cannot vouch for.
        Err(_) => false,
    }
}

#[cfg(test)]
mod broker_locality_tests {
    use super::broker_is_local;

    #[test]
    fn loopback_and_private_addresses_are_ours() {
        for host in ["127.0.0.1", "127.0.1.1", "10.0.0.4", "172.16.9.9",
                     "192.168.1.20", "169.254.3.3", "::1", "[::1]",
                     "fe80::1", "fd00::5"] {
            assert!(broker_is_local(host), "{host} should read as local");
        }
    }

    #[test]
    fn public_brokers_are_not_ours() {
        // The three this repository has actually pointed at, plus a public IP.
        for host in ["test.mosquitto.org", "broker.hivemq.com", "broker.emqx.io",
                     "8.8.8.8", "2001:4860:4860::8888"] {
            assert!(!broker_is_local(host), "{host} must NOT read as local");
        }
    }

    #[test]
    fn named_local_hosts_are_ours() {
        // `broker` is the container name the compose file uses; mDNS names end
        // in `.local` and cannot leave the link.
        for host in ["localhost", "LOCALHOST", "broker", "bench.local"] {
            assert!(broker_is_local(host), "{host} should read as local");
        }
    }

    #[test]
    fn an_unresolvable_name_is_treated_as_public() {
        // The safe direction to be wrong in: silence, not disclosure.
        assert!(!broker_is_local("mqtt.example.com"));
        assert!(!broker_is_local(""));
    }
}
