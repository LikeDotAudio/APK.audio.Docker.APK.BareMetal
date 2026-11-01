// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use std::path::Path;
use std::time::Duration;
use ini::Ini;
use rumqttc::{Client, QoS};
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

    let mqttoptions = crate::bus_client::options("apkaudio-orchestrator", &host, port);
    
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

        let status = module_status(&conf, token);
        apk_plugin_runner::loopback::published(client.publish(format!("{}/config", topic), QoS::AtLeastOnce, true, payload.to_string()).is_ok());
        apk_plugin_runner::loopback::published(client.publish(format!("{}/status", topic), QoS::AtLeastOnce, true, status).is_ok());
        if let Some(machine) = host_name.as_deref().filter(|_| disclose_host) {
            apk_plugin_runner::loopback::published(client.publish(format!("{}/host", topic), QoS::AtLeastOnce, true, machine).is_ok());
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

/// The retained `/status` word this node publishes for a module it has no
/// process for.
///
/// `disabled` when the module's own section says `enabled = false` — LIB.SNMP
/// and LIB.SMPTE2138 ship that, because nothing runs them, and this said
/// `online` for both (LIB.SNMP IMPROVEMENTS #4, LIB.SMPTE2138 #3); the census
/// already has a `disabled` verdict for it. `stub` for a crate that must not
/// claim health the system does not have (contracts H1; dnssd and sap left the
/// list 2026-07-18 with real agents). `online` otherwise.
pub(crate) fn module_status(conf: &Ini, token: &str) -> &'static str {
    const STUB_PROTOCOLS: [&str; 4] = ["nmos", "rest", "mdns", "websocket"];
    let disabled = conf
        .section(Some(token))
        .and_then(|section| section.get("enabled"))
        .is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "false" | "no" | "off" | "0"));
    if disabled {
        "disabled"
    } else if STUB_PROTOCOLS.contains(&token.to_lowercase().as_str()) {
        "stub"
    } else {
        "online"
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
    // The section named after the folder; failing that, the ONE section that
    // declares its own `topic` (LIB.SNMP is `[lib_snmp]`, so its disabled status
    // stays off PLUGIN.SNMP's `snmp` root). Two or none: nothing describes it.
    let named = configuration
        .iter()
        .filter_map(|(section, _)| section)
        .find(|section| section.eq_ignore_ascii_case(proto));
    let token = match named {
        Some(token) => token,
        None => {
            let mut declared = configuration
                .iter()
                .filter(|(_, props)| props.get("topic").is_some())
                .filter_map(|(section, _)| section);
            let only = declared.next()?;
            if declared.next().is_some() {
                return None;
            }
            only
        }
    };
    let topic = configuration
        .section(Some(token))
        .and_then(|section| section.get("topic"))
        .map(str::to_string);
    // The contract's builder, not a literal: a section name that is not a
    // legal topic segment cannot address a module, so it publishes nothing.
    let topic = match topic {
        Some(topic) => topic,
        None => apkaudio_contracts::topics::protocols(token, &[]).ok()?,
    };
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
    // THE ONE RULE IS LIB.MQTT'S (LIB.MQTT IMPROVEMENTS #3) — identical to the
    // body that stood here, now shared with every plugin that reads [mqtt].
    apkaudio_mqtt::is_local_host(host)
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

    #[test]
    fn a_module_its_own_config_turns_off_is_published_disabled_not_online() {
        let off = Ini::load_from_str("[snmp]\nenabled = false\n").unwrap();
        assert_eq!(module_status(&off, "snmp"), "disabled");
        let on = Ini::load_from_str("[snmp]\nenabled = true\n").unwrap();
        assert_eq!(module_status(&on, "snmp"), "online");
        let silent = Ini::load_from_str("[ptp]\ninterface = eth0\n").unwrap();
        assert_eq!(module_status(&silent, "ptp"), "online");
        let stub = Ini::load_from_str("[nmos]\n").unwrap();
        assert_eq!(module_status(&stub, "nmos"), "stub");
        // `disabled` wins over `stub`: a stub that is also off is off.
        let both = Ini::load_from_str("[mdns]\nenabled = false\n").unwrap();
        assert_eq!(module_status(&both, "mdns"), "disabled");
    }

    #[test]
    fn a_folder_section_or_the_one_section_with_a_topic_describes_the_module() {
        let lib = Ini::load_from_str(
            "[lib_snmp]\nenabled = false\ntopic = APK.audio/System/Protocols/lib_snmp\n",
        )
        .unwrap();
        let (token, topic) = module_topic(&lib, "SNMP").expect("the one section with a topic");
        assert_eq!(token, "lib_snmp");
        assert_eq!(topic, "APK.audio/System/Protocols/lib_snmp");
        let named = Ini::load_from_str("[snmp]\nenabled = true\n").unwrap();
        assert_eq!(module_topic(&named, "SNMP").unwrap().0, "snmp");
        let two = Ini::load_from_str("[a]\ntopic = APK.audio/x/a\n[b]\ntopic = APK.audio/x/b\n").unwrap();
        assert!(module_topic(&two, "SNMP").is_none(), "two candidates describe nothing");
        let none = Ini::load_from_str("[other]\nenabled = true\n").unwrap();
        assert!(module_topic(&none, "SNMP").is_none());
    }

    // THE AES70 BRIDGE'S HALF OF "THE RETAINED CONFIG AND THE LIVE DATA NAME
    // ONE ADDRESS" (PLAN-796.01) LEFT THIS CRATE (2026-10-30 audit). It linked
    // PLUGIN.AES70 as a dev-dependency and read `src/bin/apk-aes70.rs` off the
    // disk — this repository's test build reading another repository's source.
    // This node's half is the test above: every module it publishes is
    // addressed `APK.audio/System/Protocols/<section>` by a section its own
    // config.ini declares. That `apk-aes70` publishes under the same
    // `configured_topic()` is PLUGIN.AES70's to assert, in its own tests.
}
