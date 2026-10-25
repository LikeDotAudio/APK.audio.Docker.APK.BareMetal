// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use std::path::Path;
use std::time::Duration;
use ini::Ini;
use rumqttc::{Client, MqttOptions, QoS};
use serde_json::json;

/// The modules whose container runs on `apk-plugin-runner` and so publishes its
/// own `<topic>/config` and `/status` — one entry per `main!` token in
/// PODS/POD.THICK/PLUGINS/PLUGIN:*/SRC/src/bin/apk-*.rs. The bus tokens, not the folders:
/// MILAN's section is `[avb]`. `aes70`, `midi` and `osc` joined with step 6.4;
/// `aes67` and `ping` are runner containers too (their `main!` tokens). They
/// were missing and it did not show, because until 2026-09-25 the image's walk
/// recognised no `PLUGIN:*` folder as a module at all and published 4 configs.
/// `visa` joined with step 6.6 (`apk-visa`); the four vendor agents with step 7,
/// when they moved onto the runner. `serial_com`, `desktop_monitor` and
/// `spacenavigator` are containers that publish their own `/config` too; they
/// were unreachable here until the walk learned `POD.THICK/PLUGINS/` (2026-10-25),
/// and listing them is what keeps a checkout run from writing over them.
const CONTAINER_MODULES: [&str; 24] = [
    "dante", "ravenna", "sap", "dnssd", "printers", "nmos", "nmos-control",
    "appletv", "chromecast", "avb", "ptp", "aes70", "midi", "osc", "aes67", "ping",
    "visa", "netbox", "netgear", "playstation", "trendnet",
    "serial_com", "desktop_monitor", "spacenavigator",
];

/// Publish every protocol crate's config to the broker THIS RUN SELECTED.
///
/// WHERE THAT BROKER CAME FROM IS NOT THIS FUNCTION'S BUSINESS ANY MORE.
///
/// It used to be, and that was the defect (PLAN-35.03): this function opened
/// its own connection out of `Protocol-mqtt/config.ini` — which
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

    // EVERY MODULE FOLDER THIS NODE CARRIES, at both depths, resolved by what a
    // directory holds rather than by what it is called. See `broker::node_directory`
    // for the year this took to be worth saying: the level this used to name
    // (`<stack>/backend/ComProtocols`) dissolved on 2026-09-04 and the guard
    // below printed its own failure on every boot for a day while nothing on the
    // bench noticed, because a publisher that publishes nothing looks exactly
    // like a bench with nothing to publish.
    //
    // The dead level is quoted above ON PURPOSE -- it is what this paragraph is
    // explaining, and a history that cannot name what it is about explains
    // nothing. It stays counted by `check_baremetal_stale_paths.py`; declared
    // here rather than exempted in the pattern. PLAN-861.02.
    let modules = crate::broker::module_dirs(root);
    if modules.is_empty() {
        println!(
            "🛑 [MQTT] {} holds no readable module crate (expected `<Kind><sep><token>/config.ini`); published nothing.",
            crate::broker::node_directory(root).display()
        );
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
    // Counts what the BROKER acknowledged, so the report below says what happened
    // rather than what was queued: `client.publish` succeeds into rumqttc's queue
    // whether or not a broker is there, and this used to print "Published 8
    // protocol configs" with every connection refused.
    let drain = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let (mut connected, mut acked, mut refused) = (false, 0usize, None::<String>);
        for event in connection.iter() {
            match &event {
                Ok(rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_))) => connected = true,
                Ok(rumqttc::Event::Incoming(rumqttc::Packet::PubAck(_))) => acked += 1,
                Err(why) => refused = Some(why.to_string()),
                _ => {}
            }
            if event.is_err() || std::time::Instant::now() > deadline {
                break;
            }
        }
        (connected, acked, refused)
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

    for path in modules {
        let Some(folder) = crate::broker::module_name(&path) else {
            continue;
        };
        let Some(proto) = crate::broker::protocol_token(folder) else {
            continue;
        };
        let ini_path = path.join("config.ini");
        let Ok(conf) = Ini::load_from_file(&ini_path) else {
            println!("🛑 [MQTT] {} did not parse; nothing published for {folder}.", ini_path.display());
            continue;
        };

        let mut config_map = serde_json::Map::new();
        for (sec, prop) in conf.iter() {
            let sec_name = sec.as_deref().unwrap_or("").to_string();
            let mut prop_map = serde_json::Map::new();
            for (k, v) in prop.iter() {
                prop_map.insert(k.to_string(), json!(v));
            }
            config_map.insert(sec_name, json!(prop_map));
        }

        let Some((token, topic)) = module_topic(&conf, proto) else {
            // NOT PUBLISHED FROM DEFAULTS, and that is the whole point. See
            // `module_topic` for what a folder no section names actually is.
            let held: Vec<&str> = conf.iter().filter_map(|(section, _)| section).collect();
            println!(
                "🛑 [MQTT] {} holds [{}] and no [{proto}]; nothing in it describes this folder, so nothing was published for it.",
                ini_path.display(),
                held.join("] [")
            );
            continue;
        };

        // A MODULE THAT RUNS IN ITS OWN CONTAINER PUBLISHES ITS OWN CONFIG, and
        // its `/status` — `apk-plugin-runner` does it on every connect, with a
        // last will behind it. Publishing it here as well put two writers on one
        // retained topic, and this one said `online` for a container that was
        // down. PLAN-3316.01.
        if CONTAINER_MODULES.iter().any(|m| m.eq_ignore_ascii_case(token)) {
            continue;
        }

        let rel_path = ini_path.strip_prefix(root).unwrap_or(&ini_path).to_string_lossy();

        let payload = json!({
            "value": config_map,
            "path": rel_path,
            "source": "backend"
        });

        // Phase 0 item 4: stub crates must not claim health the system does not
        // have (contracts H1 'stub' status).
        // dnssd left the list 2026-07-18: real mdns-sd browse agent.
        // sap left it the same day: real multicast SAP/SDP listener.
        const STUB_PROTOCOLS: [&str; 4] = ["nmos", "rest", "mdns", "websocket"];
        let status = if STUB_PROTOCOLS.contains(&token.to_lowercase().as_str()) {
            "stub"
        } else {
            "online"
        };
        let _ = client.publish(format!("{}/config", topic), QoS::AtLeastOnce, true, payload.to_string());
        let _ = client.publish(format!("{}/status", topic), QoS::AtLeastOnce, true, status);
        if let Some(machine) = host_name.as_deref().filter(|_| disclose_host) {
            let _ = client.publish(format!("{}/host", topic), QoS::AtLeastOnce, true, machine);
        }

        published.push((topic, status));
    }

    // Flush: disconnect ends the drain thread's iterator once every queued
    // packet (and its QoS-1 ack) has been processed; the thread's own
    // deadline bounds a dead-broker hang. The report waits for it.
    let _ = client.disconnect();
    let (connected, acked, refused) = drain.join().unwrap_or((false, 0, None));

    if published.is_empty() {
        // The same rule as the guard above, one level in. A tree that holds
        // module folders and publishes none of them means every config.ini in
        // it named a section for some other module, which is a finding rather
        // than a quiet zero.
        println!("🛑 [MQTT] every module folder was skipped; published nothing.");
    } else if !connected {
        println!("🛑 [MQTT] {} protocol configs NOT published: no broker at {}:{} ({})",
                 published.len(), host, port, refused.as_deref().unwrap_or("no answer"));
    } else {
        println!("📡 [MQTT] Published {} protocol configs (retained) to {}:{} — {} message(s) acknowledged:",
                 published.len(), host, port, acked);
        for (t, status) in published {
            println!("   • {}/config  (+ /status={})", t, status);
        }
    }
}

/// The name a module publishes under, and the topic it hangs from — or `None`
/// when this node must publish nothing about the folder at all.
///
/// THE FOLDER GIVES THE TOKEN AND THE SECTION GIVES ITS SPELLING. `Audio:AES70`
/// holds `[aes70]` and the agent inside it publishes to `.../aes70`; `CLOCK:PTP`
/// holds `[ptp]`. The lookup was `conf.section(Some(proto))` with `proto` taken
/// from the folder, so it missed every crate whose folder is cased differently
/// from its own name — and the miss was INVISIBLE, because a lookup that failed
/// and a section carrying no `topic` key take the same branch. The default then
/// supplied `APK.audio/System/Protocols/AES70` beside the agent's own
/// `.../aes70`. MQTT topics are case-sensitive, so those are two unrelated
/// addresses: the retained `/status` went to one and every device to the other,
/// and a reader keyed on either saw half a module. `protocol_census` named four
/// of these `token-split` on 2026-09-05 and this is the line that made them.
///
/// A FOLDER THAT NO SECTION NAMES IS SKIPPED, not published from defaults. Such
/// a file is describing some other module — `Audio:MILAN/config.ini` carries
/// `[avb]` verbatim, because the folder is a copy of `Audio:AVB` (PLAN-340.01) —
/// so its `enabled` flag is not this module's, its parameters are not this
/// module's, and defaulting put a retained `status = online` on the bus under a
/// name nothing else used. Which of two duplicate folders survives is a naming
/// decision plus a deletion, and it is not this function's to make quietly.
fn module_topic<'a>(configuration: &'a Ini, proto: &str) -> Option<(&'a str, String)> {
    let token = configuration
        .iter()
        .filter_map(|(section, _)| section)
        .find(|section| section.eq_ignore_ascii_case(proto))?;
    let topic = configuration
        .section(Some(token))
        .and_then(|section| section.get("topic"))
        .map(str::to_string)
        .unwrap_or_else(|| format!("APK.audio/System/Protocols/{token}"));
    Some((token, topic))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// THE DEFECT ITSELF. `Audio:AES70` gives the token `AES70` and the crate
    /// inside it publishes to `.../aes70`; a lookup under the folder's own
    /// casing missed and the default addressed a topic no device was ever under.
    #[test]
    fn the_spelling_comes_from_the_section_and_not_from_the_folder() {
        let configuration = Ini::load_from_str("[aes70]\nenabled = true\n").unwrap();
        let (token, topic) = module_topic(&configuration, "AES70").unwrap();
        assert_eq!(token, "aes70");
        assert_eq!(topic, "APK.audio/System/Protocols/aes70");
    }

    /// A declared `topic` still wins; the section only decides the default.
    #[test]
    fn a_declared_topic_is_read_now_that_the_section_is_found() {
        let configuration = Ini::load_from_str("[ptp]\ntopic = APK.audio/System/Protocols/ptp\n").unwrap();
        assert_eq!(module_topic(&configuration, "PTP").unwrap().1, "APK.audio/System/Protocols/ptp");
    }

    /// `Audio:MILAN/config.ini` holds `[avb]`, verbatim, because the folder is a
    /// copy of `Audio:AVB`. Publishing it from defaults put a retained
    /// `status = online` on the bus under a name nothing else used.
    #[test]
    fn a_folder_that_no_section_names_is_not_published_at_all() {
        let configuration = Ini::load_from_str("[avb]\nenabled = true\n").unwrap();
        assert!(module_topic(&configuration, "MILAN").is_none());
    }

    /// AGAINST THE REAL TREE, because every unit above agrees with itself about
    /// where a section is. This asks the repository: for every module this node
    /// would publish, is the address it publishes to spelled by a section that
    /// file actually declares? A folder renamed out from under its own config
    /// fails here, which is the day the four splits were made.
    #[test]
    fn every_published_topic_is_spelled_by_a_section_of_its_own_file() {
        let root = crate::repository_root();
        let modules = crate::broker::module_dirs(&root);
        assert!(!modules.is_empty(), "no module crates under {}", root.display());

        let mut published = 0usize;
        for path in &modules {
            let folder = crate::broker::module_name(path).unwrap();
            let proto = crate::broker::protocol_token(folder).unwrap();
            let configuration = Ini::load_from_file(path.join("config.ini")).unwrap();
            let Some((token, topic)) = module_topic(&configuration, proto) else {
                continue; // skipped, and `publish_protocol_configs` says so out loud
            };
            published += 1;
            assert!(
                configuration.iter().any(|(section, _)| section == Some(token)),
                "{folder} publishes to {topic} under a name its config.ini does not declare"
            );
            assert!(
                topic.ends_with(&format!("/{token}")),
                "{folder} publishes to {topic}, which is not addressed by [{token}]"
            );
        }
        assert!(published >= 18, "only {published} modules would be published");
    }

    /// THE RETAINED CONFIG AND THE LIVE DATA MUST NAME ONE ADDRESS.
    ///
    /// `publish_protocol_configs` puts `Audio:AES70`'s topic on the bus retained
    /// as where that agent is; `bridges.rs` publishes every OCP.1 event under a
    /// prefix of its own. Those were two strings —
    /// `APK.audio/System/Protocols/aes70` retained and
    /// `APK.audio/Protocol/AES70/` live — a family of one that no subscriber and
    /// no contract declared, and it went unnoticed because until PLAN-662.01 the
    /// parser could not read a conformant frame, so the loop published nothing.
    /// Both sides now read the crate's own `config.ini`; this is what says they
    /// still do. PLAN-796.01.
    #[test]
    fn the_aes70_bridge_publishes_where_the_retained_config_says_it_does() {
        let root = crate::repository_root();
        let folder = crate::broker::module_dirs(&root)
            .into_iter()
            .find(|path| crate::broker::module_name(path) == Some("PLUGIN.AES70"))
            .expect("PLUGIN.AES70 is not among the module crates");
        let configuration = Ini::load_from_file(folder.join("config.ini")).unwrap();
        let (_token, retained) = module_topic(&configuration, "AES70")
            .expect("PLUGIN.AES70/SRC/config.ini declares no section this folder names");

        // What `bridges.rs` prefixes every event with. Compiled in from the same
        // file, so a change to it moves both or neither.
        assert_eq!(
            apkaudio_aes70::configured_topic(),
            retained,
            "the AES70 bridge publishes under a prefix the retained config does not name"
        );
        assert!(
            !retained.ends_with('/'),
            "the prefix carries its own separator, so `{retained}/<address>` would double it"
        );

        // AND THE BRIDGE STILL ASKS. The equality above holds by construction
        // once both sides read one file — which is the fix — so on its own it
        // would go on passing the day somebody types a prefix back into the
        // publish. This half is what notices: it reads the shipped source, the
        // way the repository's other parity tests do, and it fails NAMING what
        // it looked for rather than skipping.
        //
        // THE BRIDGE IS `apk-aes70` SINCE PLAN-3316.01 — the pump left
        // services/bridges.rs for the crate's own binary — so that is the file
        // read. Found beside this crate's manifest, not under the repo root.
        let bridges = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../PLUGINS/PLUGIN.AES70/SRC/src/bin/apk-aes70.rs"
        ))
        .expect("PODS/POD.THICK/PLUGINS/PLUGIN.AES70/SRC/src/bin/apk-aes70.rs is not where this test looked for it");
        assert!(
            bridges.contains("apkaudio_aes70::configured_topic()"),
            "apk-aes70 no longer takes the AES70 prefix from the crate's config.ini"
        );
        // The CONSTRUCTION, not the prose: this file's own comments explain the
        // family of one by naming it, and a check that forbade the characters
        // anywhere would forbid explaining what was fixed.
        //
        // AND AES70 SPECIFICALLY, not `APK.audio/Protocol/` at large. The OSC
        // bridge in that same file formats `APK.audio/Protocol/GuiOsc/`, which
        // is the same shape of undeclared family and is NOT this plan's to
        // change — a check that failed on it would be this test grading another
        // agent's decision. PLAN-796.01 names it and leaves it.
        assert!(
            !bridges.contains("format!(\"APK.audio/Protocol/AES70"),
            "a literal `APK.audio/Protocol/AES70` prefix is being formatted in bridges.rs again — \
             that is the family of one PLAN-796.01 removed"
        );
    }
}
