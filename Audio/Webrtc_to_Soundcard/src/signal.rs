//! SDP and ICE exchange over MQTT, because that is the bus this bench already has.
//!
//! WebRTC needs a signalling channel it does not itself provide, and adding an
//! HTTP server here would be a second control plane to secure and discover.
//! The two roles are fixed by direction: the sender OFFERS, the receiver
//! ANSWERS. Each publishes under its own role and subscribes to the other's,
//! so the same room name pairs exactly two agents and a stray third is inert.
//!
//! Nothing here is retained. A retained offer is a stale offer -- a peer that
//! reconnects would answer a session that ended, and the ICE candidates in it
//! point at ports nobody is listening on any more.
use anyhow::Result;
use rumqttc::{AsyncClient, EventLoop, MqttOptions, QoS};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::mpsc;

pub const ROOM_ROOT: &str = "APK.audio/Audio/WebRTC";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Signal {
    Offer { sdp: String },
    Answer { sdp: String },
    Ice { candidate: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Offerer,
    Answerer,
}

impl Role {
    fn leaf(self) -> &'static str {
        match self {
            Role::Offerer => "offerer",
            Role::Answerer => "answerer",
        }
    }
    fn peer(self) -> Role {
        match self {
            Role::Offerer => Role::Answerer,
            Role::Answerer => Role::Offerer,
        }
    }
}

pub struct Signalling {
    pub sender: SignalSender,
    pub inbox: mpsc::UnboundedReceiver<Signal>,
}

/// A cloneable publish handle.
///
/// Split out from the receiving half because ICE candidates are produced in a
/// callback the peer connection owns and calls from its own task, so the thing
/// that publishes them cannot be borrowed from the struct driving the session.
#[derive(Clone)]
pub struct SignalSender {
    client: AsyncClient,
    topic: String,
}

impl SignalSender {
    pub async fn send(&self, msg: &Signal) -> Result<()> {
        let payload = serde_json::to_vec(msg)?;
        self.client.publish(&self.topic, QoS::AtLeastOnce, false, payload).await?;
        Ok(())
    }
}

/// Connect to `broker`, subscribe to the peer's half of `room`, and start pumping.
pub async fn connect(broker: &str, port: u16, room: &str, role: Role) -> Result<Signalling> {
    let client_id = format!("apk-webrtc-{}-{}", role.leaf(), std::process::id());
    let mut options = MqttOptions::new(client_id, broker, port);
    options.set_keep_alive(Duration::from_secs(20));

    let (client, eventloop) = AsyncClient::new(options, 32);
    let listen_topic = format!("{ROOM_ROOT}/{room}/{}", role.peer().leaf());
    let send_topic = format!("{ROOM_ROOT}/{room}/{}", role.leaf());
    client.subscribe(&listen_topic, QoS::AtLeastOnce).await?;

    let (tx, inbox) = mpsc::unbounded_channel();
    tokio::spawn(pump(eventloop, tx));
    tracing::info!(%listen_topic, %send_topic, "signalling connected");
    Ok(Signalling { sender: SignalSender { client, topic: send_topic }, inbox })
}

impl Signalling {
    pub async fn send(&self, msg: &Signal) -> Result<()> {
        self.sender.send(msg).await
    }
}

/// Turn broker events into `Signal`s, dropping anything that is not one.
///
/// A malformed payload is logged and skipped rather than fatal: this topic is
/// public on the bench bus and one bad publish must not end a live call.
async fn pump(mut eventloop: EventLoop, tx: mpsc::UnboundedSender<Signal>) {
    loop {
        match eventloop.poll().await {
            Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(p))) => {
                match serde_json::from_slice::<Signal>(&p.payload) {
                    Ok(sig) => {
                        if tx.send(sig).is_err() {
                            return;
                        }
                    }
                    Err(e) => tracing::warn!(error = %e, "signalling payload ignored"),
                }
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %e, "signalling loop reconnecting");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}
