// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! THE ORCHESTRATOR'S OWN PULSE — the one message that says this Rust process
//! is running, repeated for as long as it is.
//!
//! Until now the orchestrator published exactly one heartbeat, from the
//! ephemeral client inside `publish_protocol_configs`, which connected, spoke
//! and disconnected inside the first second of the run. That is a birth
//! announcement, not a heartbeat: it is retained, so the bus goes on repeating
//! "orchestrator: online" to every subscriber that connects, whether the
//! process is running, wedged, or was killed three days ago. The comment in
//! mqtt.rs said as much and left it to "Phase 4".
//!
//! It matters more than it sounds. `busAgentState` in the shell's ledger only
//! calls an agent online when it SAID so AND has said something recently; with
//! one beat at boot every agent goes stale within the minute and stays stale.
//! And the street draws one car per message: a process that publishes once has
//! a building on the kerb with nothing ever coming out of it. "Is the Rust
//! running" is answerable from the DataBus window only if the Rust keeps
//! saying so.
//!
//! So: a persistent client, a Last Will the BROKER publishes if this process
//! dies, and a beat every BEAT_INTERVAL. Three states, all of them visible —
//! online (beating), stale (beats stopped, process probably wedged), offline
//! (the will fired, the connection is gone).
//!
//! The hostname is disclosed only where the broker is one this bench owns, on
//! the same reasoning as sys_monitor: presence is what makes the agent visible,
//! and which machine it is on is host telemetry. `--public-telemetry` overrides
//! that; the beat itself always goes wherever the run is publishing.

use std::time::Duration;

use apkaudio_contracts::heartbeat::AgentHeartbeatStatus;
use rumqttc::{Client, LastWill, MqttOptions, QoS};

/// How often the pulse repeats.
///
/// Faster than the reader's staleness window so that an agent which is merely
/// between beats never reads as stale, and slow enough that a retained topic is
/// not being rewritten at a rate anybody has to think about.
///
/// The number is the contract's, not this crate's. It was 10s here beside a
/// shell comment claiming 20s beside a 65s staleness window, three places with
/// no way to see each other; `apkaudio_contracts::heartbeat` now declares the
/// beat and the window as one pair, and asserts the invariant between them.
pub const BEAT_INTERVAL: Duration =
    Duration::from_millis(apkaudio_contracts::heartbeat::BEAT_INTERVAL_MS);

/// The agent name this process beats under. It is the name the roster and the
/// street's near kerb will show.
pub const AGENT: &str = "orchestrator";

/// Start beating. Returns immediately; the pulse owns its own threads and lives
/// as long as the process does.
pub fn spawn(host: String, port: u16, disclose_host: bool) {
    let started_at = apkaudio_contracts::time::from_unix_seconds(unix_now());

    let (topic, mut beat) = match apkaudio_contracts::heartbeat::heartbeat_lwt(
        AGENT,
        &started_at,
        None,
        // THE REV GOES IN BEFORE THE WILL IS SERIALISED. It used to be set on
        // the online copy below, three lines after `will_payload` was taken —
        // so this crate published a beat that named its code and a will that
        // did not, and the will is the document that OVERWRITES the beat when
        // the process dies. PLAN-856.03.
        Some(env!("CARGO_PKG_VERSION")),
    ) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("🛑 [BEAT] cannot build the orchestrator heartbeat: {e}");
            return;
        }
    };

    // The will, as the contract's own `offline` payload: same topic, same
    // shape, published by the broker when this connection drops. Built before
    // the online copy is filled in, so what the broker holds is exactly what
    // `heartbeat_lwt` returns — a heartbeat that says offline.
    let will_payload = match serde_json::to_vec(&beat) {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("🛑 [BEAT] cannot serialise the orchestrator will: {e}");
            return;
        }
    };

    beat.status = AgentHeartbeatStatus::Online;
    beat.pid = Some(std::process::id() as i64);
    if disclose_host {
        beat.host = hostname();
    }

    // A client id of its own. `publish_protocol_configs` connects as
    // `apkaudio-orchestrator` and disconnects; a broker seeing that id arrive
    // twice would kick the first session off, and the two would take turns
    // reconnecting for as long as both ran.
    let mut options = MqttOptions::new(format!("apkaudio-{AGENT}-beat"), &host, port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }
    options.set_last_will(LastWill::new(&topic, will_payload, QoS::AtLeastOnce, true));

    let (client, mut connection) = Client::new(options, 16);

    // rumqttc only moves packets while the eventloop is driven, and
    // `Connection::iter()` blocks — hence a thread of its own, and a thread
    // rather than a tokio task for the same reason. It never breaks out: the
    // iterator yields reconnection attempts too, and a broker that is down is
    // a broker this agent should still be beating at when it comes back.
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            "orchestrator-beat",
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    println!("💓 [BEAT] {AGENT} beating every {}s at {topic} on {host}:{port}",
             BEAT_INTERVAL.as_secs());

    std::thread::spawn(move || loop {
        if let Ok(stamp) = apkaudio_contracts::time::from_unix_seconds(unix_now()).parse() {
            beat.last_beat = stamp;
        }
        match serde_json::to_vec(&beat) {
            Ok(bytes) => {
                let _ = client.publish(&topic, QoS::AtLeastOnce, true, bytes);
            }
            Err(e) => eprintln!("🛑 [BEAT] {e}"),
        }
        std::thread::sleep(BEAT_INTERVAL);
    });
}

fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn hostname() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}
