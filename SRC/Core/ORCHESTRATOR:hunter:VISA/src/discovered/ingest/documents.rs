// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One JSON document per device — VISA, AVB, SAP and PING — folded into rows,
//! and the `port` label a VISA resource string reads as.

use crate::discovered::{presence_status, Fields, State};

use super::set_default;

/// What a VISA resource is plugged into, for the `port` column.
pub(in crate::discovered) fn visa_port_label(value: &str) -> String {
    if value.starts_with("USB") {
        value.split("::").next().unwrap_or("USB").to_string()
    } else if value.starts_with("GPIB") {
        let parts: Vec<&str> = value.split("::").collect();
        if parts.len() >= 2 {
            format!("GPIB #{}", parts[1])
        } else {
            "GPIB".to_string()
        }
    } else if value.starts_with("TCPIP") {
        let parts: Vec<&str> = value.split("::").collect();
        if parts.len() >= 4 && parts[3] == "SOCKET" {
            format!("TCP :{}", parts[2])
        } else if parts.len() >= 3 && parts[2] == "INSTR" {
            "VXI-11 (:111)".to_string()
        } else if parts.len() >= 4 {
            format!("TCP :{}", parts[2])
        } else {
            "TCPIP".to_string()
        }
    } else {
        value.split("::").next().unwrap_or(value).to_string()
    }
}

/// One VISA instrument's document: the row is REPLACED, never merged, so a
/// field the instrument stopped reporting leaves with it. An empty (or
/// non-object) payload removes the row and its presence link.
pub(in crate::discovered) fn ingest_visa_document(state: &mut State, topic: &str, rest: &[&str], payload: &str) {
    let (dev_type, model, dev_n) = (rest[0], rest[1], rest[2]);
    let block = format!("{model} ({dev_n})");
    let Some(doc) = apkaudio_bench::device_doc::parse(payload.as_bytes()) else {
        if let Some(blocks) = state.collected.get_mut(dev_type) {
            blocks.remove(&block);
            if blocks.is_empty() {
                state.collected.remove(dev_type);
            }
        }
        state.presence_links.remove(topic);
        return;
    };
    let mut fields = Fields::new();
    for key in doc.keys() {
        let text = apkaudio_bench::device_doc::text(&doc, key);
        if key == presence_status::LINK_LEAF {
            state.presence_links.insert(topic.to_string(), text);
        } else if !matches!(doc.get(key), Some(serde_json::Value::Object(_) | serde_json::Value::Array(_))) {
            fields.insert(key.clone(), text);
        }
    }
    if !doc.contains_key(presence_status::LINK_LEAF) {
        state.presence_links.remove(topic);
    }
    // A serial row names its own port (`/dev/ttyUSB0`); only fill the label in
    // when the document did not.
    if !fields.contains_key("port") {
        if let Some(resource) = fields.get("resource").cloned() {
            fields.insert("port".to_string(), visa_port_label(&resource));
        }
    }
    fields.insert("_topic_prefix".to_string(), topic.to_string());
    state.collected.entry(dev_type.to_string()).or_default().insert(block, fields);
}

/// Fold one device document — `APK.audio/System/Protocols/{proto}/Device/{id}`
/// whose payload is a JSON object — into rows.
///
/// The topic IS the row's prefix, since nothing sits below it, and a document
/// is the device's complete account: rows this topic filed before are replaced
/// rather than merged, so a SAP session the device stopped announcing leaves
/// with the next document instead of lingering.
///
/// AVB and PING are one row per device. SAP is one row per SESSION in the device's
/// `sessions` map, each carrying the device-level fields beneath its own —
/// the table has always shown streams, and the device is where they came from.
pub(in crate::discovered) fn ingest_document(state: &mut State, proto: &str, topic: &str, segment: &str, payload: &str) {
    let Ok(serde_json::Value::Object(doc)) = serde_json::from_str::<serde_json::Value>(payload) else {
        return;
    };
    if let Some(link) = doc.get(presence_status::LINK_LEAF).and_then(|v| v.as_str()) {
        state.presence_links.insert(topic.to_string(), link.to_string());
    }

    // Scalars only: nested maps and lists are the console's to show, and the
    // raw SDP is a paragraph, not a cell.
    let scalars = |map: &serde_json::Map<String, serde_json::Value>, fields: &mut Fields| {
        for (key, v) in map {
            if key == "sdp" || key == presence_status::LINK_LEAF {
                continue;
            }
            let text = match v {
                serde_json::Value::String(t) => t.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            set_default(fields, key, text);
        }
    };

    let mut rows: Vec<(String, Fields)> = Vec::new();
    match proto {
        "sap" => {
            let origin = doc.get("origin").and_then(|v| v.as_str()).unwrap_or(segment).to_string();
            for (name, session) in doc.get("sessions").and_then(|v| v.as_object()).into_iter().flatten() {
                let Some(session) = session.as_object() else { continue };
                let mut fields = Fields::new();
                scalars(session, &mut fields);
                scalars(&doc, &mut fields);
                set_default(&mut fields, "stream", name.clone());
                set_default(&mut fields, "source", origin.clone());
                rows.push((format!("{name} @ {segment}"), fields));
            }
        }
        _ => {
            let mut fields = Fields::new();
            scalars(&doc, &mut fields);
            rows.push((segment.to_string(), fields));
        }
    }

    let blocks = state.collected.entry(proto.to_string()).or_default();
    blocks.retain(|_, f| f.get("_topic_prefix").map(String::as_str) != Some(topic));
    for (block, mut fields) in rows {
        fields.insert("_topic_prefix".to_string(), topic.to_string());
        blocks.insert(block, fields);
    }
}

#[cfg(test)]
#[path = "documents_tests.rs"]
mod tests;
