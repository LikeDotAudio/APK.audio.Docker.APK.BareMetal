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
        let _ = client.subscribe("APK.audio/System/DataMigration/+/Clear", rumqttc::QoS::AtLeastOnce);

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

                // CLEAR: the panel's "clear data table". Only a live press: a
                // retained Clear replayed on reconnect must not wipe an import.
                if topic.ends_with("/Clear") {
                    if pub_msg.retain {
                        continue;
                    }
                    if let Some(target) = clear_target(&topic) {
                        match client.try_publish(target.as_str(), rumqttc::QoS::AtLeastOnce, true, Vec::<u8>::new()) {
                            Ok(()) => println!("🧹 [DATA MIGRATION] Cleared retained '{target}'"),
                            Err(e) => eprintln!("🛑 [DATA MIGRATION] could not clear '{target}': {e}"),
                        }
                    }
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

                use oaRustCore::data_migration::{csv_importer, ias_importer, soundbase_importer, wwb_importer};
                fn json<T: serde::Serialize>(r: Result<T, String>) -> Result<serde_json::Value, String> {
                    r.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
                }
                let outcome: Option<(String, Result<serde_json::Value, String>)> = if topic.contains("/IAS/") {
                    let r = match content_opt {
                        Some(ref text) => ias_importer::parse_ias_report_str(text, &filename),
                        None => ias_importer::parse_ias_report(&payload_str),
                    };
                    Some((ias_importer::ias_mqtt_topic(), json(r)))
                } else if topic.contains("/Soundbase/") {
                    let r = match content_opt {
                        Some(ref text) => soundbase_importer::parse_soundbase_report_str(text, &filename),
                        None => soundbase_importer::parse_soundbase_report(&payload_str),
                    };
                    Some((soundbase_importer::soundbase_mqtt_topic(), json(r)))
                } else if topic.contains("/WWB/") {
                    let r = if let Some(ref bytes) = blob_opt {
                        wwb_importer::parse_wwb_bytes(bytes, &filename)
                    } else if let Some(ref text) = content_opt {
                        wwb_importer::parse_wwb_str(text, &filename)
                    } else {
                        wwb_importer::parse_wwb_file(&payload_str)
                    };
                    Some((wwb_importer::wwb_mqtt_topic(), json(r)))
                } else if topic.contains("/CSV/") {
                    // classify_*: the CSV importer's side-effect-free half, so it
                    // too is published here and not to the loopback broker.
                    let r = match content_opt {
                        Some(ref text) => csv_importer::classify_csv_str(text, &filename),
                        None => std::fs::read_to_string(&payload_str)
                            .map_err(|e| format!("Failed to read file {payload_str:?}: {e}"))
                            .and_then(|t| csv_importer::classify_csv_str(&t, &payload_str)),
                    };
                    Some((csv_importer::csv_importer_mqtt_topic(), json(r)))
                } else {
                    None
                };

                match outcome {
                    Some((out_topic, Ok(value))) => {
                        let status = value.get("status").and_then(|s| s.as_str()).unwrap_or("?").to_string();
                        let body = serde_json::to_vec_pretty(&value).unwrap_or_default();
                        match client.try_publish(out_topic.as_str(), rumqttc::QoS::AtLeastOnce, true, body) {
                            Ok(()) => println!("📤 [DATA MIGRATION] Published {status} to '{out_topic}'"),
                            Err(e) => eprintln!("🛑 [DATA MIGRATION] could not publish '{out_topic}': {e}"),
                        }
                    }
                    Some((out_topic, Err(e))) => eprintln!("🛑 [DATA MIGRATION] {filename} not imported to '{out_topic}': {e}"),
                    None => {}
                }
            }
        }
    });
}

/// `APK.audio/System/DataMigration/<Source>/Clear` -> that source's retained
/// `.../<Source>/ImportedData`, built from the contract. None for anything else.
fn clear_target(topic: &str) -> Option<String> {
    let source = topic
        .strip_prefix("APK.audio/System/DataMigration/")?
        .strip_suffix("/Clear")?;
    if source.is_empty() || source.contains('/') {
        return None;
    }
    apkaudio_contracts::topics::data_migration(source, "ImportedData").ok()
}

#[cfg(test)]
mod tests {
    use super::clear_target;

    #[test]
    fn a_clear_names_its_own_sources_imported_data() {
        for s in ["IAS", "Soundbase", "WWB", "CSV"] {
            assert_eq!(
                clear_target(&format!("APK.audio/System/DataMigration/{s}/Clear")).as_deref(),
                Some(format!("APK.audio/System/DataMigration/{s}/ImportedData").as_str())
            );
        }
        assert_eq!(clear_target("APK.audio/System/DataMigration/IAS/FilePath"), None);
        assert_eq!(clear_target("APK.audio/System/DataMigration/a/b/Clear"), None);
    }
}
