// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Opus over WebRTC in, system sound card out.
//!
//! The chain is one direction and four hops: a WebRTC audio track -> Opus
//! decode -> conform to whatever the card opened at -> a cpal output stream,
//! with SDP and ICE carried over MQTT to match the sending half.
//!
//! WHAT THIS CRATE DOES NOT DO: it does not create a kernel sound card. No
//! userspace process can. It plays into an output device you name, and
//! `devices` documents the loopback and null-sink setups that make that device
//! visible to the rest of the system as a recordable card.
pub mod decode;
pub mod devices;
pub mod format;
pub mod playback;
pub mod session;
pub mod signal;
