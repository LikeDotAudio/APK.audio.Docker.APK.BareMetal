// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The orchestrator's one rumqttc option builder (2026-10-30 audit).
//!
//! Owns: what every client this process opens has in common — its own client
//! id, a 30 s keep-alive, and the broker credentials from
//! `apkaudio_contracts::broker_auth` (APK_MQTT_USERNAME / APK_MQTT_PASSWORD).
//! Four modules (`mqtt.rs`, `beat.rs`, `services/spog_bridge.rs`,
//! `discovered/mirror/connect.rs`) each spelled those three steps; a fifth that
//! forgot the credentials would connect anonymously and be refused by an
//! authenticated broker, which is exactly the class of drift one builder ends.
//!
//! Must not: build the `Client` or drive its eventloop. Queue capacity, a Last
//! Will, packet-size limits and the drain policy differ per caller on purpose
//! (a one-shot config publish, a beating heartbeat, a standing mirror), and
//! every eventloop is paced by `apkaudio_contracts::broker_backoff`.

use std::time::Duration;

use rumqttc::MqttOptions;

/// Keep-alive every client here uses.
pub const KEEP_ALIVE: Duration = Duration::from_secs(30);

/// Options for one client: id, broker, keep-alive and credentials.
///
/// Each caller passes an id of its own — a broker that sees one id twice kicks
/// the first session off, and the two take turns reconnecting for ever.
pub fn options(client_id: impl Into<String>, host: &str, port: u16) -> MqttOptions {
    let mut options = MqttOptions::new(client_id, host, port);
    options.set_keep_alive(KEEP_ALIVE);
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_client_gets_the_shared_keep_alive_and_its_own_id() {
        let options = options("apkaudio-test", "127.0.0.1", 1883);
        assert_eq!(options.keep_alive(), KEEP_ALIVE);
        assert_eq!(options.client_id(), "apkaudio-test");
        assert_eq!(options.broker_address(), ("127.0.0.1".to_string(), 1883));
    }
}
