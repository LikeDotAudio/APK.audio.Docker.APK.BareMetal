// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One retained leaf message → the collected map. Each protocol's topic shape
//! is one arm of `ingest`; whole-document protocols go to `documents`.

use super::presence_status;
use super::state::{Fields, State};
use super::topics::{CLEAR_TOPIC, LIVE_TABLE_PREFIX, SCAN_STATE_TOPIC};

mod documents;

use documents::{ingest_document, ingest_visa_document, visa_port_label};

/// Insert `value` only if the key is absent — Python's `dict.setdefault`.
fn set_default(fields: &mut Fields, key: &str, value: String) {
    fields.entry(key.to_string()).or_insert(value);
}

/// Fold one retained message into the collected map.
///
/// Every branch mirrors the shape its agent publishes; the shapes differ
/// because the things being described differ. A Dante interface has channels
/// under it, a PTP box has one row per *port* (a NIC can run v1, v2 and gPTP at
/// once and each is an independent clock that can disagree with the others),
/// and a VISA instrument is identified by model plus device index.
pub fn ingest(state: &mut State, topic: &str, payload: &str, retained: bool) {
    let value = payload.trim();

    if presence_status::ingest(state, topic, payload) {
        return;
    }

    if topic == SCAN_STATE_TOPIC.as_str() {
        state.scanning = value == "scanning";
        return;
    }
    if topic == CLEAR_TOPIC.as_str() {
        // The Discovered tab's CLEAR button. The write daemon wipes the retained
        // device topics; this drops what we already mirrored so a rebuild agrees.
        //
        // Both guards are load-bearing, and the same two the write daemon applies
        // to this topic. A retained message is STATE, not a command: the browser
        // leaves one behind, so every reconnect would replay it and empty the
        // mirror — and an empty mirror does not just write empty tables, it
        // PRUNES every tab. The truthiness check matters for the same reason:
        // the retained payload sitting on this bench's broker right now is
        // `{"value":0}`, which is the button at rest, not a request to wipe.
        if !retained && crate::is_truthy_trigger(payload) {
            state.collected.clear();
        }
        return;
    }
    if let Some(rest) = topic.strip_prefix(&format!("{}/", *LIVE_TABLE_PREFIX)) {
        // Rows we published ourselves; nothing to collect. The exception is the
        // `<category>/config` siblings left by an older widget.
        if rest.ends_with("/config") && !payload.is_empty() {
            state.stale_gui_config.insert(topic.to_string());
        }
        return;
    }

    let parts: Vec<&str> = topic.split('/').collect();

    // APK.audio/System/Protocols/{proto}/Agent/{key} — the agent talking about
    // itself rather than about the network.
    //
    // Taken BEFORE the Device/Stream gate below, which would otherwise discard
    // it: `apkaudio-ptp` publishes `state`, `detail`, `udp_seen`, `l2_seen` and
    // `udp_blocked`, and `apkaudio-AVB-Milan` the same `state` pair. These are
    // how a scanner says WHY it found nothing, and none of them is a Device or a
    // Stream.
    if parts.len() == 6 && parts[4] == "Agent" {
        state
            .agents
            .entry(parts[3].to_string())
            .or_default()
            .insert(parts[5].to_string(), value.to_string());
        return;
    }

    // APK.audio/System/Protocols/{proto}/{Device|Stream}/...
    if parts.len() < 6 || (parts[4] != "Device" && parts[4] != "Stream") {
        return;
    }
    let proto = parts[3];
    let rest = &parts[5..];

    // VISA: ONE DOCUMENT PER INSTRUMENT at `…/Device/{type}/{model}/Dev{n}` —
    // see apkaudio_bench::device_doc. Taken before the empty-payload return,
    // because here an empty payload is the instrument being wiped.
    if proto == "visa" && rest.len() == 3 {
        ingest_visa_document(state, topic, rest, value);
        return;
    }
    if value.is_empty() {
        return;
    }

    // ONE JSON DOCUMENT PER DEVICE (avb, sap, ping): the device's whole account in
    // one unkept message, at `…/Device/{id}` with no leaf below it.
    if rest.len() == 1 && matches!(proto, "avb" | "sap" | "ping") {
        ingest_document(state, proto, topic, rest[0], value);
        return;
    }

    // Which (category, block) this topic landed in, so the device's own topic
    // prefix can be recorded once at the end rather than in eleven branches.
    // Every branch's last segment is the KEY, so the prefix is always the topic
    // with that segment removed — one rule, and the rule VISA already used.
    let mut touched: Option<(String, String)> = None;

    match proto {
        "visa" => {
            // {type}/{model}/Dev{n}/{key}
            if rest.len() != 4 || rest[3] == "Write" || rest[3] == "Read" {
                return;
            }
            let (dev_type, model, dev_n, key) = (rest[0], rest[1], rest[2], rest[3]);
            let block = format!("{model} ({dev_n})");
            let entry = state
                .collected
                .entry(dev_type.to_string())
                .or_default()
                .entry(block.clone())
                .or_default();
            entry.insert(key.to_string(), value.to_string());
            if key == "resource" {
                entry.insert("port".to_string(), visa_port_label(value));
            }
            touched = Some((dev_type.to_string(), block));
        }
        "midi" => {
            // {Input|Output}/Dev{n}/{key}
            if rest.len() != 3 {
                return;
            }
            let (direction, dev_n, key) = (rest[0], rest[1], rest[2]);
            let block = format!("{direction} {dev_n}");
            let entry = state
                .collected
                .entry("midi".to_string())
                .or_default()
                .entry(block.clone())
                .or_default();
            touched = Some(("midi".to_string(), block));
            // 'type' is widget vocabulary in panel JSON, so it cannot also be a
            // column name.
            let key = if key == "type" { "direction" } else { key };
            entry.insert(key.to_string(), value.to_string());
            set_default(entry, "port", format!("{direction} {dev_n}"));
        }
        "chromecast" => {
            // {category}/{friendly_name}/{key} — the Cast agent has already
            // decoded the TXT record and chosen a category, so this is a
            // straight passthrough. One tab per category (Speaker, Video Cast,
            // Smart Display …), which is the point: 40 raw mDNS rows become a
            // handful of meaningful ones.
            if rest.len() != 3 {
                return;
            }
            let (category, friendly, key) = (rest[0], rest[1], rest[2]);
            let (cat, block) = (format!("cast_{category}"), friendly.replace('_', " "));
            state
                .collected
                .entry(cat.clone())
                .or_default()
                .entry(block.clone())
                .or_default()
                .insert(key.to_string(), value.to_string());
            touched = Some((cat, block));
        }
        "appletv" | "nmos" | "printers" | "playstation" => {
            // All four are already merged to one entry per thing by their agent
            // (Apple TV by hostname, NMOS by host+port, printers by the Bonjour
            // UUID, PlayStation by host-id — which is the console's MAC), so
            // this is a straight passthrough.
            //
            // `playstation` was missing here and the cost was invisible: the
            // arm below is `_ => {}`, so an unlisted protocol is dropped in
            // silence. `touched` stays None, no `_topic_prefix` is recorded,
            // and `devices_from_collected` therefore has nothing to build a
            // console from. The agent published all 29 fields correctly, the
            // panel was authored and declared, `[discovered-gui] received by
            // protocol` counted the messages arriving — and the device appeared
            // in neither the Discovered table nor the console tree. Nothing
            // logged a complaint, because from this match's point of view
            // nothing had happened.
            if rest.len() != 2 {
                return;
            }
            let block = rest[0].replace('_', " ");
            state
                .collected
                .entry(proto.to_string())
                .or_default()
                .entry(block.clone())
                .or_default()
                .insert(rest[1].to_string(), value.to_string());
            touched = Some((proto.to_string(), block));
        }
        "dante" => {
            // Two shapes under one protocol, matching Dante's split personality:
            //   Device/{name}/{key}                  — native, found over mDNS
            //   Device/{device}/Channel/{ch}/{key}    — a channel of one
            // AES67-over-SAP streams belong to apkaudio-sap and land in the `sap`
            // tab: SAP is vendor-neutral, so filing it under "Dante" would
            // mislabel RAVENNA and translator traffic too.
            if parts[4] != "Device" {
                return;
            }
            if rest.len() == 2 {
                let block = rest[0].replace('_', " ");
                state
                    .collected
                    .entry("dante".to_string())
                    .or_default()
                    .entry(block.clone())
                    .or_default()
                    .insert(rest[1].to_string(), value.to_string());
                touched = Some(("dante".to_string(), block));
            } else if rest.len() == 4 && rest[1] == "Channel" {
                // Channels live under their device, so a 16-channel interface is
                // one device row plus 16 channel rows, not 16 devices.
                let (dev, ch, key) = (rest[0], rest[2], rest[3]);
                let block = format!("{ch} @ {dev}");
                state
                    .collected
                    .entry("dante_channels".to_string())
                    .or_default()
                    .entry(block.clone())
                    .or_default()
                    .insert(key.to_string(), value.to_string());
                touched = Some(("dante_channels".to_string(), block));
            }
        }
        "ravenna" => {
            // {host}/{stream}/{key} — one tab for all RAVENNA audio, one row per
            // stream, labelled with its host. A single node commonly publishes
            // several streams, so host is context rather than a separate tab.
            if rest.len() != 3 {
                return;
            }
            let (host, stream_name, key) = (rest[0], rest[1], rest[2]);
            let block = format!("{} @ {host}", stream_name.replace('_', " "));
            touched = Some(("ravenna".to_string(), block.clone()));
            let entry = state
                .collected
                .entry("ravenna".to_string())
                .or_default()
                .entry(block)
                .or_default();
            entry.insert(key.to_string(), value.to_string());
            set_default(entry, "host", host.to_string());
        }
        "ptp" => {
            // {clock_id}-{port}-d{domain}/{key} — one row per PTP *port*, not
            // per device. Merging ports by device would hide exactly the
            // disagreement worth seeing.
            if rest.len() != 2 {
                return;
            }
            let (segment, key) = (rest[0], rest[1]);
            // The clock id is itself colon-separated and may contain dashes, so
            // split from the RIGHT and keep anything that does not match as-is.
            let block = match segment.rsplitn(3, '-').collect::<Vec<_>>()[..] {
                [dom, port_no, clock] if dom.starts_with('d') => {
                    format!("{clock} port {port_no} (domain {})", &dom[1..])
                }
                _ => segment.to_string(),
            };
            state
                .collected
                .entry("ptp".to_string())
                .or_default()
                .entry(block.clone())
                .or_default()
                .insert(key.to_string(), value.to_string());
            touched = Some(("ptp".to_string(), block));
        }
        "dnssd" => {
            // {service_type}/{instance}/{key} — one category for all DNS-SD
            // services, one block per instance, grouped by type.
            if rest.len() != 3 {
                return;
            }
            let (service_type, instance, key) = (rest[0], rest[1], rest[2]);
            let block = format!("{instance} ({service_type})");
            state
                .collected
                .entry("dnssd".to_string())
                .or_default()
                .entry(block.clone())
                .or_default()
                .insert(key.to_string(), value.to_string());
            touched = Some(("dnssd".to_string(), block));
        }
        _ => {}
    }

    // The device's own topic prefix — the topic with its trailing KEY segment
    // removed. It is kept because a device's control topics cannot be rebuilt
    // from the row fields alone (the VISA Dev index appears in none of them,
    // and a Cast device's category is not a column either), and the per-device
    // console binds to exactly this prefix.
    //
    // Recorded for every family, not just VISA. That single field is what makes
    // a discovered thing addressable, and therefore what decides whether it can
    // have a console at all — see `instruments::devices_from_collected`.
    if let Some((category, block)) = touched {
        let prefix = parts[..parts.len() - 1].join("/");
        state
            .collected
            .entry(category)
            .or_default()
            .entry(block)
            .or_default()
            .insert("_topic_prefix".to_string(), prefix);
    }
}

#[cfg(test)]
#[path = "ingest_tests.rs"]
mod tests;
