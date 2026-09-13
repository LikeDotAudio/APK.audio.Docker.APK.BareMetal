// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! apkaudio-heartbeat — the bench's metronome.
//!
//! The Missions "Timer" is a clock that does not tell you the time; it tells
//! everything else *when*. An hour is cut into 100 beats, a beat into 100 sub
//! beats, and the ordinary second/minute/hour boundaries ride alongside them.
//! Every tier is its own MQTT topic, so a subscriber asks for the rate it can
//! actually live with instead of being handed 1 kHz and told to decimate.
//!
//! Why Rust and not the browser: a `setInterval` in a tab that the compositor
//! throttles the moment the window is not focused is not a clock, it is a
//! suggestion. The pulse belongs to a process the OS schedules, and the GUI is
//! left with the only job it is honest at — a row of on/off switches.
//!
//! Every tier is phase-locked to the top of the hour. Every period below
//! divides 3_600_000 ms exactly, which is the whole point: at :00:00.000 all
//! seven tiers fire on the same edge, and drift is impossible because each
//! deadline is recomputed from the wall clock rather than accumulated.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::Parser;
use rumqttc::{AsyncClient, Event, Incoming, LastWill, MqttOptions, QoS};
use serde_json::json;
use apkaudio_contracts::topics::MQTT_DEFAULT_PORT;

const HOUR_MS: u64 = 3_600_000;

/// One rate the metronome can beat at.
///
/// `period_ms` must divide HOUR_MS. `default_on` is deliberately false for the
/// two fast tiers: 1 kHz of retained-nothing traffic is a fine thing to opt
/// into and a rude thing to inflict on a broker nobody asked.
struct Tier {
    name: &'static str,
    period_ms: u64,
    default_on: bool,
    /// What this tier *is*, published in the status block so the switch panel
    /// can explain itself without the wording being duplicated in the layout.
    meaning: &'static str,
}

const TIERS: &[Tier] = &[
    Tier { name: "Milli",  period_ms: 1,       default_on: false, meaning: "1/1000 second" },
    Tier { name: "Centi",  period_ms: 10,      default_on: false, meaning: "1/100 second" },
    // 27.8 Hz — the ballistic-needle tier (PLAN-18.09). The table had a hole
    // between Centi (100 Hz) and Sub (2.8 Hz) which is exactly the range a
    // meter wants: fast enough to read as motion, slow enough that a 120 Hz
    // panel is not doing four times the work nobody can see. 36 ms is a tenth
    // of Sub and divides the hour 100_000 times, so it phase-locks like the
    // rest. OFF by default: it exists so a display has a canonical period to
    // cap itself against, and a local meter must not depend on this daemon
    // running — nothing publishes it until a bench asks for it.
    Tier { name: "Frame",  period_ms: 36,      default_on: false, meaning: "1/1000 beat — 1/100000 hour" },
    Tier { name: "Sub",    period_ms: 360,     default_on: true,  meaning: "1/100 beat — 1/10000 hour" },
    Tier { name: "Second", period_ms: 1_000,   default_on: true,  meaning: "1 second" },
    Tier { name: "Beat",   period_ms: 36_000,  default_on: true,  meaning: "1/100 hour" },
    Tier { name: "Minute", period_ms: 60_000,  default_on: true,  meaning: "1 minute" },
    Tier { name: "Hour",   period_ms: HOUR_MS, default_on: true,  meaning: "1 hour" },
];

#[derive(Parser, Debug)]
#[command(name = "apkaudio-heartbeat", about = "The bench metronome: GO on every tier of the hour.")]
struct Cli {
    /// Broker host. The shell's own bus is the IPv4 loopback (mosquitto_local.conf).
    #[arg(long, env = "APK_MQTT_HOST", default_value = "127.0.0.1")]
    host: String,

    /// Broker TCP port. The browser talks MQTT_WEBSOCKET_PORT; a native
    /// client such as this one talks MQTT_DEFAULT_PORT.
    #[arg(long, env = "APK_MQTT_PORT", default_value_t = MQTT_DEFAULT_PORT)]
    port: u16,

    /// Topic root. Every tier hangs off this.
    ///
    /// Under `APK.audio/System/` deliberately: the widget engine subscribes to
    /// `APK.audio/Gui/#` and `APK.audio/System/#` and nothing else, so a root
    /// outside those two families is a metronome the panels cannot hear —
    /// beating perfectly, on a topic no browser ever asked for.
    #[arg(long, env = "APK_HEARTBEAT_ROOT", default_value = "APK.audio/System/Missions/Timer/Heartbeat")]
    root: String,

    /// MQTT client id.
    #[arg(long, default_value = "apkaudio-heartbeat")]
    client_id: String,

    /// Force a tier on at startup, before any retained switch is read. Repeatable.
    #[arg(long = "on", value_name = "TIER")]
    on: Vec<String>,

    /// Force a tier off at startup, before any retained switch is read. Repeatable.
    #[arg(long = "off", value_name = "TIER")]
    off: Vec<String>,
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn unix_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

/// Reads a switch the way a switch should be read: generously.
///
/// The GUI's widget engine wraps every publish in `{servername, root, topic,
/// value}`, `mosquitto_pub` from a terminal sends the bare word, and a shell
/// script sends `1`. All three mean the same thing and all three are accepted;
/// an unreadable payload leaves the switch where it was rather than guessing.
fn parse_switch(payload: &[u8]) -> Option<bool> {
    let text = std::str::from_utf8(payload).ok()?.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let inner = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(serde_json::Value::Object(map)) => match map.get("value") {
            Some(serde_json::Value::Bool(b)) => return Some(*b),
            Some(serde_json::Value::Number(n)) => return Some(n.as_f64().unwrap_or(0.0) != 0.0),
            Some(serde_json::Value::String(s)) => s.clone(),
            _ => return None,
        },
        Ok(serde_json::Value::Bool(b)) => return Some(b),
        Ok(serde_json::Value::Number(n)) => return Some(n.as_f64().unwrap_or(0.0) != 0.0),
        _ => text,
    };
    match inner.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "go" | "yes" | "enabled" => Some(true),
        "0" | "off" | "false" | "stop" | "no" | "disabled" => Some(false),
        _ => None,
    }
}

/// This process's row on `APK.audio/System/Agents/{agent}`, filled in.
///
/// Factored out of `main` so the test at the bottom can build the exact
/// document that goes on the wire rather than a second one that resembles it —
/// a fixture written beside a publisher is a fixture that stops describing it.
fn agent_beat(
    connected_at: &str,
) -> Result<(String, apkaudio_contracts::heartbeat::AgentHeartbeat), String> {
    // The rev is handed to the WILL helper rather than set on the online copy,
    // so the will this same function seeds carries it too — the will is the one
    // document a dead process still publishes, and it is the one that gets
    // asked what died. PLAN-856.03.
    let (topic, mut beat) = apkaudio_contracts::heartbeat::heartbeat_lwt(
        AGENT_NAME,
        connected_at,
        None,
        Some(env!("CARGO_PKG_VERSION")),
    )?;
    beat.status = apkaudio_contracts::heartbeat::AgentHeartbeatStatus::Online;
    beat.pid = Some(std::process::id() as i64);
    Ok((topic, beat))
}

/// The name this process answers to on the roster. One segment, because
/// `topics::agents` requires one.
const AGENT_NAME: &str = "heartbeat";

/// Live state of one tier: whether it beats, and how many times it has.
struct TierState {
    enabled: AtomicBool,
    ticks: AtomicU64,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let states: Arc<Vec<TierState>> = Arc::new(
        TIERS
            .iter()
            .map(|t| {
                let mut on = t.default_on;
                if cli.on.iter().any(|n| n.eq_ignore_ascii_case(t.name)) {
                    on = true;
                }
                if cli.off.iter().any(|n| n.eq_ignore_ascii_case(t.name)) {
                    on = false;
                }
                TierState { enabled: AtomicBool::new(on), ticks: AtomicU64::new(0) }
            })
            .collect(),
    );

    let status_topic = format!("{}/Status", cli.root);

    let mut opts = MqttOptions::new(cli.client_id.clone(), cli.host.clone(), cli.port);
    opts.set_keep_alive(Duration::from_secs(15));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        opts.set_credentials(username, password);
    }
    // The fast tiers can queue faster than a stalled socket drains. A deep
    // channel absorbs a hiccup; anything longer than a hiccup and dropping
    // beats is the correct answer, because a late GO is worse than no GO.
    opts.set_max_packet_size(16 * 1024, 16 * 1024);
    // A metronome that has stopped must say so on the same topic it says it is
    // running on, or a subscriber has no way to tell "no beat yet" from "dead".
    opts.set_last_will(LastWill::new(
        status_topic.clone(),
        json!({ "status": "offline", "root": cli.root }).to_string(),
        QoS::AtLeastOnce,
        true,
    ));

    let (client, mut eventloop) = AsyncClient::new(opts, 4096);

    // The switch panel writes here, retained, so a metronome that restarts
    // comes back beating exactly the tiers the bench last asked for.
    let enable_filter = format!("{}/Enable/+", cli.root);
    let _ = client.subscribe(&enable_filter, QoS::AtLeastOnce).await;

    println!("💓 apkaudio-heartbeat → {}:{}", cli.host, cli.port);
    println!("   root   {}", cli.root);
    println!("   switch {}", enable_filter);
    for (i, t) in TIERS.iter().enumerate() {
        println!(
            "   • {:<6} {:>7} ms  {:>9}/hour  {:<3} — {}",
            t.name,
            t.period_ms,
            HOUR_MS / t.period_ms,
            if states[i].enabled.load(Ordering::Relaxed) { "ON" } else { "off" },
            t.meaning
        );
    }

    // One task per tier. Each recomputes its next deadline from the wall clock
    // every iteration, so a task that oversleeps rejoins the grid on the next
    // edge instead of dragging every later beat behind it.
    for (index, tier) in TIERS.iter().enumerate() {
        let client = client.clone();
        let states = Arc::clone(&states);
        let topic = format!("{}/{}", cli.root, tier.name);
        let period = tier.period_ms;
        tokio::spawn(async move {
            loop {
                let now = unix_ms();
                let hour_start = now - (now % HOUR_MS);
                let elapsed = now - hour_start;
                // The next edge strictly after now; `+ 1` keeps a wakeup that
                // lands exactly on an edge from firing that edge twice.
                let next_index = (elapsed / period) + 1;
                let deadline = hour_start + next_index * period;
                tokio::time::sleep(Duration::from_millis(deadline.saturating_sub(now))).await;

                if !states[index].enabled.load(Ordering::Relaxed) {
                    continue;
                }
                states[index].ticks.fetch_add(1, Ordering::Relaxed);

                // `GO:<edge>:<unix_micros>` — the edge number within the hour,
                // and the instant it was stamped. Both numbers matter: the edge
                // is what a listener syncs to, the stamp is how it measures how
                // late the bus delivered it. Not retained: a GO is an event,
                // and a retained GO would fire every late joiner at once.
                let edge = next_index % (HOUR_MS / period);
                let payload = format!("GO:{}:{}", edge, unix_us());
                let _ = client.try_publish(topic.clone(), QoS::AtMostOnce, false, payload);
            }
        });
    }

    // The status block, once a second, retained: where in the hour we are and
    // which tiers are actually beating. This is what the switch panel reads
    // back, so a switch that did not take is visible rather than merely wrong.
    {
        let client = client.clone();
        let states = Arc::clone(&states);
        let root = cli.root.clone();
        let status_topic = status_topic.clone();
        tokio::spawn(async move {
            loop {
                let now = unix_ms();
                let hour_start = now - (now % HOUR_MS);
                let elapsed = now - hour_start;
                tokio::time::sleep(Duration::from_millis(1000 - (elapsed % 1000))).await;

                let now = unix_ms();
                let elapsed = now - (now - (now % HOUR_MS));
                let mut tiers = serde_json::Map::new();
                for (i, t) in TIERS.iter().enumerate() {
                    tiers.insert(
                        t.name.to_string(),
                        json!({
                            "periodMs": t.period_ms,
                            "perHour": HOUR_MS / t.period_ms,
                            "meaning": t.meaning,
                            "enabled": states[i].enabled.load(Ordering::Relaxed),
                            "ticks": states[i].ticks.load(Ordering::Relaxed),
                        }),
                    );
                }
                let payload = json!({
                    "status": "online",
                    "root": root,
                    "unixMs": now,
                    // Where the hour is, in the units the mission is built on.
                    "beat": elapsed / 36_000,
                    "sub": (elapsed % 36_000) / 360,
                    "second": elapsed / 1000 % 60,
                    "minute": elapsed / 60_000,
                    "tiers": tiers,
                });
                let _ = client
                    .try_publish(status_topic.clone(), QoS::AtLeastOnce, true, payload.to_string());
            }
        });
    }

    // ── This process, on the roster the contract declares ────────────────────
    //
    // The block above is a CLOCK DOCUMENT: beat, sub, second, minute, tiers. It
    // is the mission's own shape and it belongs on the mission's own topic. It
    // is NOT an `AgentHeartbeat`, and for a long time this crate was believed to
    // publish one because both things are called a heartbeat — four of
    // `AgentHeartbeat`'s five required fields were absent and `System/Agents`
    // appeared nowhere in the file (PLAN-131.04, measured; the same false claim
    // still headed `Core/src/heartbeat_core.rs`).
    //
    // So the roster document is published here, BESIDE the clock rather than
    // instead of it, and it is the contract's own type rather than a fourth
    // hand-rolled JSON literal: `orchestrator` and `komand` already answer on
    // `APK.audio/System/Agents/{agent}` and a reader of that family should not
    // have to know which agent wrote a row.
    //
    // WHY THERE IS NO LAST WILL ON IT, unlike komand's. MQTT gives a connection
    // ONE will, and this connection's is spent on the clock's `Status` topic --
    // "a metronome that has stopped must say so on the same topic it says it is
    // running on". That will is load-bearing and a second socket to buy a
    // second will is a worse trade than the alternative the contract already
    // declares: `beat_is_fresh()` / `STALE_AFTER_MS` exist precisely because
    // `status` alone is never the answer on a retained topic, and this agent
    // beats every BEAT_INTERVAL_MS so a reader that consults the age sees it
    // stop. PLAN-161.02 is the failure in its other form -- an agent that
    // announced itself once at connect and then went quiet forever.
    {
        let connected_at = apkaudio_contracts::time::iso_from_unix_ms(unix_ms() as i64);
        match agent_beat(&connected_at) {
            Ok((topic, mut beat)) => {
                println!("   agent  {topic}");

                let client = client.clone();
                tokio::spawn(async move {
                    let interval = Duration::from_millis(
                        apkaudio_contracts::heartbeat::BEAT_INTERVAL_MS,
                    );
                    loop {
                        let stamp = apkaudio_contracts::time::iso_from_unix_ms(unix_ms() as i64);
                        if let Ok(parsed) = stamp.parse() {
                            beat.last_beat = parsed;
                        }
                        if let Ok(bytes) = serde_json::to_vec(&beat) {
                            // A failed publish is a broker that is down or
                            // reconnecting, which the event loop below already
                            // reports. Beating at it anyway is deliberate: the
                            // next beat after a reconnect is what tells the bus
                            // this agent came back.
                            let _ = client.try_publish(topic.clone(), QoS::AtLeastOnce, true, bytes);
                        }
                        tokio::time::sleep(interval).await;
                    }
                });
            }
            // The agent name is a literal and the topic grammar accepts it, so
            // this branch is unreachable in practice. It is not an `unwrap`
            // because a metronome that refuses to beat because it could not
            // introduce itself is the wrong failure: the clock is the mission.
            Err(err) => eprintln!("⚠️  AgentHeartbeat not published: {err}"),
        }
    }

    // The event loop is what actually puts packets on the wire, and it is also
    // where the switches arrive. Both live here so there is one place that
    // knows whether the socket is up.
    let mut announced = false;
    loop {
        match eventloop.poll().await {
            Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                if !announced {
                    println!("📡 connected");
                    announced = true;
                }
            }
            Ok(Event::Incoming(Incoming::Publish(p))) => {
                let Some(name) = p.topic.rsplit('/').next() else { continue };
                let Some(index) = TIERS.iter().position(|t| t.name.eq_ignore_ascii_case(name)) else {
                    continue;
                };
                if let Some(on) = parse_switch(&p.payload) {
                    let was = states[index].enabled.swap(on, Ordering::Relaxed);
                    if was != on {
                        println!("🎛️  {} → {}", TIERS[index].name, if on { "ON" } else { "off" });
                    }
                }
            }
            Ok(_) => {}
            Err(err) => {
                announced = false;
                eprintln!("⚠️  broker: {err}");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

// ── The tier table is declared twice, so it is checked ───────────────────────
//
// `TIERS` above and `OS.HEARTBEAT_TIERS` in APK:OS/Midi/heartbeat/heartbeat-clock.js
// are one table split across two languages. The daemon is the authority — it is
// what actually beats — and the shell restates the periods so it can convert a
// GO's edge number into a position in the hour without a round trip.
//
// A drifted period does not error. It plays: the kit keeps perfect time to a
// tempo derived from the wrong period and sounds entirely correct while being
// wrong about the hour. That is why this is a test and not a comment.
#[cfg(test)]
mod tier_parity {
    use super::{HOUR_MS, TIERS};

    /// The shell's copy of the table, pulled in AT COMPILE TIME so the next
    /// move of that tree is a build error rather than a panic on a full run.
    ///
    /// It was four `..` from `CARGO_MANIFEST_DIR` and read at run time, which
    /// was the repository root until `APK:DOCKERS/` was introduced and the
    /// shell was filed under `APK:audio:WebPortal/`. Four up then named
    /// `APK:DOCKERS/APK:BareMetal`, the path resolved to nothing, and the
    /// one test holding the two halves of this table together stopped comparing
    /// them (PLAN-302.01, the same miss as the orchestrator's).
    ///
    /// Only the test build reads it: the image's build stage copies the node
    /// and nothing under `APK:OS/`, and this module is `#[cfg(test)]`.
    const SHELL_CLOCK: &str =
        include_str!("../../../../../APK:audio:WebPortal/SRC/APK:OS/Midi/heartbeat/heartbeat-clock.js");

    /// `OS.HEARTBEAT_TIERS` as the shell actually declares it.
    ///
    /// Read out of the file rather than restated here. A copy of the table in
    /// the test would be a THIRD place for it to drift, and it would pass
    /// while the other two disagreed — which is the exact failure this exists
    /// to catch.
    fn shell_tiers() -> Vec<(String, u64)> {
        let src = SHELL_CLOCK;

        let at = src
            .find("OS.HEARTBEAT_TIERS")
            .expect("heartbeat-clock.js no longer declares OS.HEARTBEAT_TIERS");
        let open = src[at..].find('{').expect("OS.HEARTBEAT_TIERS is not an object literal") + at;
        let close = src[open..].find('}').expect("unterminated OS.HEARTBEAT_TIERS literal") + open;

        src[open + 1..close]
            .lines()
            .filter_map(|line| {
                let line = line.trim().trim_end_matches(',');
                if line.is_empty() || line.starts_with("//") {
                    return None;
                }
                let (name, period) = line.split_once(':')?;
                let name = name.trim().trim_matches(['\'', '"']).to_string();
                let period: u64 = period.trim().parse().ok()?;
                Some((name, period))
            })
            .collect()
    }

    #[test]
    fn the_shell_and_the_daemon_agree_on_every_tier() {
        let shell = shell_tiers();
        let daemon: Vec<(String, u64)> =
            TIERS.iter().map(|t| (t.name.to_string(), t.period_ms)).collect();

        assert_eq!(
            daemon, shell,
            "\nThe tier table has drifted between the two languages.\n\
             \n  daemon (TIERS, main.rs):        {daemon:?}\
             \n  shell  (OS.HEARTBEAT_TIERS):    {shell:?}\n\
             \nThe daemon is the authority on its own periods. Correct the shell \
             to match, not the other way round."
        );
    }

    #[test]
    fn every_period_divides_the_hour() {
        // The module header states this as the reason drift is impossible:
        // "Every period below divides 3_600_000 ms exactly". A period that does
        // not divide the hour cannot be phase-locked to the top of it.
        for t in TIERS {
            assert!(
                t.period_ms > 0 && HOUR_MS % t.period_ms == 0,
                "tier {} has period {} ms, which does not divide the hour ({HOUR_MS} ms)",
                t.name,
                t.period_ms
            );
        }
    }
}

// ── The roster document is the contract's, so it is checked against it ───────
//
// This crate published a clock document and nothing else for its whole life,
// while three separate places — the plan, `Core/src/heartbeat_core.rs`, and the
// contract's own topic table — recorded that it published an `AgentHeartbeat`.
// The failure mode is not a crash: a roster reader subscribing to
// `System/Agents/+` simply never sees this process, and an agent that is absent
// from a liveness family looks exactly like an agent that is down.
//
// So the assertion is against `contracts/schemas/AgentHeartbeat.schema.json`,
// READ OFF DISK. A required-field list restated here would be a third copy and
// would pass while the other two disagreed, which is the same argument the tier
// parity test above makes.
#[cfg(test)]
mod agent_roster {
    use super::{agent_beat, AGENT_NAME};

    const SCHEMA: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contracts/schemas/AgentHeartbeat.schema.json"
    );

    fn schema() -> serde_json::Value {
        let src = std::fs::read_to_string(SCHEMA).unwrap_or_else(|e| {
            panic!(
                "cannot read {SCHEMA}: {e}\n\
                 The contract this crate publishes against is unreadable, so the \
                 payload cannot be checked. If schemas/ moved, this path moves with it."
            )
        });
        serde_json::from_str(&src).expect("AgentHeartbeat.schema.json is not JSON")
    }

    #[test]
    fn the_published_beat_carries_every_required_field() {
        let (_, beat) = agent_beat("2026-09-02T12:00:00.000Z").expect("agent_beat refused");
        let doc = serde_json::to_value(&beat).expect("AgentHeartbeat does not serialise");
        let doc = doc.as_object().expect("an AgentHeartbeat is an object");

        let s = schema();
        let required = s["required"]
            .as_array()
            .expect("the schema declares no `required` list");
        assert!(!required.is_empty(), "the schema's `required` list is empty");

        for name in required {
            let name = name.as_str().expect("a required field name is not a string");
            assert!(
                doc.contains_key(name),
                "the published beat omits `{name}`, which AgentHeartbeat requires.\n\
                 published: {:?}",
                doc.keys().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn status_and_agent_are_values_the_schema_admits() {
        let (topic, beat) = agent_beat("2026-09-02T12:00:00.000Z").expect("agent_beat refused");
        let doc = serde_json::to_value(&beat).unwrap();

        // `status` is an enum in the schema and a free string in the clock
        // document this crate also publishes. Confusing the two is what made
        // the old payload look like it honoured the contract.
        let s = schema();
        let allowed: Vec<&str> = s["properties"]["status"]["enum"]
            .as_array()
            .expect("status is not an enum in the schema")
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let status = doc["status"].as_str().expect("status is not a string");
        assert!(
            allowed.contains(&status),
            "status {status:?} is not one of {allowed:?}"
        );
        assert_eq!(status, "online", "a running metronome must not announce itself offline");

        assert_eq!(doc["agent"].as_str(), Some(AGENT_NAME));
        assert_eq!(
            topic,
            format!("APK.audio/System/Agents/{AGENT_NAME}"),
            "the roster topic is not the family orchestrator and komand answer on"
        );
    }
}
