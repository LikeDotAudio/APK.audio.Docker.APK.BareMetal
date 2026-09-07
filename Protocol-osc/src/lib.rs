// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! OSC over UDP: decode a packet, flatten a bundle, hand each message on as an
//! `OscEvent` whose `address` is the OSC address string exactly as it arrived.
//!
//! **That address is a wire contract, not a label.** The orchestrator's OSC
//! bridge (`backend/Core/orchestrator/src/services/bridges.rs`) writes it
//! straight into an MQTT topic as `APK.audio/Protocol/GuiOsc/{address}`, so
//! anything this crate puts in `address` a subscriber has to match on. The
//! tests at the foot of this file pin that string, including the parts of it
//! that are wrong today.
//!
//! ONE lint is allowed crate-wide and it is not this crate's code:
//! `unsafe_op_in_unsafe_fn` fires inside pyo3's `#[pymethods]` expansion in
//! `socket`, which is why it is named here rather than blanketed -- the same
//! one line `Protocol-aes70` and `Protocol-mqtt` carry, for the same reason.
#![allow(unsafe_op_in_unsafe_fn)]
use rosc::{OscPacket, OscType};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use serde_json::{json, Value};
use std::sync::Arc;

/// A simple structure to represent our unified internal state format
#[derive(Debug, Clone)]
pub struct OscEvent {
    pub address: String,
    pub value: Value,
}

pub struct OscAgent {
    pub host: String,
    pub port: u16,
}

impl OscAgent {
    pub fn new(host: String, port: u16) -> Self {
        Self { host, port }
    }

    /// Starts the OSC UDP Listener as a Tokio task
    /// It sends incoming unified JSON events to the provided MPSC Sender.
    pub async fn start(&self, tx: mpsc::Sender<OscEvent>) -> std::io::Result<()> {
        let addr = format!("{}:{}", self.host, self.port);
        let socket = UdpSocket::bind(&addr).await?;
        let socket = Arc::new(socket);

        println!("📡 [OSC AGENT] Listening on {}", addr);

        let socket_clone = socket.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65535];
            loop {
                match socket_clone.recv_from(&mut buf).await {
                    Ok((size, _peer)) => {
                        if let Ok((_, packet)) = rosc::decoder::decode_udp(&buf[..size]) {
                            handle_packet(packet, &tx).await;
                        }
                    }
                    Err(e) => {
                        eprintln!("📡⚙️❌ [OSC AGENT] Socket receive error: {:?}", e);
                    }
                }
            }
        });

        Ok(())
    }
}

use std::pin::Pin;
use std::future::Future;

// Inline comment: Logic for handle_packet
fn handle_packet<'a>(
    packet: OscPacket,
    tx: &'a mpsc::Sender<OscEvent>,
) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        match packet {
            OscPacket::Message(message) => {
                if let Some(json_val) = convert_osc_args(message.args) {
                    let event = OscEvent {
                        address: message.addr,
                        value: json_val,
                    };
                    let _ = tx.send(event).await;
                }
            }
            OscPacket::Bundle(bundle) => {
                for sub_packet in bundle.content {
                    handle_packet(sub_packet, tx).await;
                }
            }
        }
    })
}

// Inline comment: Logic for convert_osc_args
fn convert_osc_args(args: Vec<OscType>) -> Option<Value> {
    if args.is_empty() {
        return None;
    }
    
    // If it's a single value, unwrap it from the array
    if args.len() == 1 {
        return Some(osc_type_to_json(&args[0]));
    }

    // Otherwise return a JSON array
    let json_array: Vec<Value> = args.iter().map(osc_type_to_json).collect();
    Some(json!(json_array))
}

// Inline comment: Logic for osc_type_to_json
fn osc_type_to_json(arg: &OscType) -> Value {
    match arg {
        OscType::Int(i) => json!(i),
        OscType::Float(f) => json!(f),
        OscType::String(s) => json!(s),
        OscType::Blob(_) => json!("[BLOB]"),
        OscType::Time(t) => json!({ "seconds": t.seconds, "fraction": t.fractional }),
        OscType::Long(l) => json!(l),
        OscType::Double(d) => json!(d),
        OscType::Char(c) => json!(c.to_string()),
        OscType::Color(c) => json!({ "r": c.red, "g": c.green, "b": c.blue, "a": c.alpha }),
        OscType::Midi(m) => json!({ "port": m.port, "status": m.status, "data1": m.data1, "data2": m.data2 }),
        OscType::Bool(b) => json!(b),
        OscType::Array(arr) => {
            let json_arr: Vec<Value> = arr.content.iter().map(osc_type_to_json).collect();
            json!(json_arr)
        }
        OscType::Nil => Value::Null,
        OscType::Inf => json!("INFINITY"),
    }
}

#[cfg(feature = "python")]
pub mod socket;

#[cfg(test)]
mod tests {
    //! The first tests this crate has ever had. They PIN what the pump does
    //! rather than certify that it is right, and three of them pin a defect:
    //! a bare OSC message reaches the bus as nothing, a blob reaches it as the
    //! word `[BLOB]`, and the address is concatenated into a topic that
    //! therefore carries an empty level. Each is named so that fixing it
    //! arrives here as a red test instead of as silence.

    use super::*;
    use rosc::{OscArray, OscBundle, OscColor, OscMessage, OscMidiMessage, OscTime};

    fn message(addr: &str, args: Vec<OscType>) -> OscPacket {
        OscPacket::Message(OscMessage { addr: addr.to_string(), args })
    }

    fn bundle(content: Vec<OscPacket>) -> OscPacket {
        OscPacket::Bundle(OscBundle {
            timetag: OscTime { seconds: 0, fractional: 1 },
            content,
        })
    }

    /// Drain everything the pump produced for one packet.
    async fn events_for(packet: OscPacket) -> Vec<OscEvent> {
        let (tx, mut rx) = mpsc::channel(16);
        handle_packet(packet, &tx).await;
        drop(tx);
        let mut out = Vec::new();
        while let Some(event) = rx.recv().await {
            out.push(event);
        }
        out
    }

    #[test]
    fn one_argument_is_unwrapped_and_several_are_handed_on_together() {
        assert_eq!(convert_osc_args(vec![OscType::Int(7)]), Some(json!(7)));
        assert_eq!(
            convert_osc_args(vec![OscType::Int(1), OscType::String("on".into())]),
            Some(json!([1, "on"]))
        );
    }

    #[tokio::test]
    async fn a_message_with_no_arguments_reaches_the_bus_as_nothing() {
        // `/play` with no argument is an ordinary OSC bang and every console
        // sends them. `convert_osc_args` returns None for an empty argument
        // list and the pump then sends no event at all, so the press is not
        // published late -- it is not published.
        assert_eq!(convert_osc_args(vec![]), None);
        assert!(events_for(message("/play", vec![])).await.is_empty());
    }

    #[tokio::test]
    async fn the_address_is_passed_through_verbatim_so_the_bus_topic_carries_an_empty_level() {
        let events = events_for(message("/mixer/1/fader", vec![OscType::Float(0.5)])).await;
        assert_eq!(events.len(), 1);
        // The address keeps its leading slash, which is what OSC puts on the wire.
        assert_eq!(events[0].address, "/mixer/1/fader");

        // And this is what the orchestrator's OSC bridge builds out of it, in
        // `backend/Core/orchestrator/src/services/bridges.rs`. The doubled
        // slash is an empty MQTT topic level: legal, matched by `+`, and not
        // what anyone writing a subscription would guess.
        let topic = format!("APK.audio/Protocol/GuiOsc/{}", events[0].address);
        assert_eq!(topic, "APK.audio/Protocol/GuiOsc//mixer/1/fader");
    }

    #[tokio::test]
    async fn a_bundle_is_flattened_in_order_and_so_is_a_bundle_inside_it() {
        let packet = bundle(vec![
            message("/a", vec![OscType::Int(1)]),
            bundle(vec![
                message("/b", vec![OscType::Int(2)]),
                message("/c", vec![OscType::Int(3)]),
            ]),
            message("/d", vec![OscType::Int(4)]),
        ]);

        let events = events_for(packet).await;
        let seen: Vec<(&str, &Value)> =
            events.iter().map(|e| (e.address.as_str(), &e.value)).collect();
        assert_eq!(
            seen,
            vec![("/a", &json!(1)), ("/b", &json!(2)), ("/c", &json!(3)), ("/d", &json!(4))]
        );
    }

    #[tokio::test]
    async fn a_blob_reaches_the_bus_as_a_placeholder_and_its_bytes_do_not() {
        let events = events_for(message("/sysex", vec![OscType::Blob(vec![0xF0, 0x7E, 0xF7])])).await;
        assert_eq!(events[0].value, json!("[BLOB]"));
    }

    #[test]
    fn every_osc_type_this_crate_knows_has_a_json_shape() {
        // rosc's `OscType` has fifteen variants and `osc_type_to_json` matches
        // all fifteen exhaustively; this is the list, so a rosc upgrade that
        // adds one -- or renames a field inside one -- fails here rather than
        // changing a payload that is already on the bus.
        let cases: Vec<(OscType, Value)> = vec![
            (OscType::Int(-3), json!(-3)),
            (OscType::Float(1.5), json!(1.5)),
            (OscType::String("hi".into()), json!("hi")),
            (OscType::Blob(vec![1, 2]), json!("[BLOB]")),
            (
                OscType::Time(OscTime { seconds: 9, fractional: 4 }),
                json!({ "seconds": 9, "fraction": 4 }),
            ),
            (OscType::Long(-9_000_000_000), json!(-9_000_000_000i64)),
            (OscType::Double(0.25), json!(0.25)),
            (OscType::Char('x'), json!("x")),
            (
                OscType::Color(OscColor { red: 1, green: 2, blue: 3, alpha: 4 }),
                json!({ "r": 1, "g": 2, "b": 3, "a": 4 }),
            ),
            (
                OscType::Midi(OscMidiMessage { port: 1, status: 144, data1: 60, data2: 100 }),
                json!({ "port": 1, "status": 144, "data1": 60, "data2": 100 }),
            ),
            (OscType::Bool(true), json!(true)),
            (
                OscType::Array(OscArray { content: vec![OscType::Int(1), OscType::Bool(false)] }),
                json!([1, false]),
            ),
            (OscType::Nil, Value::Null),
            (OscType::Inf, json!("INFINITY")),
        ];

        for (arg, want) in &cases {
            assert_eq!(&osc_type_to_json(arg), want, "{arg:?} lost its shape");
        }
        // Fourteen listed; `Bool` covers both of its states and there is no
        // fifteenth that carries a shape of its own.
        assert_eq!(cases.len(), 14);
    }
}

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
