// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The VISA background services: liveness heartbeat, and the write daemon.
//!
//! Split out of `main.rs` for WP-18 / PLAN-45.02 — the orchestrator's entry
//! point carried 1,793 lines, of which these two daemons and their constants
//! were ~670 that have nothing to do with starting the process.
//!
//! Both own a MQTT client of their own and are spawned once from `main`. The
//! heartbeat's contract is the important one and it is a hard-won constraint:
//! it probes with a REAL VISA session, never a raw socket, because knocking on
//! the VXI-11 RPC portmapper wedged this bench's LAN-GPIB gateways until they
//! were power-cycled. See `spawn_visa_heartbeat`'s own docs.

use crate::visa_constants::{VISA_PROBE_SCRIPT, VISA_WRITE_SCRIPT};
use crate::{SCAN_LOG_TOPIC, SCAN_STATE_TOPIC, is_truthy_trigger};

/// Seconds between heartbeat probes. `APKAUDIO_VISA_HEARTBEAT_SECS=0` disables it.
///
/// ONE instrument is probed per tick, round-robin, so this is also the per-device
/// load: a 24-instrument bench sees one VISA session every 20 seconds and each
/// instrument is re-verified about every 8 minutes.
///
/// That used to have to beat `ONLINE_WINDOW_SECONDS` (15 min) in
/// `discovered.rs`, because a row was green while its timestamp was fresh. It
/// no longer does: this daemon says `reachable` and `last_online = -1` in its
/// own words and the table reads them, so the cadence is now only about how
/// quickly an unplugged instrument is NOTICED, not about keeping a live one
/// from expiring.
///
/// Liveness used to be a by-product of scanning: `last_online` was stamped when a
/// scan probed an instrument and never touched again, so the Discovered table
/// turned red fifteen minutes after every scan whether or not anything had moved.
fn visa_heartbeat_secs() -> u64 {
    std::env::var("APKAUDIO_VISA_HEARTBEAT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20)
}

/// Consecutive failed probes before an instrument is called unreachable.
///
/// One miss is a busy GPIB gateway mid-transaction, not a disconnected
/// instrument. Two is a pattern.
const VISA_HEARTBEAT_FAILS: u32 = 2;

/// Keep discovered instruments' liveness current between scans.
///
/// Probes with the SAME `*IDN?` path the scan uses — one python process, one
/// pyvisa session, opened and closed properly.
///
/// It is worth saying why, because the cheap-looking alternative is a trap. A
/// previous version of this opened a bare TCP connection to each instrument's
/// transport port instead: no python, no instrument traffic, microseconds per
/// device. For `::SOCKET` instruments that is harmless. For VXI-11 it means
/// knocking on the RPC portmapper (port 111), and this bench's LAN-GPIB gateways
/// do not reclaim the state that leaves behind. After roughly twenty minutes of
/// 30-second knocks BOTH gateways stopped creating links — every instrument
/// behind them went dark with VI_ERROR_IO, including to the scanner, and they
/// needed a power cycle. A directly-attached instrument on the same network was
/// unaffected, which is what identified the gateways as the victim.
///
/// So: no raw-socket probing. A real VISA session, one at a time, is both the
/// honest signal (the instrument answered, not merely its gateway's portmapper)
/// and the gentle one.
pub(crate) fn spawn_visa_heartbeat(
    topic_to_resource: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
    scanning: std::sync::Arc<std::sync::atomic::AtomicBool>,
    listen_only: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    mqtt_host: String,
    mqtt_port: u16,
) {
    let interval = visa_heartbeat_secs();
    if interval == 0 {
        println!("⏸️  [VISA HEARTBEAT] disabled (APKAUDIO_VISA_HEARTBEAT_SECS=0)");
        return;
    }
    tokio::spawn(async move {
        let mut mqttoptions =
            rumqttc::MqttOptions::new("apkaudio-visa-heartbeat", &mqtt_host, mqtt_port);
        mqttoptions.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            mqttoptions.set_credentials(username, password);
        }
        let (client, mut connection) = rumqttc::Client::new(mqttoptions, 10);
        std::thread::spawn(move || {
            apkaudio_contracts::broker_backoff::drain(
                "visa",
                connection.iter(),
                |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
                |_| {},
            );
        });
        println!("💓 [VISA HEARTBEAT] one instrument re-verified every {interval}s");

        let mut misses: std::collections::HashMap<String, u32> = Default::default();
        let mut unreachable: std::collections::HashSet<String> = Default::default();
        // Instrument -> when its current answering spell began, and when it
        // last actually answered.
        //
        // VISA is the one hunter for which `last_online` earns its name. Every
        // other agent retracts a device's whole subtree when it goes away, so
        // the stamp is deleted at the exact moment it becomes worth reading;
        // this one keeps the row and flips `reachable` to 0, so "it last
        // answered at 14:36" is a fact somebody can still see. So the field is
        // written HERE, once, on the way out — and carries `-1` (present tense,
        // see `apkaudio_contracts::presence`) for as long as the instrument is
        // answering, which is also what stops a 24-instrument bench restamping
        // a timestamp every twenty seconds forever.
        let mut online_since: std::collections::HashMap<String, u64> = Default::default();
        let mut answered_at: std::collections::HashMap<String, u64> = Default::default();
        let mut cursor: usize = 0;

        loop {
            tokio::time::sleep(std::time::Duration::from_secs(interval)).await;

            // A scan is already talking to every instrument on the bench, and
            // GPIB gateways serve one link at a time. Probing across it would
            // contend for the resource the scan is mid-way through using.
            if scanning.load(std::sync::atomic::Ordering::Relaxed) {
                continue;
            }

            let mut devices: Vec<(String, String)> = {
                let map = topic_to_resource.lock().unwrap();
                map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
            };
            if devices.is_empty() {
                continue;
            }
            // HashMap order is not stable across iterations; sorting makes the
            // rotation actually visit every device instead of resampling.
            devices.sort();
            // A declared listen-only instrument answers no query, so probing it
            // proves nothing and costs a gateway the whole timeout.
            {
                let skip = listen_only.lock().unwrap();
                devices.retain(|(_, resource)| !skip.contains(resource));
            }
            if devices.is_empty() {
                continue;
            }
            misses.retain(|prefix, _| devices.iter().any(|(p, _)| p == prefix));
            online_since.retain(|prefix, _| devices.iter().any(|(p, _)| p == prefix));
            answered_at.retain(|prefix, _| devices.iter().any(|(p, _)| p == prefix));

            let (prefix, resource) = devices[cursor % devices.len()].clone();
            cursor = cursor.wrapping_add(1);

            let probe_res = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                tokio::process::Command::new("python3")
                    .arg("-c")
                    .arg(VISA_PROBE_SCRIPT)
                    .arg(&resource)
                    .output()
            ).await;

            let alive = match probe_res {
                Ok(Ok(out)) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    serde_json::from_str::<serde_json::Value>(&text)
                        .map(|v| v.get("error").is_none())
                        .unwrap_or(false)
                }
                _ => false,
            };

            if alive {
                misses.insert(prefix.clone(), 0);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                // Remembered, not published. The one reader of "when did it
                // last answer" is the transition below, and putting it on the
                // bus every probe is the churn this whole change removes.
                answered_at.insert(prefix.clone(), now);
                // Only on the FIRST probe of a spell. Both values are constant
                // while the instrument keeps answering, so there is nothing to
                // say on the twentieth.
                if let std::collections::hash_map::Entry::Vacant(e) =
                    online_since.entry(prefix.clone())
                {
                    e.insert(now);
                    publish_patch(&client, &prefix, &[
                        ("last_online", serde_json::json!(apkaudio_contracts::presence::ONLINE_NOW)),
                        ("online_since", serde_json::json!(now)),
                        ("reachable", serde_json::json!(1)),
                        ("connected", serde_json::json!(1)),
                    ]);
                }
                if unreachable.remove(&prefix) {
                    publish_patch(&client, &prefix, &[("status", serde_json::json!("identified"))]);
                    scan_log(&client, "ok", format!("{resource} is answering again"));
                }
            } else {
                let count = misses.entry(prefix.clone()).or_insert(0);
                *count += 1;
                if *count >= VISA_HEARTBEAT_FAILS && unreachable.insert(prefix.clone()) {
                    // The spell is over, so `last_online` stops being a tense
                    // and becomes a time: the last probe this instrument
                    // actually answered. The row stays on the table carrying
                    // it, which is the whole reason it is worth writing.
                    online_since.remove(&prefix);
                    let mut fields = vec![
                        ("reachable", serde_json::json!(0)),
                        ("connected", serde_json::json!(0)),
                        ("status", serde_json::json!("unreachable")),
                        ("online_since", serde_json::Value::Null),
                    ];
                    if let Some(last) = answered_at.remove(&prefix) {
                        fields.push(("last_online", serde_json::json!(last.to_string())));
                    }
                    publish_patch(&client, &prefix, &fields);
                    scan_log(&client, "warn", format!("{resource} stopped answering"));
                }
            }
        }
    });
}

/// Change some fields of a device and republish its WHOLE document. A device
/// this process never published has no document to amend, so says nothing.
fn publish_patch(client: &rumqttc::Client, prefix: &str, fields: &[(&str, serde_json::Value)]) {
    if let Some(doc) = apkaudio_visa::device_doc::patch(prefix, fields) {
        let _ = client.publish(prefix.to_string(), rumqttc::QoS::AtLeastOnce, true, doc.into_bytes());
    }
}

/// Delete a device: its document, and every per-field leaf the old layout
/// ever wrote beneath it, so no fossil outlives the migration. MQTT has no
/// delete-by-wildcard; an empty retained payload per exact topic is the delete.
pub(crate) fn wipe_device(client: &rumqttc::Client, prefix: &str) {
    apkaudio_visa::device_doc::forget(prefix);
    let _ = client.publish(prefix.to_string(), rumqttc::QoS::AtLeastOnce, true, Vec::<u8>::new());
    for leaf in apkaudio_visa::device_doc::LEGACY_LEAVES {
        let _ = client.publish(format!("{prefix}/{leaf}"), rumqttc::QoS::AtLeastOnce, true, Vec::<u8>::new());
    }
}

pub(crate) fn set_scan_state(client: &rumqttc::Client, state: &str) {
    let _ = client.publish(SCAN_STATE_TOPIC, rumqttc::QoS::AtLeastOnce, true, state.as_bytes().to_vec());
}

/// Print a scan line to the container log AND publish it to the bus.
///
/// The container log is invisible to anyone running the UI — which is the whole
/// problem this solves. Everything that matters goes on the bus (design audit
/// §4.6); this is that principle applied to the scan.
pub(crate) fn scan_log(client: &rumqttc::Client, level: &str, message: impl AsRef<str>) {
    let message = message.as_ref();
    println!("   📡 [VISA SCAN] {message}");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // THE LEVEL IS A CONTRACT NOW, AND FOR ITS WHOLE LIFE IT WAS A COMMENT.
    //
    // This used to be a `serde_json::json!` literal whose only declaration of
    // the level vocabulary was a trailing `// "info" | "ok" | "warn" | "error"`
    // on the field. `ok` is in that comment, on the wire, and toned green by
    // two front-end files -- and it was in NO vocabulary the contracts package
    // exported, because `LOG_LEVELS` judges a topic SEGMENT of the `System/Log`
    // family and this level rides in a PAYLOAD. So nothing anywhere could have
    // caught a typo here. `apkaudio_contracts::scan_log_line` is that
    // vocabulary, generated from the same zod schema the front end's shape
    // comes from. PLAN-1040.01.
    let line = match apkaudio_contracts::scan_log_line::line(level, message, ts) {
        Ok(line) => line,
        Err(fault) => {
            // A refusal must not cost the sentence: this is live-event
            // narration a human is watching, and losing the line entirely is a
            // worse outcome than toning it neutrally. Say what was wrong in the
            // container log -- the one reader that can act on it -- and send
            // the line as `info`, which is what every consumer already falls
            // back to for a level it cannot tone.
            eprintln!("   ⚠️  [VISA SCAN] {fault}");
            match apkaudio_contracts::scan_log_line::line("info", message, ts) {
                Ok(line) => line,
                Err(_) => return, // an empty message; there is nothing to narrate
            }
        }
    };
    let Ok(payload) = serde_json::to_string(&line) else { return };
    // QoS 0, non-retained: dropping a narration line under load is preferable to
    // slowing the scan down for it.
    let _ = client.publish(SCAN_LOG_TOPIC, rumqttc::QoS::AtMostOnce, false, payload.into_bytes());
}


/// Ask `*IDN?` of every candidate, concurrently — but one lane per HOST.
///
/// THE LANE IS THE HOST, AND THAT IS THE ONLY THING HERE THAT IS NOT PARALLEL.
///
/// Probing is a python3 subprocess with a three-second ceiling, and it spends
/// all three of them waiting on a socket. Twenty-six candidates in a row is a
/// minute and a quarter of a boot in which nothing at all is computed, which is
/// why the old single-file loop had to go.
///
/// It does not follow that every probe can run at once. A GPIB-to-LAN gateway
/// is ONE TCP endpoint serving several instruments behind it, and it serves one
/// link at a time — the same fact that makes `spawn_visa_heartbeat` stand aside
/// during a scan. Two probes racing for one gateway is how a healthy instrument
/// reports as missing, which is the exact failure this whole file keeps trying
/// not to cause.
///
/// So resources are grouped by the host in their VISA address: different hosts
/// are asked simultaneously, resources sharing a host are asked in turn. On this
/// bench that is roughly ten lanes rather than one, and no gateway is ever
/// spoken to twice at the same moment.
///
/// Returns one entry per candidate, IN CANDIDATE ORDER, so that the caller's
/// order-dependent attribution is untouched by which host happened to answer
/// first. `None` means the probe produced nothing parseable — a timeout, a
/// missing python3, or garbage on stdout.
pub(crate) async fn probe_idn_by_host(candidates: Vec<String>) -> Vec<(String, Option<serde_json::Value>)> {
    if candidates.is_empty() {
        return Vec::new();
    }

    // `TCPIP::<host>::INSTR`, `TCPIP::<host>::<port>::SOCKET` and
    // `TCPIP::<host>::gpib0,17::INSTR` all name the host in the same place.
    // Anything else — USB::, GPIB::, ASRL:: — is a local bus with no shared
    // endpoint to protect, so it gets a lane of its own under its own name.
    fn lane_of(resource: &str) -> String {
        let mut parts = resource.split("::");
        match (parts.next(), parts.next()) {
            (Some(scheme), Some(host)) if scheme.to_ascii_uppercase().starts_with("TCPIP") => {
                host.to_ascii_lowercase()
            }
            _ => resource.to_string(),
        }
    }

    let mut lanes: std::collections::HashMap<String, Vec<(usize, String)>> =
        std::collections::HashMap::new();
    for (idx, resource) in candidates.iter().enumerate() {
        lanes.entry(lane_of(resource)).or_default().push((idx, resource.clone()));
    }
    println!("   🔀 [VISA AGENT] probing {} resource(s) across {} host lane(s)",
             candidates.len(), lanes.len());

    let mut set = tokio::task::JoinSet::new();
    for (_lane, work) in lanes {
        set.spawn(async move {
            let mut answers = Vec::with_capacity(work.len());
            for (idx, resource) in work {
                let probe = tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    tokio::process::Command::new("python3")
                        .arg("-c")
                        .arg(VISA_PROBE_SCRIPT)
                        .arg(&resource)
                        .output(),
                )
                .await;

                let parsed = match probe {
                    Ok(Ok(output)) => {
                        let out_str = String::from_utf8_lossy(&output.stdout);
                        serde_json::from_str::<serde_json::Value>(&out_str).ok()
                    }
                    _ => None,
                };
                answers.push((idx, parsed));
            }
            answers
        });
    }

    let mut by_index: Vec<Option<serde_json::Value>> = (0..candidates.len()).map(|_| None).collect();
    while let Some(joined) = set.join_next().await {
        // A panicking lane loses its own results and nobody else's. It used to
        // be able to take the scan with it.
        let Ok(answers) = joined else { continue };
        for (idx, parsed) in answers {
            by_index[idx] = parsed;
        }
    }

    candidates.into_iter().zip(by_index).collect()
}

/// Collect the device-topic prefixes already retained on the broker.
///
/// MQTT has no "delete by wildcard": clearing retained state requires publishing
/// an empty payload to each exact topic. So to tidy up after a previous run we
/// must first find out what that run left behind.
///
/// Subscribes to the device wildcard, drains retained deliveries for a short
/// window, and returns the distinct `.../<Category>/<Model>/<DevN>` prefixes.
pub(crate) fn harvest_retained_device_prefixes(host: &str, port: u16) -> Vec<String> {
    harvest_retained_devices(host, port).into_keys().collect()
}

/// The same sweep, keeping the `resource` each device was last reachable at.
///
/// THE BUS IS ALREADY THE MEMORY. `resource` is one of the fourteen retained
/// device keys, so the address every instrument answered on last time has been
/// sitting on the broker across every restart — and this function threw it
/// away, returning only the topic prefixes it needed for the cleanup.
///
/// Keeping it is what lets a scan start with "we found this here last time,
/// check there first" instead of walking 254 addresses to rediscover a bench
/// that has not moved. No new file, no cache to go stale, and it works for a
/// second machine attaching to the same broker: whatever the bus remembers is
/// what the next scan starts from.
///
/// An empty string is a real value here and means the prefix is known but the
/// address is not — a device adopted from a run whose `resource` had already
/// been cleared. The caller filters those; it must not probe "".
pub(crate) fn harvest_retained_devices(host: &str, port: u16) -> std::collections::HashMap<String, String> {
    use std::collections::HashMap;

    let mut opts = rumqttc::MqttOptions::new("apkaudio-visa-retained-harvest", host, port);
    opts.set_keep_alive(std::time::Duration::from_secs(5));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        opts.set_credentials(username, password);
    }
    let (client, mut connection) = rumqttc::Client::new(opts, 64);
    if client
        .subscribe("APK.audio/System/Protocols/visa/Device/#", rumqttc::QoS::AtLeastOnce)
        .is_err()
    {
        return HashMap::new();
    }

    let mut prefixes: HashMap<String, String> = HashMap::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    for notification in connection.iter() {
        if std::time::Instant::now() > deadline {
            break;
        }
        if let Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(p))) = notification {
            // Only retained deliveries describe prior state; live traffic during
            // the window is somebody else's business.
            if !p.retain || p.payload.is_empty() {
                continue;
            }
            // .../Device/<Category>/<Model>/<DevN>  carrying the device document.
            if let Some(doc) = apkaudio_visa::device_doc::parse(&p.payload) {
                if p.topic.split('/').count() == 8 {
                    let resource = apkaudio_visa::device_doc::text(&doc, "resource");
                    prefixes.insert(p.topic.clone(), resource.trim().chars().take(200).collect());
                }
                continue;
            }
            // LEGACY: .../Device/<Category>/<Model>/<DevN>/<key>  ->  strip <key>.
            // Still read, so the first boot after the migration adopts — and
            // then wipes — the old per-field rows.
            if let Some((prefix, key)) = p.topic.rsplit_once('/') {
                if prefix.contains("/Device/") && prefix != "APK.audio/System/Protocols/visa/Device" {
                    let entry = prefixes.entry(prefix.to_string()).or_default();
                    if key == "resource" {
                        // Clipped and trimmed: this becomes an argv to a probe
                        // subprocess, and it arrived off a broker.
                        *entry = String::from_utf8_lossy(&p.payload).trim().chars().take(200).collect();
                    }
                }
            }
        }
    }
    let _ = client.disconnect();
    prefixes
}


/// VISA Write daemon + rescan listener. Owns its own MQTT connection on a
/// dedicated OS thread (rumqttc sync iter blocks). `topic_to_resource` is
/// shared with the scan loop, which swaps in a fresh mapping per scan;
/// a non-retained truthy publish on .../Device/Rescan signals that loop.
pub(crate) fn spawn_visa_write_daemon(
    topic_to_resource: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
    rescan_tx: tokio::sync::mpsc::Sender<()>,
    daemon_host: String,
    daemon_port: u16,
) {
    const RESCAN_TOPIC: &str = "APK.audio/System/Protocols/visa/Device/Rescan";
    /// Wipes every retained discovered-device topic. The Discovered tab's CLEAR
    /// button publishes here.
    const CLEAR_TOPIC: &str = "APK.audio/System/Protocols/visa/Device/Clear";
    println!("🚀 [VISA AGENT] Starting MQTT Daemon for live SCPI commands + rescan/clear triggers...");
    let mut mqttoptions_sub = rumqttc::MqttOptions::new("apkaudio-visa-daemon", &daemon_host, daemon_port);
    mqttoptions_sub.set_keep_alive(std::time::Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        mqttoptions_sub.set_credentials(username, password);
    }
    // An instrument reply can be far larger than a control value. One N9340B
    // trace is 461 samples — roughly 8 KB of text — and asking for all four
    // plus the span returns about 31 KB. rumqttc's default packet limit is
    // 10 KB, so those publishes were dropped on send: the query ran, the
    // instrument answered, and nothing ever appeared on the bus. Matches the
    // 256 MB the KOMAND agent already allows on its side.
    mqttoptions_sub.set_max_packet_size(256 * 1024 * 1024, 256 * 1024 * 1024);
    let (mqtt_client_sub, mut mqtt_connection_sub) = rumqttc::Client::new(mqttoptions_sub, 10);

    // THERE IS A SECOND CONSUMER OF THIS EXACT FILTER, AND IT IS NOT REACHED.
    //
    // `apkaudio-visa`'s own `mqtt/logic_mqtt_listen.rs:165-216` serves the same
    // `…/+/+/+/Write` shape and reads a DIFFERENT payload: it unwraps
    // `{correlation_id, command}`, executes only the command, and echoes
    // `{correlation_id, result}` back on `/Read`. This consumer hands the whole
    // payload to `python3` as argv below (`:476-480`), so that envelope would go
    // to the instrument as SCPI — the two are not interchangeable and neither
    // file named the other until PLAN-273.01.
    //
    // Reachability is the asymmetry: that arm is only entered through
    // `start_mqtt_daemon`, a `#[pyfunction]` whose one caller anywhere is
    // `Protocol-visa/Test/visa_tester.py:119`. This thread is started by the
    // orchestrator. So there is one contract on the wire today and two written
    // down, and WHICH ONE IS THE CONTRACT IS AN OPEN DECISION, not an oversight.
    //
    // If the id is brought here: `/Reply` (`:512-525`) is the surface for it —
    // it is unretained and already carries `command`, `raw` and `resource` —
    // and the write queue below must be read first. `:625` drops a pending
    // query whose payload is byte-identical and `:630` drops superseded
    // non-query writes, so a timeout cannot tell "no answer" from "never
    // asked", and an id in the payload changes what those two lines collapse.
    let _ = mqtt_client_sub.subscribe("APK.audio/System/Protocols/visa/Device/+/+/+/Write", rumqttc::QoS::AtLeastOnce);
    let _ = mqtt_client_sub.subscribe(RESCAN_TOPIC, rumqttc::QoS::AtLeastOnce);
    let _ = mqtt_client_sub.subscribe(CLEAR_TOPIC, rumqttc::QoS::AtLeastOnce);

    // Instrument writes run on their OWN thread, and a superseded one is dropped.
    //
    // Each write costs a fresh `python3` + pyvisa import + VXI-11 link — a few
    // hundred milliseconds. Running that inline on the event loop meant the whole
    // consumer stalled for the duration, so a fader drag emitting eight values
    // queued eight interpreters back to back: KOMAND had already reached 535 MHz
    // while the instrument was still being told 476. The panel led the hardware
    // by seconds and every other subscription waited behind it.
    //
    // Queued as (topic_prefix, resource, payload) in arrival order. Pushing a
    // non-query write DISCARDS any pending non-query write for the same topic,
    // because an intermediate point of a drag that has already moved on is a
    // value nobody wants the instrument to stop at. Queries are never discarded:
    // something is waiting for each reply, and dropping one strands that reader.
    type WriteJob = (String, String, String);
    let write_queue: std::sync::Arc<(std::sync::Mutex<std::collections::VecDeque<WriteJob>>, std::sync::Condvar)> =
        std::sync::Arc::new((std::sync::Mutex::new(std::collections::VecDeque::new()), std::sync::Condvar::new()));

    {
        let rescan_tx_worker = rescan_tx.clone();
        let write_queue = write_queue.clone();
        let mqtt_client_worker = mqtt_client_sub.clone();
        std::thread::spawn(move || {
            let (lock, cvar) = &*write_queue;
            loop {
                let job = {
                    let mut q = lock.lock().unwrap();
                    while q.is_empty() {
                        q = cvar.wait(q).unwrap();
                    }
                    q.pop_front()
                };
                let Some((topic_prefix, resource_name, payload)) = job else { continue };

                println!("   📡 [VISA MQTT] Executing on {} -> {}", resource_name, payload);

                // Hard Reset trigger: executing *RST / RESET explicitly requests an immediate re-discovery pass
                if payload.contains("*RST") || payload.to_uppercase().contains("RESET") {
                    println!("   🔥 [VISA MQTT] Hard Reset requested on {}. Triggering immediate re-discovery...", resource_name);
                    let _ = rescan_tx_worker.try_send(());
                }

                // SECURITY: the resource and the SCPI command are passed as
                // argv, never interpolated into the script body. The previous
                // version built the source with `payload.replace("'", "\\'")`,
                // which is not an escape — it writes a backslash into Python
                // source, so a payload ending in a backslash consumed the
                // closing quote and broke out into executable code. The
                // payload arrives raw off MQTT, so that was remote code
                // execution. As argv, a payload containing quotes,
                // backslashes, or newlines is inert data to the interpreter.
                if let Ok(output) = std::process::Command::new("python3")
                    .arg("-c")
                    .arg(VISA_WRITE_SCRIPT)
                    .arg(&resource_name)
                    .arg(&payload)
                    .output()
                {
                    let out_str = String::from_utf8_lossy(&output.stdout).trim().to_string();

                    // A failure is not a reading.
                    //
                    // The VISA helper reports faults on stdout like any other
                    // answer, so an error string is indistinguishable from a
                    // measurement to everything downstream. Publishing it landed
                    // `Reading/bandwidth_settings/resolution = ERROR: … Hz` on a
                    // RETAINED topic — a listener would unit-convert it, and it
                    // would sit there until the next successful query replaced
                    // it. Which never comes, if the instrument stays unreachable.
                    if out_str.starts_with("ERROR:") {
                        eprintln!("      ⚠️ [VISA MQTT] {} -> {}", resource_name, out_str);
                        continue;
                    }

                    if payload.contains('?') {
                        println!("      ⮜ [VISA MQTT] {} response -> {}", resource_name, out_str);
                        let read_topic = format!("{}/Read", topic_prefix);
                        let _ = mqtt_client_worker.publish(read_topic, rumqttc::QoS::AtLeastOnce, true, out_str.as_bytes());

                        // Say WHICH QUESTION this answers.
                        //
                        // `/Read` carries a bare string, so a reply cannot be
                        // told from any other reply on the same device: the
                        // heartbeat's `*IDN?` lands on the same topic as a
                        // frequency query and overwrites it. Nothing downstream
                        // can decompose a compound answer it cannot attribute.
                        // Pairing the query with its answer here is what lets
                        // KOMAND look the command up and publish each field as its
                        // own reading. Non-retained: this is an event about one
                        // exchange, while the readings it produces are state.
                        let envelope = serde_json::json!({
                            "command": payload,
                            "raw": out_str,
                            "resource": resource_name,
                        });
                        let _ = mqtt_client_worker.publish(
                            format!("{}/Reply", topic_prefix),
                            rumqttc::QoS::AtLeastOnce,
                            false,
                            envelope.to_string().into_bytes(),
                        );
                        let write_topic = format!("{}/Write", topic_prefix);
                        let _ = mqtt_client_worker.publish(write_topic, rumqttc::QoS::AtLeastOnce, true, "");
                    } else if !out_str.is_empty() {
                        println!("      ⚠️ [VISA MQTT] {} warning/error -> {}", resource_name, out_str);
                    }
                }
            }
        });
    }

    let daemon_host_sub = daemon_host.clone();
    std::thread::spawn(move || {
        for notification in mqtt_connection_sub.iter() {
            if let Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish))) = notification {
                let topic = publish.topic.clone();
                let payload = String::from_utf8_lossy(&publish.payload).trim().to_string();

                if topic == CLEAR_TOPIC {
                    // Same retained-vs-live rule as rescan: a retained replay at
                    // boot must not wipe the registry.
                    if !publish.retain && is_truthy_trigger(&payload) {
                        println!("   🧹 [VISA MQTT] Clear requested — wiping retained device topics");
                        // Harvest what is actually retained, then delete each by
                        // publishing an empty retained payload. MQTT has no
                        // delete-by-wildcard, and the in-memory map only knows
                        // about devices this process found — anything left by an
                        // earlier run would otherwise survive forever.
                        let prefixes = harvest_retained_device_prefixes(&daemon_host_sub, daemon_port);
                        let mut wiped = 0usize;
                        for prefix in &prefixes {
                            wipe_device(&mqtt_client_sub, prefix);
                            wiped += 1;
                        }
                        topic_to_resource.lock().unwrap().clear();
                        println!("   🧹 [VISA MQTT] cleared {wiped} device(s)");
                    }
                    continue;
                }

                if topic == RESCAN_TOPIC {
                    // Retained messages are state, not commands: only a live
                    // press triggers (the browser's settle-retained publish
                    // and boot-time retained replay must not start scans).
                    if !publish.retain && is_truthy_trigger(&payload) {
                        println!("   🔁 [VISA MQTT] Rescan requested via {}", topic);
                        let _ = rescan_tx.try_send(()); // full channel = scan already pending
                    }
                    continue;
                }

                if payload.is_empty() { continue; }

                if let Some(topic_prefix) = topic.strip_suffix("/Write") {
                    // An EMPTY resource is not a resource.
                    //
                    // Device prefixes are adopted from the retained tree at boot,
                    // before any scan has resolved them to a VISA address, so the
                    // map answers Some("") for a device that is known-about but
                    // not yet connected. That passed the `if let Some` guard and
                    // ran the command against nothing — `Executing on  -> :FREQ…`
                    // followed by VI_ERROR_INV_RSRC_NAME, once per control the
                    // panel published on load.
                    //
                    // Bounce instead: say so once, and drop it. A command sent
                    // before the instrument is reachable has nowhere to go, and
                    // pretending otherwise fills the log with failures that look
                    // like instrument faults rather than a timing window.
                    let resource = topic_to_resource
                        .lock()
                        .unwrap()
                        .get(topic_prefix)
                        .cloned()
                        .filter(|r| !r.trim().is_empty());
                    if resource.is_none() {
                        println!("   ↩️  [VISA MQTT] no connected resource for {topic_prefix} — bounced: {payload}");
                    }
                    if let Some(resource_name) = resource {
                        // Hand off and go straight back to reading the socket —
                        // see the worker above for why this must not run inline.
                        let (lock, cvar) = &*write_queue;
                        let mut q = lock.lock().unwrap();
                        let before = q.len();
                        if payload.contains('?') {
                            // An IDENTICAL query still pending would return an
                            // identical answer to the same uncorrelated /Read
                            // topic, so running it twice buys nothing and costs
                            // another interpreter. This matters because every
                            // readback-bearing control queues one query per
                            // sample of a drag; without this, closing the loop
                            // would reintroduce exactly the backlog that moving
                            // writes off the event loop removed. Queries that
                            // DIFFER are all kept — each has its own answer.
                            q.retain(|(t, _, p)| t != topic_prefix || p != &payload);
                        } else {
                            // A superseded set: an intermediate point of a drag
                            // that has already moved on is not a value anyone
                            // wants the instrument to stop at.
                            q.retain(|(t, _, p)| t != topic_prefix || p.contains('?'));
                        }
                        let dropped = before - q.len();
                        if dropped > 0 {
                            println!("   ⏭️  [VISA MQTT] superseded {dropped} pending on {topic_prefix}");
                        }
                        q.push_back((topic_prefix.to_string(), resource_name, payload.clone()));
                        cvar.notify_one();
                    }
                }
            }
        }
    });

    // Launch Data Migration Background Daemon: Listens for raw file payload blobs uploaded over MQTT
    let (dm_mqtt_host, dm_mqtt_port) = (daemon_host.clone(), daemon_port);
    std::thread::spawn(move || {
        println!("🚀 [DATA MIGRATION] Starting MQTT File Payload Parser Daemon...");
        let mut opts = rumqttc::MqttOptions::new("apkaudio-datamigration-daemon", &dm_mqtt_host, dm_mqtt_port);
        opts.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            opts.set_credentials(username, password);
        }
        opts.set_max_packet_size(50 * 1024 * 1024, 50 * 1024 * 1024);
        let (client, mut connection) = rumqttc::Client::new(opts, 10);
        let _ = client.subscribe("APK.audio/System/DataMigration/+/FilePath", rumqttc::QoS::AtLeastOnce);

        // Paced: an unpaced refusal here reconnects inside the same
        // millisecond. See apkaudio_contracts::broker_backoff.
        let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
        for notification in connection.iter() {
            let Some(notification) = apkaudio_contracts::broker_backoff::step(
                "datamigration-listen", &mut backoff, notification, |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_))) else {
                continue;
            };
            if let rumqttc::Event::Incoming(rumqttc::Packet::Publish(pub_msg)) = notification {
                let topic = pub_msg.topic.clone();
                let payload_str = String::from_utf8_lossy(&pub_msg.payload).to_string();

                if payload_str.is_empty() || payload_str == "[]" {
                    continue;
                }

                println!("📥 [DATA MIGRATION MQTT] Received payload on topic: '{}'", topic);

                // Parse incoming JSON payload (containing raw_content or raw_blob) or treat as disk path
                let mut filename = "uploaded_file".to_string();
                let mut content_opt: Option<String> = None;

                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload_str) {
                    if let Some(fname) = v.get("filename").and_then(|s| s.as_str()) {
                        filename = fname.to_string();
                    }
                    if let Some(raw) = v.get("raw_content").and_then(|s| s.as_str()) {
                        content_opt = Some(raw.to_string());
                    } else if let Some(blob) = v.get("raw_blob").and_then(|s| s.as_str()) {
                        use base64::Engine;
                        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(blob.as_bytes()) {
                            content_opt = Some(String::from_utf8_lossy(&decoded).to_string());
                        }
                    }
                }

                if topic.contains("/IAS/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::ias_importer::parse_ias_report_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::ias_importer::parse_ias_report(&payload_str);
                    }
                } else if topic.contains("/Soundbase/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::soundbase_importer::parse_soundbase_report_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::soundbase_importer::parse_soundbase_report(&payload_str);
                    }
                } else if topic.contains("/WWB/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::wwb_importer::parse_wwb_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::wwb_importer::parse_wwb_file(&payload_str);
                    }
                } else if topic.contains("/CSV/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::csv_importer::parse_and_classify_csv_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::csv_importer::parse_and_classify_csv(&payload_str);
                    }
                }
            }
        }
    });
}
