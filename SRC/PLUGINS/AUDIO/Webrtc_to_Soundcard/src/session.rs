// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The peer connection: one Opus track in, answered rather than offered.
//!
//! THIS SIDE ALWAYS ANSWERS. It has no media of its own and cannot know when a
//! session is wanted, so it waits for an offer on the room and replies to it.
//! Two receivers on one room is a misconfiguration that simply never connects,
//! which is the failure you want over two cards fighting for one stream.
//!
//! `on_track` fires once per inbound track and its future must return promptly
//! -- the read loop is spawned rather than awaited inline, or the peer
//! connection's own dispatch stalls behind it.
use crate::{decode, playback::Sink};
use anyhow::Result;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use webrtc::api::APIBuilder;
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::MediaEngine;
use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;
use webrtc::track::track_remote::TrackRemote;

use crate::signal::{Role, Signal, SignalSender, Signalling};

pub const ROLE: Role = Role::Answerer;

/// Frames between throughput lines -- 250 x 20 ms is five seconds.
const REPORT_EVERY: u64 = 250;

/// Build a peer connection that expects one inbound audio track.
pub async fn build(stun: &str, packets: UnboundedSender<bytes::Bytes>) -> Result<Arc<RTCPeerConnection>> {
    let mut media = MediaEngine::default();
    media.register_default_codecs()?;
    let mut registry = Registry::new();
    registry = register_default_interceptors(registry, &mut media)?;
    let api = APIBuilder::new().with_media_engine(media).with_interceptor_registry(registry).build();

    let config = RTCConfiguration {
        ice_servers: vec![RTCIceServer { urls: vec![stun.to_owned()], ..Default::default() }],
        ..Default::default()
    };
    let pc = Arc::new(api.new_peer_connection(config).await?);

    // Declared up front so the answer's SDP offers a receiving audio m-line
    // even before a track is seen.
    pc.add_transceiver_from_kind(
        webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Audio,
        Some(webrtc::peer_connection::sdp::sdp_type::RTCSdpType::Answer)
            .map(|_| webrtc::rtp_transceiver::RTCRtpTransceiverInit {
                direction: RTCRtpTransceiverDirection::Recvonly,
                send_encodings: vec![],
            }),
    )
    .await?;

    pc.on_track(Box::new(move |track: Arc<TrackRemote>, _receiver, _transceiver| {
        let packets = packets.clone();
        Box::pin(async move {
            tracing::info!(codec = %track.codec().capability.mime_type, "inbound track");
            tokio::spawn(read_track(track, packets));
        })
    }));

    Ok(pc)
}

/// Forward each RTP payload to the decoder thread until the track ends.
async fn read_track(track: Arc<TrackRemote>, packets: UnboundedSender<bytes::Bytes>) {
    loop {
        match track.read_rtp().await {
            Ok((rtp, _)) => {
                if rtp.payload.is_empty() {
                    continue;
                }
                if packets.send(rtp.payload).is_err() {
                    return;
                }
            }
            Err(e) => {
                tracing::info!(error = %e, "inbound track ended");
                return;
            }
        }
    }
}

/// Wait for an offer, answer it, and service candidates until the call drops.
pub async fn run(pc: Arc<RTCPeerConnection>, mut sig: Signalling) -> Result<()> {
    publish_candidates(&pc, sig.sender.clone());
    tracing::info!("waiting for an offer");

    while let Some(msg) = sig.inbox.recv().await {
        match msg {
            Signal::Offer { sdp } => {
                let offer = RTCSessionDescription::offer(sdp)?;
                pc.set_remote_description(offer).await?;
                let answer = pc.create_answer(None).await?;
                pc.set_local_description(answer.clone()).await?;
                sig.send(&Signal::Answer { sdp: answer.sdp }).await?;
                tracing::info!("answer published, call is up");
            }
            Signal::Ice { candidate } => {
                let init = RTCIceCandidateInit { candidate, ..Default::default() };
                if let Err(e) = pc.add_ice_candidate(init).await {
                    tracing::warn!(error = %e, "peer candidate rejected");
                }
            }
            Signal::Answer { .. } => tracing::warn!("ignoring an answer: this agent is the answerer"),
        }
    }
    Ok(())
}

/// Publish our own candidates as they are discovered. A candidate that cannot
/// be serialised costs a route, not the call, so it is dropped and logged.
fn publish_candidates(pc: &Arc<RTCPeerConnection>, sender: SignalSender) {
    pc.on_ice_candidate(Box::new(move |candidate| {
        let sender = sender.clone();
        Box::pin(async move {
            let Some(candidate) = candidate else { return };
            let init = match candidate.to_json() {
                Ok(init) => init,
                Err(e) => {
                    tracing::warn!(error = %e, "local candidate could not be serialised");
                    return;
                }
            };
            if let Err(e) = sender.send(&Signal::Ice { candidate: init.candidate }).await {
                tracing::warn!(error = %e, "local candidate could not be published");
            }
        })
    }));
}

/// Decode packets onto the card until the sender hangs up.
///
/// Runs on its own OS thread for the reason the capture bridge encodes on one:
/// Opus is CPU-bound and must not sit on a tokio worker.
pub fn decode_loop(mut packets: tokio::sync::mpsc::UnboundedReceiver<bytes::Bytes>, mut out: Sink) {
    let mut stream = match decode::OpusStream::new() {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, "decoder unavailable");
            return;
        }
    };
    let mut frames = 0u64;
    let mut samples = 0u64;
    while let Some(packet) = packets.blocking_recv() {
        match stream.decode(&packet) {
            Ok(pcm) => {
                let written = out.push(&pcm);
                if written == 0 {
                    tracing::debug!("playback ring full, frame dropped");
                }
                frames += 1;
                samples += written as u64;
                // One line every five seconds of audio, matching the sender.
                if frames.is_multiple_of(REPORT_EVERY) {
                    tracing::info!(frames, samples, "decoded to the card");
                }
            }
            Err(e) => tracing::warn!(error = %e, "Opus decode failed"),
        }
    }
}
