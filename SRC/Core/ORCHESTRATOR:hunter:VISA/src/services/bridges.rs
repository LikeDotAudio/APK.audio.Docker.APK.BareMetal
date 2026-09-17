// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bridges this process still starts: SPOG, and nothing else.
//!
//! THE OSC, MIDI AND AES70 PUMPS LEFT (PLAN-3316.01, step 6.4). They were the
//! three agents here that carried a body rather than a call, each opening its
//! own MQTT client and republishing a foreign transport onto the bus — and each
//! sharing this process's restart domain and its tokio pool with the web API,
//! which is how PLAN-3317.01 found a fader able to stop `/api/health`. Each is
//! now a binary in the crate that speaks its protocol, run as its own container:
//!
//!   `apk-osc`    PLUGIN:protocol:OSC/src/bin/apk-osc.rs     APK:plugin:OSC
//!   `apk-midi`   PLUGIN:protocol:MIDI/src/bin/apk-midi.rs   APK:plugin:MIDI
//!   `apk-aes70`  PLUGIN:audio:AES70/src/bin/apk-aes70.rs    APK:plugin:AES70
//!
//! `PublishTally` and `republish` — PLAN-1120.01's counted drops and
//! PLAN-3317.01's never-wait publish — went with them, with their tests, to
//! `apk_plugin_runner::republish`. `--osc-bind` went too: the bind is the
//! container's `APK_OSC_BIND` now, and OSC is off port 8000.
//!
//! SPOG STAYS: it is a translator between two topic trees on one broker, holds
//! no hardware, and is the `spog-translator` of audit §10.5 — a move of its own.

/// Start the bridges this process still owns. Returns as soon as they are
/// scheduled; it must not order them (see the gate note in `main.rs`).
///
/// `root` is what the SPOG translator reads its mapping override from.
pub(crate) fn spawn_all(root: &std::path::Path, mqtt_host: String, mqtt_port: u16) {
    // The SPOG -> sampler translator: a console's parameter writes, arbitrated
    // by the same seat rule every SPOG console applies, republished in the
    // sampler's own namespace. One-way, and reachable only where a broker is,
    // so the published sampler behaves exactly as it does today.
    super::spog_bridge::spawn(root, mqtt_host, mqtt_port);
}
