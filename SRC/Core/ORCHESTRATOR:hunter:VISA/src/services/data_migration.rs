// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Data Migration file-payload daemon: IAS, Soundbase, WWB and CSV reports
//! arriving on `APK.audio/System/DataMigration/+/FilePath`, parsed by the
//! importers `oaRustCore::data_migration` re-exports.
//!
//! LIFTED OUT OF `services::visa` UNCHANGED (PLAN-3316.01 step 6.6). It was
//! started from inside `spawn_visa_write_daemon` for no reason but proximity —
//! it shares no state, topic or client with VISA — so VISA could not leave the
//! orchestrator without taking the importers with it, or leaving them behind
//! unstarted. Its own client id and its own thread, as before.

/// Start the daemon on its own OS thread (rumqttc's sync iterator blocks).
/// Returns immediately.
pub(crate) fn spawn(dm_mqtt_host: String, dm_mqtt_port: u16) {
    std::thread::spawn(move || {
        println!("🚀 [DATA MIGRATION] Starting MQTT File Payload Parser Daemon...");
        let mut opts = rumqttc::MqttOptions::new("apkaudio-datamigration-daemon", &dm_mqtt_host, dm_mqtt_port);
        opts.set_keep_alive(std::time::Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            opts.set_credentials(username, password);
        }
        opts.set_max_packet_size(50 * 1024 * 1024, 50 * 1024 * 1024);
        let (client, mut connection) = rumqttc::Client::new(opts, 10);
        let _ = client.subscribe("APK.audio/System/DataMigration/+/FilePath", rumqttc::QoS::AtLeastOnce);

        // Paced: an unpaced refusal here reconnects inside the same
        // millisecond. See apkaudio_contracts::broker_backoff.
        let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
        for notification in connection.iter() {
            let Some(notification) = apkaudio_contracts::broker_backoff::step(
                "datamigration-listen", &mut backoff, notification, |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_))) else {
                continue;
            };
            if let rumqttc::Event::Incoming(rumqttc::Packet::Publish(pub_msg)) = notification {
                let topic = pub_msg.topic.clone();
                let payload_str = String::from_utf8_lossy(&pub_msg.payload).to_string();

                if payload_str.is_empty() || payload_str == "[]" {
                    continue;
                }

                println!("📥 [DATA MIGRATION MQTT] Received payload on topic: '{}'", topic);

                // Parse incoming JSON payload (containing raw_content or raw_blob) or treat as disk path
                let mut filename = "uploaded_file".to_string();
                let mut content_opt: Option<String> = None;
                // The decoded blob as bytes too: a zipped .shw is binary, and the text
                // decoding below would destroy it (the WWB importer unzips from bytes).
                let mut blob_opt: Option<Vec<u8>> = None;

                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload_str) {
                    if let Some(fname) = v.get("filename").and_then(|s| s.as_str()) {
                        filename = fname.to_string();
                    }
                    if let Some(raw) = v.get("raw_content").and_then(|s| s.as_str()) {
                        content_opt = Some(raw.to_string());
                    } else if let Some(blob) = v.get("raw_blob").and_then(|s| s.as_str()) {
                        use base64::Engine;
                        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(blob.as_bytes()) {
                            content_opt = Some(String::from_utf8_lossy(&decoded).to_string());
                            blob_opt = Some(decoded);
                        }
                    }
                }

                if topic.contains("/IAS/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::ias_importer::parse_ias_report_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::ias_importer::parse_ias_report(&payload_str);
                    }
                } else if topic.contains("/Soundbase/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::soundbase_importer::parse_soundbase_report_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::soundbase_importer::parse_soundbase_report(&payload_str);
                    }
                } else if topic.contains("/WWB/") {
                    if let Some(ref bytes) = blob_opt {
                        let _ = oaRustCore::data_migration::wwb_importer::parse_wwb_bytes(bytes, &filename);
                    } else if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::wwb_importer::parse_wwb_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::wwb_importer::parse_wwb_file(&payload_str);
                    }
                } else if topic.contains("/CSV/") {
                    if let Some(ref text) = content_opt {
                        let _ = oaRustCore::data_migration::csv_importer::parse_and_classify_csv_str(text, &filename);
                    } else {
                        let _ = oaRustCore::data_migration::csv_importer::parse_and_classify_csv(&payload_str);
                    }
                }
            }
        }
    });
}
