// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The VISA instrument scan: one background task that owns the whole discovery
//! pass, from the retained warm start through the subnet sweep to the declared
//! instruments a probe can never find.
//!
//! Split out of `main.rs` for WP-18 / PLAN-45.02 and PLAN-19.05's step 3 — the
//! entry point carried this loop inline, 518 lines of instrument attribution
//! inside a function whose contract says it starts threads and does not
//! sequence them.
//!
//! Owns the `Mirror` that rebuilds the Discovered tab, because the mirror and
//! the scan are one clock: the rebuild has to happen after the retained tree
//! has settled and `main` has no way to know when that is. `main` calls `spawn`
//! and never speaks to it again.
//!
//! It must NOT be the only writer of the Discovered tab. The dozen network
//! agents publish continuously and the watcher spawned here keeps their rows
//! live whether or not a scan ever runs — which is why `--no-scan` skips the
//! sweep and nothing else.

use std::path::PathBuf;

use super::visa::{harvest_retained_documents, probe_idn_by_host, scan_log,
                  set_scan_state, spawn_visa_heartbeat, spawn_visa_write_daemon};
use crate::{discovered, instruments};

/// How long an instrument may go unsighted before its presence says offline.
///
/// The trust window and nothing longer: an instrument is present only while its
/// last identity-proving answer is younger than `VERIFIED_TTL_SECS`. This was
/// three passes (990 s) — which is how a generator whose DHCP lease had moved
/// went on reading online for a quarter of an hour at an address a Chromecast
/// now holds.
const PRESENCE_INACTIVE_AFTER: std::time::Duration =
    std::time::Duration::from_secs(apkaudio_visa::device_doc::VERIFIED_TTL_SECS);

fn visa_scan_interval_secs() -> u64 {
    std::env::var("APKAUDIO_VISA_SCAN_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30)
}

/// Start the Discovered mirror and the VISA scan loop that feeds it.
///
/// The mirror is spawned synchronously, before the task, for the same reason it
/// always was: `spawn_watcher` and the first rebuild both run inside the task
/// and both need the mirror to already exist.
pub(crate) fn spawn(root: PathBuf, mqtt_host: String, mqtt_port: u16, no_scan: bool) {
    // Discovered-device panels and live tables (see discovered.rs).
    // One mirror of the retained discovery tree serves both the scan loop, which
    // rebuilds the panel FILES, and the watcher task, which keeps the rows live.
    let discovered_mirror = discovered::Mirror::spawn(root.clone(), &mqtt_host, mqtt_port);

    // The instruments' STATUS, one retained document per instrument at
    // `APK.audio/Discovery/visa/{deviceId}` (PLAN-3318.01) — the same tracker
    // every discovery plugin reports through, with its own session and its one
    // five-second tick.
    apk_plugin_runner::presence::start(
        "visa",
        &mqtt_host,
        mqtt_port,
        vec!["visa".to_string()],
        Some(PRESENCE_INACTIVE_AFTER),
    );

    let (visa_mqtt_host, visa_mqtt_port) = (mqtt_host.clone(), mqtt_port);
    let args_no_scan = no_scan;
    let root_for_scan = root.clone();
    tokio::spawn(async move {
        println!("🚀 [AGENT] Launching Native VISA Agent (Background Scan)...");

        // Let the retained tree land before anything is written. The first scan
        // starts immediately, and its opening rebuild would otherwise run against
        // an empty mirror — which does not merely write empty tables, it PRUNES
        // every existing category folder for having no devices in it.
        discovered_mirror.settle().await;
        // Rows go live from here, whether or not a scan ever runs: the dozen
        // network agents publish continuously and none of them needs VISA.
        discovered_mirror.spawn_watcher();

        let mut mqttoptions = rumqttc::MqttOptions::new("apkaudio-visa-scanner", &visa_mqtt_host, visa_mqtt_port);
        mqttoptions.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            mqttoptions.set_credentials(username, password);
        }
        let (mqtt_client, mut mqtt_connection) = rumqttc::Client::new(mqttoptions, 10);

        std::thread::spawn(move || {
            apkaudio_contracts::broker_backoff::drain(
                "visa-scanner",
                mqtt_connection.iter(),
                |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
                |_| {},
            );
        });

        // The Write daemon and the scan loop share the topic→resource map:
        // every rescan swaps in a fresh mapping.
        let topic_to_resource: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>> =
            Default::default();
        // Rescan trigger: the Discovered tab's Scan panel publishes value=1
        // (non-retained) to .../visa/Device/Rescan; the daemon thread signals
        // this loop. Capacity 1: triggers during a running scan coalesce.
        let (rescan_tx, mut rescan_rx) = tokio::sync::mpsc::channel::<()>(1);

        // Resources that must never be sent a query.
        //
        // The heartbeat re-verifies one instrument a minute with `*IDN?`. A
        // listen-only unit cannot answer that, so it would be marked
        // unreachable for ever, and every rotation would spend the probe
        // timeout holding a GPIB gateway that other instruments are queued
        // behind. Declared devices name themselves here and the heartbeat
        // steps over them.
        let listen_only: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>> =
            Default::default();

        spawn_visa_write_daemon(topic_to_resource.clone(), rescan_tx, visa_mqtt_host.clone(), visa_mqtt_port);
        // Raised for the duration of a scan so the heartbeat stands aside: a
        // GPIB gateway serves one link at a time, and two probers competing for
        // it is how a healthy instrument reports as missing.
        let scanning_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        spawn_visa_heartbeat(topic_to_resource.clone(), scanning_flag.clone(),
                             listen_only.clone(), visa_mqtt_host.clone(), visa_mqtt_port);

        // Seed the cleanup map from what is ALREADY retained on the broker.
        //
        // Retained topics outlive this process; the in-memory map does not. After
        // a restart the agent had no record of what it had published, so device
        // topics from previous runs were never cleared — they simply accumulated.
        // The visible symptom was one instrument appearing as several rows in the
        // Discovered tab, each a fossil of an earlier scan, and no rescan could
        // remove them because nothing knew they existed.
        //
        // Harvesting them at boot makes the existing cleanup work across
        // restarts, which is what it always intended to do.
        {
            // Run on a plain OS thread, NOT this one.
            //
            // This task is a `tokio::spawn`, so it runs on a runtime worker.
            // `harvest_retained_device_prefixes` iterates a blocking rumqttc
            // `Connection`, and that iterator calls `Runtime::block_on`
            // internally (rumqttc client.rs:433) — starting a runtime from
            // inside one, which tokio panics on. The panic killed this whole
            // task before it ever scanned, so no VISA device topics were ever
            // published and every instrument silently vanished from the
            // Discovered tab. A plain thread carries no runtime context, so
            // rumqttc's own runtime is free to block there.
            //
            // The other `connection.iter()` calls in this file were already on
            // `std::thread::spawn` for the same reason; this one was the outlier.
            let harvested_docs = {
                let host = visa_mqtt_host.clone();
                std::thread::spawn(move || harvest_retained_documents(&host, visa_mqtt_port))
                    .join()
                    .unwrap_or_default()
            };
            // WHAT THE BUS REMEMBERS IS NOT WHAT IS TRUE NOW. Boot is a clean
            // slate of trust, before the first scan: every retained document
            // is adopted into this process's store (so the heartbeat and the
            // scan can amend it) and republished at once as stale — connected
            // 0, reachable 0, its `verified_at` left as it was so its age stays
            // readable. It is present again only after answering `*IDN?` as
            // itself. Under `--no-scan` this is what stops yesterday's bench
            // reading green; its resources stay as hints for the heartbeat.
            //
            // A prefix known only from the old per-field leaves has no document
            // to demote and is wiped outright; every other one has its legacy
            // leaves wiped, which the top-of-pass wipe used to do.
            let mut demoted = 0usize;
            let mut harvested: std::collections::HashMap<String, String> = Default::default();
            for (prefix, (resource, doc)) in harvested_docs {
                match doc {
                    Some(doc) => {
                        super::visa::wipe_legacy_leaves(&mqtt_client, &prefix);
                        if let Some(payload) = apkaudio_visa::device_doc::adopt(&prefix, doc) {
                            let _ = mqtt_client.publish(prefix.clone(), rumqttc::QoS::AtLeastOnce, true,
                                                        payload.into_bytes());
                            demoted += 1;
                        }
                    }
                    None => super::visa::wipe_device(&mqtt_client, &prefix),
                }
                harvested.insert(prefix, resource);
            }
            if demoted > 0 {
                println!("   ⏳ [VISA AGENT] {demoted} retained device(s) republished as stale until they answer again");
            }
            if !harvested.is_empty() {
                let with_address = harvested.values().filter(|r| !r.is_empty()).count();
                println!("   🧹 [VISA AGENT] adopted {} retained device prefix(es) from a previous run ({} with a known address)",
                         harvested.len(), with_address);
                let mut map = topic_to_resource.lock().unwrap();
                for (prefix, resource) in harvested {
                    // The address is kept, not discarded. The cleanup only needs
                    // the keys, but the first scan of this run uses the values as
                    // its warm start — see the WARM START note in the scan loop.
                    let entry = map.entry(prefix).or_insert_with(String::new);
                    if entry.is_empty() {
                        *entry = resource;
                    }
                }
            }
        }

        // --no-scan: come up on what is already known.
        //
        // The scan is the slow, noisy part of a boot — a subnet gateway hunt
        // plus an *IDN? probe per candidate — and it is pure waste when the
        // bench has not changed and you only want the site back. Skipping the
        // FIRST pass leaves everything else intact: the write daemon, the
        // heartbeat, the panels built from the retained tree, and the rescan
        // trigger. The instruments are the ones the last scan found.
        let mut skip_scan = args_no_scan;
        // Whether the pass about to run starts from a clean slate of trust:
        // the boot pass and any pass a live Rescan asked for. A timer pass
        // does not demote first — each document is still held to its own
        // VERIFIED_TTL_SECS by the heartbeat and by every reader.
        let mut clean_slate = true;
        loop {

        if skip_scan {
            skip_scan = false;
            println!("⏭️  [VISA AGENT] --no-scan — using the instruments already on the bus.");
            set_scan_state(&mqtt_client, "idle");
            scanning_flag.store(false, std::sync::atomic::Ordering::Relaxed);
            discovered_mirror.set_scanning(false);
            discovered_mirror.settle().await;
            discovered_mirror.build_async().await;
            let interval = visa_scan_interval_secs();
            println!("⏸️  [VISA AGENT] Scan idle — auto-rescan in {}s or publish 1 to APK.audio/System/Protocols/visa/Device/Rescan.", interval);
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(interval)) => {
                    println!("⏰ [VISA AGENT] {}s background discovery timer triggered.", interval);
                    clean_slate = false;
                }
                msg = rescan_rx.recv() => {
                    if msg.is_none() {
                        break;
                    }
                    println!("🔁 [VISA AGENT] Rescan triggered from the bus.");
                    clean_slate = true;
                }
            }
        }

        // WHERE THE INSTRUMENTS WERE LAST TIME — read before anything is wiped.
        //
        // On the first pass these are the addresses harvested off the retained
        // tree at boot; on a rescan they are what the previous pass found. Both
        // answer the same question, which is the only question worth asking
        // before a subnet sweep: has anything actually moved?
        //
        // Taken here, at the top of the pass, before this pass swaps the map.
        // They are HINTS of where to look first and nothing more: each must
        // answer `*IDN?` again before anything is published from it.
        let known_resources: Vec<String> = {
            let map = topic_to_resource.lock().unwrap();
            let mut seen = std::collections::HashSet::new();
            map.values()
                .filter(|r| !r.trim().is_empty())
                .filter(|r| seen.insert((*r).clone()))
                .cloned()
                .collect()
        };

        // A SWEEP IS A CLEAN SLATE OF TRUST. On a pass a live Rescan asked
        // for (and the boot pass), every document published before loses its
        // presence NOW — connected 0, reachable 0, status `stale`, its
        // `verified_at` untouched — and gets it back only by answering `*IDN?`
        // as itself during this sweep. The remembered resources above are
        // still tried first: as hints of where to look, never as evidence.
        //
        // Nothing is wiped here any more. A document the sweep does not
        // republish is wiped when the sweep ends (see `unpublished` below), so
        // devices that moved category or disappeared still do not linger —
        // they are just not deleted before anyone knows whether they are there.
        {
            let old_prefixes: Vec<String> =
                topic_to_resource.lock().unwrap().keys().cloned().collect();
            if clean_slate {
                let demoted = distrust_all(&old_prefixes, |prefix, payload| {
                    let _ = mqtt_client.publish(prefix.to_string(), rumqttc::QoS::AtLeastOnce, true,
                                                payload.into_bytes());
                });
                if demoted > 0 {
                    println!("   ⏳ [VISA AGENT] sweep is a clean slate — {demoted} device(s) stale until they answer as themselves");
                }
            }
            // The Discovery documents do NOT go with them (PLAN-3318.01). They
            // used to be retracted here and rewritten by the sweep — a
            // clear-and-rewrite of every instrument every five minutes, which
            // the capture recorded as history. They are presence now: an
            // instrument that has been unplugged goes offline on the tracker's
            // clock, and one still there writes nothing.
        }

        scanning_flag.store(true, std::sync::atomic::Ordering::Relaxed);
        set_scan_state(&mqtt_client, "scanning");
        scan_log(&mqtt_client, "info", "Scan started — hunting for VXI-11/LAN gateways and instruments…");
        // Told directly rather than read back off the bus. The mirror does
        // subscribe to the scan-state topic, but the publish above has not
        // round-tripped the broker yet, and the rebuild below is immediate —
        // it would render last scan's rows green while this scan invalidates
        // them.
        discovered_mirror.set_scanning(true);
        // Regenerate panels immediately so the tables show "scanning" rather than
        // last scan's results while this one runs.
        discovered_mirror.build_async().await;

        let mut counts: std::collections::HashMap<(String, String), usize> = std::collections::HashMap::new();

        // One physical instrument can be reachable by more than one transport —
        // a Rigol scope answers BOTH `TCPIP::<ip>::INSTR` (VXI-11) and
        // `TCPIP::<ip>::5555::SOCKET`, and showed up as two identical rows.
        // After *IDN? we know the real identity, so publish each instrument once.
        //
        // Keyed on the SERIAL, and only when the serial is actually meaningful.
        // This bench has four HP 34401A DMMs that all report serial "0"; keying
        // on (model, serial) alone would silently merge four real instruments
        // into one. When a device gives us nothing to identify itself with, every
        // resource is kept — a duplicate row is a far smaller error than a
        // disappeared instrument.
        let mut seen_identities: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();

        // Fresh map per scan; swapped into the shared handle after the loop.
        let mut scan_topic_to_resource = std::collections::HashMap::new();

        // TWO STAGES, AND THE SPLIT IS THE WHOLE POINT.
        //
        // This used to be one loop: probe a resource, publish it, probe the
        // next. The probe is a python3 subprocess with a three-second ceiling,
        // so twenty-six candidates were a minute and a quarter of strictly
        // sequential waiting — and every one of those seconds was spent
        // waiting on a socket, not computing anything.
        //
        // The probes are now concurrent (by host — see probe_idn_by_host, which
        // explains why the lane is the host and not the resource). The
        // ATTRIBUTION is not, and must not be: `Dev<n>` indices, the
        // first-sighting-wins dedup and the seen-identity set below are all
        // order-dependent, and network timing is not allowed a vote in what a
        // device is called. So stage one returns results in CANDIDATE order and
        // stage two walks them exactly as the old loop did.
        let mut attribute = |probed: Vec<(String, Option<serde_json::Value>)>| {
        let total = probed.len();
        for (i, (dev, parsed)) in probed.into_iter().enumerate() {
            scan_log(&mqtt_client, "info", format!("[{}/{}] probed {}", i + 1, total, dev));

            // `None` is a probe that never answered — timed out, or python3
            // could not be run at all. It is not a device saying "not me", and
            // it is deliberately not logged as one.
            if let Some(parsed) = parsed {
                    if parsed.get("error").is_none() {
                        let mut merged = parsed.as_object().unwrap().clone();
                        merged.insert("resource".to_string(), serde_json::Value::String(dev.clone()));
                        merged.insert("status".to_string(), serde_json::Value::String("identified".to_string()));
                        
                        let model = merged.get("model").and_then(|m| m.as_str()).unwrap_or("Unknown").to_string();
                        let (device_type, notes) = apkaudio_visa::known_devices::get_device_info(&model);
                        merged.insert("device_type".to_string(), serde_json::Value::String(device_type.clone()));
                        merged.insert("notes".to_string(), serde_json::Value::String(notes));
                        
                        // Suppress a second transport for an instrument already
                        // published. First sighting wins, and list_resources()
                        // orders sources USB -> mDNS -> subnet sweep, so the more
                        // specific discovery (and VXI-11 INSTR before raw SOCKET)
                        // is the one that survives.
                        let serial = merged.get("serial").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                        let serial_is_usable = !serial.is_empty()
                            && serial != "0"
                            && !serial.eq_ignore_ascii_case("none")
                            && !serial.eq_ignore_ascii_case("n/a");
                        if serial_is_usable {
                            let identity = (model.clone(), serial.clone());
                            if !seen_identities.insert(identity) {
                                scan_log(&mqtt_client, "info", format!(
                                    "{} (serial {}) already found on another transport — skipping {}",
                                    model, serial, dev));
                                continue;
                            }
                        }

                        let key = (device_type.clone(), model.clone());
                        let count = counts.entry(key).or_insert(0);
                        
                        let topic_prefix = format!("APK.audio/System/Protocols/visa/Device/{}/{}/Dev{}", device_type.replace(" ", "_"), model.replace(" ", "_"), count);
                        scan_topic_to_resource.insert(topic_prefix.clone(), dev.clone());
                        
                        let mut is_online = false;
                        if let Some(raw_idn) = merged.get("raw_idn").and_then(|r| r.as_str()) {
                            if !raw_idn.trim().is_empty() { is_online = true; }
                        }
                        
                        // Only an instrument that ANSWERED gets a presence
                        // claim. The scan used to stamp `last_online = now` on
                        // every row it touched, including the ones that failed
                        // to identify — a timestamp saying "seen now" on a
                        // device that did not answer is the plausible-wrong
                        // number this field kept producing. A row with no
                        // answer is left with whatever presence it already had,
                        // and `connected = 0` below is what colours it.
                        if is_online {
                            if let Ok(duration) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                                merged.insert(
                                    "last_online".to_string(),
                                    serde_json::Value::String(
                                        apkaudio_contracts::presence::ONLINE_NOW.to_string(),
                                    ),
                                );
                                merged.insert(
                                    "online_since".to_string(),
                                    serde_json::Value::Number(duration.as_secs().into()),
                                );
                            }
                        }
                        merged.insert("connected".to_string(), serde_json::Value::Number((if is_online { 1 } else { 0 }).into()));
                        merged.insert("reachable".to_string(), serde_json::Value::Number((if is_online { 1 } else { 0 }).into()));
                        // The proof, dated: this document is present only
                        // while this stamp is younger than VERIFIED_TTL_SECS.
                        // Every reader can apply that rule on its own.
                        if is_online {
                            merged.insert(
                                apkaudio_visa::device_doc::VERIFIED_AT.to_string(),
                                serde_json::Value::from(apkaudio_visa::device_doc::now_secs()),
                            );
                        }
                        
                        // Published below as ONE document, once presence has
                        // named the device — see apkaudio_visa::device_doc.
                        // The same instrument as a DeviceRecord.
                        //
                        // IDENTITY IS THE SERIAL WHEN THE SERIAL IS REAL, and
                        // the VISA resource string otherwise — the same rule
                        // `serial_is_usable` above already applies, and for the
                        // same reason: this bench has four HP 34401A DMMs that
                        // all report serial "0", so trusting the field blindly
                        // would merge four instruments into one row. `Dev{n}`
                        // is deliberately NOT identity — it is scan order, so
                        // it moves when an instrument is unplugged and the
                        // registry would rename every device after it.
                        {
                            let sighting = super::visa::visa_sighting(&dev, &merged, is_online);
                            if is_online {
                                apk_plugin_runner::presence::seen(&sighting, None);
                                if let Ok(presence) = sighting.topic() {
                                    merged.insert("presence_topic".to_string(), serde_json::Value::String(presence));
                                }
                            }
                        }
                        let _ = mqtt_client.publish(topic_prefix.clone(), rumqttc::QoS::AtLeastOnce, true,
                            apkaudio_visa::device_doc::put(&topic_prefix, merged.clone()).into_bytes());

                        let _ = mqtt_client.publish(format!("{}/Write", topic_prefix), rumqttc::QoS::AtLeastOnce, true, "");
                        let _ = mqtt_client.publish(format!("{}/Read", topic_prefix), rumqttc::QoS::AtLeastOnce, true, "");
                        
                        *count += 1;
                        
                        scan_log(&mqtt_client, "ok",
                            format!("identified {} {} at {}", 
                                merged.get("manufacturer").and_then(|m| m.as_str()).unwrap_or("?"),
                                model, dev));
                    } else {
                        scan_log(&mqtt_client, "warn",
                            format!("no identity from {} — {}", dev,
                                parsed.get("error").and_then(|e| e.as_str()).unwrap_or("no response")));
                    }
            }
        }
        };

        // WARM START — what the last run found, asked about first.
        //
        // A cold sweep is the expensive way to learn something this bench
        // already knows. The retained tree on the broker still carries the
        // `resource` string of every instrument the previous run identified, and
        // those addresses are the single best guess about where the instruments
        // are now: benches do not rearrange themselves between reboots.
        //
        // So they are probed before the sweep starts, not after it finishes.
        // The Discovered tab repopulates in about a second on a warm boot
        // instead of after a full subnet walk, and an instrument that HAS moved
        // costs one failed probe and is then found by the sweep like any other.
        // Nothing is trusted here — a remembered address still has to answer
        // `*IDN?` for itself before it is published.
        let warm: Vec<String> = known_resources
            .iter()
            .filter(|r| !r.trim().is_empty())
            .cloned()
            .collect();
        // Which hosts are LAN/GPIB gateways THIS pass, asked fresh. A
        // remembered `…::gpib7,1::INSTR` on a host that is not one (a LAN
        // instrument answers any VXI-11 device name as itself) is dropped
        // before it can be probed — see `scanner::gateway_backed`.
        let (warm, mut gateway_listings) = tokio::task::spawn_blocking(move || {
            let mut listings = std::collections::HashMap::new();
            let kept = apkaudio_visa::scanner::keep_gateway_backed(warm, &mut listings);
            (kept, listings)
        }).await.unwrap_or_default();
        if !warm.is_empty() {
            scan_log(&mqtt_client, "info", format!(
                "{} instrument(s) remembered from the last run — checking those first…", warm.len()));
            attribute(probe_idn_by_host(warm.clone()).await);
            // Rebuilt here, before the sweep, because this is the moment the
            // warm start is FOR: the bench that has not moved is on screen now
            // rather than at the end of a subnet walk. The rows still say
            // scanning — the sweep has not run, and a remembered instrument is
            // not yet a confirmed inventory.
            discovered_mirror.settle().await;
            discovered_mirror.build_async().await;
        }

        let devices = tokio::task::spawn_blocking(|| {
            apkaudio_visa::scan_for_devices::list_resources()
        }).await.unwrap_or_default();
        // The sweep already filtered its own gpib candidates; the same rule is
        // applied here once more against this pass's listings, which is also
        // what the declared instruments below are judged by.
        let (devices, listings) = tokio::task::spawn_blocking(move || {
            let mut listings = gateway_listings;
            let kept = apkaudio_visa::scanner::keep_gateway_backed(devices, &mut listings);
            (kept, listings)
        }).await.unwrap_or_default();
        gateway_listings = listings;

        // Anything the warm start already identified is not asked twice.
        let already: std::collections::HashSet<&String> = warm.iter().collect();
        let devices: Vec<String> = devices.into_iter().filter(|d| !already.contains(d)).collect();

        // ASRL never goes through the python probe: pyvisa opens a serial port
        // at its 9600-8N1 default and asks once, so an instrument on any other
        // line settings comes back a confident "no identity". The hunter below
        // negotiates baud, framing and flow control instead, and publishes a row
        // either way — see serial_publish.
        let (serial, devices): (Vec<String>, Vec<String>) =
            devices.into_iter().partition(|d| d.starts_with("ASRL"));

        scan_log(&mqtt_client, "info", format!("Found {} candidate resource(s); probing *IDN?…", devices.len()));
        attribute(probe_idn_by_host(devices).await);
        drop(attribute);

        // Serial, negotiated rather than guessed at. Mute ports publish too.
        if !serial.is_empty() {
            let found = tokio::task::spawn_blocking(
                apkaudio_visa::serial_hunter::hunt).await.unwrap_or_default();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs()).unwrap_or(0);
            for row in apkaudio_visa::serial_publish::rows_for(found, &mut counts, now) {
                scan_topic_to_resource.insert(row.topic_prefix.clone(), row.resource.clone());
                let mut doc = apkaudio_visa::device_doc::from_pairs(row.fields.iter().map(|(k, v)| (*k, v.clone())));
                if apkaudio_visa::device_doc::text(&doc, "connected") == "1" {
                    doc.insert(apkaudio_visa::device_doc::VERIFIED_AT.to_string(), serde_json::Value::from(now));
                }
                let _ = mqtt_client.publish(row.topic_prefix.clone(), rumqttc::QoS::AtLeastOnce, true,
                    apkaudio_visa::device_doc::put(&row.topic_prefix, doc).into_bytes());
                for key in ["Write", "Read"].iter().take(if row.commandable { 2 } else { 0 }) {
                    let _ = mqtt_client.publish(format!("{}/{}", row.topic_prefix, key),
                        rumqttc::QoS::AtLeastOnce, true, "");
                }
                scan_log(&mqtt_client, row.level, row.message);
            }
        }

        // ── instruments a scan can never find ───────────────────────────────
        //
        // The HP 3235 matrix takes commands and answers none of them, so
        // `*IDN?` returns nothing and every probe above concludes it is not
        // there. It is, and it is switching audio. A device like that is
        // DECLARED in its own capability sheet instead
        // (`Instruments/<Family>/<Model>/<Model>.gui`, `declared.resource`) and
        // joined to this scan's results here.
        //
        // Injected at the END on purpose: it takes whatever `Dev<n>` index is
        // left after the real probes, so a talking instrument of the same model
        // never has its topic taken by a declared one.
        let declared = instruments::declared_devices(&root_for_scan);
        // Their gateways, asked now (cached from above when already asked).
        let declared_hosts: Vec<String> = declared.iter()
            .filter_map(|d| apkaudio_visa::scanner::gpib_behind_gateway(&d.resource).map(|(h, _)| h))
            .filter(|h| !gateway_listings.contains_key(h))
            .collect();
        if !declared_hosts.is_empty() {
            let fresh = tokio::task::spawn_blocking(move || {
                apkaudio_visa::scanner::gateway_listings(&declared_hosts)
            }).await.unwrap_or_default();
            gateway_listings.extend(fresh);
        }
        for d in declared {
            let count = counts.entry((d.dtype.clone(), d.model.clone())).or_insert(0);
            let topic_prefix = format!(
                "APK.audio/System/Protocols/visa/Device/{}/{}/Dev{}",
                d.dtype.replace(' ', "_"), d.model.replace(' ', "_"), count);
            *count += 1;
            scan_topic_to_resource.insert(topic_prefix.clone(), d.resource.clone());
            if d.listen_only {
                listen_only.lock().unwrap().insert(d.resource.clone());
            }

            // Published like any other device so it appears on the Discovered
            // tab and `devices_from_collected` builds its panel — but `status`
            // says `declared`, not `identified`. Nothing asked this instrument
            // who it is, and the row must not imply otherwise.
            let now = apkaudio_visa::device_doc::now_secs();
            // The sheet says WHERE it is; only its gateway, asked now, can say
            // whether it is there. See `declared_presence`.
            let presence = declared_presence(&d.resource, &gateway_listings);
            let mut pairs: Vec<(&str, String)> = [
                ("model", d.model.as_str()),
                ("manufacturer", d.manufacturer.as_str()),
                ("device_type", d.dtype.as_str()),
                ("resource", d.resource.as_str()),
                ("notes", d.notes.as_str()),
                ("serial", ""),
                ("firmware", ""),
                ("raw_idn", ""),
            ].map(|(k, v)| (k, v.to_string())).to_vec();
            pairs.extend(declared_fields(presence, now));
            let doc = apkaudio_visa::device_doc::from_pairs(pairs);
            let _ = mqtt_client.publish(topic_prefix.clone(), rumqttc::QoS::AtLeastOnce, true,
                apkaudio_visa::device_doc::put(&topic_prefix, doc).into_bytes());
            let _ = mqtt_client.publish(format!("{topic_prefix}/Write"),
                rumqttc::QoS::AtLeastOnce, true, "");
            let _ = mqtt_client.publish(format!("{topic_prefix}/Read"),
                rumqttc::QoS::AtLeastOnce, true, "");
            scan_log(&mqtt_client, if presence.is_present() { "ok" } else { "warn" }, format!(
                "declared {} {} at {}{} — {}", d.manufacturer, d.model, d.resource,
                if d.listen_only { " (listen-only — never probed)" } else { "" },
                presence.describe()));
            if !presence.is_present() {
                // Nothing to put in a known state: nobody is there to hear it.
                continue;
            }

            // Put it in a known state, now, from here.
            //
            // The 3235 has no clear-all — `CLR` clears the state and `RESET`
            // restarts the unit, and neither is defined as leaving every
            // crosspoint open — so the sheet names `Open_All`, which is
            // `OPEN 000-999`: every relay in the frame, nothing connected to
            // anything.
            //
            // Sent by the orchestrator rather than seeded by the panel. A GUI
            // control that fires on mount is exactly the hazard MqttProvider
            // refuses for triggers: it would run every time somebody opened the
            // tab, and would not run at all if nobody did. "Once connected" is
            // a fact about the instrument, and this is the moment it becomes
            // true.
            for scpi in &d.on_connect {
                let _ = mqtt_client.publish(format!("{topic_prefix}/Write"),
                    rumqttc::QoS::AtLeastOnce, false, scpi.as_bytes());
                scan_log(&mqtt_client, "info",
                    format!("{} on connect -> {}", d.model, scpi));
            }
        }

        scanning_flag.store(false, std::sync::atomic::Ordering::Relaxed);
        set_scan_state(&mqtt_client, "idle");
        scan_log(&mqtt_client, "ok",
            format!("Scan complete — {} device(s) published to the bus", scan_topic_to_resource.len()));

        // A row this pass did not publish again was cleared above; its link
        // to presence goes with it. PLAN-3318.01.
        let unpublished: Vec<String> = topic_to_resource
            .lock()
            .unwrap()
            .keys()
            .filter(|prefix| !scan_topic_to_resource.contains_key(*prefix))
            .cloned()
            .collect();
        for prefix in &unpublished {
            apk_plugin_runner::presence::unlink(prefix);
            // Not found by this sweep: its document goes (it was only
            // demoted, not deleted, while the sweep ran).
            super::visa::wipe_device(&mqtt_client, prefix);
        }

        // Publish the fresh topic→resource mapping for the Write daemon.
        *topic_to_resource.lock().unwrap() = scan_topic_to_resource;

        // Regenerate the Discovered tab panels from the retained discovery
        // topics just published. Phase 4 replaces this whole pipeline with the
        // Device Registry + a live Discovered widget.
        discovered_mirror.set_scanning(false);
        // The instruments this scan just found are published but not yet
        // mirrored — the retained tree has to come back round the broker. Give
        // it the same settle window a fresh subscribe gets, or the rebuild
        // writes tables that are one scan behind.
        discovered_mirror.settle().await;
        discovered_mirror.build_async().await;

        // Release the network browsers, which have been holding since boot so
        // the bench got the network to itself. Idempotent, so a rescan simply
        // finds the gate already open.

        // Triggers that arrived DURING the scan are stale — the scan they
        // asked for just ran. This also absorbs the browser's 400 ms
        // settle-retained republish of the same press (forwarded live by
        // the broker), which would otherwise queue a second scan.
        // Signal healthy discovery completion without affecting active handles
        println!("✅ [VISA AGENT] Discovery completed successfully. Active connections intact and undisturbed.");

        let interval = visa_scan_interval_secs();
        println!("⏸️  [VISA AGENT] Scan idle — auto-rescan in {}s or publish 1 to APK.audio/System/Protocols/visa/Device/Rescan.", interval);
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(interval)) => {
                println!("⏰ [VISA AGENT] {}s background discovery timer triggered.", interval);
                clean_slate = false;
            }
            msg = rescan_rx.recv() => {
                if msg.is_none() {
                    break;
                }
                println!("🔁 [VISA AGENT] Rescan triggered from the bus.");
                clean_slate = true;
            }
        }

        } // end scan loop
    });
}

/// Withdraw trust from every document in `prefixes` this process holds,
/// handing each changed payload to `publish`. Returns how many changed.
pub(crate) fn distrust_all(prefixes: &[String], mut publish: impl FnMut(&str, String)) -> usize {
    let mut changed = 0;
    for prefix in prefixes {
        if let Some(payload) = apkaudio_visa::device_doc::distrust(prefix) {
            publish(prefix, payload);
            changed += 1;
        }
    }
    changed
}

/// What can be known, NOW, about an instrument that never answers a query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DeclaredPresence {
    /// Its gateway answered its bus-find page and listed this address.
    Listed,
    /// Its gateway answered its bus-find page, and this address was not listed.
    ///
    /// THIS IS THE BEST EVIDENCE THERE IS for a listen-only unit, and it is
    /// weaker than an answer. The HP 3235 takes commands and replies to none, so
    /// it does not answer the gateway's find either and is never listed. That
    /// the gateway in front of it is alive is all anything can observe; it is
    /// published as present on that evidence, and says so in `evidence`.
    GatewayOnly,
    /// No gateway answered (or the resource is not behind one, so there is no
    /// one to ask). Not present.
    Absent,
}

impl DeclaredPresence {
    pub(crate) fn is_present(self) -> bool {
        !matches!(self, DeclaredPresence::Absent)
    }

    pub(crate) fn describe(self) -> &'static str {
        match self {
            DeclaredPresence::Listed => "listed on its gateway's bus find",
            DeclaredPresence::GatewayOnly => "gateway present now (a listen-only unit is never listed)",
            DeclaredPresence::Absent => "its gateway did not answer — unreachable",
        }
    }
}

/// Judge a declared resource against this pass's gateway listings (host ->
/// `Some(bus find)` for a gateway, `None` for a host that is not one).
pub(crate) fn declared_presence(
    resource: &str,
    listings: &std::collections::HashMap<String, Option<Vec<String>>>,
) -> DeclaredPresence {
    let Some((host, device)) = apkaudio_visa::scanner::gpib_behind_gateway(resource) else {
        return DeclaredPresence::Absent;
    };
    match listings.get(&host) {
        Some(Some(listed)) if listed.iter().any(|l| l.eq_ignore_ascii_case(&device)) => {
            DeclaredPresence::Listed
        }
        Some(Some(_)) => DeclaredPresence::GatewayOnly,
        _ => DeclaredPresence::Absent,
    }
}

/// The presence half of a declared instrument's document.
///
/// Present: connected/reachable 1, `verified_at` now, and the evidence named.
/// Absent: connected/reachable 0, status `unreachable`, no `verified_at` — an
/// empty value is dropped by `device_doc`, so the key is absent.
pub(crate) fn declared_fields(presence: DeclaredPresence, now: u64) -> Vec<(&'static str, String)> {
    if presence.is_present() {
        vec![
            ("status", "declared".to_string()),
            ("connected", "1".to_string()),
            ("reachable", "1".to_string()),
            ("evidence", presence.describe().to_string()),
            (apkaudio_visa::device_doc::VERIFIED_AT, now.to_string()),
            ("last_online", apkaudio_contracts::presence::ONLINE_NOW.to_string()),
            ("online_since", now.to_string()),
        ]
    } else {
        vec![
            ("status", "unreachable".to_string()),
            ("connected", "0".to_string()),
            ("reachable", "0".to_string()),
            ("evidence", presence.describe().to_string()),
            (apkaudio_visa::device_doc::VERIFIED_AT, String::new()),
            ("last_online", String::new()),
            ("online_since", String::new()),
        ]
    }
}

#[cfg(test)]
mod trust_tests {
    use super::*;
    use std::collections::HashMap;

    fn listings(gateway_up: bool) -> HashMap<String, Option<Vec<String>>> {
        let mut m = HashMap::new();
        m.insert("44.44.44.222".to_string(),
                 gateway_up.then(|| vec!["gpib7,5".to_string(), "gpib7,6".to_string()]));
        m
    }

    #[test]
    fn a_rescan_leaves_nothing_trusted_until_it_answers_again() {
        use apkaudio_visa::device_doc::{from_pairs, parse, put, text};
        let a = "test/sweep/Generator/33210A/Dev0".to_string();
        let b = "test/sweep/DMM/34401A/Dev0".to_string();
        put(&a, from_pairs([("model", "33210A".into()), ("connected", "1".into()),
                            ("reachable", "1".into()), ("verified_at", "1000".into())]));
        put(&b, from_pairs([("model", "34401A".into()), ("connected", "1".into()),
                            ("reachable", "1".into()), ("verified_at", "2000".into())]));
        let mut published = Vec::new();
        let n = distrust_all(&[a.clone(), b.clone(), "test/sweep/never".into()],
                             |p, payload| published.push((p.to_string(), payload)));
        assert_eq!(n, 2);
        for (prefix, payload) in &published {
            let doc = parse(payload.as_bytes()).unwrap();
            assert_eq!(text(&doc, "connected"), "0", "{prefix}");
            assert_eq!(text(&doc, "reachable"), "0", "{prefix}");
            assert_eq!(text(&doc, "status"), "stale", "{prefix}");
        }
        let doc_a = parse(published[0].1.as_bytes()).unwrap();
        assert_eq!(text(&doc_a, "verified_at"), "1000", "the last proof's age stays visible");
    }

    #[test]
    fn a_declared_instrument_is_present_only_while_its_gateway_is() {
        let r3235 = "TCPIP::44.44.44.222::gpib7,10::INSTR";
        assert_eq!(declared_presence(r3235, &listings(true)), DeclaredPresence::GatewayOnly);
        assert_eq!(declared_presence("TCPIP::44.44.44.222::gpib7,5::INSTR", &listings(true)),
                   DeclaredPresence::Listed);
        assert_eq!(declared_presence(r3235, &listings(false)), DeclaredPresence::Absent);
        // Nobody asked about that host this pass: not present.
        assert_eq!(declared_presence(r3235, &HashMap::new()), DeclaredPresence::Absent);
        // Not behind a gateway: there is nothing to ask.
        assert_eq!(declared_presence("TCPIP::44.44.44.9::INSTR", &listings(true)),
                   DeclaredPresence::Absent);
    }

    #[test]
    fn a_declared_document_says_what_the_gateway_said() {
        let now = 1_700_000_000;
        let field = |f: &[(&str, String)], k: &str| f.iter().find(|(key, _)| *key == k).map(|(_, v)| v.clone());
        let up = declared_fields(DeclaredPresence::GatewayOnly, now);
        assert_eq!(field(&up, "connected").as_deref(), Some("1"));
        assert_eq!(field(&up, "verified_at"), Some(now.to_string()));
        let down = declared_fields(DeclaredPresence::Absent, now);
        assert_eq!(field(&down, "connected").as_deref(), Some("0"));
        assert_eq!(field(&down, "status").as_deref(), Some("unreachable"));
        // Through the store: an absent one carries no verification at all.
        let payload = apkaudio_visa::device_doc::put("test/declared/Dev0",
            apkaudio_visa::device_doc::from_pairs(down));
        let doc = apkaudio_visa::device_doc::parse(payload.as_bytes()).unwrap();
        assert!(!doc.contains_key("verified_at"));
        assert!(!apkaudio_visa::device_doc::is_fresh(&doc, now));
    }
}
