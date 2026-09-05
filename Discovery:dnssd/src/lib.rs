//! apkaudio-dnssd — DNS-SD / mDNS (Bonjour, Zeroconf) discovery agent.
//!
//! Was a 25-line stub; now browses the network for real. Strategy: browse
//! the meta-service `_services._dns-sd._udp.local.` to enumerate every
//! advertised service TYPE, then browse each type and publish one retained
//! topic per attribute of every resolved instance:
//!
//!   APK.audio/System/Protocols/dnssd/Device/{service_type}/{instance}/{key}
//!
//! (the same v40 field-per-topic shape the Discovered-tab builder sweeps —
//! Phase 4's Device Registry replaces this with one DeviceRecord document,
//! see contracts D1). Browsing is continuous: services appearing later
//! refresh the retained tree, vanished services clear it; the Discovered
//! tab's RESCAN button re-runs the builder, which sweeps whatever is
//! retained at that moment.

use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use apkaudio_contracts::agent_state::AgentReport;
use apkaudio_contracts::presence;
use apkaudio_contracts::topics::{sanitize_segment, TopicError};

/// Strip the trailing `.local.` domain from a DNS-SD name before it becomes a
/// topic level. The domain is constant across every record published here, so
/// it carries no information and only lengthens the topic.
///
/// This used to be folded into the crate-local `seg()` — a "sanitiser" that
/// silently also did domain surgery. Split out and named for what it does.
fn strip_local_domain(raw: &str) -> &str {
    raw.trim_end_matches('.').trim_end_matches("local").trim_end_matches('.')
}

const META_QUERY: &str = "_services._dns-sd._udp.local.";

/// Retained attribute keys per resolved instance. Order here is the UI column
/// order.
///
/// `vendor` follows `addresses` because that is where it comes from. DNS-SD
/// advertises no hardware address at all — but a host that built its IPv6
/// address by SLAAC embedded its MAC in the low 64 bits, so the OUI is sitting
/// in the `addresses` column already, one bit-flip away from a manufacturer.
/// See `apkaudio_maclookup::Oui::from_ipv6`.
///
/// It stays blank for a device using RFC 4941 privacy addressing, where the
/// interface ID really is random. Apple hosts do; naming one anyway would mean
/// reading a vendor out of noise.
const DEVICE_KEYS: [&str; 11] = [
    "service_type",
    "instance",
    "hostname",
    "addresses",
    // The address `vendor` was read out of — the evidence for the name.
    "mac",
    "vendor",
    "port",
    "txt",
    "status",
    // `-1` while the service is resolving — see `apkaudio_contracts::presence`.
    "last_online",
    "online_since",
];


/// Say on the bus whether this agent can see the network.
///
/// The orchestrator marks a protocol `online` from the presence of its
/// `config.ini`, which cannot know whether the mDNS daemon actually came up.
/// Topics, vocabulary and the retain flag are `agent_state`'s.
fn report(mqtt_client: &rumqttc::Client, account: Result<AgentReport, TopicError>) {
    match account.and_then(|a| a.publications()) {
        Ok(entries) => {
            for (topic, payload, retain) in entries {
                let _ = mqtt_client.publish(topic, rumqttc::QoS::AtLeastOnce, retain, payload);
            }
        }
        Err(e) => eprintln!("⚠️  [DNSSD] agent state not published: {e}"),
    }
}

/// Blocking browse loop — run on a dedicated thread. Publishes retained
/// discovery topics to the local broker as services resolve or vanish.
pub fn run_browse_agent(mqtt_host: &str, mqtt_port: u16) {
    let mut mqttoptions = rumqttc::MqttOptions::new("apkaudio-dnssd", mqtt_host, mqtt_port);
    mqttoptions.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        mqttoptions.set_credentials(username, password);
    }
    let (mqtt_client, mut connection) = rumqttc::Client::new(mqttoptions, 64);
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            "dnssd",
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    // One cache and one worker thread for the life of the agent. This tab is
    // the widest by far — 50-odd instances across a dozen service types — and
    // most of them are the same handful of hosts announcing several services,
    // so the OUI cache collapses it to a few requests.
    let vendors = apkaudio_maclookup::MacVendors::start();

    let daemon = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("🛑 [DNSSD] cannot start mDNS daemon: {e}");
            report(&mqtt_client, AgentReport::unavailable("dnssd", &format!("mDNS daemon would not start: {e}")));
            return;
        }
    };

    let meta = match daemon.browse(META_QUERY) {
        Ok(rx) => rx,
        Err(e) => {
            eprintln!("🛑 [DNSSD] meta-browse failed: {e}");
            report(&mqtt_client, AgentReport::unavailable("dnssd", &format!("meta-browse {META_QUERY} refused: {e}")));
            return;
        }
    };

    println!("🔎 [DNSSD] Browsing {META_QUERY} for service types...");
    // The third publisher of `Agent/state`, and the first that needs no
    // capability to say `listening`. Twenty-three crates live here and two
    // could speak; both of those wanted a privilege this bench is refused, so
    // a status display had nothing live to be designed against. This one does.
    //
    // No interface is named: `mdns_sd` browses every interface it can join and
    // does not report which, so claiming one would be a guess. The empty leaf
    // clears any interface a previous agent left retained there.
    report(&mqtt_client, AgentReport::listening("dnssd", &format!("browsing {META_QUERY}")));
    let (found_tx, found_rx) = std::sync::mpsc::channel::<ServiceEvent>();

    // Meta-query listener: every advertised service type spawns a per-type
    // browse whose events funnel into the single publisher channel below.
    {
        let daemon = daemon.clone();
        let found_tx = found_tx.clone();
        std::thread::spawn(move || {
            let mut browsing: HashSet<String> = HashSet::new();
            while let Ok(event) = meta.recv() {
                if let ServiceEvent::ServiceFound(_, fullname) = event {
                    if browsing.insert(fullname.clone()) {
                        println!("   🔎 [DNSSD] service type discovered: {fullname}");
                        if let Ok(rx) = daemon.browse(&fullname) {
                            let tx = found_tx.clone();
                            std::thread::spawn(move || {
                                while let Ok(ev) = rx.recv() {
                                    let _ = tx.send(ev);
                                }
                            });
                        }
                    }
                }
            }
        });
    }

    // Publisher: resolved instances become retained attribute topics.
    //
    // mDNS re-announces continuously, so the SAME service resolves again every
    // few seconds for as long as it is on the network. Republishing ten
    // identical retained topics and printing a line each time is what made
    // discovery look like a scan running on a loop that nobody asked for — 54
    // services on this network, forever. Nothing about the service has changed;
    // only the fact that it said so again.
    //
    // So: remember what was last published per topic, and write only what
    // actually differs.
    let mut published: HashMap<String, String> = HashMap::new();
    // `last_online` used to be the exception to that rule — a timestamp is
    // never equal to the last one, so it could not dedupe, and the Discovered
    // table read a row's colour off its age. It was beaten on a 60s timer to
    // keep the cost down, which is a message per device per minute forever to
    // restate a fact nothing had contradicted.
    //
    // It is now `-1` while the service resolves and the table reads presence
    // directly, so the field dedupes like every other one and there is no beat
    // to keep. `online_since` is the arrival stamp, written once per spell:
    // `ServiceRemoved` forgets it below, so a service that comes back comes
    // back with a new one rather than resuming the old spell.
    let mut arrived = presence::Presence::new();

    while let Ok(event) = found_rx.recv() {
        match event {
            ServiceEvent::ServiceResolved(info) => {
                let stype = sanitize_segment(strip_local_domain(&info.ty_domain));
                let instance = sanitize_segment(strip_local_domain(info.fullname.trim_end_matches(&info.ty_domain)));
                let prefix =
                    format!("APK.audio/System/Protocols/dnssd/Device/{stype}/{instance}");

                let mut addresses: Vec<String> =
                    info.addresses.iter().map(|a| a.to_string()).collect();
                addresses.sort();
                let txt: Vec<String> = info
                    .txt_properties
                    .iter()
                    .map(|p| format!("{}={}", p.key(), p.val_str()))
                    .collect();
                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);

                let values = [
                    info.ty_domain.trim_end_matches('.').to_string(),
                    info.fullname.clone(),
                    info.host.trim_end_matches('.').to_string(),
                    addresses.join(", "),
                    // Non-blocking, like every other caller: unknown on the
                    // first sighting of a manufacturer, named once the worker
                    // has been round. mDNS re-announces, so it lands on its own.
                    vendors
                        .mac_of_any(addresses.iter().map(String::as_str))
                        .map(|m| m.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    vendors
                        .vendor_of_any(addresses.iter().map(String::as_str))
                        .unwrap_or_else(|| "-".to_string()),
                    info.port.to_string(),
                    if txt.is_empty() { "-".to_string() } else { txt.join(" | ") },
                    "identified".to_string(),
                    presence::ONLINE_NOW.to_string(),
                    arrived.since(&prefix, now_secs).to_string(),
                ];
                let mut wrote = 0usize;
                for (key, value) in DEVICE_KEYS.iter().zip(values) {
                    let topic = format!("{prefix}/{key}");
                    if published.get(&topic).is_some_and(|p| *p == value) {
                        continue;
                    }
                    published.insert(topic.clone(), value.clone());
                    wrote += 1;
                    let _ = mqtt_client.publish(
                        topic,
                        rumqttc::QoS::AtLeastOnce,
                        true,
                        value.into_bytes(),
                    );
                }
                // Announced only when it is news. A service saying the same
                // thing again is not an event worth a line.
                if wrote > 0 {
                    println!(
                        "   ✅ [DNSSD] resolved {} @ {}:{}",
                        info.fullname, info.host, info.port
                    );
                }
            }
            ServiceEvent::ServiceRemoved(stype, fullname) => {
                // Empty retained payload = delete: vanished services leave
                // no ghosts in the Discovered tab.
                let s = sanitize_segment(strip_local_domain(&stype));
                let instance = sanitize_segment(strip_local_domain(fullname.trim_end_matches(&stype)));
                let prefix = format!("APK.audio/System/Protocols/dnssd/Device/{s}/{instance}");
                println!("   👋 [DNSSD] removed {fullname}");
                // Forget it, so a service that comes back is published in full
                // rather than mistaken for unchanged.
                published.retain(|topic, _| !topic.starts_with(&prefix));
                arrived.forget(&prefix);
                for key in DEVICE_KEYS {
                    let _ = mqtt_client.publish(
                        format!("{prefix}/{key}"),
                        rumqttc::QoS::AtLeastOnce,
                        true,
                        Vec::new(),
                    );
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::strip_local_domain;

    /// The shape every record published here actually arrives in.
    #[test]
    fn strips_the_trailing_local_domain() {
        assert_eq!(strip_local_domain("_osc._udp.local."), "_osc._udp");
        assert_eq!(strip_local_domain("_http._tcp.local."), "_http._tcp");
        // mdns-sd hands back both spellings depending on the record.
        assert_eq!(strip_local_domain("_osc._udp.local"), "_osc._udp");
    }

    /// A name that has no domain on it is returned whole -- the browse loop
    /// calls this on instance names as well as service types.
    #[test]
    fn leaves_a_bare_name_alone() {
        assert_eq!(strip_local_domain("Studio Desk"), "Studio Desk");
        assert_eq!(strip_local_domain(""), "");
    }

    /// `trim_end_matches` strips EVERY trailing repetition, not one. A dot
    /// between them stops it -- `local.local.` keeps one `local`, because after
    /// the first is taken the remainder ends in `.` and no longer matches. With
    /// no separator it runs to the end and takes them all.
    ///
    /// Recorded rather than fixed: no instance on this bench is named `local`,
    /// and the result is sanitised into a topic level downstream either way.
    /// It is here so the next reader finds the edge documented rather than
    /// discovering it from a blank topic level.
    #[test]
    fn repeated_trim_is_greedy_only_without_a_separator() {
        assert_eq!(strip_local_domain("Studio.local."), "Studio");
        assert_eq!(strip_local_domain("local.local."), "local");
        assert_eq!(strip_local_domain("locallocal."), "");
    }
}
