// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The four protocol bridges: OSC, MIDI, AES70 and SPOG.
//!
//! Split out of `main.rs` for WP-18 / PLAN-45.02 and PLAN-19.05 — these are the
//! only agents `main` started that carried a body rather than a call, ~190
//! lines of event pump inside a function whose contract is that it starts
//! things and does not run them.
//!
//! What makes them one module and not three: each owns a transport that speaks
//! its own event stream, opens ITS OWN MQTT client, and republishes onto the
//! bus. The network browse agents next door in `main` are one line each because
//! their crate already publishes; these three do not, and that republication is
//! the code that lived here.
//!
//! The fourth, SPOG, is a translator rather than a pump and lives in
//! `spog_bridge` beside this file; it is started from here because it is the
//! same kind of thing -- a foreign transport, its own client, a republication
//! onto the bus -- and because `main` starts services, it does not list them.
//!
//! It must NOT order them. Nothing any one of them learns changes what another
//! should ask -- see the gate note in `main.rs`, which is the whole reason the
//! gate is gone. `spawn_all` returns as soon as the three tasks are scheduled.

use std::net::IpAddr;
use std::time::Instant;

/// One bridge's republication results, COUNTED RATHER THAN PRINTED.
///
/// `rumqttc::Client::publish` returns `Result<(), ClientError>` and fails when
/// the outgoing request channel is full or closed -- which is exactly what a
/// broker that has gone away produces. Every republication site below used to
/// spell it `let _ = …publish(…)`, with a `📡 ⮜ topic = payload` line printed
/// on the row ABOVE, so the bench log claimed the event was published whether
/// or not it reached the request queue. That is an output with no load on it:
/// the same defect shape as the discarded `start()` PLAN-1018.01 removed from
/// the top of this file. PLAN-1120.01.
///
/// A DROPPED CONTROL EVENT IS NOT WORTH STOPPING A BRIDGE FOR, AND IT IS NOT
/// WORTH A LINE EACH. These loops run at fader rate; a per-event error line is
/// the log flood `broker_backoff` exists to prevent -- 15,187 identical lines
/// in two megabytes, which is the same thing as producing none. So this counts,
/// and speaks on two events only: the moment a healthy bridge starts failing or
/// a failing one recovers (a CHANGE is news), and once per
/// [`REFUSAL_SPEAK_EVERY`] while it stays broken. The schedule is that
/// constant and not a second number written here.
///
/// [`REFUSAL_SPEAK_EVERY`]: apkaudio_contracts::broker_backoff::REFUSAL_SPEAK_EVERY
struct PublishTally {
    /// What the bridge calls itself in a log line -- `OSC`, `MIDI`, `AES70`.
    label: &'static str,
    /// Failures in the current unbroken run of them. Reset by a success.
    failing: u64,
    /// Failures since the last line this tally printed, so a quiet log still
    /// carries the true count when it finally speaks.
    suppressed: u64,
    /// When it last printed. `None` means it has not printed in this run.
    spoke_at: Option<Instant>,
}

impl PublishTally {
    fn new(label: &'static str) -> Self {
        Self { label, failing: 0, suppressed: 0, spoke_at: None }
    }

    /// Record one publish result. Returns whether it reached the queue, so the
    /// caller can print its `📡 ⮜` line for a republication that HAPPENED and
    /// not for one it merely attempted.
    fn record<E: std::fmt::Display>(&mut self, topic: &str, result: Result<(), E>) -> bool {
        self.record_at(topic, result, Instant::now())
    }

    /// `record`, with the clock supplied. The tests drive the throttle through
    /// this: an `Instant` cannot be advanced, and a schedule nothing can move
    /// is a schedule nothing can test.
    fn record_at<E: std::fmt::Display>(
        &mut self, topic: &str, result: Result<(), E>, now: Instant,
    ) -> bool {
        match result {
            Ok(()) => {
                if self.failing > 0 {
                    // THE RECOVERY IS NEWS TOO. A bridge that was told it was
                    // dropping events and never told it had stopped has to be
                    // polled to find out, and the last word in the log about a
                    // working bridge would be a complaint.
                    println!("   📡 [{} MQTT] ✅ publishing again — {} event(s) were dropped",
                             self.label, self.failing);
                    self.failing = 0;
                    self.suppressed = 0;
                    self.spoke_at = None;
                }
                true
            }
            Err(why) => {
                self.failing += 1;
                let due = self.spoke_at.map_or(true, |at| {
                    now.duration_since(at)
                        >= apkaudio_contracts::broker_backoff::REFUSAL_SPEAK_EVERY
                });
                if due {
                    let also = if self.suppressed > 0 {
                        format!(" (+{} more since the last line)", self.suppressed)
                    } else {
                        String::new()
                    };
                    eprintln!("   📡 [{} MQTT] ❌ {topic} not published — {why}{also}",
                              self.label);
                    self.suppressed = 0;
                    self.spoke_at = Some(now);
                } else {
                    self.suppressed += 1;
                }
                false
            }
        }
    }
}

/// Start the OSC, MIDI and AES70 bridges, each on its own task.
///
/// `osc_bind` is passed rather than read from a global because it is a security
/// decision the operator makes on the command line: loopback unless `--osc-bind`
/// says otherwise. `root` is what the SPOG translator reads its mapping
/// override from.
pub(crate) fn spawn_all(root: &std::path::Path, mqtt_host: String, mqtt_port: u16, osc_bind: IpAddr) {
    // The SPOG -> sampler translator: a console's parameter writes, arbitrated
    // by the same seat rule every SPOG console applies, republished in the
    // sampler's own namespace. One-way, and reachable only where a broker is,
    // so the published sampler behaves exactly as it does today.
    super::spog_bridge::spawn(root, mqtt_host.clone(), mqtt_port);

    let (osc_mqtt_host, osc_mqtt_port) = (mqtt_host.clone(), mqtt_port);
    tokio::spawn(async move {
        println!("🚀 [AGENT] Launching Native OSC Agent on {osc_bind}:8000...");
        // SECURITY: loopback unless --osc-bind says otherwise. Every other agent
        // (AES70, MIDI, DNS-SD) already binds 127.0.0.1; this was the outlier.
        let osc_agent = apkaudio_osc::OscAgent::new(osc_bind.to_string(), 8000);
        let (osc_tx, mut osc_rx) = tokio::sync::mpsc::channel(100);
        // `start` SUPERVISES, and there is no longer an error to discard.
        // `let _ = osc_agent.start(osc_tx).await;` used to stand here, and
        // `UdpSocket::bind` was the ONLY failure the agent could report -- so
        // port 8000 already held by a second orchestrator produced no line
        // anywhere, three lines under the println above claiming it launched.
        // The agent reports a failed bind itself now and retries it on the
        // curve its ErrorKind earns: the slow one for a port somebody holds,
        // the fast one for an interface still coming up. PLAN-1018.01.
        //
        // The spawn is still needed and now for a real reason: `start` used to
        // return the instant it had spawned an inner task, and it now runs the
        // receive pump inline, so this task is the one it occupies while the
        // republication loop below runs on ours.
        tokio::spawn(async move {
            osc_agent.start(osc_tx).await;
        });
        // Publish to MQTT — the one bus every consumer actually reads.
        // Previously these events went only to the /ws broadcast channel, which
        // has no subscribers, so OSC discoveries reached nothing at all. MIDI and
        // VISA were dual-homed and therefore worked; OSC and AES70 were not.
        let mut osc_mqtt_options = rumqttc::MqttOptions::new("apkaudio-osc-publisher", &osc_mqtt_host, osc_mqtt_port);
        osc_mqtt_options.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            osc_mqtt_options.set_credentials(username, password);
        }
        let (osc_mqtt, mut osc_conn) = rumqttc::Client::new(osc_mqtt_options, 10);
        std::thread::spawn(move || {
            apkaudio_contracts::broker_backoff::drain(
                "osc-publisher",
                osc_conn.iter(),
                |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
                |_| {},
            );
        });

        // ONE TALLY PER BRIDGE, owned by the loop that publishes -- two bridges
        // sharing one would report the OSC bridge's outage against the AES70
        // bridge's topic, which is the same reason `Backoff` is not shared.
        let mut osc_failures = PublishTally::new("OSC");
        while let Some(osc_event) = osc_rx.recv().await {
            // THE ORCHESTRATOR TRIMS, NOT THE CRATE, and that is the seam. An
            // OSC address arrives with the leading slash OSC puts on the wire --
            // `/mixer/1/fader` -- and `apkaudio_osc` carries it verbatim on
            // purpose, because `OscEvent::address` is a wire contract and every
            // other consumer of one wants the address OSC actually sent. It is
            // THIS line that turns an address into a TOPIC, so it is this line
            // that owes MQTT its spelling: until 2026-09-10 the concatenation
            // published `APK.audio/Protocol/GuiOsc//mixer/1/fader`, a doubled
            // separator that MQTT reads as an EMPTY TOPIC LEVEL. Legal, matched
            // by `+`, and not what anyone writing that subscription by hand
            // would produce. PLAN-1119.01, found by PLAN-232.01.
            //
            // `strip_prefix`, NOT `trim_start_matches`: exactly one slash, so an
            // address that really does begin `//` keeps the level it meant.
            //
            // AND THE ONE THING THIS BUYS THAT IS NOT FREE. The four settings
            // topics of this same agent live one level up in the same subtree --
            // `GuiOsc/Host`, `/Port`, `/Enable`, `/Log`, the fields of
            // `Gui_Frames/5_Protocols/55_OSC/gui_OSC.json`. The doubled slash was
            // accidentally keeping an incoming OSC `/Enable` off the GUI's own
            // checkbox topic, and trimming removes that accident. A console that
            // sends a top-level `/Enable` now writes the field. Named here rather
            // than left to be met: the fix for it, if it is ever wanted, is a
            // subtree for addresses and not a slash nobody can read.
            let address = osc_event.address.strip_prefix('/').unwrap_or(&osc_event.address);
            let topic = format!("APK.audio/Protocol/GuiOsc/{}", address);
            let payload = osc_event.value.to_string();
            // THE LINE FOLLOWS THE PUBLISH, and that ordering is the fix. It
            // used to be printed above the discarded result, so a broker that
            // had gone away produced a log full of republications that never
            // left this process.
            let sent = osc_mqtt.publish(topic.clone(), rumqttc::QoS::AtLeastOnce, false, payload.as_bytes());
            if osc_failures.record(&topic, sent) {
                println!("   📡 [OSC MQTT] ⮜ {} = {}", topic, payload);
            }

        }
    });

    let (midi_mqtt_host, midi_mqtt_port) = (mqtt_host.clone(), mqtt_port);
    tokio::spawn(async move {
        println!("🚀 [AGENT] Launching Native MIDI Agent...");

        let (dev_host, dev_port) = (midi_mqtt_host.clone(), midi_mqtt_port);
        let midi_agent = std::sync::Arc::new(apkaudio_midi::MidiAgent::new(None)); 
        let (midi_tx, mut midi_rx) = tokio::sync::mpsc::channel(100);
        
        let mut mqttoptions = rumqttc::MqttOptions::new("apkaudio-midi-listener", &midi_mqtt_host, midi_mqtt_port);
        mqttoptions.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            mqttoptions.set_credentials(username, password);
        }
        let (mqtt_client, mut mqtt_connection) = rumqttc::Client::new(mqttoptions, 10);
        
        // A ONE-SHOT WHOSE FAILURE IS PERMANENT -- the same class as the bind
        // PLAN-1018.01 fixed, and NOT the same class as a dropped event, so it
        // is not counted and not throttled: it is said once, loudly, because it
        // is only ever true once. It ran as `let _ = …subscribe(…)`, and a
        // refusal here left the MIDI OUTPUT half of this bridge receiving
        // nothing for the life of the process, with no line anywhere.
        //
        // IT DOES NOT RETURN. The input half of this same task -- MIDI in,
        // republished to the bus below -- does not depend on the subscription,
        // and killing a working half to punish a broken one would turn one
        // silent failure into two. The line says which half is gone.
        const MIDI_OUT: &str = "APK.audio/System/Protocols/midi/Device/Output/#";
        if let Err(why) = mqtt_client.subscribe(MIDI_OUT, rumqttc::QoS::AtLeastOnce) {
            eprintln!("🎹❌ [MIDI AGENT] could not subscribe to {MIDI_OUT} -- {why}");
            eprintln!("🎹❌ [MIDI AGENT] MIDI OUTPUT is dead for the life of this process; \
                       input is unaffected and still republishes.");
        }
        
        let midi_agent_clone = midi_agent.clone();
        std::thread::spawn(move || {
            // Paced: an unpaced refusal here reconnects inside the same
            // millisecond. See apkaudio_contracts::broker_backoff.
            let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
            for notification in mqtt_connection.iter() {
                let Some(notification) = apkaudio_contracts::broker_backoff::step(
                    "midi-listener", &mut backoff, notification, |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_))) else {
                    continue;
                };
                if let rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish)) = notification {
                    let topic = publish.topic.clone();
                    if topic.contains("/Output/Dev") {
                        let parts: Vec<&str> = topic.split('/').collect();
                        if let Some(dev_idx) = parts.iter().position(|&p| p.starts_with("Dev")) {
                            if let Ok(port_idx) = parts[dev_idx].trim_start_matches("Dev").parse::<usize>() {
                                let payload = String::from_utf8_lossy(&publish.payload).trim().to_string();
                                
                                // Topic format: .../Output/Dev1/Channel0/Note/60
                                if dev_idx + 2 < parts.len() && parts[dev_idx + 1].starts_with("Channel") {
                                    if let Ok(channel_display) = parts[dev_idx + 1].trim_start_matches("Channel").parse::<u8>() {
                                        let channel = if channel_display > 0 { channel_display - 1 } else { 0 };
                                        let message_type = parts[dev_idx + 2];
                                        let data1 = if dev_idx + 3 < parts.len() {
                                            parts[dev_idx + 3].parse::<u8>().unwrap_or(0)
                                        } else { 0 };
                                        
                                        let value = payload.parse::<u8>().unwrap_or(0);
                                        
                                        let mut raw_midi = Vec::new();
                                        if message_type == "Note" {
                                            if value > 0 {
                                                raw_midi = vec![144 | channel, data1, value];
                                            } else {
                                                raw_midi = vec![128 | channel, data1, 0];
                                            }
                                        } else if message_type == "ControlChange" {
                                            raw_midi = vec![176 | channel, data1, value];
                                        } else if message_type == "ProgramChange" {
                                            raw_midi = vec![192 | channel, value, 0];
                                        } else if message_type == "PitchBend" {
                                            let pval = payload.parse::<u16>().unwrap_or(0);
                                            raw_midi = vec![224 | channel, (pval & 0x7F) as u8, ((pval >> 7) & 0x7F) as u8];
                                        }
                                        
                                        if !raw_midi.is_empty() {
                                            println!("   📡 [MIDI MQTT] ⮞ Output on Dev{} -> {} = {}", port_idx, topic, value);
                                            let _ = midi_agent_clone.send(port_idx, &raw_midi);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });

        // `start_with` SUPERVISES. It re-enumerates the ports for as long as
        // this channel has a receiver, so a keyboard plugged in after boot is
        // seen -- until PLAN-1017.01 `start` asked the system for its ports
        // exactly once and returned `Ok(())`, which is why there is no error to
        // handle here any more and why the empty-bench case is no longer
        // permanent.
        //
        // THE DEVICE SCAN IS THE SAME PASS NOW. It used to be a SECOND one-shot
        // -- a `spawn_blocking` calling `scan_inputs`/`scan_outputs` once,
        // awaited above -- so the retained family under
        // `APK.audio/System/Protocols/midi/Device` was a boot-time snapshot
        // beside a boot-time attachment. The callback fires on a CHANGE in the
        // port set, never once per poll, so the retained topics do not become a
        // poll log.
        tokio::spawn(async move {
            midi_agent
                .start_with(midi_tx, move |was: Option<&apkaudio_midi::MidiPorts>,
                                           ports: &apkaudio_midi::MidiPorts| {
                    // NO EARLY RETURN ON AN EMPTY SET ANY MORE. It used to
                    // return here because there was nothing to publish -- and
                    // that is exactly the pass where the whole bench was
                    // unplugged and every retained topic needed clearing, so
                    // the one case that most needed saying was the one case
                    // that said nothing. An empty set with nothing before it is
                    // still a no-op, because there is genuinely nothing to
                    // retract. PLAN-1100.01.
                    let previous = was.map(|p| (p.inputs.clone(), p.outputs.clone()));
                    if ports.is_empty() && previous.is_none() {
                        return;
                    }
                    // `publish_devices_mqtt` opens a client and sleeps half a
                    // second to flush it, so it does not run on a tokio worker.
                    let (host, port) = (dev_host.clone(), dev_port);
                    let (inputs, outputs) = (ports.inputs.clone(), ports.outputs.clone());
                    tokio::task::spawn_blocking(move || {
                        let _ = apkaudio_midi::mqtt_publish::publish_devices_mqtt(
                            &host,
                            port,
                            "APK.audio/System/Protocols/midi/Device",
                            inputs,
                            outputs,
                            previous,
                        );
                    });
                })
                .await;
        });
        
        let mut midi_failures = PublishTally::new("MIDI");
        while let Some(midi_event) = midi_rx.recv().await {
            if let Some(port_idx) = midi_event.value.get("port_index").and_then(|v| v.as_u64()) {
                let channel = midi_event.value.get("channel").and_then(|v| v.as_u64()).unwrap_or(0) + 1;
                let command = midi_event.value.get("command").and_then(|v| v.as_u64()).unwrap_or(0);
                let data1 = midi_event.value.get("data1").and_then(|v| v.as_u64()).unwrap_or(0);
                let data2 = midi_event.value.get("data2").and_then(|v| v.as_u64()).unwrap_or(0);

                let (subtopic, payload_val) = match command {
                    128 => (format!("Channel{}/Note/{}", channel, data1), 0),
                    144 => (format!("Channel{}/Note/{}", channel, data1), data2),
                    176 => (format!("Channel{}/ControlChange/{}", channel, data1), data2),
                    192 => (format!("Channel{}/ProgramChange", channel), data1),
                    224 => (format!("Channel{}/PitchBend", channel), (data2 << 7) | data1),
                    _ => (format!("Channel{}/Raw/{}", channel, command), data1),
                };

                let topic = format!("APK.audio/System/Protocols/midi/Device/Input/Dev{}/{}", port_idx, subtopic);
                let payload = payload_val.to_string();
                let sent = mqtt_client.publish(&topic, rumqttc::QoS::AtLeastOnce, false, payload.as_bytes());
                if midi_failures.record(&topic, sent) {
                    println!("   📡 [MIDI MQTT] ⮜ Input on Dev{} -> {} = {}", port_idx, subtopic, payload_val);
                }
            }
        }
    });

    let (aes_mqtt_host, aes_mqtt_port) = (mqtt_host.clone(), mqtt_port);
    tokio::spawn(async move {
        println!("🚀 [AGENT] Launching Native AES70 Agent (OCP.1 TCP)...");
        // The target comes out of the crate's own config.ini, which is what its
        // Depth::Device self test already read. The `"127.0.0.1"` and `50014`
        // that used to be written here were a second declaration of one
        // address, and the configurable one was the other. PLAN-836.01.
        let aes70_agent = match apkaudio_aes70::Aes70Agent::from_config() {
            Ok(agent) => agent,
            Err(why) => {
                eprintln!("🔊❌ [AES70 AGENT] not started -- {why}");
                return;
            }
        };
        let (aes70_tx, mut aes70_rx) = tokio::sync::mpsc::channel(100);
        // `start` SUPERVISES. It reconnects, paced, for as long as this channel
        // has a receiver, and it returns only when there is nobody left to
        // publish for -- so there is no error to handle here and no
        // ConnectionRefused to filter, both of which this call site used to do
        // for the one and only connection it would ever get. A device reboot,
        // a transport error, or one corrupt frame (PLAN-798.01 made a malformed
        // frame drop the connection) silenced this bridge for the life of the
        // process. PLAN-836.01.
        tokio::spawn(async move {
            aes70_agent.start(aes70_tx).await;
        });
        // Publish to MQTT — see the OSC agent above for why this was missing.
        let mut aes_mqtt_options = rumqttc::MqttOptions::new("apkaudio-aes70-publisher", &aes_mqtt_host, aes_mqtt_port);
        aes_mqtt_options.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            aes_mqtt_options.set_credentials(username, password);
        }
        let (aes_mqtt, mut aes_conn) = rumqttc::Client::new(aes_mqtt_options, 10);
        std::thread::spawn(move || {
            apkaudio_contracts::broker_backoff::drain(
                "aes70-publisher",
                aes_conn.iter(),
                |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
                |_| {},
            );
        });

        let mut aes_failures = PublishTally::new("AES70");
        // THE PREFIX COMES FROM THE CRATE'S OWN `config.ini`, NOT FROM A LITERAL
        // HERE. It was `"APK.audio/Protocol/AES70/"`, a family of one: the crate
        // declares `APK.audio/System/Protocols/aes70`, `mqtt.rs` publishes THAT
        // string retained as this agent's address, and the MIDI bridge fifty
        // lines up publishes under `System/Protocols/` too — so the retained
        // config said one thing and every event said another. Harmless while the
        // OCP.1 parser could not read a conformant frame; PLAN-662.01 ended that,
        // and four address shapes have been landing under an undeclared family
        // since. Read once, outside the loop: it is a compile-time constant in
        // that crate and cannot change while this runs. PLAN-796.01 — the same
        // correction PLAN-836.01 made to `host` and `port`, one field over.
        let aes70_prefix = apkaudio_aes70::configured_topic();
        while let Some(aes70_event) = aes70_rx.recv().await {
            let topic = format!("{}/{}", aes70_prefix, aes70_event.address);
            let payload = aes70_event.value.to_string();
            let sent = aes_mqtt.publish(topic.clone(), rumqttc::QoS::AtLeastOnce, false, payload.as_bytes());
            if aes_failures.record(&topic, sent) {
                println!("   📡 [AES70 MQTT] ⮜ {} = {}", topic, payload);
            }

        }
    });
}

#[cfg(test)]
mod publish_tally_tests {
    use super::PublishTally;
    use apkaudio_contracts::broker_backoff::REFUSAL_SPEAK_EVERY;
    use std::time::{Duration, Instant};

    /// A failed publish is not a published event, and the caller must be able
    /// to tell -- that return value is what moves the `📡 ⮜` line off the
    /// unconditional path it used to sit on.
    #[test]
    fn success_and_failure_are_distinguishable_to_the_caller() {
        let mut tally = PublishTally::new("TEST");
        let now = Instant::now();
        assert!(tally.record_at("t/ok", Ok::<(), String>(()), now));
        assert!(!tally.record_at("t/bad", Err::<(), String>("queue full".into()), now));
    }

    /// THE FLOOD THIS EXISTS TO PREVENT. A fader-rate loop against a dead
    /// broker must produce ONE line, not one per event.
    #[test]
    fn a_run_of_failures_speaks_once_and_counts_the_rest() {
        let mut tally = PublishTally::new("TEST");
        let now = Instant::now();
        for _ in 0..10_000 {
            assert!(!tally.record_at("t", Err::<(), String>("gone".into()), now));
        }
        assert_eq!(tally.failing, 10_000, "every failure is counted");
        assert_eq!(tally.suppressed, 9_999, "and 9,999 of them were not printed");
        assert!(tally.spoke_at.is_some(), "the first one was");
    }

    /// Quiet, but not forever: the schedule is `broker_backoff`'s and not a
    /// second number, so a persisting outage is findable in a long log.
    #[test]
    fn it_speaks_again_when_the_schedule_comes_round() {
        let mut tally = PublishTally::new("TEST");
        let start = Instant::now();
        tally.record_at("t", Err::<(), String>("gone".into()), start);
        let first = tally.spoke_at.expect("the first failure speaks");

        tally.record_at("t", Err::<(), String>("gone".into()),
                        start + REFUSAL_SPEAK_EVERY - Duration::from_millis(1));
        assert_eq!(tally.spoke_at, Some(first), "inside the quiet stretch, still quiet");
        assert_eq!(tally.suppressed, 1);

        tally.record_at("t", Err::<(), String>("gone".into()), start + REFUSAL_SPEAK_EVERY);
        assert_ne!(tally.spoke_at, Some(first), "the schedule came round");
        assert_eq!(tally.suppressed, 0, "and the suppressed count went into that line");
    }

    /// A bridge told it was dropping events and never told it had stopped has
    /// to be polled to find out. The recovery resets the throttle too, so the
    /// NEXT outage is news immediately rather than inside somebody else's
    /// quiet stretch.
    #[test]
    fn recovery_is_news_and_rearms_the_throttle() {
        let mut tally = PublishTally::new("TEST");
        let now = Instant::now();
        tally.record_at("t", Err::<(), String>("gone".into()), now);
        tally.record_at("t", Err::<(), String>("gone".into()), now);
        assert_eq!(tally.failing, 2);

        assert!(tally.record_at("t", Ok::<(), String>(()), now));
        assert_eq!(tally.failing, 0);
        assert_eq!(tally.suppressed, 0);
        assert_eq!(tally.spoke_at, None, "the next outage speaks at once");
    }

    /// A healthy bridge says nothing about failures it has not had, and one
    /// success does not arm anything.
    #[test]
    fn a_bridge_that_never_fails_never_speaks() {
        let mut tally = PublishTally::new("TEST");
        let now = Instant::now();
        for _ in 0..1_000 {
            assert!(tally.record_at("t", Ok::<(), String>(()), now));
        }
        assert_eq!(tally.failing, 0);
        assert_eq!(tally.spoke_at, None);
    }
}
