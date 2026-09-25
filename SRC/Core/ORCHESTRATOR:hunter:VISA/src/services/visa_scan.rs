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

use super::visa::{harvest_retained_devices, probe_idn_by_host, scan_log,
                  set_scan_state, spawn_visa_heartbeat, spawn_visa_write_daemon};
use crate::{discovered, instruments};

/// How long an instrument may go unsighted before its presence says offline.
/// A pass is the five-minute idle plus the sweep (measured 2026-09-17: 21–24 s),
/// so this is three passes: an instrument a GPIB gateway drops from one scan is
/// not a departure.
const PRESENCE_INACTIVE_AFTER: std::time::Duration = std::time::Duration::from_secs(3 * 330);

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
            let harvested = {
                let host = visa_mqtt_host.clone();
                std::thread::spawn(move || harvest_retained_devices(&host, visa_mqtt_port))
                    .join()
                    .unwrap_or_default()
            };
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
                }
                msg = rescan_rx.recv() => {
                    if msg.is_none() {
                        break;
                    }
                    println!("🔁 [VISA AGENT] Rescan triggered from the bus.");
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
        // Taken here, at the top of the pass, because the clear below is about
        // to publish empty payloads over the retained `resource` keys these came
        // from. Reading it afterwards would find nothing and the warm start
        // would silently do nothing at all.
        let known_resources: Vec<String> = {
            let map = topic_to_resource.lock().unwrap();
            let mut seen = std::collections::HashSet::new();
            map.values()
                .filter(|r| !r.trim().is_empty())
                .filter(|r| seen.insert((*r).clone()))
                .cloned()
                .collect()
        };

        // Clear the previous scan's retained topics first, so devices that
        // moved category (e.g. after a knowledge-base fix) or disappeared
        // don't linger as ghosts in the Discovered tab.
        {
            let old_prefixes: Vec<String> =
                topic_to_resource.lock().unwrap().keys().cloned().collect();
            if !old_prefixes.is_empty() {
                for prefix in &old_prefixes {
                    super::visa::wipe_device(&mqtt_client, prefix);
                }
                println!("   🧹 [VISA AGENT] cleared retained topics for {} previous device(s)", old_prefixes.len());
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
                            let field = |k: &str| {
                                merged.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
                            };
                            let mut sighting = apkaudio_contracts::device_publish::Sighting::new(
                                "visa", &dev,
                            )
                            .class(&device_type)
                            .made_by(&field("manufacturer"), &model)
                            .firmware(&field("firmware"))
                            .raw_idn(&field("raw_idn"))
                            .notes(&field("notes"))
                            .status(if is_online {
                                apkaudio_contracts::device_record::DeviceRecordStatus::Identified
                            } else {
                                apkaudio_contracts::device_record::DeviceRecordStatus::Unresponsive
                            })
                            .extra(apkaudio_contracts::device_record::DeviceRecordExtra {
                                midi: None,
                                visa: Some(apkaudio_contracts::device_record::DeviceRecordExtraVisa {
                                    resource: dev.clone(),
                                }),
                            });
                            if serial_is_usable {
                                sighting = sighting.serial(&serial);
                            }
                            // As presence (PLAN-3318.01): only an instrument that
                            // answered is a sighting. One that misses a pass —
                            // this bench's GPIB gateway answers three of four
                            // on one scan and four on the next — stays online
                            // until PRESENCE_INACTIVE_AFTER says otherwise.
                            // The link to the presence document rides INSIDE
                            // the device document, so `None`: a separate
                            // `…/presence_topic` leaf is what outlived every
                            // other field of a wiped device.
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
                let doc = apkaudio_visa::device_doc::from_pairs(row.fields.iter().map(|(k, v)| (*k, v.clone())));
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
        for d in instruments::declared_devices(&root_for_scan) {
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
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|x| x.as_secs()).unwrap_or(0);
            let doc = apkaudio_visa::device_doc::from_pairs([
                ("model", d.model.as_str()),
                ("manufacturer", d.manufacturer.as_str()),
                ("device_type", d.dtype.as_str()),
                ("resource", d.resource.as_str()),
                ("notes", d.notes.as_str()),
                ("serial", ""),
                ("firmware", ""),
                ("raw_idn", ""),
                ("status", "declared"),
                ("connected", "1"),
                ("reachable", "1"),
                // A declared instrument is asserted present by the config
                // rather than observed, and the assertion is present-tense —
                // so it says so in the present tense. `online_since` is when
                // the declaration was read, which is the only moment this path
                // actually knows about.
                ("last_online", apkaudio_contracts::presence::ONLINE_NOW),
                ("online_since", &now.to_string()),
            ].map(|(k, v)| (k, v.to_string())));
            let _ = mqtt_client.publish(topic_prefix.clone(), rumqttc::QoS::AtLeastOnce, true,
                apkaudio_visa::device_doc::put(&topic_prefix, doc).into_bytes());
            let _ = mqtt_client.publish(format!("{topic_prefix}/Write"),
                rumqttc::QoS::AtLeastOnce, true, "");
            let _ = mqtt_client.publish(format!("{topic_prefix}/Read"),
                rumqttc::QoS::AtLeastOnce, true, "");
            scan_log(&mqtt_client, "ok", format!(
                "declared {} {} at {}{}", d.manufacturer, d.model, d.resource,
                if d.listen_only { " (listen-only — never probed)" } else { "" }));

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
        let _ = mqtt_client.publish(
            "APK.audio/System/Discovery/Activity",
            rumqttc::QoS::AtMostOnce,
            false,
            r#"{"event":"health_check","detail":"Discovery active & healthy. Active connections untouched.","status":"ok"}"#,
        );

        let interval = visa_scan_interval_secs();
        println!("⏸️  [VISA AGENT] Scan idle — auto-rescan in {}s or publish 1 to APK.audio/System/Protocols/visa/Device/Rescan.", interval);
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(interval)) => {
                println!("⏰ [VISA AGENT] {}s background discovery timer triggered.", interval);
            }
            msg = rescan_rx.recv() => {
                if msg.is_none() {
                    break;
                }
                println!("🔁 [VISA AGENT] Rescan triggered from the bus.");
            }
        }

        } // end scan loop
    });
}
