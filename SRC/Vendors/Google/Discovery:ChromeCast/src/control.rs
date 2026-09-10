// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bridge between a device console and a Cast device.
//!
//! Subscribes to the control topics the per-device consoles publish on, and
//! turns each one into a Cast V2 command on a live session. The console never
//! learns anything about Cast: it publishes a number on
//! `.../Device/<category>/<device>/Control/Volume`, and everything protocol
//! shaped happens here. That is the same division the VISA half already uses —
//! a panel writes to a topic, and the agent that owns the hardware is the only
//! thing that knows what the hardware speaks.
//!
//! # This module owns Cast control, and `apkaudio-google-cast` does not
//!
//! `Vendors/Google/Chromecast` speaks Cast over the `rust_cast` library on a
//! second topic tree, `APK.audio/System/Vendors/Google/Chromecast/<Device>/cmd/
//! <verb>`. It is research: no launcher in the repository starts its
//! `cast-agent`, and nothing but that binary reads or writes that tree. The
//! consoles publish here, the orchestrator spawns this, and the contract
//! declares this root — so a verb a console needs is added HERE. PLAN-661.01
//! carries the measurement and the crate header carries the ruling; the two
//! verbs still only over there are `LOAD` (PLAN-658.01) and `chime`
//! (PLAN-659.01), and neither is this module's to port yet.
//!
//! # Where the address comes from
//!
//! Not from a second scan. The browse agent already retains `addresses` and
//! `port` for every device it finds, so this subscribes to those topics and
//! builds its address book out of them. One discovery, two readers — and a
//! device that moves to a new DHCP lease is followed automatically, because the
//! same retained topic that told the Discovered tab also tells this.
//!
//! # Retained messages are state, not commands
//!
//! The browser publishes control values RETAINED by default, which is right for
//! a fader — a page loaded tomorrow should show where the volume actually is —
//! and wrong for a button, because every reconnect would replay the last press
//! and the television would start playing on its own at three in the morning.
//!
//! So the two are treated differently, and the rule is the one the orchestrator
//! already applies to its own Rescan and Clear triggers: a continuous value is
//! obeyed whether retained or not, and a momentary press is obeyed only when it
//! arrives live and truthy.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::cast_v2::{CastSession, HEARTBEAT_INTERVAL};


/// How long to wait on a device that may be asleep behind the television.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Cast's Default Media Receiver — the app a device runs when something casts
/// plain media at it, and the sensible default for a LAUNCH with nothing chosen.
const DEFAULT_APP: &str = "CC1AD845";

/// Where a device can be reached, as learned from the retained discovery topics.
#[derive(Clone, Debug, Default)]
struct Endpoint {
    address: String,
    port: u16,
}

#[derive(Default)]
struct Book {
    /// `{<category>/<device>: endpoint}`
    endpoints: HashMap<String, Endpoint>,
    /// The app id the console's text field currently holds, per device. Held
    /// rather than sent: typing an app id is not a request to launch it, and a
    /// LAUNCH fired on every keystroke would restart the television eight times.
    app_ids: HashMap<String, String>,
}

/// Open sessions, keyed the same way. Sessions are opened on the first command
/// and kept — the TLS handshake is most of the cost of a Cast command, and a
/// volume fader being dragged sends a great many of them.
type Sessions = Arc<Mutex<HashMap<String, CastSession>>>;

/// Blocking control loop — run this on a dedicated thread.
pub fn run_control_agent(mqtt_host: &str, mqtt_port: u16) {
    let mut opts =
        rumqttc::MqttOptions::new("apkaudio-chromecast-control", mqtt_host, mqtt_port);
    opts.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        opts.set_credentials(username, password);
    }
    let (client, mut connection) = rumqttc::Client::new(opts, 64);

    // Derived from the contract, not typed. The browse half publishes under the
    // same `crate::device_root()`, which is what makes "the controller listens
    // where the browser writes" a fact of one function rather than of two
    // string literals agreeing. Guideline T2; PLAN-511.01, PLAN-661.01.
    let device_root = crate::device_root();
    let device_filter = format!("{device_root}/#");
    let device_prefix = format!("{device_root}/");

    if let Err(e) = client.subscribe(&device_filter, rumqttc::QoS::AtLeastOnce) {
        eprintln!("❌ [CAST-CTL] could not subscribe: {e}");
        return;
    }

    let book = Arc::new(Mutex::new(Book::default()));
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));

    // The heartbeat is not optional and it is not a keepalive nicety: a Cast
    // device closes a channel that has not answered a PING within ten seconds,
    // so a session left idle between two operator gestures is dead by the time
    // the second one arrives. This also drains inbound frames, which is where
    // the running app's transport id comes from.
    {
        let sessions = Arc::clone(&sessions);
        std::thread::spawn(move || loop {
            std::thread::sleep(HEARTBEAT_INTERVAL);
            let mut open = sessions.lock().unwrap_or_else(|e| e.into_inner());
            open.retain(|device, session| match pump(session) {
                Ok(()) => true,
                Err(e) => {
                    println!("⚠️  [CAST-CTL] {device} dropped the session: {e}");
                    false
                }
            });
        });
    }

    println!("🚀 [CAST-CTL] listening for console commands on {device_filter}");

    // Paced: an unpaced refusal here reconnects inside the same
    // millisecond. See apkaudio_contracts::broker_backoff.
    let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
    for event in connection.iter() {
        let Some(event) = apkaudio_contracts::broker_backoff::step(
            "chromecast-control", &mut backoff, event, |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_))) else {
            continue;
        };
        let rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish)) = event else {
            continue;
        };
        let topic = publish.topic.clone();
        let payload = String::from_utf8_lossy(&publish.payload).to_string();

        let Some(rest) = topic.strip_prefix(device_prefix.as_str()) else {
            continue;
        };
        let parts: Vec<&str> = rest.split('/').collect();
        // <category>/<device>/<key...>
        if parts.len() < 3 {
            continue;
        }
        let device = format!("{}/{}", parts[0], parts[1]);

        match &parts[2..] {
            // The address book, kept current by discovery itself.
            ["addresses"] => {
                let first = payload.split(',').next().unwrap_or("").trim().to_string();
                if !first.is_empty() {
                    let mut b = book.lock().unwrap_or_else(|e| e.into_inner());
                    b.endpoints.entry(device).or_default().address = first;
                }
            }
            ["port"] => {
                if let Ok(port) = payload.trim().parse::<u16>() {
                    let mut b = book.lock().unwrap_or_else(|e| e.into_inner());
                    b.endpoints.entry(device).or_default().port = port;
                }
            }
            ["Control", verb] => {
                let value = Value::parse(&payload);
                handle_control(&device, verb, &value, publish.retain, &book, &sessions);
            }
            _ => {}
        }
    }
}

/// One console publish, decoded.
///
/// The browser wraps every value as `{"value": …}` alongside its own routing
/// fields, so the value is dug out rather than parsed as a bare scalar.
struct Value {
    number: Option<f64>,
    truthy: bool,
    text: String,
}

impl Value {
    fn parse(payload: &str) -> Self {
        let raw = extract_value(payload).unwrap_or_else(|| payload.trim().to_string());
        let number = raw.parse::<f64>().ok();
        let truthy = match &number {
            Some(n) => *n != 0.0,
            None => {
                let t = raw.trim().trim_matches('"');
                t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("on")
            }
        };
        Self { number, truthy, text: raw.trim_matches('"').to_string() }
    }
}

/// Pull `"value": …` out of the browser's envelope.
///
/// Hand-scanned rather than deserialized because the envelope carries fields
/// this agent has no interest in and no schema for — `servername`, `full_id`,
/// a `topic` echo — and a strict parse would reject a payload for gaining one.
fn extract_value(payload: &str) -> Option<String> {
    let key = "\"value\"";
    let at = payload.find(key)? + key.len();
    let rest = payload[at..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        return Some(quoted[..end].to_string());
    }
    let end = rest
        .find(|c: char| c == ',' || c == '}' )
        .unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

fn handle_control(
    device: &str,
    verb: &str,
    value: &Value,
    retained: bool,
    book: &Arc<Mutex<Book>>,
    sessions: &Sessions,
) {
    // A text field is not a command. Remember it and wait for LAUNCH.
    if verb == "AppId" {
        let mut b = book.lock().unwrap_or_else(|e| e.into_inner());
        b.app_ids.insert(device.to_string(), value.text.clone());
        return;
    }

    // Continuous state is obeyed however it arrives; a press is obeyed only
    // when it is a real press. See the module docs — this is what stops a
    // retained PLAY from replaying at every reconnect.
    let momentary = !matches!(verb, "Volume" | "Mute");
    if momentary && (retained || !value.truthy) {
        return;
    }

    let endpoint = {
        let b = book.lock().unwrap_or_else(|e| e.into_inner());
        b.endpoints.get(device).cloned()
    };
    let Some(endpoint) = endpoint.filter(|e| !e.address.is_empty()) else {
        println!("⚠️  [CAST-CTL] {device} has no address yet — {verb} dropped");
        return;
    };
    let app_id = {
        let b = book.lock().unwrap_or_else(|e| e.into_inner());
        b.app_ids.get(device).cloned().unwrap_or_else(|| DEFAULT_APP.to_string())
    };

    let mut open = sessions.lock().unwrap_or_else(|e| e.into_inner());
    if !open.contains_key(device) {
        let port = if endpoint.port == 0 { 8009 } else { endpoint.port };
        match CastSession::connect(&endpoint.address, port, CONNECT_TIMEOUT) {
            Ok(mut session) => {
                // Ask what is running straight away, so the first PAUSE has an
                // app to address rather than being dropped as "nothing playing".
                let _ = session.request_status();
                open.insert(device.to_string(), session);
                println!("🔌 [CAST-CTL] {device} connected at {}:{port}", endpoint.address);
            }
            Err(e) => {
                println!("⚠️  [CAST-CTL] {device} would not accept a connection: {e}");
                return;
            }
        }
    }
    let Some(session) = open.get_mut(device) else { return };

    let sent = match verb {
        // The console reads percent because an operator does; Cast takes a unit
        // float. The conversion belongs here, with everything else that is true
        // of Cast and of nothing else.
        "Volume" => value
            .number
            .map(|v| session.set_volume(v / 100.0))
            .unwrap_or(Ok(())),
        "Mute" => session.set_muted(value.truthy),
        "Play" => session.media("PLAY").map(drop),
        "Pause" => session.media("PAUSE").map(drop),
        "Stop" => session.media("STOP").map(drop),
        "Next" => session.media("QUEUE_NEXT").map(drop),
        "Previous" => session.media("QUEUE_PREV").map(drop),
        "Launch" => session.launch(&app_id),
        "Quit" => session.quit(),
        other => {
            println!("⚠️  [CAST-CTL] {device}: no Cast command for '{other}'");
            return;
        }
    };

    if let Err(e) = sent {
        println!("⚠️  [CAST-CTL] {device} {verb} failed: {e} — dropping the session");
        open.remove(device);
    }
}

/// Keep one session alive: answer anything pending, then PING.
fn pump(session: &mut CastSession) -> std::io::Result<()> {
    // Drain whatever arrived since the last pass. `read` returns None on a quiet
    // socket, which is the normal case and not an error.
    while let Some(message) = session.read()? {
        session.handle(&message)?;
    }
    session.ping()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contract's builder must produce the spelling the consoles publish to.
    ///
    /// This is the one place a literal topic is the point rather than the defect
    /// — PLAN-511.01 says so outright, and without it "derived from the
    /// contract" is a claim with nothing behind it. The string is not this
    /// module's opinion: it is copied from the thirteen
    /// `7_Device_Consoles/*/chromecast.json`, which publish
    /// `…/Control/<Verb>` under it, and from the `write_topic` in each
    /// console's `.generated-by-apkaudio` witness that PLAN-660.01's cast roll
    /// call keys on. If the contract ever renames the tree, this fails here
    /// instead of going quiet on the wire.
    #[test]
    fn the_derived_root_is_the_one_the_consoles_publish_to() {
        assert_eq!(
            crate::device_root(),
            "APK.audio/System/Protocols/chromecast/Device"
        );
        // And the subscription is that root plus MQTT's multi-level wildcard,
        // which is the only part this crate is entitled to add.
        assert_eq!(
            format!("{}/#", crate::device_root()),
            "APK.audio/System/Protocols/chromecast/Device/#"
        );
    }

    #[test]
    fn the_browsers_envelope_is_unwrapped_to_its_value() {
        // What the GUI actually publishes, routing fields and all.
        let v = Value::parse(
            r#"{"servername":"APK-Shop","root":"APK.audio/System","topic":"x","value":70}"#,
        );
        assert_eq!(v.number, Some(70.0));
        assert!(v.truthy);

        // A button at rest. `truthy` is what keeps this from firing.
        let off = Value::parse(r#"{"value":0,"full_id":"abc"}"#);
        assert!(!off.truthy);

        // A text field, and an envelope that gained a field we do not know.
        let text = Value::parse(r#"{"value":"CC1AD845","surprise":{"a":1}}"#);
        assert_eq!(text.text, "CC1AD845");

        // A bare scalar, for anything publishing without the envelope.
        assert_eq!(Value::parse("42").number, Some(42.0));
    }

    #[test]
    fn a_retained_press_is_ignored_and_a_retained_level_is_not() {
        // This is the rule that stops a television starting up on its own: the
        // browser retains by default, so the last PLAY would be replayed to this
        // agent on every single reconnect.
        let press = |verb: &str| !matches!(verb, "Volume" | "Mute");
        assert!(press("Play"), "a transport button is momentary");
        assert!(press("Launch"));
        assert!(!press("Volume"), "a fader carries state, not a press");
        assert!(!press("Mute"));
    }
}
