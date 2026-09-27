// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Discovered-device panels and live tables — the Rust port of
//! `build_discovered_gui.py`.
//!
//! Collects the retained discovery topics every protocol agent publishes and
//! turns them into two things:
//!
//! - **panel files** under `FrontEnd/Gui_Frames/0_discovered/`, because folders
//!   make tabs: one directory per device category is one tab in the UI.
//! - **live row topics** under `APK.audio/System/Gui/Discovered/<category>`, which
//!   the `OcaTable` widget subscribes to.
//!
//! The split matters. A panel file is a snapshot, so a table written to disk
//! only changes when something regenerates it AND the browser is reloaded. The
//! live topic carries rows appearing, vanishing and changing state without
//! either. Columns and new categories still need a rebuild — that is the one
//! thing live rows cannot deliver, and the only reason to reload.
//!
//! This runs IN-PROCESS, not as a spawned interpreter. Duplicate rescans are
//! held off by an `AtomicBool` rather than a flock, the device map goes straight
//! to the instrument-panel builder rather than through a second five-second
//! collect, and the broker host is the one the orchestrator was configured with
//! (`MQTT_HOST`, which is `broker` in the container) rather than a hardcoded
//! `127.0.0.1`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use apkaudio_contracts::presence;
use chrono::{Local, TimeZone};
use serde::Serialize;

/// Where live table rows are published, one retained topic per category.
pub const LIVE_TABLE_PREFIX: &str = "APK.audio/System/Gui/Discovered";

const RESCAN_TOPIC: &str = "APK.audio/System/Protocols/visa/Device/Rescan";
const CLEAR_TOPIC: &str = "APK.audio/System/Protocols/visa/Device/Clear";
const SCAN_STATE_TOPIC: &str = "APK.audio/System/Protocols/visa/Scan/State";

/// Does this message ask the panel builder to rebuild? (PLAN-3316.01 step 6.6)
///
/// A LIVE scan-state announcement does, and nothing else. The VISA scan used to
/// hold this `Mirror` and call `build_async` itself, which tied the one thing
/// that must leave the orchestrator (VISA) to the one thing that stays (the
/// panel builder). The scan already announced every transition on this topic,
/// so the announcement IS the request: `scanning` at the start of a pass, again
/// after the warm start, and `idle` when the pass has settled its rows. The
/// retained replay is state and never a request — a reconnect must not rebuild.
pub(crate) fn announces_a_rebuild(topic: &str, retained: bool) -> bool {
    topic == SCAN_STATE_TOPIC && !retained
}

/// How long the retained replay must be silent before it counts as finished.
const QUIET_MS: u64 = 750;

/// Upper bound on waiting for the replay, so a chatty bus cannot stall a scan.
const MAX_SETTLE_SECONDS: u64 = 30;


/// How recently a device must have answered to count as ONLINE.
///
/// Retained MQTT topics are the state store, so a device unplugged weeks ago
/// still has retained state and still appears in this table. Without an age
/// check every row looks equally current — which is how a table ends up showing
/// a month-old reading next to a live one with no visual difference.
///
/// This is now the FALLBACK reading, not the primary one. An agent that can see
/// a device says so directly, with `last_online = -1` — see
/// `apkaudio_contracts::presence`. The window still governs a real stamp,
/// which is what a retained topic left behind by an agent that died without
/// retracting looks like: nobody is asserting presence, so age is all there is.
const ONLINE_WINDOW_SECONDS: f64 = 15.0 * 60.0;

/// Fields carried in each row for the widget's benefit but never shown as
/// columns — row colouring, the write-topic binding, raw identity strings.
///
/// `online_since` is hidden for the same reason `last_online` is: the column
/// the operator reads is `last_seen`, which `rows_for` writes out of both.
const HIDDEN_COLUMNS: [&str; 12] = [
    "last_online",
    apkaudio_bench::device_doc::VERIFIED_AT,
    "online_since",
    "connected",
    "raw_idn",
    "device_type",
    "_row_state",
    "_topic_prefix",
    "reachable",
    presence_status::STATE_FIELD,
    presence_status::ONLINE_FIELD,
    presence_status::OFFLINE_FIELD,
];

/// `{field: value}` for one device.
pub type Fields = BTreeMap<String, String>;
/// `{block name: fields}` for one category.
pub type Blocks = BTreeMap<String, Fields>;
/// `{category: blocks}` — the whole discovered world.
pub type Collected = BTreeMap<String, Blocks>;

/// `{protocol: what its own agent reports about itself}`.
///
/// A parallel map to `Collected` and deliberately not part of it: one says what
/// is out there, the other says whether anybody was able to look.
pub type Agents = BTreeMap<String, Fields>;

/// Everything the mirror thread maintains from the bus.
#[derive(Default)]
pub struct State {
    pub collected: Collected,
    /// Latest value of the VISA scan-state topic. While a scan runs every row
    /// is provisional, which changes how rows are coloured.
    pub scanning: bool,
    /// Retained `<category>/config` topics found under our own output prefix,
    /// left by an older `OcaTable` that published its node definition alongside
    /// the rows. Dead weight on the broker, and one keystroke away from
    /// overwriting the row topic.
    pub stale_gui_config: BTreeSet<String>,
    /// `{category: digest of the payload that topic currently holds}`.
    ///
    /// The live tables are RETAINED, so republishing a byte-identical table
    /// tells nobody anything — a late joiner receives the last value from the
    /// broker on subscribe regardless. Republishing every table on every pass
    /// costs ~25 KB/s sustained, ~85% of it byte-for-byte repeats.
    ///
    /// Digested over the SERIALIZED PAYLOAD, not the source state, so what is
    /// compared is exactly what would be sent. A token derived from anything
    /// else can drift from the bytes it gates and pass everything through while
    /// the tables sit still.
    ///
    /// MUST be cleared on reconnect: the broker's retained set does not survive
    /// a broker restart, and a cache that still believes those topics are
    /// populated would suppress the republish that would refill them.
    pub live_table_digests: BTreeMap<String, u64>,
    /// `{protocol: publishes received}`, counted at the socket before parsing.
    pub arrived: BTreeMap<String, usize>,
    /// Retained publishes received. The broker replays the retained tree as one
    /// burst on subscribe; this counter is how the burst is known to be over.
    pub retained_seen: usize,
    /// `{protocol: what its agent says about itself}` — from
    /// `APK.audio/System/Protocols/<proto>/Agent/<key>`.
    ///
    /// Separate from `collected` because it is a different KIND of statement.
    /// `collected` is what the agent found on the network; this is whether the
    /// agent could look at all. Folding them together would put an agent's
    /// health in the device table as if it were a device.
    ///
    /// The distinction is the whole point. A PTP table with no rows means one
    /// of two opposite things — nothing is announcing PTP, or this host could
    /// not open a single socket to hear it with — and until these fields were
    /// carried they rendered identically. The agents have always published
    /// this; nothing downstream was reading it.
    pub agents: Agents,
    /// `{Discovery topic: status}` — the retained presence documents
    /// (PLAN-3318.01). See `discovered_presence.rs`.
    pub presence: BTreeMap<String, apkaudio_contracts::discovery_presence::DiscoveryPresence>,
    /// `{hunter Device prefix: Discovery topic}` — how a row finds its status.
    pub presence_links: BTreeMap<String, String>,
}

// ── Collection ───────────────────────────────────────────────────────────────

/// The topic filters the mirror subscribes to. One per protocol agent, plus the
/// scan state and our own output tree.
/// The whole protocol tree in ONE filter, rather than one filter per agent.
///
/// Two reasons, and the first is a bug this cost real time to find. Subscribing
/// to a dozen filters at once did not reliably take: the first ten were honoured
/// and the rest silently were not, so `avb` and `ptp` — last in the list — never
/// received a single message and their tabs simply never appeared. No error was
/// raised anywhere, by the client or the broker. One filter cannot be partially
/// applied.
///
/// The second reason is that the per-agent list was duplicated knowledge. Every
/// entry had to match a branch in `ingest`, so adding an agent meant editing two
/// places and a missing tab was the only symptom of forgetting the second. The
/// filter is now broad and `ingest` alone decides what is a device: anything
/// that is not `.../Device/...` or `.../Stream/...` falls straight through.
///
/// `SCAN_STATE_TOPIC` and `CLEAR_TOPIC` both live under this prefix, so they
/// come along with it.
const SUBSCRIPTIONS: [&str; 3] = [
    "APK.audio/System/Protocols/#",
    // Device STATUS (PLAN-3318.01): one retained presence document per device,
    // written on a transition only, so this adds a replay and then silence.
    presence_status::SUBSCRIPTION,
    // Our own output tree, narrowed to exactly the legacy `<category>/config`
    // topics we exist to delete. `Discovered/#` would also replay every table we
    // publish — tens of kilobytes of rows we already have, read back for nothing.
    "APK.audio/System/Gui/Discovered/+/config",
];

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

    if topic == SCAN_STATE_TOPIC {
        state.scanning = value == "scanning";
        return;
    }
    if topic == CLEAR_TOPIC {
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
    if let Some(rest) = topic.strip_prefix(&format!("{LIVE_TABLE_PREFIX}/")) {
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

/// What a VISA resource is plugged into, for the `port` column.
fn visa_port_label(value: &str) -> String {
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
fn ingest_visa_document(state: &mut State, topic: &str, rest: &[&str], payload: &str) {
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
fn ingest_document(state: &mut State, proto: &str, topic: &str, segment: &str, payload: &str) {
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

/// The protocol-family registry — column order, tab group, top-level promotion
/// and the always-present set, all read from `families.json`.
///
/// Declared HERE rather than in `main.rs` because it is this module's data and
/// nothing else reads it, and because `main.rs` is a god file three sessions are
/// splitting at once — a `mod` line added there is a merge conflict for a fact
/// that belongs in this file.
#[path = "discovered_presence.rs"]
pub(crate) mod presence_status;

#[path = "families.rs"]
pub(crate) mod families;

// ── Rows and columns ─────────────────────────────────────────────────────────

/// Which column family a category's table follows.
///
/// The table itself lives in `families.json`; see `families::family_of` for why
/// the routing is derived from it rather than listed a second time.
pub(crate) fn family_of(category: &str) -> &'static str {
    families::family_of(category)
}

/// Classify a device row as `online` | `offline` | `unknown`.
///
/// Recency is the primary signal, because every agent publishes `last_online`.
/// `connected` is only published by the VISA agent (it means "*IDN? answered"),
/// so its ABSENCE must not count as offline — DNS-SD rows have no such field,
/// and treating missing as false marked every live service red.
///
/// An explicit `connected = 0` does override recency: a device probed seconds
/// ago that failed to answer is not online, however fresh the timestamp.
///
/// `unknown` is deliberate rather than folded into `offline`: a row with no
/// timestamp at all (a probe that half-answered) is a different situation from
/// one we know is stale, and colouring it red would assert more than we know.
pub fn row_state(fields: &Fields, now: f64) -> &'static str {
    let falsey = |k: &str| {
        matches!(
            fields.get(k).map(|v| v.trim()),
            Some("0") | Some("false") | Some("False")
        )
    };

    // The device's retained presence, when a hunter links this row to one
    // (PLAN-3318.01). The tracker holds the sighting clock first-hand and says
    // only transitions, so it is consulted ahead of the hunter's own fields.
    match fields.get(presence_status::STATE_FIELD).map(String::as_str) {
        Some("online") => return "online",
        Some("offline") => return "offline",
        _ => {}
    }

    // Explicit negative from an agent that actually measures it.
    if falsey("connected") {
        return "offline";
    }
    // The VISA heartbeat's verdict: the instrument's transport stopped answering
    // repeated probes. Distinct from `connected`, which records whether *IDN?
    // ever answered — an instrument can be identified and later unplugged, and
    // only this notices within 30s instead of waiting out the online window.
    if falsey("reachable") {
        return "offline";
    }
    // The trust window. A VISA document is present only while its last
    // identity-proving answer is younger than VERIFIED_TTL_SECS; the hunter
    // demotes it when that lapses, and this reads the same rule off the stamp
    // so a hunter that died cannot leave a row green.
    if let Some(at) = fields
        .get(apkaudio_bench::device_doc::VERIFIED_AT)
        .and_then(|v| v.trim().parse::<f64>().ok())
    {
        if now - at > apkaudio_bench::device_doc::VERIFIED_TTL_SECS as f64 {
            return "offline";
        }
    }

    match fields.get("last_online").map(|v| v.trim()) {
        None | Some("") => "unknown",
        // The agent's own present-tense assertion, and the only one consulted.
        // It holds the device's `valid_time`, its mDNS lease or its probe result
        // first-hand and retracts the whole subtree when that lapses, so a `-1`
        // still on the broker means a device an agent can currently see.
        // Inferring the same fact from a timestamp's age would be a second
        // opinion about something already known, and the restamping it needs is
        // what makes a hunter republish its whole attribute set every few
        // seconds.
        Some(raw) if presence::is_online_now(raw) => "online",
        Some(raw) => match raw.parse::<f64>() {
            Err(_) => "unknown",
            Ok(ts) => {
                let age = now - ts;
                if (0.0..=ONLINE_WINDOW_SECONDS).contains(&age) {
                    "online"
                } else {
                    "offline"
                }
            }
        },
    }
}

/// Categories whose rows are collapsed to one per physical box before drawing.
///
/// Only `appletv` today, and deliberately only `appletv`: NMOS merges on
/// host+port and printers on the Bonjour UUID, neither of which a device can
/// change its mind about mid-discovery. See `collapse_by_identity`.
const COLLAPSE_BY_IDENTITY: [&str; 1] = ["appletv"];

/// One box, one row — whatever the broker is still holding.
///
/// GHOSTS. A retained topic keyed on a name the device has stopped answering to
/// is a row nothing will ever retract — one Apple TV on `44.44.44.150` appears
/// as both `…/Device/Living_Room` and `…/Device/Living-Room_local` because
/// `_sleep-proxy._udp` and `_raop._tcp` answer with different spellings during
/// discovery. Agents key on the hostname and retract the names they watched a
/// host advertise, which stops new ghosts; it cannot clear a key no live device
/// will claim again, and a long-running broker holds those.
///
/// So the mirror collapses defensively, on the same identity
/// `load_snapshots_from_disk` uses on cold start: the address the device answers
/// on plus the model it says it is. Newest `last_online` wins — the ghost is by
/// definition the spelling that stopped being updated — and the winning row
/// brings its own `_topic_prefix`, so `GO` opens the console the live topics are
/// actually on. A row missing either half of the identity is LEFT ALONE: merging
/// on a guess would take a real device off the table.
fn collapse_by_identity(rows: Vec<Fields>) -> Vec<Fields> {
    let identity = |row: &Fields| -> Option<String> {
        let addresses = row.get("addresses").map(|v| v.trim()).unwrap_or("");
        let model_id = row.get("model_id").map(|v| v.trim()).unwrap_or("");
        if addresses.is_empty() || model_id.is_empty() {
            return None;
        }
        // Unit separator: neither an address list nor a model id contains one,
        // so no pair of fields can spell another pair's identity.
        Some(format!("{addresses}\u{1f}{model_id}"))
    };

    // A row with no timestamp loses to one that has any, and two rows with none
    // keep the first — which is the block order, and `Blocks` is a BTreeMap.
    //
    // A row an agent is currently asserting beats every stamp, however fresh
    // the stamp reads. `-1` sorts BELOW every real timestamp as a number, so
    // comparing the raw field would hand the seat to exactly the ghost this
    // function exists to drop — the spelling that stopped being updated is the
    // one still carrying a big number. Live first, then arrival order among the
    // live, then the stamp among the dead.
    let answered_at = |row: &Fields| -> (u8, f64) {
        let raw = row.get("last_online").map(|v| v.trim()).unwrap_or("");
        if presence::is_online_now(raw) {
            let since = row
                .get("online_since")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .unwrap_or(f64::NEG_INFINITY);
            return (1, since);
        }
        (0, raw.parse::<f64>().unwrap_or(f64::NEG_INFINITY))
    };

    let mut kept: Vec<Fields> = Vec::with_capacity(rows.len());
    let mut seat: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        match identity(&row) {
            None => kept.push(row),
            Some(id) => match seat.get(&id) {
                Some(&taken) => {
                    if answered_at(&row) > answered_at(&kept[taken]) {
                        kept[taken] = row;
                    }
                }
                None => {
                    seat.insert(id, kept.len());
                    kept.push(row);
                }
            },
        }
    }
    kept
}

/// `last_seen` for a device an agent can currently see: `since 14:36 (4h 12m)`.
///
/// The clock is shown as well as the elapsed time because they answer different
/// questions — "how long has this been up" and "did it come up when I power
/// cycled the rack at 14:30". The date is added once the spell began on another
/// day, since a bare `since 14:36` on a device up for a week is a lie by
/// omission and the elapsed half is the only thing that gives it away.
///
/// A device asserting presence with no readable `online_since` still gets an
/// honest row: it is here, and we do not know since when.
fn render_online_for(online_since: &str, now: f64) -> String {
    let now_secs = if now > 0.0 { now as u64 } else { 0 };
    match presence::uptime_secs(online_since, now_secs) {
        None => "online now".to_string(),
        Some(secs) => {
            let began = online_since
                .parse::<f64>()
                .ok()
                .and_then(|s| Local.timestamp_opt(s as i64, 0).single());
            let elapsed = presence::render_uptime(secs);
            match began {
                None => format!("online now ({elapsed})"),
                Some(dt) => {
                    let same_day = Local
                        .timestamp_opt(now_secs as i64, 0)
                        .single()
                        .is_some_and(|n| n.date_naive() == dt.date_naive());
                    let stamp = if same_day {
                        dt.format("%H:%M").to_string()
                    } else {
                        dt.format("%Y-%m-%d %H:%M").to_string()
                    };
                    format!("since {stamp} ({elapsed})")
                }
            }
        }
    }
}

/// Device map -> table rows, with the unix `last_online` rendered readable.
pub fn rows_for(category: &str, blocks: &Blocks, scanning: bool) -> (Vec<String>, Vec<Fields>) {
    let now = unix_now();
    let mut rows: Vec<Fields> = Vec::new();

    for fields in blocks.values() {
        let mut row = fields.clone();
        if let Some(raw) = fields.get("last_online") {
            let readable = if presence::is_online_now(raw.trim()) {
                // Still here, so "when was it last seen" has no date to give:
                // the answer is that it never stopped. The column says when the
                // current spell began and how long it has run, and the elapsed
                // half is subtracted HERE rather than published — that is the
                // whole reason the device is silent between changes.
                render_online_for(fields.get("online_since").map(|v| v.trim()).unwrap_or(""), now)
            } else {
                raw.trim()
                    .parse::<f64>()
                    .ok()
                    .and_then(|secs| Local.timestamp_opt(secs as i64, 0).single())
                    .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
                    .unwrap_or_else(|| raw.clone())
            };
            row.insert("last_seen".to_string(), readable);
        }
        // Presence speaks for the row when it is linked: since when it has been
        // up, or since when it has been gone — both straight off the document.
        let stamp = |key: &str| fields.get(key).and_then(|v| presence_status::unix_secs(v));
        match fields.get(presence_status::STATE_FIELD).map(String::as_str) {
            Some("online") => {
                let since = stamp(presence_status::ONLINE_FIELD).map(|s| (s as i64).to_string()).unwrap_or_default();
                row.insert("last_seen".to_string(), render_online_for(&since, now));
            }
            Some("offline") => {
                let gone = stamp(presence_status::OFFLINE_FIELD)
                    .and_then(|secs| Local.timestamp_opt(secs as i64, 0).single())
                    .map(|dt| format!("offline since {}", dt.format("%Y-%m-%d %H:%M:%S")))
                    .unwrap_or_else(|| "offline".to_string());
                row.insert("last_seen".to_string(), gone);
            }
            _ => {}
        }
        // Consumed by OcaTable for row colouring; hidden from the columns.
        // While a scan is running every row is provisional — the instrument may
        // be gone and we simply have not re-probed it yet. Showing last scan's
        // green during a live scan asserts something we do not currently know.
        let state = if scanning { "unknown" } else { row_state(&row, now) };
        if state == "offline" {
            row.insert("status".to_string(), "offline".to_string());
        }
        row.insert("_row_state".to_string(), state.to_string());
        rows.push(row);
    }

    // Two retained keys for one box are still two blocks here — the mirror is
    // whatever the broker holds. Collapsed before the headers are worked out,
    // so a ghost cannot contribute a column of its own either.
    if COLLAPSE_BY_IDENTITY.contains(&category) {
        rows = collapse_by_identity(rows);
    }

    // An empty category still needs columns, or its tab renders as a bare box.
    // It gets the family's full preferred set: those are the columns a device of
    // this kind will have, so the table that appears before anything is found
    // has the same shape as the one that fills in afterwards — and filling it in
    // needs no reload, because the headers did not change.
    if rows.is_empty() {
        let headers = families::columns_for(family_of(category))
            .iter()
            .map(|c| c.to_string())
            .collect();
        return (headers, rows);
    }

    let keys: BTreeSet<&String> = rows.iter().flat_map(|r| r.keys()).collect();
    let preferred: Vec<String> = families::columns_for(family_of(category))
        .iter()
        .filter(|c| keys.contains(&c.to_string()))
        .map(|c| c.to_string())
        .collect();
    let rest: Vec<String> = keys
        .iter()
        .map(|k| (*k).clone())
        .filter(|k| !preferred.contains(k) && !HIDDEN_COLUMNS.contains(&k.as_str()))
        .collect();

    ([preferred, rest].concat(), rows)
}

// ── Tab grouping ─────────────────────────────────────────────────────────────
//
// Folders make tabs, so nesting a category inside a group folder nests its tab.
// The groups, the top-level promotions and the always-present protocol set are
// all entries in `families.json` now, with the reasoning for each carried across
// beside the data it explains — see `families.rs`.

/// Every category that gets a tab regardless of what is on the bus.
///
/// The instrument half is READ from the panel-template manifest rather than
/// listed in `families.json`, for the same reason the group falls back to a
/// default: a second copy of the instrument-type list is a second thing to keep
/// in sync, and the symptom of forgetting is a tab that never appears.
fn always_present(root: &Path) -> BTreeSet<String> {
    families::install(root);
    let mut cats = families::always_present_protocols();
    let manifest = crate::library_root(root).join("manifest.json");
    match std::fs::read_to_string(&manifest) {
        Ok(body) => match serde_json::from_str::<serde_json::Value>(&body) {
            Ok(serde_json::Value::Object(map)) => cats.extend(map.keys().cloned()),
            _ => println!("⚠️  [DISCOVERED-GUI] {} is not a JSON object", manifest.display()),
        },
        // Not fatal: without it the instrument tabs simply go back to appearing
        // only once something is discovered.
        Err(e) => println!("⚠️  [DISCOVERED-GUI] no instrument manifest ({e}) — instrument tabs will appear only when found"),
    }
    cats
}

fn top_level_tab(category: &str) -> Option<(&'static str, &'static str)> {
    families::top_level_tab(category)
}

/// Delete the folder a promoted category used to live in.
///
/// `prune` is deliberately a no-op — panels are retained so a tab that stops
/// being discovered does not vanish — so promoting a category to a top-level
/// tab leaves its old grouped folder standing and the tab appears TWICE, once
/// at the strip and once inside the group it came from. `nmos` did, under
/// `4_Audio_Over_IP/`, on the bench where the promotion was made.
///
/// Nothing else can clear it. The moment `families.json` stops naming a group
/// for a category, the group it came from is written down nowhere, so a later
/// pass has no way to look it up. What IS still true is the shape: a directory
/// named exactly after a category that is no longer grouped, sitting inside a
/// group folder, is that category's leftover and nothing else.
///
/// TWO NAMES, because the promotion leaves two folders behind. One is the
/// category's own (`nmos`), from before it was promoted. The other is the
/// TAB's (`NMOS`), written by a boot that read the promoted document's key back
/// as a category name — the fault `category_for_document` now refuses, and this
/// is what clears the ones already on a bench. Measured 2026-09-07: three of
/// them, `NMOS`, `PTP` and `All_Discovered`, rewritten every boot.
///
/// CASE IS NOT FOLDED AND `live` IS THE GUARD. `1_Lab_Instruments/PTP` would be
/// a real tab if the instrument knowledge base ever recognised a `PTP` type,
/// and the promoted protocol category is `ptp`; a tab name that is also a live
/// category is somebody's tab and is left alone.
fn clear_grouped_leftover(root: &Path, category: &str, tab: &str, live: &BTreeSet<String>) {
    let mut names = vec![category];
    if tab != category && !live.contains(tab) {
        names.push(tab);
    }
    let Ok(entries) = std::fs::read_dir(out_dir(root)) else { return };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        for name in &names {
            let stale = entry.path().join(name);
            if !stale.is_dir() {
                continue;
            }
            match std::fs::remove_dir_all(&stale) {
                Ok(()) => println!(
                    "[discovered-gui] {category} is a top-level tab now — removed {}",
                    stale.display()
                ),
                Err(e) => println!("⚠️  [DISCOVERED-GUI] {} stayed behind: {e}", stale.display()),
            }
        }
    }
}

/// Which group folder a category's tab belongs in.
fn group_for(category: &str) -> &'static str {
    families::group_for(category)
}

// ── Panel documents ──────────────────────────────────────────────────────────
//
// These are structs rather than `serde_json::json!` maps on purpose. A JSON
// object is unordered in theory, but the UI renders a block's fields in the
// order they appear, so key order here is layout: build the scan panel from a
// map and serde's alphabetical ordering silently moves the RESCAN button below
// the activity feed. Struct fields serialize in declaration order, which makes
// the layout explicit and stable.

#[derive(Serialize)]
struct En {
    #[serde(rename = "En")]
    en: String,
}

impl En {
    fn new(text: impl Into<String>) -> Self {
        Self { en: text.into() }
    }
}

#[derive(Serialize)]
struct Behavior {
    overflow_ns: &'static str,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ActiveLabel {
    active: LabelText,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct LabelText {
    text: En,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ToggleLabel {
    active: LabelText,
    inactive: LabelText,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct Layout {
    height: u32,
    width: serde_json::Value,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct Actuator {
    #[serde(rename = "type")]
    kind: &'static str,
    topic: &'static str,
    label: ToggleLabel,
    layout: Layout,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct LabelField {
    #[serde(rename = "type")]
    kind: &'static str,
    label: ActiveLabel,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ActivityField {
    #[serde(rename = "type")]
    kind: &'static str,
    description: En,
    layout: Layout,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ScanFields {
    rescan: Actuator,
    clear: Actuator,
    last_scan: LabelField,
    activity: ActivityField,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ScanControls {
    #[serde(rename = "type")]
    kind: &'static str,
    label: ActiveLabel,
    fields: ScanFields,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ScanBin {
    #[serde(rename = "type")]
    kind: &'static str,
    description: En,
    behavior: Behavior,
    blocks: BTreeMap<String, ScanControls>,
}

#[derive(Serialize)]
struct TableBlock {
    #[serde(rename = "type")]
    kind: &'static str,
    description: En,
    /// Live rows. `data` below is the cold-start snapshot so the table is
    /// populated the moment the panel loads; this topic then replaces it as
    /// devices change, with no rebuild and no browser refresh.
    topic: String,
    headers: Vec<String>,
    data: Vec<Fields>,
    /// When `data` was written, in unix seconds — the age of the snapshot.
    ///
    /// Every row in `data` carries a `_row_state`, and that verdict was true at
    /// this instant and at no other. Without a stamp the browser cannot tell a
    /// snapshot written a second ago from one written in July, so it renders
    /// both the same green, and a panel file that outlives its bench keeps
    /// insisting the instruments are online. The static `/api` fallbacks make
    /// that permanent: they are COMMITTED, so a page served without a backend
    /// shows whatever the last committed scan believed, forever.
    ///
    /// The widget compares this against the same window `row_state` uses and
    /// falls back to `unknown` once the snapshot is older than it — which is the
    /// honest answer, because a stale snapshot knows nothing about now.
    snapshot_at: u64,
    #[serde(rename = "Sort")]
    sort: bool,
}

#[derive(Serialize)]
struct TableBin {
    #[serde(rename = "type")]
    kind: &'static str,
    description: En,
    behavior: Behavior,
    blocks: BTreeMap<String, TableBlock>,
}

// ── Writing ──────────────────────────────────────────────────────────────────

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn out_dir(root: &Path) -> PathBuf {
    crate::frontend_root(root).join("Gui_Frames").join("0_discovered")
}

fn write_json<T: Serialize>(path: &Path, doc: &T) -> std::io::Result<()> {
    let body = serde_json::to_string_pretty(doc)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, body)
}

pub fn build_connection_map_rows(collected: &Collected, scanning: bool) -> Vec<Fields> {
    let mut map_rows = Vec::new();
    for (category, blocks) in collected.iter() {
        let (_headers, rows) = rows_for(category, blocks, scanning);
        for row in rows {
            let mut map_entry = Fields::new();
            let model = row.get("model")
                .or_else(|| row.get("device"))
                .or_else(|| row.get("printer"))
                .or_else(|| row.get("stream"))
                .cloned()
                .unwrap_or_else(|| "Unknown Device".to_string());

            let address = row.get("resource")
                .or_else(|| row.get("addresses"))
                .or_else(|| row.get("source"))
                .or_else(|| row.get("host"))
                .or_else(|| row.get("mac"))
                .cloned()
                .unwrap_or_else(|| "N/A".to_string());

            let port = row.get("port")
                .or_else(|| row.get("rtp_port"))
                .cloned()
                .unwrap_or_else(|| "N/A".to_string());

            let status = row.get("status").cloned().unwrap_or_else(|| "unknown".to_string());
            let last_seen = row.get("last_seen").cloned().unwrap_or_else(|| "".to_string());
            let row_state = row.get("_row_state").cloned().unwrap_or_else(|| "unknown".to_string());

            let subnet = if address.starts_with("USB") {
                "Local USB Bus".to_string()
            } else if address.contains('.') {
                let parts: Vec<&str> = address.split('.').collect();
                if parts.len() >= 3 {
                    format!("{}.{}.{}.0/24", parts[0], parts[1], parts[2])
                } else {
                    "LAN Network".to_string()
                }
            } else {
                "Local Bus / mDNS".to_string()
            };

            map_entry.insert("subnet".to_string(), subnet);
            map_entry.insert("family".to_string(), category.clone());
            map_entry.insert("device".to_string(), model);
            map_entry.insert("address".to_string(), address);
            map_entry.insert("port".to_string(), port);
            map_entry.insert("status".to_string(), status);
            map_entry.insert("last_seen".to_string(), last_seen);
            map_entry.insert("_row_state".to_string(), row_state);
            // CARRIED, NOT DROPPED. This is a pivot of `rows_for`'s output into
            // seven named columns, and the seven were chosen for what a reader
            // wants to see -- so the underscore-prefixed keys, which OcaTable
            // reads and never draws, were lost with everything else unnamed.
            // `_topic_prefix` is the one that costs something: it is what the
            // GO column joins on, so the table that lists EVERY discovered
            // device was the one table on the desk from which none of them
            // could be opened. Absent on a row that never had one, which is
            // how the column decides whether to appear at all.
            if let Some(prefix) = row.get("_topic_prefix") {
                map_entry.insert("_topic_prefix".to_string(), prefix.clone());
            }

            map_rows.push(map_entry);
        }
    }
    map_rows
}

/// The Discovered tab's control panel: RESCAN and CLEAR actuators, Subnet Connection Map table, and activity feed.
fn write_scan_panel(root: &Path, collected: &Collected, device_count: usize, scanning: bool) -> std::io::Result<()> {
    let scan_dir = out_dir(root).join("0_Scan");
    std::fs::create_dir_all(&scan_dir)?;
    let stamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

    let status = if scanning {
        "⏳ SCAN IN PROGRESS — rows below are last scan's results and are shown amber until it finishes.".to_string()
    } else {
        format!("Last scan: {stamp} — {device_count} device(s).")
    };

    let connection_map_rows = build_connection_map_rows(collected, scanning);

    let doc = serde_json::json!({
        "Device_Scan": {
            "type": "OcaBin",
            "description": { "En": "Device discovery controls and subnet connection map" },
            "behavior": { "overflow_ns": "auto" },
            "blocks": {
                "Controls": {
                    "type": "OcaBlock",
                    "label": { "active": { "text": { "En": "Device Discovery Controls" } } },
                    "fields": {
                        "rescan": {
                            "type": "_GuiActuator",
                            "topic": RESCAN_TOPIC,
                            "label": {
                                "active": { "text": { "En": "RESCANNING..." } },
                                "inactive": { "text": { "En": "RESCAN DEVICES" } }
                            },
                            "layout": { "height": 50, "width": 250 }
                        },
                        "clear": {
                            "type": "_GuiActuator",
                            "topic": CLEAR_TOPIC,
                            "label": {
                                "active": { "text": { "En": "CLEARING..." } },
                                "inactive": { "text": { "En": "CLEAR ALL DEVICES" } }
                            },
                            "layout": { "height": 50, "width": 250 }
                        },
                        "last_scan": {
                            "type": "_GuiLabel",
                            "label": {
                                "active": {
                                    "text": { "En": format!("{status} Rows update live; reload only to pick up new tabs or columns.") }
                                }
                            }
                        },
                        "activity": {
                            "type": "_GuiScanActivity",
                            "description": { "En": "Discovery Activity" },
                            "layout": { "height": 220, "width": "100%" }
                        }
                    }
                },
                "Connection_Map": {
                    "type": "OcaTable",
                    "description": { "En": "Device Family & Network Topology Mind Map" },
                    "topic": "APK.audio/System/Gui/Discovered/ConnectionMap",
                    "headers": ["family", "subnet", "device", "address", "port", "status", "last_seen"],
                    "data": connection_map_rows,
                    "snapshot_at": unix_now() as u64,
                    "Sort": true
                }
            }
        }
    });

    write_json(&scan_dir.join("Scan.json"), &doc)?;
    println!("[discovered-gui] wrote scan control panel ({device_count} device(s) at {stamp})");
    Ok(())
}

const IDENTITY_FIELDS: [&str; 6] = ["resource", "addresses", "source", "host", "model", "device"];

/// The category a panel document on disk is evidence of, or `None`.
///
/// A DOCUMENT KEY IS NOT A CATEGORY NAME, and reading it as one is how the
/// discovery tree grew tabs nobody published. `write_panels` names a promoted
/// category's document after its TAB — `nmos` is written to `0_NMOS/NMOS.json`
/// under the key `NMOS` — so a reader that seeds `collected` straight from the
/// key invents `NMOS`, which has no group, lands in the default group, is
/// written to `1_Lab_Instruments/NMOS/NMOS.json`, and is read back as a
/// category again on the next boot. Measured 2026-09-07: `NMOS` (4 rows beside
/// the real one's 42), `PTP` and `All_Discovered` (15) each held a permanent
/// ghost tab, and every boot rewrote all three.
///
/// The test is the writer's own placement rule run backwards: this document is
/// evidence of category `c` exactly when `write_panels` would have written
/// THIS PATH for `c`. That admits a VISA type the knowledge base recognised
/// and `families.json` has never heard of — `group_for` gives it the default
/// group and the path agrees — while refusing a key the writer would have
/// filed somewhere else. `family_for_tab` is the one bridge between the two
/// namespaces; see the argument there for why case is never folded to cross
/// it.
fn category_for_document(root: &Path, path: &Path, key: &str) -> Option<String> {
    let placed = |category: &str| -> PathBuf {
        match top_level_tab(category) {
            Some((folder, doc)) => out_dir(root).join(folder).join(format!("{doc}.json")),
            None => out_dir(root)
                .join(group_for(category))
                .join(category)
                .join(format!("{category}.json")),
        }
    };
    if placed(key) == path {
        return Some(key.to_string());
    }
    match families::family_for_tab(key) {
        Some(family) if placed(family) == path => Some(family.to_string()),
        _ => None,
    }
}

/// Seed `state.collected` from an earlier run's panels. A row with none of
/// `IDENTITY_FIELDS` is DROPPED and counted, never keyed on its own position:
/// that named 54 rows `dev_<n>` and put them in `bench.json` (PLAN-207.01).
///
/// A document whose key does not resolve to a category is dropped and named,
/// never seeded — see `category_for_document`.
pub fn load_snapshots_from_disk(root: &Path, state: &mut State) {
    let dir = out_dir(root);
    if !dir.is_dir() { return; }

    fn walk_dir(root: &Path, path: &Path, state: &mut State, dropped: &mut usize, ghosts: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk_dir(root, &p, state, dropped, ghosts);
                } else if p.extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&content) {
                            if let Some(obj) = doc.as_object() {
                                for (key, val) in obj {
                                    if key == "Device_Scan" { continue; }
                                    let Some(cat) = category_for_document(root, &p, key) else {
                                        ghosts.push(format!("{} names '{key}'", p.display()));
                                        continue;
                                    };
                                    let cat = &cat;
                                    if let Some(blocks) = val.get("blocks").and_then(|b| b.as_object()) {
                                        for (_blk_name, blk_val) in blocks {
                                            if let Some(data) = blk_val.get("data").and_then(|d| d.as_array()) {
                                                let cat_entry = state.collected.entry(cat.clone()).or_default();
                                                for row in data {
                                                    if let Some(row_obj) = row.as_object() {
                                                        let mut fields = Fields::new();
                                                        for (k, v) in row_obj {
                                                            if let Some(s) = v.as_str() {
                                                                fields.insert(k.clone(), s.to_string());
                                                            }
                                                        }
                                                        let Some(key) = IDENTITY_FIELDS.iter().find_map(|f| fields.get(*f)).cloned()
                                                            else { *dropped += 1; continue; };
                                                        cat_entry.insert(key, fields);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut dropped = 0usize;
    let mut ghosts = Vec::new();
    walk_dir(root, &dir, state, &mut dropped, &mut ghosts);
    println!("[discovered-gui] loaded snapshots from disk: {} category(ies), {dropped} address-less row(s) dropped", state.collected.len());
    for ghost in &ghosts {
        println!("⚠️  [DISCOVERED-GUI] not a category, not seeded: {ghost}");
    }
}

/// The headers of the `Agent` block — one row per fact the agent published.
///
/// A property table rather than columns, because the keys differ per protocol
/// (`udp_blocked` is a PTP concept and means nothing to Dante) and a fixed
/// column set would either invent blanks or silently drop the interesting one.
/// The qualifier that must survive any rewording of these panel headers: it is
/// what tells a reader the table is a measurement of a network at a moment
/// rather than a live list. One constant, so the two sites cannot drift apart.
const SCAN_SNAPSHOT: &str = "scan snapshot";

use apkaudio_contracts::agent_state::{
    AgentState, AGENT_LEAF_DETAIL, AGENT_LEAF_INTERFACE, AGENT_LEAF_STATE,
};

const AGENT_HEADERS: [&str; 2] = ["property", "value"];

/// Turn one agent's reported facts into `OcaTable` rows.
///
/// Ordered by the map, which is `BTreeMap` — so `detail` precedes `state`
/// precedes `udp_*` on every write, and the file does not churn in git for
/// having been serialised in a different order.
fn agent_rows(facts: &Fields) -> Vec<Fields> {
    facts
        .iter()
        .map(|(key, value)| {
            Fields::from([
                ("property".to_string(), key.clone()),
                ("value".to_string(), value.clone()),
            ])
        })
        .collect()
}

/// The fleet table of hunters: `Gui/Discovered/Hunters`, one row per AGENT.
///
/// The per-family `Agent` block above answers "what did THIS protocol's agent
/// say", and it is the wrong shape for the question the Protocols display
/// exists to ask — *which agents are hunting, and on which interface*. Answering
/// that from the per-family blocks means opening twenty-three panels and
/// reading a property table in each. So the same facts are pivoted once, here,
/// into one row per agent on one live topic.
///
/// NOT under `LIVE_TABLE_PREFIX`, and that is deliberate. `System/Gui/Discovered`
/// is where the GENERATED per-family panels put their rows, and the topic
/// grammar does not admit it — `topic_grammar.classify` returns `None` for
/// every one of its twenty-three live topics. It has survived only because
/// every frame naming it is untracked, so the layout validator never read one.
/// The two other AUTHORED live tables — `build_capture_points.py` and
/// `build_captures.py` — publish to `APK.audio/Gui/CapturePoints/{category}`
/// and `APK.audio/Gui/Captures/{key}`, which the grammar does admit. This is an
/// authored panel's table, so it goes where the authored tables go.
///
/// Widening the grammar to admit `System/Gui/Discovered` is worth doing and is
/// not this table's job: it is a three-language change (`builders.ts`,
/// `match-rules.ts`, `topics.rs`, the vector corpus and the emitted JSON) and
/// it belongs to whoever owns the topic roots.
const HUNTERS_TOPIC: &str = "APK.audio/Gui/Hunters";

/// The key this table's digest is filed under in `live_table_digests`, which is
/// keyed by category rather than by topic. Distinct from every category name a
/// protocol could have, because the map is shared with the device tables.
const HUNTERS_DIGEST_KEY: &str = "\u{0}Hunters";

/// The live table behind the Protocols strip's `Controllable` tab.
///
/// Beside `Gui/Hunters` for the same reason and under the same root: it is an
/// AUTHORED panel's table, and authored tables go under `APK.audio/Gui/`.
const CONTROLLABLE_TOPIC: &str = "APK.audio/Gui/Controllable";

/// Its digest key. A leading NUL for the same reason `HUNTERS_DIGEST_KEY` has
/// one — `live_table_digests` is keyed by category, and no category can spell
/// this.
const CONTROLLABLE_DIGEST_KEY: &str = "\u{0}Controllable";

/// One row per agent that has reported, for the `Hunters` live table.
///
/// THE KEYS HERE ARE THE COLUMN NAMES and the only statement of them left in
/// this file — `discovered_tests.rs` ties them to `hunters.json` both ways.
///
/// `state` is carried through VERBATIM, including a word outside the contract's
/// closed vocabulary. `AgentState::parse` returning `None` means a publisher
/// that did not go through `agent_state.rs`, and showing it as itself is the
/// only way that is ever noticed; folding it into `unavailable` would make the
/// one case the contract exists to catch look like the ordinary bad news.
///
/// `_row_state` is DERIVED here and is the widget's three-value colour, not a
/// fourth state word. `partial` maps to `unknown` — amber — because a half-open
/// capture is honestly neither online nor offline, and that is the distinction
/// the `partial` word was added to the vocabulary to preserve. `under_test`
/// maps there too, for the same reason and not the same cause: an agent on the
/// workbench can see perfectly well and is not to be believed.
fn build_hunter_rows(agents: &Agents) -> Vec<Fields> {
    agents
        .iter()
        .map(|(agent, facts)| {
            let word = facts.get(AGENT_LEAF_STATE).cloned().unwrap_or_default();
            let row_state = match AgentState::parse(&word) {
                Some(AgentState::Listening) => "online",
                Some(AgentState::Unavailable) => "offline",
                // Withdrawn onto the workbench — amber BY NAME rather than by
                // falling off the end of the match. It is neither online nor
                // offline, and it is not the contract-violation case either:
                // somebody put it there on purpose (PLAN-459.01). The `state`
                // column carries the word itself, so the row says which.
                Some(AgentState::UnderTest) => "unknown",
                // `partial`, and anything the contract does not admit.
                _ => "unknown",
            };
            Fields::from([
                ("agent".to_string(), agent.clone()),
                ("state".to_string(), word),
                (
                    "interface".to_string(),
                    facts.get(AGENT_LEAF_INTERFACE).cloned().unwrap_or_default(),
                ),
                (
                    "finding".to_string(),
                    facts.get(AGENT_LEAF_DETAIL).cloned().unwrap_or_default(),
                ),
                ("_row_state".to_string(), row_state.to_string()),
            ])
        })
        .collect()
}

/// Everything discovered that can actually be DRIVEN, on one topic.
///
/// `Discovered` answers *what is out there*, twenty-three tabs at a time.
/// `Hunters` answers *who is looking*. Neither answers the question somebody
/// standing at the bench actually has — **which of these can I open and turn a
/// knob on** — and it is not a filter over either of them, because the fact
/// that settles it is in a third place: whether a console was authored for the
/// device's kind, which is a file on disk and not a field on the row.
///
/// So the join is made here, from the two halves already on hand: the collected
/// mirror, and `instruments::console_types` — the SAME resolution
/// `devices_from_collected` uses to decide what to stamp, asked rather than
/// re-derived. A row appears here if and only if a console was generated for
/// that device, which is what makes the tab's claim true rather than hopeful.
///
/// `_topic_prefix` is carried and is the whole point: it is what OcaTable's GO
/// column joins on, so every row here opens the panel that drives it. A device
/// whose ingest recorded no prefix is NOT controllable by this definition —
/// there is no topic to write to — and is left out rather than listed with a
/// button that could never do anything.
///
/// Sorted by console kind then by name, so the eight 34401As arrive together.
/// The order is load-bearing beyond reading: the payload is hashed to decide
/// whether to publish at all, and an unstable order would republish the whole
/// table on every pass while claiming it had changed.
fn build_controllable_rows(root: &Path, collected: &Collected, scanning: bool) -> Vec<Fields> {
    let types = crate::instruments::console_types(root, collected.keys().cloned());

    let mut out: Vec<Fields> = Vec::new();
    for (category, blocks) in collected.iter() {
        let Some(console) = types.get(category) else { continue };
        let (_headers, rows) = rows_for(category, blocks, scanning);
        for row in rows {
            let Some(prefix) = row.get("_topic_prefix").cloned() else { continue };

            // The families disagree about what "what is this called" is called:
            // a meter has a `model`, a Cast speaker a `friendly_name`, an Apple
            // TV a `device`, a printer a `printer`. Same list as
            // `instruments::first_field` asks in, because the name on this row
            // and the name on the panel it opens should be the same word.
            let device = ["model", "friendly_name", "device", "service", "printer",
                          "stream", "instance"]
                .iter()
                .find_map(|k| row.get(*k).filter(|v| !v.trim().is_empty()))
                .cloned()
                .unwrap_or_else(|| prefix.rsplit('/').next().unwrap_or("").to_string());

            let address = ["resource", "addresses", "address", "hostname", "host",
                           "source", "mac"]
                .iter()
                .find_map(|k| row.get(*k).filter(|v| !v.trim().is_empty()))
                .cloned()
                .unwrap_or_else(|| "N/A".to_string());

            out.push(Fields::from([
                ("device".to_string(), device),
                ("console".to_string(), console.clone()),
                ("family".to_string(), category.clone()),
                ("address".to_string(), address),
                (
                    "status".to_string(),
                    row.get("status").cloned().unwrap_or_else(|| "unknown".to_string()),
                ),
                (
                    "last_seen".to_string(),
                    row.get("last_seen").cloned().unwrap_or_default(),
                ),
                (
                    "_row_state".to_string(),
                    row.get("_row_state").cloned().unwrap_or_else(|| "unknown".to_string()),
                ),
                ("_topic_prefix".to_string(), prefix),
            ]));
        }
    }

    out.sort_by(|a, b| {
        let key = |r: &Fields| {
            (
                r.get("console").cloned().unwrap_or_default(),
                r.get("device").cloned().unwrap_or_default(),
                r.get("address").cloned().unwrap_or_default(),
                r.get("_topic_prefix").cloned().unwrap_or_default(),
            )
        };
        key(a).cmp(&key(b))
    });
    out
}

/// Write one panel per category. Returns how many were written.
///
/// NOTHING IS PRUNED: a category panel stays on disk after its devices stop
/// answering. There was a `prune()` here whose doc described deleting them and
/// whose body returned immediately; PLAN-343.01 deleted it and states the rule
/// here instead.
///
/// `agents` is carried alongside `collected` because an empty device table is
/// ambiguous on its own. `apkaudio-ptp` publishes `state=unavailable` with the
/// permission error in `detail` when it cannot open a socket, and publishes
/// `state=listening` when it opened one and heard nothing — two opposite
/// findings behind the same empty table. Persisting the agent's own report is
/// what lets a panel tell the reader which of the two it is looking at.
pub fn write_panels(
    root: &Path,
    collected: &Collected,
    agents: &Agents,
    scanning: bool,
) -> std::io::Result<usize> {
    // The union, not just what was discovered: an always-present category with
    // no devices still gets its (empty) panel, so its tab is there to fill in.
    let empty = Blocks::new();
    let mut categories: BTreeSet<String> = collected.keys().cloned().collect();
    categories.extend(always_present(root));

    let mut written = 0;
    for category in &categories {
        let category = category.as_str();
        let blocks = collected.get(category).unwrap_or(&empty);
        let (folder, doc_name, cat_dir) = match top_level_tab(category) {
            Some((folder, doc_name)) => {
                clear_grouped_leftover(root, category, doc_name, &categories);
                (folder, doc_name.to_string(), out_dir(root).join(folder))
            }
            None => {
                let folder = group_for(category);
                (folder, category.to_string(), out_dir(root).join(folder).join(category))
            }
        };
        std::fs::create_dir_all(&cat_dir)?;
        let (headers, rows, topic) = if category == "all_discovered" {
            let headers = vec![
                "family".to_string(),
                "subnet".to_string(),
                "device".to_string(),
                "address".to_string(),
                "port".to_string(),
                "status".to_string(),
                "last_seen".to_string(),
            ];
            let rows = build_connection_map_rows(collected, scanning);
            let topic = format!("{LIVE_TABLE_PREFIX}/ConnectionMap");
            (headers, rows, topic)
        } else {
            let (h, r) = rows_for(category, blocks, scanning);
            let t = format!("{LIVE_TABLE_PREFIX}/{category}");
            (h, r, t)
        };
        let n_rows = rows.len();
        let n_cols = headers.len();

        // The library OcaTable (libControl/text/OcaTable) — the component built
        // for exactly this: sticky header, zebra rows, row-count footer, own
        // scroll region.
        let mut blocks_out = BTreeMap::from([(
            "Devices".to_string(),
            TableBlock {
                kind: "OcaTable",
                // A panel inside the `Discovered` window does not need to say
                // "Discovered": the window is already titled with it, and the
                // OcaBin wrapping this block says it again. Written the old way
                // the word appeared twice stacked, under a window title that
                // said it a third time, above three rows of table.
                description: En::new(format!("{category} devices")),
                topic,
                headers,
                data: rows,
                snapshot_at: unix_now() as u64,
                sort: true,
            },
        )]);

        // Only when the agent actually said something. An absent block means
        // "this agent has never reported" — a third state again, and distinct
        // from a block that is present and says `unavailable`.
        if let Some(facts) = agents.get(category) {
            blocks_out.insert(
                "Agent".to_string(),
                TableBlock {
                    kind: "OcaTable",
                    description: En::new(format!(
                        "What the {category} agent reports about its own ability to look"
                    )),
                    topic: format!("APK.audio/System/Protocols/{category}/Agent"),
                    headers: AGENT_HEADERS.iter().map(|h| h.to_string()).collect(),
                    data: agent_rows(facts),
                    snapshot_at: unix_now() as u64,
                    // Insertion order is already the BTreeMap's key order;
                    // re-sorting in the widget would only re-derive it.
                    sort: false,
                },
            );
        }

        let doc = BTreeMap::from([(
            doc_name.clone(),
            TableBin {
                kind: "OcaBin",
                // `(scan snapshot)` is real information and survives the
                // rewording: it says this is a measurement of a network at a
                // moment rather than a live list. "Discovered" is not -- see
                // the OcaTable above.
                description: En::new(format!("{category} ({SCAN_SNAPSHOT})")),
                behavior: Behavior { overflow_ns: "auto" },
                blocks: blocks_out,
            },
        )]);

        write_json(&cat_dir.join(format!("{doc_name}.json")), &doc)?;
        written += 1;
        println!("[discovered-gui] wrote {folder}/{doc_name} ({n_rows} device(s), {n_cols} columns)");
    }
    Ok(written)
}

// ── Publishing ───────────────────────────────────────────────────────────────
//
// In `discovered_publishing.rs`. A child module, not a sibling: it publishes from
// this file's private constants and row builders, and `super::*` reaches them, so
// the move widened nothing. `pub use` keeps `discovered::publish_live_tables`
// spelled exactly as every caller already spells it, and the plain `use` puts
// the two private ones back in this
// scope — which is also what `discovered_tests.rs` reaches them through.
#[path = "discovered_publishing.rs"]
mod publishing;
pub use publishing::publish_live_tables;
use publishing::{device_states, watch_fingerprint};

// ── The mirror ───────────────────────────────────────────────────────────────

/// A live view of the retained discovery tree, plus a client to publish with.
#[derive(Clone)]
pub struct Mirror {
    state: Arc<Mutex<State>>,
    client: rumqttc::Client,
    root: PathBuf,
    /// Raised by the eventloop thread on every live scan-state announcement;
    /// awaited by [`Mirror::rebuild_requested`]. A `Notify` coalesces: three
    /// announcements during one build are one more build, not three.
    rebuild: Arc<tokio::sync::Notify>,
    /// `{panel key: payload}` as last retained under
    /// `instruments::present::PANELS_TOPIC_ROOT`. `None` until the first
    /// build, which loads the keys a previous run left on the broker.
    presented: Arc<Mutex<Option<BTreeMap<String, String>>>>,
}

/// Only one watcher task may run, however many scans have finished.
///
/// The orchestrator asked for a watcher after EVERY scan, so the subprocess
/// version needed an flock to stop N copies republishing identical rows and
/// narrating every change N times. In-process this is the whole of that logic.
static WATCHER_RUNNING: AtomicBool = AtomicBool::new(false);

impl Mirror {
    /// Subscribe to every agent's discovery tree and keep mirroring it.
    ///
    /// The connection lives on its own OS thread because rumqttc's sync
    /// `Connection::iter()` blocks, and this is called from inside the tokio
    /// runtime.
    pub fn spawn(root: PathBuf, host: &str, port: u16) -> Self {
        let mut opts = rumqttc::MqttOptions::new("apkaudio-discovered-gui", host, port);
        opts.set_keep_alive(Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            opts.set_credentials(username, password);
        }
        // rumqttc defaults to a 10 KB incoming limit, and an oversized packet is
        // not skipped — it kills the connection. A single Discovered table on a
        // busy bench passes 10 KB easily (this bench's dnssd rows are 28 KB), so
        // the default turned one large retained payload into a mirror that
        // silently stopped receiving. Sized for the whole retained tree instead.
        opts.set_max_packet_size(4 * 1024 * 1024, 4 * 1024 * 1024);
        // Every retained device topic on a busy bench arrives in one burst on
        // subscribe; a small queue here drops them on the floor.
        let (client, mut connection) = rumqttc::Client::new(opts, 256);

        let state = Arc::new(Mutex::new(State::default()));
        if let Ok(mut g) = state.lock() {
            load_snapshots_from_disk(&root, &mut g);
        }
        let thread_state = state.clone();
        let sub_client = client.clone();
        let rebuild = Arc::new(tokio::sync::Notify::new());
        let thread_rebuild = rebuild.clone();
        std::thread::spawn(move || {
            for notification in connection.iter() {
                match notification {
                    // Subscribing on ConnAck rather than once at startup, because
                    // rumqttc restores the SESSION on reconnect but not the
                    // SUBSCRIPTIONS. Any blip — broker restart, oversized packet,
                    // a second process stealing the client id — otherwise leaves
                    // this connected and subscribed to nothing, still holding the
                    // devices it saw before the drop. That failure is invisible:
                    // the tables keep rendering, frozen, with no error anywhere.
                    Ok(rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_))) => {
                        // Forget what the live topics are believed to hold.
                        //
                        // The publish gate suppresses a table whose digest
                        // matches what that topic already carries — which is
                        // only true while the broker still HAS it. A broker
                        // restart drops the whole retained set, and a cache that
                        // survived it would suppress exactly the republish that
                        // would refill the tables, leaving every panel empty
                        // until some device happened to change. Cheap to clear,
                        // and the worst case is one redundant round of tables.
                        if let Ok(mut g) = thread_state.lock() {
                            g.live_table_digests.clear();
                        }
                        // ONE SubscribeFilter list, not a loop of subscribe()
                        // calls. This runs on the eventloop's own thread — the
                        // thread that drains the request queue — so a burst of
                        // individual requests queues against a drainer that
                        // cannot run until the burst finishes. Fifteen of them
                        // left the last five silently unsubscribed, which shows
                        // up as two permanently missing tabs (avb and ptp) with
                        // no error anywhere. One packet cannot half-arrive.
                        // QoS 0, and that is load-bearing rather than lazy. The
                        // broker QUEUES QoS>0 messages per subscriber and drops
                        // whatever exceeds `max_queued_messages` (mosquitto
                        // defaults to 1000); the retained replay on this bench is
                        // ~1400. Subscribing at QoS 1 therefore lost several
                        // hundred retained messages with no error on either side
                        // — and what it lost was, by definition, the protocols
                        // that only ever publish retained state and never
                        // republish it. MIDI's tab was empty for exactly this
                        // reason while chatty agents like Cast looked fine.
                        //
                        // QoS 0 costs nothing here: retained state is re-sent in
                        // full on every subscribe, so the recovery for a dropped
                        // message is the reconnect that was going to happen anyway.
                        let filters = SUBSCRIPTIONS.iter().map(|f| {
                            rumqttc::SubscribeFilter::new(f.to_string(), rumqttc::QoS::AtMostOnce)
                        });
                        if let Err(e) = sub_client.subscribe_many(filters) {
                            // Never swallowed: an unsubscribed mirror still
                            // renders, just frozen and empty, so a dropped
                            // subscribe is invisible unless it is said out loud.
                            println!("⚠️  [DISCOVERED-GUI] subscribe failed: {e}");
                        }
                    }
                    Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish))) => {
                        let payload = String::from_utf8_lossy(&publish.payload).to_string();
                        // Counted here, at the socket, before any parsing can
                        // drop it — this is what separates "the message never
                        // arrived" from "it arrived and ingest made nothing of
                        // it", which look identical from a missing tab.
                        // Presence documents count as one family: their third
                        // level is a device id, which would make a line per device.
                        let arrived = if publish.topic.starts_with(presence_status::PRESENCE_ROOT) {
                            "presence".to_string()
                        } else {
                            publish.topic.split('/').nth(3).unwrap_or("?").to_string()
                        };
                        if let Ok(mut guard) = thread_state.lock() {
                            *guard.arrived.entry(arrived).or_insert(0) += 1;
                            if publish.retain {
                                guard.retained_seen += 1;
                            }
                            ingest(&mut guard, &publish.topic, &payload, publish.retain);
                        }
                        // After the ingest, so the build this wakes already
                        // reads the state the announcement set.
                        if announces_a_rebuild(&publish.topic, publish.retain) {
                            thread_rebuild.notify_one();
                        }
                    }
                    Err(e) => {
                        // The eventloop reconnects on its own; log once per blip
                        // rather than spinning silently.
                        println!("⚠️  [DISCOVERED-GUI] mirror connection: {e}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                    _ => {}
                }
            }
        });

        Self { state, client, root, rebuild, presented: Arc::new(Mutex::new(None)) }
    }

    /// Wait for the next live scan-state announcement (see
    /// [`announces_a_rebuild`]). One that arrived while nobody was waiting is
    /// kept, so a build in progress does not lose the next request.
    pub async fn rebuild_requested(&self) {
        self.rebuild.notified().await;
    }

    /// A snapshot of the collected tree and the current scan state.
    fn snapshot(&self) -> (Collected, Agents, bool) {
        match self.state.lock() {
            Ok(g) => {
                let mut collected = g.collected.clone();
                presence_status::fold(&mut collected, &g);
                (collected, g.agents.clone(), g.scanning)
            }
            Err(_) => (Collected::new(), Agents::new(), false),
        }
    }

    /// `build()` off the async runtime.
    ///
    /// The build writes a tree of files and waits out an interpreter, which is
    /// long enough to matter: called directly from the scan task it would hold a
    /// tokio worker thread for the whole of it. Awaited rather than detached, so
    /// the two builds a scan performs cannot overlap and race on `Gui_Frames`.
    pub async fn build_async(&self) {
        let mirror = self.clone();
        let _ = tokio::task::spawn_blocking(move || mirror.build()).await;
    }

    /// Rebuild every panel file, then seed the live topics.
    ///
    /// Fire-and-forget by contract: a failed regeneration must never abort a
    /// scan, so every error is reported and swallowed.
    pub fn build(&self) {
        let (collected, agents, scanning) = self.snapshot();
        let devices: usize = collected.values().map(|b| b.len()).sum();

        // What the socket actually delivered, per protocol. Worth a line on every
        // build: a protocol missing from here has a subscription problem, one
        // present here but absent from the panels below has a parsing problem,
        // and without it those two look identical — a tab that is simply not
        // there. Diagnosing exactly that took considerably longer than printing
        // it would have.
        if let Ok(guard) = self.state.lock() {
            let arrived: Vec<String> =
                guard.arrived.iter().map(|(p, n)| format!("{p}={n}")).collect();
            println!("[discovered-gui] received by protocol: {}", arrived.join(" "));
        }

        let written = match write_panels(&self.root, &collected, &agents, scanning) {
            Ok(n) => n,
            Err(e) => {
                println!("⚠️  [DISCOVERED-GUI] panel write failed: {e}");
                return;
            }
        };
        if let Err(e) = write_scan_panel(&self.root, &collected, devices, scanning) {
            println!("⚠️  [DISCOVERED-GUI] scan panel write failed: {e}");
        }

        // One control surface per discovered instrument, stamped from the
        // backend template library. Runs from the map just collected rather than
        // re-reading the bus, and in-process rather than as a second writer, so
        // it cannot race the panel tree this just wrote.
        let instruments = crate::instruments::devices_from_collected(&self.root, &collected);
        let (panels, built) = crate::instruments::build(&self.root, &instruments);
        println!("[discovered-gui] instrument panels: {built} device(s), {panels} file(s)");

        // And each device presents it: the stamped folders are this node's
        // working copy, and the bus is how the panel reaches a browser. Only
        // what changed goes out; a device whose folder was pruned has its
        // retained panel emptied, so its tab leaves every shell at once.
        if let Ok(mut presented) = self.presented.lock() {
            let (sent, cleared) =
                crate::instruments::present::present(&self.client, &self.root, &mut presented);
            println!("[discovered-gui] presented {sent} panel(s), cleared {cleared} \
                      -> {}/<device>", crate::instruments::present::PANELS_TOPIC_ROOT);
        }

        // The static /api fallbacks are deliberately NOT refreshed here. They are
        // committed files — tree.json alone is 2.5 MB — so writing them on every
        // scan would leave the working tree permanently dirty and bury real edits
        // under a regenerated snapshot. `--write-api-snapshot` does it on demand.

        // Seed the live topics too, so a panel written now has rows the instant
        // it loads rather than waiting for the watcher's first change.
        publish_live_tables(&self.client, &self.root, &collected, &agents, scanning, &self.state);

        // Drop the retained `<category>/config` leftovers. MQTT deletes retained
        // state by publishing an empty payload to the exact topic.
        let stale: Vec<String> = self
            .state
            .lock()
            .map(|mut g| std::mem::take(&mut g.stale_gui_config).into_iter().collect())
            .unwrap_or_default();
        for topic in &stale {
            let _ = publishing::client_publish_empty(&self.client, topic);
        }
        if !stale.is_empty() {
            println!("[discovered-gui] cleared {} stale /config topic(s)", stale.len());
        }

        if written == 0 {
            println!("[discovered-gui] no retained discovery topics found — only the scan panel written");
        }
    }

    /// Republish rows whenever the retained tree changes.
    ///
    /// Publish-only on purpose. `build()` owns the panel FILES; two writers would
    /// race, and only a new category or column actually requires a file rewrite.
    /// Rows change constantly and are exactly what this keeps live.
    ///
    /// Republishing only on change keeps an idle bench quiet: PTP alone would
    /// otherwise put a full table on the bus every couple of seconds forever.
    pub fn spawn_watcher(&self) {
        if WATCHER_RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let mirror = self.clone();
        tokio::spawn(async move {
            println!("[discovered-gui] watching — live rows -> {LIVE_TABLE_PREFIX}/<category>");
            let mut last: Option<String> = None;
            loop {
                // Ten seconds, not two. The tables are retained state, not a
                // stream: the cost of noticing a change late is one tick of
                // staleness, and the cost of looking constantly was five passes
                // a second-and-a-half over a bench where 1,047 of 1,066 topics
                // had nothing to say for a full minute.
                tokio::time::sleep(Duration::from_secs(10)).await;
                let (collected, agents, scanning) = mirror.snapshot();
                // Row STATE is time-dependent, not just content-dependent: a
                // device goes stale because the clock moved, with no new message
                // to change the fingerprint. Folding the states in is what makes
                // the table turn amber on its own.
                let current = device_states(&collected, scanning);
                let fingerprint = watch_fingerprint(&collected, &agents, &current);
                if fingerprint.is_some() && fingerprint == last {
                    continue;
                }
                last = fingerprint;
                let n = publish_live_tables(&mirror.client, &mirror.root, &collected, &agents, scanning, &mirror.state);
                println!("[discovered-gui] live update: {n} table(s)");
            }
        });
    }

    /// Wait for the broker's retained replay to finish.
    ///
    /// Not a fixed sleep. Retained state arrives as one burst on subscribe, and
    /// on a populated bench that burst is thousands of messages — the five
    /// seconds this replaces covered maybe half of it. Building against half a
    /// mirror does not merely write partial tables: `prune` deletes every
    /// category that has not arrived yet, so a short wait silently destroys
    /// tabs for hardware that is sitting right there.
    ///
    /// Quiescence is measured on RETAINED publishes only. Live traffic never
    /// stops — this bench pushes thousands of Cast and DNS-SD updates a minute —
    /// so waiting for the socket as a whole to go quiet would always run to the
    /// cap. The replay, by contrast, ends.
    pub async fn settle(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(MAX_SETTLE_SECONDS);
        let mut last = usize::MAX;
        loop {
            tokio::time::sleep(Duration::from_millis(QUIET_MS)).await;
            let seen = self.state.lock().map(|g| g.retained_seen).unwrap_or(0);
            if seen == last {
                return;
            }
            if std::time::Instant::now() >= deadline {
                println!(
                    "⚠️  [DISCOVERED-GUI] retained replay still arriving after {MAX_SETTLE_SECONDS}s ({seen} messages) — building anyway"
                );
                return;
            }
            last = seen;
        }
    }
}

#[cfg(test)]
#[path = "discovered_tests.rs"]
mod tests;
