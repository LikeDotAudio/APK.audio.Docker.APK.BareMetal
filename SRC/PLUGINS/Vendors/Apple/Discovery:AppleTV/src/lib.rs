// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-appletv` — Apple TV / AirPlay receiver discovery.
//!
//! An Apple TV is chatty on mDNS, and each service answers a different question:
//!
//! | Service | Port | What it tells you |
//! |---|---|---|
//! | `_airplay._tcp` | 7000 | AirPlay video / screen mirroring receiver |
//! | `_raop._tcp` | 7000 | AirPlay **audio** (Remote Audio Output Protocol) — the richest TXT |
//! | `_homekit._tcp` | ephemeral | HomeKit accessory (paired) |
//! | `_hap._tcp` | ephemeral | HomeKit Accessory Protocol |
//! | `_companion-link._tcp` | ephemeral | Continuity / Handoff |
//! | `_mediaremotetv._tcp` | ephemeral | Media Remote (the Remote app) |
//! | `_touch-able._tcp` | ephemeral | legacy DACP remote |
//! | `_sleep-proxy._udp` | ephemeral | Bonjour Sleep Proxy — it answers for sleeping devices |
//!
//! As with printers, that is **one device with many roles**, so this agent emits
//! one row per device and turns the service list into a `roles` column.
//! Grouping is by **hostname**, which every service shares.
//!
//! # What the `_raop` TXT actually carries
//!
//! ```text
//! am=AppleTV5,3     model identifier  -> decoded to a marketing name
//! ov=26.5           OS version (tvOS)
//! vs=950.7.1        AirPlay source version
//! cn=0,1,2,3        audio codecs      -> PCM, ALAC, AAC, AAC-ELD
//! md=0,1,2          metadata support  -> text, artwork, progress
//! et=0,3,5          encryption types
//! ft=0x5A7FDFD5,…   feature bitmask
//! pk=…              public key (pairing identity)
//! ```
//!
//! Codec and metadata lists are decoded because they are short, stable and
//! documented. The feature bitmask is **not** decoded: its bits are only partly
//! public and vary by tvOS release, so it is published raw rather than guessed
//! at — the same rule applied to the Cast capability mask.
//!
//! # Scope
//!
//! Discovery, plus as much control as an unpaired sender can reach.
//!
//! Discovery answers "what Apple hardware is on this network, and what will it
//! accept?" — and that was the whole of this agent, deliberately, until every
//! discovered device gained a console. A console whose transport bar does
//! nothing is worse than no console, so [`airplay`] drives the HTTP command
//! surface on port 7000 and [`control`] bridges it to the console's topics.
//!
//! What that reaches is bounded and the boundary is stated rather than papered
//! over: a receiver with no pairing requirement is driven; a current tvOS
//! refuses at the transport, because `pk`/`et` above advertise that it expects a
//! HomeKit-style pairing first. That handshake — SRP6a, then a Curve25519
//! exchange keying a ChaCha20-Poly1305 channel — is a protocol implementation in
//! its own right whose correctness cannot be established without the hardware,
//! so it is not half-written here. The refusal is reported to the console's
//! `paired` readout instead, which is the difference between a control surface
//! that is honest about its reach and one that silently does nothing.

pub mod airplay;
pub mod control;

pub use control::run_control_agent;

use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;
use apkaudio_contracts::device_publish::{Register, Sighting};
use apkaudio_contracts::presence;
use apkaudio_contracts::topics::sanitize_segment;

/// Services an Apple TV (or other AirPlay receiver) advertises, with the short
/// role label used in the `roles` column.
const APPLE_SERVICES: [(&str, &str); 8] = [
    ("_airplay._tcp.local.", "airplay"),
    ("_raop._tcp.local.", "airplay-audio"),
    ("_homekit._tcp.local.", "homekit"),
    ("_hap._tcp.local.", "homekit-hap"),
    ("_companion-link._tcp.local.", "continuity"),
    ("_mediaremotetv._tcp.local.", "media-remote"),
    ("_touch-able._tcp.local.", "remote-legacy"),
    ("_sleep-proxy._udp.local.", "sleep-proxy"),
];

const DEVICE_KEYS: [&str; 15] = [
    "device",
    "model",
    "model_id",
    "os_version",
    "airplay_version",
    "roles",
    "audio_codecs",
    "metadata",
    "features_raw",
    "addresses",
    // Neither is advertised. Both are recovered from the SLAAC IPv6 address,
    // which carries the host's MAC in its low 64 bits — `mac` is the address
    // itself, `vendor` is who holds that IEEE block. Blank for a host using
    // privacy addressing, where the interface ID is genuinely random.
    "mac",
    "vendor",
    "status",
    // `-1` while the host is advertising — see `apkaudio_contracts::presence`.
    "last_online",
    "online_since",
];

/// Apple model identifiers seen on AirPlay receivers.
///
/// Only identifiers that are unambiguous are mapped. Anything unknown returns
/// the raw identifier rather than a guess — `AppleTV14,1` meaning nothing to
/// this table is better than it meaning the wrong thing.
pub fn decode_model(am: &str) -> String {
    let name = match am.trim() {
        "AppleTV3,1" | "AppleTV3,2" => "Apple TV (3rd gen)",
        "AppleTV5,3" => "Apple TV HD (4th gen)",
        "AppleTV6,2" => "Apple TV 4K (1st gen)",
        "AppleTV11,1" => "Apple TV 4K (2nd gen)",
        "AppleTV14,1" => "Apple TV 4K (3rd gen)",
        "AudioAccessory1,1" | "AudioAccessory1,2" => "HomePod",
        "AudioAccessory5,1" => "HomePod mini",
        "AudioAccessory6,1" => "HomePod (2nd gen)",
        "" => return "Unknown".to_string(),
        other => return other.to_string(),
    };
    name.to_string()
}

/// Decode the `cn` audio-codec list.
///
/// Documented and stable: 0=PCM, 1=ALAC, 2=AAC, 3=AAC-ELD.
pub fn decode_codecs(cn: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for token in cn.split(',') {
        let name = match token.trim() {
            "0" => "PCM",
            "1" => "ALAC",
            "2" => "AAC",
            "3" => "AAC-ELD",
            "" => continue,
            _ => continue, // unknown code: silently skip rather than invent
        };
        if !out.contains(&name) {
            out.push(name);
        }
    }
    if out.is_empty() { "-".to_string() } else { out.join(", ") }
}

/// Decode the `md` metadata-capability list: 0=text, 1=artwork, 2=progress.
pub fn decode_metadata(md: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for token in md.split(',') {
        let name = match token.trim() {
            "0" => "text",
            "1" => "artwork",
            "2" => "progress",
            _ => continue,
        };
        if !out.contains(&name) {
            out.push(name);
        }
    }
    if out.is_empty() { "-".to_string() } else { out.join(", ") }
}


/// Unix milliseconds. `now_secs` is what the retained `online_since` field
/// wants; a DeviceRecord stamp is ISO with milliseconds, so it wants this.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// What kind of thing the roles say this is.
///
/// Read downstream by `element.rs::KEYWORDS`, which infers direction from
/// class words for anything it cannot measure on the bus — so "Speaker" here
/// is what earns an AirPlay receiver an NMOS Receiver rather than nothing.
/// An Apple TV that also does HomeKit is still a player; audio-only AirPlay
/// with no video role is a speaker.
fn apple_device_class(roles: &BTreeSet<String>) -> String {
    let has = |r: &str| roles.iter().any(|x| x == r);
    if has("airplay") {
        "Media Player".to_string()
    } else if has("airplay-audio") {
        "Speaker".to_string()
    } else if has("homekit") || has("homekit-hap") {
        "Home Accessory".to_string()
    } else {
        "AirPlay Device".to_string()
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Default, Clone)]
struct Device {
    name: String,
    txt: HashMap<String, String>,
    roles: BTreeSet<String>,
    addresses: BTreeSet<String>,
    /// Every instance name this host has answered to, in the order mDNS
    /// happened to resolve them. Not decoration: the retained topics this agent
    /// used to write were keyed on the CURRENT name, and the name changes as
    /// services arrive, so each one it was ever known by is a row still sitting
    /// on the broker. See `run_browse_agent`.
    aliases: BTreeSet<String>,
}

/// Blocking browse loop — run on a dedicated thread.
pub fn run_browse_agent(mqtt_host: &str, mqtt_port: u16) {
    let mut opts = rumqttc::MqttOptions::new("apkaudio-appletv", mqtt_host, mqtt_port);
    opts.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        opts.set_credentials(username, password);
    }
    let (mqtt_client, mut connection) = rumqttc::Client::new(opts, 32);
    let vendors = apkaudio_maclookup::MacVendors::start();
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            "appletv",
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    let mdns = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("❌ [APPLETV] could not start mDNS daemon: {e}");
            return;
        }
    };

    let (tx, rx) = std::sync::mpsc::channel::<(String, ServiceEvent)>();
    for (stype, role) in APPLE_SERVICES {
        match mdns.browse(stype) {
            Ok(receiver) => {
                let tx = tx.clone();
                let role = role.to_string();
                std::thread::spawn(move || {
                    while let Ok(ev) = receiver.recv() {
                        if tx.send((role.clone(), ev)).is_err() {
                            break;
                        }
                    }
                });
            }
            Err(e) => eprintln!("   ⚠️  [APPLETV] cannot browse {stype}: {e}"),
        }
    }
    drop(tx);

    println!("🚀 [APPLETV] browsing AirPlay/HomeKit/Continuity (one row per device, not per role)");

    // Hostname is the join key: every service on one device shares it.
    let mut devices: HashMap<String, Device> = HashMap::new();

    // Name-keyed prefixes already retracted this run, so a device that resolves
    // eight services does not publish eight identical retractions.
    let mut cleared: BTreeSet<String> = BTreeSet::new();
    // What was last published per topic, and when each host arrived. One Apple
    // TV answers on five service types and re-announces continuously, so every
    // one of those used to rewrite all fifteen attributes and print a line.
    let mut published: HashMap<String, String> = HashMap::new();
    let mut arrived = presence::Presence::new();
    // The same device, said in the one document the NMOS bridge reads. The
    // fifteen retained fields above are what the Discovered table draws from
    // and they stay; `Server:Discovery:NMOS/bridge` subscribes to
    // `APK.audio/Discovery/+/+` and cannot see them, because `element.rs`
    // classifies `System/Protocols/…` as an agent root on purpose. So this is
    // an addition, not a replacement: two readers, two shapes, one browse.
    let mut discovered = Register::new();

    while let Ok((role, event)) = rx.recv() {
        let ServiceEvent::ServiceResolved(info) = event else {
            continue;
        };
        let host = info.get_hostname().trim_end_matches('.').to_string();
        if host.is_empty() {
            continue;
        }

        let entry = devices.entry(host.clone()).or_default();
        entry.roles.insert(role.clone());
        for a in info.get_addresses() {
            let s = a.to_string();
            if s.contains('.') {
                entry.addresses.insert(s);
            }
        }
        // Merge TXT without clobbering: `_raop` carries the rich record, the
        // others are nearly empty. Last-write-wins would erase the good data.
        for prop in info.get_properties().iter() {
            let v = prop.val_str().to_string();
            if !v.is_empty() {
                entry.txt.entry(prop.key().to_ascii_lowercase()).or_insert(v);
            }
        }
        // Friendly name: `_raop` instances are `<mac>@<Name>`; everything else
        // uses the plain instance name.
        let fullname = info.get_fullname().to_string();
        let instance = fullname
            .split_once("._")
            .map(|(s, _)| s.to_string())
            .unwrap_or_default();
        let friendly = instance
            .split_once('@')
            .map(|(_, n)| n.to_string())
            .unwrap_or(instance);
        if !friendly.is_empty() {
            entry.aliases.insert(friendly.clone());
        }
        if !friendly.is_empty() && (entry.name.is_empty() || role == "airplay-audio") {
            entry.name = friendly;
        }

        let d = entry.clone();
        // Only publish once something has actually identified the device.
        // `_sleep-proxy` alone is a Bonjour feature, not an Apple TV — a router
        // can offer it, and claiming that as an Apple TV would be wrong.
        let identifying = d.roles.iter().any(|r| {
            matches!(r.as_str(), "airplay" | "airplay-audio" | "homekit" | "homekit-hap" | "media-remote")
        });
        if !identifying {
            continue;
        }

        let get = |k: &str| d.txt.get(k).cloned().unwrap_or_default();
        let model_id = get("am");
        let name = if d.name.is_empty() { host.clone() } else { d.name.clone() };

        // The topic key is the HOSTNAME — see the note below the values for why
        // it is not the friendly name. Wanted here because it is also what the
        // arrival register is keyed on: the one identity that does not change
        // while the device is being discovered.
        let key = sanitize_segment(&host);
        let prefix = format!("APK.audio/System/Protocols/appletv/Device/{key}");

        let values = [
            name.clone(),
            decode_model(&model_id),
            if model_id.is_empty() { "-".into() } else { model_id.clone() },
            { let ov = get("ov"); if ov.is_empty() { "-".into() } else { ov } },
            { let vs = get("vs"); if vs.is_empty() { "-".into() } else { vs } },
            d.roles.iter().cloned().collect::<Vec<_>>().join(", "),
            decode_codecs(&get("cn")),
            decode_metadata(&get("md")),
            { let ft = get("ft"); if ft.is_empty() { "-".into() } else { ft } },
            d.addresses.iter().cloned().collect::<Vec<_>>().join(", "),
            {
                let addrs: Vec<String> = d.addresses.iter().cloned().collect();
                vendors
                    .mac_of_any(addrs.iter().map(String::as_str))
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "-".to_string())
            },
            {
                let addrs: Vec<String> = d.addresses.iter().cloned().collect();
                vendors
                    .vendor_of_any(addrs.iter().map(String::as_str))
                    .unwrap_or_else(|| "-".to_string())
            },
            "identified".to_string(),
            presence::ONLINE_NOW.to_string(),
            arrived.since(&key, now_secs()).to_string(),
        ];

        // The topic key is the HOSTNAME, which is also the join key above — one
        // box, one set of retained topics, however many services it advertises
        // and in whatever order they resolve.
        //
        // It used to be the friendly name, and that is why the Discovered table
        // showed one Apple TV three times. The name is not stable while a device
        // is being discovered: `_sleep-proxy` resolves first and its instance is
        // `70-35-60-63.1 Living Room`, `_raop` resolves later and its instance is
        // `<mac>@Living Room`. Each spelling was a topic key, every topic was
        // retained, and nothing ever retracted the previous one — so the row a
        // person saw was not a device, it was a name the device had passed
        // through on its way to being identified.
        //
        // And retract what the old key wrote. Only names THIS host answered to
        // are cleared, and only once per run: an empty retained payload is how
        // MQTT deletes, and deleting a topic on a guess would take a real device
        // off the table.
        for alias in d.aliases.iter() {
            let stale = sanitize_segment(alias);
            if stale == key || !cleared.insert(stale.clone()) {
                continue;
            }
            let stale_prefix = format!("APK.audio/System/Protocols/appletv/Device/{stale}");
            println!("   🧹 [APPLETV] clearing the row {name} used to be filed under: {stale}");
            for key_name in DEVICE_KEYS {
                let _ = mqtt_client.publish(
                    format!("{stale_prefix}/{key_name}"),
                    rumqttc::QoS::AtLeastOnce,
                    true,
                    Vec::new(),
                );
            }
        }
        let mut wrote = 0usize;
        for (field, value) in DEVICE_KEYS.iter().zip(values) {
            let topic = format!("{prefix}/{field}");
            if published.get(&topic).is_some_and(|prev| *prev == value) {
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
        // And the same sighting as a DeviceRecord, for the registry side.
        //
        // IDENTITY IS THE MAC, THEN THE HOSTNAME — never the friendly name and
        // never the IP. The comment above this block spends a paragraph on why
        // the name is not stable while a device is being discovered; the IP is
        // not stable either, because it is whatever DHCP said this week. The
        // MAC is hardware and the hostname is what this agent already keys its
        // whole join on, so `deviceId` moves only when the device does.
        let mac = {
            let addrs: Vec<String> = d.addresses.iter().cloned().collect();
            vendors.mac_of_any(addrs.iter().map(String::as_str)).map(|m| m.to_string())
        };
        let mut sighting = Sighting::new("appletv", &host)
            .class(&apple_device_class(&d.roles))
            .made_by(
                &vendors
                    .vendor_of_any(d.addresses.iter().map(String::as_str))
                    .unwrap_or_else(|| "Apple".to_string()),
                &decode_model(&model_id),
            )
            .status(apkaudio_contracts::device_record::DeviceRecordStatus::Identified);
        if let Some(mac) = mac.as_deref() {
            sighting = sighting.serial(mac);
        }
        if !model_id.is_empty() {
            sighting = sighting.raw_idn(&model_id);
        }
        let os = get("ov");
        if !os.is_empty() {
            sighting = sighting.firmware(&os);
        }
        // The addresses are the one fact the document would otherwise lose:
        // `address` carries the hostname for the stability reason above, so
        // where it actually answers goes here rather than nowhere.
        if !d.addresses.is_empty() {
            sighting = sighting.notes(&format!(
                "reachable at {}",
                d.addresses.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        match discovered.observe(&sighting, now_ms()) {
            Ok(Some(publication)) => {
                let _ = mqtt_client.publish(
                    publication.topic,
                    rumqttc::QoS::AtLeastOnce,
                    true,
                    publication.payload.into_bytes(),
                );
            }
            Ok(None) => {}
            Err(e) => eprintln!("   ⚠️  [APPLETV] {name} not published as a DeviceRecord: {e}"),
        }

        // Only when it is news. The roles accumulate as the five services
        // resolve, so the first few announcements ARE news and print; the
        // hundreds after them are the same device saying the same thing.
        if wrote > 0 {
            println!(
                "   ✅ [APPLETV] {name} — {} ({}) roles: {}",
                decode_model(&model_id),
                if model_id.is_empty() { "?" } else { &model_id },
                d.roles.iter().cloned().collect::<Vec<_>>().join("/")
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_model_on_this_network() {
        // The Living Room unit.
        assert_eq!(decode_model("AppleTV5,3"), "Apple TV HD (4th gen)");
        assert_eq!(decode_model("AppleTV14,1"), "Apple TV 4K (3rd gen)");
        assert_eq!(decode_model("AudioAccessory5,1"), "HomePod mini");
    }

    /// An unknown identifier must survive verbatim, not become a wrong guess.
    #[test]
    fn unknown_models_pass_through_unchanged() {
        assert_eq!(decode_model("AppleTV99,9"), "AppleTV99,9");
        assert_eq!(decode_model("iPhone16,1"), "iPhone16,1");
        assert_eq!(decode_model(""), "Unknown");
    }

    #[test]
    fn decodes_the_real_codec_and_metadata_lists() {
        // cn=0,1,2,3 and md=0,1,2 from the bench.
        assert_eq!(decode_codecs("0,1,2,3"), "PCM, ALAC, AAC, AAC-ELD");
        assert_eq!(decode_metadata("0,1,2"), "text, artwork, progress");
        assert_eq!(decode_codecs(""), "-");
        assert_eq!(decode_metadata(""), "-");
    }

    /// Unrecognised codes are skipped rather than invented.
    #[test]
    fn unknown_codes_are_skipped_not_guessed() {
        assert_eq!(decode_codecs("0,99"), "PCM");
        assert_eq!(decode_metadata("7"), "-");
    }

    #[test]
    fn sanitize_segment_neutralises_topic_metacharacters() {
        assert_eq!(sanitize_segment("Living Room"), "Living_Room");
        assert_eq!(sanitize_segment("a/b+c#d"), "a_b_c_d");
    }
}

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
