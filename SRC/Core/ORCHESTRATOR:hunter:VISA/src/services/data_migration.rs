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

                // A FILE IS AN EVENT. A retained FilePath is an old upload the
                // broker would replay into this daemon on every reconnect; the
                // panel publishes uploads unretained, so a retained one is stale.
                if pub_msg.retain {
                    continue;
                }

                println!("📥 [DATA MIGRATION MQTT] Received payload on topic: '{}'", topic);

                // Only the file's CONTENT is accepted: {filename, raw_content} or
                // {filename, raw_blob (base64)}. A bare string used to be read as
                // a path on the node's own disk; a browser has no host path to
                // give, and a bus message must not choose which node file opens
                // (LOOSE-web-frontend-assets-the-ias-soundbase).
                let Some(UploadedFile { filename, text, bytes }) = uploaded_file(&payload_str) else {
                    eprintln!("🛑 [DATA MIGRATION] '{topic}': no raw_content or raw_blob, ignored (a host path is not accepted)");
                    continue;
                };

                use oaRustCore::data_migration::{csv_importer, ias_importer, soundbase_importer, wwb_importer};
                fn json<T: serde::Serialize>(r: Result<T, String>) -> Result<serde_json::Value, String> {
                    r.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
                }
                let outcome: Option<(String, Result<serde_json::Value, String>)> = if topic.contains("/IAS/") {
                    let r = ias_importer::parse_ias_report_str(&text, &filename);
                    Some((ias_importer::ias_mqtt_topic(), json(r)))
                } else if topic.contains("/Soundbase/") {
                    let r = soundbase_importer::parse_soundbase_report_str(&text, &filename);
                    Some((soundbase_importer::soundbase_mqtt_topic(), json(r)))
                } else if topic.contains("/WWB/") {
                    let r = match bytes {
                        Some(ref b) => wwb_importer::parse_wwb_bytes(b, &filename),
                        None => wwb_importer::parse_wwb_str(&text, &filename),
                    };
                    Some((wwb_importer::wwb_mqtt_topic(), json(r)))
                } else if topic.contains("/CSV/") {
                    // classify_*: the CSV importer's side-effect-free half, so it
                    // too is published here and not to the loopback broker.
                    let r = csv_importer::classify_csv_str(&text, &filename);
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

/// One uploaded file, as the panel's FileBrowserButton sends it.
struct UploadedFile {
    filename: String,
    /// The file as text (the decoded blob, lossily, when it came as `raw_blob`).
    text: String,
    /// The decoded bytes, when it came as `raw_blob`: a zipped .shw is binary
    /// and the text decoding would destroy it (the WWB importer unzips bytes).
    bytes: Option<Vec<u8>>,
}

/// `{filename?, raw_content}` or `{filename?, raw_blob}` -> the file. None for
/// anything else, a bare host path included: this daemon never opens a file
/// the message names.
fn uploaded_file(payload: &str) -> Option<UploadedFile> {
    let v = serde_json::from_str::<serde_json::Value>(payload).ok()?;
    let filename = v.get("filename").and_then(|s| s.as_str()).unwrap_or("uploaded_file").to_string();
    if let Some(raw) = v.get("raw_content").and_then(|s| s.as_str()) {
        return Some(UploadedFile { filename, text: raw.to_string(), bytes: None });
    }
    let blob = v.get("raw_blob").and_then(|s| s.as_str())?;
    use base64::Engine;
    let decoded = base64::engine::general_purpose::STANDARD.decode(blob.as_bytes()).ok()?;
    Some(UploadedFile { filename, text: String::from_utf8_lossy(&decoded).to_string(), bytes: Some(decoded) })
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
    use super::{clear_target, uploaded_file};

    #[test]
    fn only_file_content_is_accepted_never_a_host_path() {
        assert!(uploaded_file("/etc/passwd").is_none());
        assert!(uploaded_file("\"/home/x/report.csv\"").is_none());
        assert!(uploaded_file(r#"{"filename":"a.csv"}"#).is_none());
        let f = uploaded_file(r#"{"filename":"a.csv","raw_content":"x,y"}"#).unwrap();
        assert_eq!((f.filename.as_str(), f.text.as_str(), f.bytes.is_none()), ("a.csv", "x,y", true));
        let f = uploaded_file(r#"{"raw_blob":"UEsDBA=="}"#).unwrap();
        assert_eq!((f.filename.as_str(), f.bytes.as_deref()), ("uploaded_file", Some(&b"PK\x03\x04"[..])));
    }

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
