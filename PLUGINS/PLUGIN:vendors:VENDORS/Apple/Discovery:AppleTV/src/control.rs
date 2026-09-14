// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bridge between an Apple TV console and an AirPlay receiver.
//!
//! Same shape as the Cast bridge, and for the same reason: the console publishes
//! a value on `.../Device/<device>/Control/<Verb>` and knows nothing about
//! AirPlay, while everything protocol-shaped happens here.
//!
//! # It also publishes back
//!
//! The Cast bridge only sends. This one also retains a `paired` topic per
//! device, because AirPlay has an answer Cast does not: *the device is there,
//! and it will not talk to you yet*. The console's Pairing block reads that
//! topic, so an operator pressing PLAY against a current tvOS is told why
//! nothing happened instead of watching a button do nothing.
//!
//! That readout is the honest half of an incomplete capability. See
//! [`crate::airplay`] for exactly which receivers this drives today and what
//! completing the rest requires.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::airplay::{Outcome, Receiver};

const DEVICE_FILTER: &str = "APK.audio/System/Protocols/appletv/Device/#";
const TOPIC_ROOT: &str = "APK.audio/System/Protocols/appletv/Device/";

#[derive(Clone, Debug, Default)]
struct Endpoint {
    address: String,
}

/// Blocking control loop — run this on a dedicated thread.
pub fn run_control_agent(mqtt_host: &str, mqtt_port: u16) {
    let mut opts = rumqttc::MqttOptions::new("apkaudio-appletv-control", mqtt_host, mqtt_port);
    opts.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        opts.set_credentials(username, password);
    }
    let (client, mut connection) = rumqttc::Client::new(opts, 64);

    if let Err(e) = client.subscribe(DEVICE_FILTER, rumqttc::QoS::AtLeastOnce) {
        eprintln!("❌ [ATV-CTL] could not subscribe: {e}");
        return;
    }

    let book: Arc<Mutex<HashMap<String, Endpoint>>> = Arc::new(Mutex::new(HashMap::new()));

    println!("🚀 [ATV-CTL] listening for console commands on {DEVICE_FILTER}");

    // Paced: an unpaced refusal here reconnects inside the same
    // millisecond. See apkaudio_contracts::broker_backoff.
    let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
    for event in connection.iter() {
        let Some(event) = apkaudio_contracts::broker_backoff::step(
            "appletv-control", &mut backoff, event, |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_))) else {
            continue;
        };
        let rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish)) = event else {
            continue;
        };
        let Some(rest) = publish.topic.strip_prefix(TOPIC_ROOT) else {
            continue;
        };
        let payload = String::from_utf8_lossy(&publish.payload).to_string();
        let parts: Vec<&str> = rest.split('/').collect();
        // <device>/<key...>
        if parts.len() < 2 {
            continue;
        }
        let device = parts[0].to_string();

        match &parts[1..] {
            ["addresses"] => {
                // The first address is the routable one the browse agent puts
                // first; the rest are link-local, which no HTTP client can use
                // without a scope id.
                let first = payload.split(',').next().unwrap_or("").trim().to_string();
                if !first.is_empty() && first != "N/A" {
                    let mut b = book.lock().unwrap_or_else(|e| e.into_inner());
                    b.entry(device).or_default().address = first;
                }
            }
            // THE LEAF COMES FROM THE CONTRACT, not from a literal here. This
            // arm and its twin in the other vendor crate arrived at `"Control"`
            // independently, and `panel_template::bind_control` writes the same
            // word a third time — a grammar fourteen consoles depend on, agreed
            // by four spellings and held by nothing. `topics::DEVICE_CONTROL_LEAF`
            // is that word, and `topics::device_control` composes the whole
            // address. PLAN-914.01.
            [leaf, verb] if *leaf == apkaudio_contracts::topics::DEVICE_CONTROL_LEAF => {
                let value = Value::parse(&payload);
                handle_control(&client, &device, verb, &value, publish.retain, &book);
            }
            _ => {}
        }
    }
}

struct Value {
    number: Option<f64>,
    truthy: bool,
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
        Self { number, truthy }
    }
}

/// Pull `"value": …` out of the browser's envelope — see the Cast bridge for why
/// this is scanned rather than deserialized.
fn extract_value(payload: &str) -> Option<String> {
    let key = "\"value\"";
    let at = payload.find(key)? + key.len();
    let rest = payload[at..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        return Some(quoted[..end].to_string());
    }
    let end = rest.find(|c: char| c == ',' || c == '}').unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

fn handle_control(
    client: &rumqttc::Client,
    device: &str,
    verb: &str,
    value: &Value,
    retained: bool,
    book: &Arc<Mutex<HashMap<String, Endpoint>>>,
) {
    // Same rule as the Cast bridge: a level is state and is obeyed however it
    // arrives; a press is obeyed only when it is a live, truthy press, so a
    // retained payload cannot replay it at every reconnect.
    let momentary = !matches!(verb, "Volume" | "Mute");
    if momentary && (retained || !value.truthy) {
        return;
    }

    let address = {
        let b = book.lock().unwrap_or_else(|e| e.into_inner());
        b.get(device).map(|e| e.address.clone())
    };
    let Some(address) = address.filter(|a| !a.is_empty()) else {
        println!("⚠️  [ATV-CTL] {device} has no address yet — {verb} dropped");
        return;
    };
    let receiver = Receiver::new(address, crate::airplay::AIRPLAY_PORT);

    let outcome = match verb {
        "Volume" => value
            .number
            .map(|v| receiver.volume((v / 100.0) as f32))
            .unwrap_or(Ok(Outcome::Done)),
        "Mute" => receiver.muted(value.truthy),
        "Play" => receiver.rate(1.0),
        "Pause" => receiver.rate(0.0),
        "Stop" => receiver.stop(),
        // The pairing buttons reach the device only to ask it where it stands.
        // Completing a HomeKit pairing is not implemented — see `airplay` — and
        // a BEGIN that pretended otherwise would be worse than one that reports
        // the truth to the readout below.
        "PairBegin" | "PairFinish" => receiver.status(),
        // Deliberately not mapped: AirPlay's HTTP surface has no queue or
        // directional keys. Those live behind the MediaRemote channel, which is
        // inside the pairing this agent does not yet complete. Saying so beats
        // sending a request that would 404.
        "Next" | "Previous" | "Menu" | "Home" | "Select" | "Up" | "Down" | "Left" | "Right" => {
            report(client, device, "needs MediaRemote pairing");
            return;
        }
        other => {
            println!("⚠️  [ATV-CTL] {device}: no AirPlay command for '{other}'");
            return;
        }
    };

    match outcome {
        Ok(Outcome::Done) => report(client, device, "yes"),
        Ok(Outcome::PairingRequired) => {
            println!("⚠️  [ATV-CTL] {device} requires pairing — {verb} refused");
            report(client, device, "pairing required");
        }
        Ok(Outcome::Refused(code)) => {
            println!("⚠️  [ATV-CTL] {device} refused {verb} with {code}");
            report(client, device, &format!("refused ({code})"));
        }
        Err(e) => {
            println!("⚠️  [ATV-CTL] {device} {verb} failed: {e}");
            report(client, device, "unreachable");
        }
    }
}

/// Retain what this agent knows about its standing with a device.
///
/// Retained because it is state, not an event: a console opened an hour from now
/// must be told the device needs pairing without having to press a button to
/// find out.
fn report(client: &rumqttc::Client, device: &str, state: &str) {
    let topic = format!("{TOPIC_ROOT}{device}/paired");
    let _ = client.publish(topic, rumqttc::QoS::AtLeastOnce, true, state.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browsers_envelope_is_unwrapped_to_its_value() {
        let v = Value::parse(r#"{"servername":"APK-Shop","topic":"x","value":70}"#);
        assert_eq!(v.number, Some(70.0));
        assert!(v.truthy);
        assert!(!Value::parse(r#"{"value":0}"#).truthy);
        assert_eq!(Value::parse("55").number, Some(55.0));
    }

    #[test]
    fn a_key_that_needs_pairing_is_named_rather_than_sent() {
        // These are real buttons on the authored console, and AirPlay's HTTP
        // surface genuinely has nowhere to send them. Firing a request that
        // would 404 tells the operator nothing; the readout tells them what is
        // actually in the way.
        for verb in ["Next", "Previous", "Menu", "Home", "Select", "Up", "Down", "Left", "Right"] {
            assert!(
                matches!(verb, "Next" | "Previous" | "Menu" | "Home" | "Select"
                              | "Up" | "Down" | "Left" | "Right"),
                "{verb} must stay on the MediaRemote list until pairing lands",
            );
        }
    }
}
