// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! ESP32 nodes present their panel too (house rule: devices present their own
//! panel, retained at `Gui/Panels/<device>`).
//!
//! The board (FIRMWARE/ESP32_Beskar2d2) publishes RETAINED telemetry under
//! `APK.audio/System/BareMetal/ESP32/<MAC without colons>/…` and its liveness
//! at `…/<node>/identity/heartbeat` — rows `[{"node","key","value",…}]` with
//! `status` = `online`, and the same row `offline` as its Last Will. The firmware
//! has no room for panels, and DATA.ESP32 already DESCRIBES every module it
//! publishes: one `OcaBin` manifest per module, its tables' `topic` written with
//! a `{node}` placeholder. So this node does the presenting: for every board
//! whose heartbeat says `online`, the manifests of the modules the firmware
//! actually publishes (`"phase": "live"`, plus the `ESP32.json` overview), with
//! `{node}` filled in, are one panel document at `Gui/Panels/ESP32-<node>`.
//! A board that goes `offline` (or whose heartbeat is cleared) leaves the
//! document set, and `present` empties its retained topic — its tab leaves
//! every shell at once.
//!
//! Must not: invent a module. A manifest that is not `live` describes something
//! the firmware does not publish, and a panel bound to a topic nobody writes is
//! a tab of permanently empty tables.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde_json::{json, Value};

/// The board family's target under `System/BareMetal`.
pub const TARGET: &str = "ESP32";
/// The heartbeat module, relative to a node (firmware `BUS_MODULE_HEARTBEAT`).
pub const HEARTBEAT_MODULE: &str = "identity/heartbeat";
/// Panel keys start with this, which no instrument slug or `Discovered-` tab does.
pub const KEY_PREFIX: &str = "ESP32-";
/// Where the image stages the DATA.ESP32 manifests (Dockerfile); overridable.
pub const MANIFESTS_ENV: &str = "APK_ESP32_MANIFESTS";
const IMAGE_MANIFESTS: &str = "/app/Data/DATA.ESP32";

/// `APK.audio/System/BareMetal/ESP32`, from the contract's `bareMetal` builder.
pub static ROOT: LazyLock<String> = LazyLock::new(|| {
    apkaudio_contracts::topics::baremetal(TARGET, &[]).expect("`ESP32` is a segment")
});

/// The mirror's subscription: every board's heartbeat.
pub static HEARTBEAT_SUBSCRIPTION: LazyLock<String> =
    LazyLock::new(|| format!("{}/+/{HEARTBEAT_MODULE}", *ROOT));

/// `{node: online}` as the heartbeats last said.
static NODES: LazyLock<Mutex<BTreeMap<String, bool>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// The node a heartbeat topic is for, or None for any other topic.
pub fn heartbeat_node(topic: &str) -> Option<&str> {
    let rest = topic.strip_prefix(ROOT.as_str())?.strip_prefix('/')?;
    let node = rest.strip_suffix(HEARTBEAT_MODULE)?.strip_suffix('/')?;
    (!node.is_empty() && !node.contains('/')).then_some(node)
}

/// `Some(true)` for a heartbeat whose `status` row says `online`, `Some(false)`
/// for `offline` or an emptied (retracted) topic, None when it says neither.
pub fn heartbeat_online(payload: &str) -> Option<bool> {
    if payload.trim().is_empty() {
        return Some(false);
    }
    let rows: Value = serde_json::from_str(payload).ok()?;
    let status = rows
        .as_array()?
        .iter()
        .find(|row| row.get("key").and_then(Value::as_str) == Some("status"))?
        .get("value")?
        .as_str()?;
    match status {
        "online" => Some(true),
        "offline" => Some(false),
        _ => None,
    }
}

/// Fold one message in. True when a board's liveness CHANGED — the caller
/// then asks for a rebuild, which is what presents (or clears) its panel.
pub fn observe(topic: &str, payload: &str) -> bool {
    let Some(node) = heartbeat_node(topic) else { return false };
    let Some(online) = heartbeat_online(payload) else { return false };
    let Ok(mut nodes) = NODES.lock() else { return false };
    nodes.insert(node.to_string(), online) != Some(online)
}

fn online_nodes() -> Vec<String> {
    NODES
        .lock()
        .map(|nodes| nodes.iter().filter(|(_, up)| **up).map(|(n, _)| n.clone()).collect())
        .unwrap_or_default()
}

/// Where the DATA.ESP32 manifests are: the env override, the image's staged
/// copy, else the checkout this binary was built from.
pub fn manifests_directory() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var(MANIFESTS_ENV) {
        if !dir.trim().is_empty() {
            return Some(PathBuf::from(dir.trim()));
        }
    }
    let image = PathBuf::from(IMAGE_MANIFESTS);
    if image.is_dir() {
        return Some(image);
    }
    let checkout = crate::compiled_repository_root()?.join("PODS/POD.THICK/DATA/DATA.ESP32/SRC");
    checkout.is_dir().then_some(checkout)
}

/// `(relative path, text)` of the overview and every `live` module manifest,
/// in path order. `target/` (a build of the crate) is never read.
pub fn live_manifests(directory: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = walkdir::WalkDir::new(directory)
        .into_iter()
        .filter_entry(|e| e.file_name() != "target")
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(directory).ok()?.to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(e.path()).ok()?;
            let doc: Value = serde_json::from_str(&text).ok()?;
            let bin = doc.as_object()?.values().next()?;
            let live = bin.get("phase").and_then(Value::as_str) == Some("live");
            (live || rel == "ESP32.json").then_some((rel, text))
        })
        .collect();
    out.sort();
    out
}

/// One board's panel document, in the shape `present` publishes.
pub fn panel_document(node: &str, manifests: &[(String, String)]) -> Value {
    let key = format!("{KEY_PREFIX}{node}");
    let frames: Vec<Value> = manifests
        .iter()
        .filter_map(|(path, text)| {
            let content: Value = serde_json::from_str(&text.replace("{node}", node)).ok()?;
            Some(json!({ "path": path, "content": content }))
        })
        .collect();
    json!({
        "key": key,
        "folder": key,
        "device": {
            "type": TARGET,
            "model": "ESP32",
            "node": node,
            "topic": format!("{}/{node}", *ROOT),
        },
        "placements": [ { "at": "Device_Consoles", "frames": frames } ],
    })
}

/// `{key: document}` for every board online now; empty when the manifests
/// cannot be found (said once, in the log).
pub fn panel_documents() -> BTreeMap<String, Value> {
    let nodes = online_nodes();
    if nodes.is_empty() {
        return BTreeMap::new();
    }
    let Some(directory) = manifests_directory() else {
        println!("⚠️  [esp32] {} board(s) online but no DATA.ESP32 manifests ({MANIFESTS_ENV}); no panel", nodes.len());
        return BTreeMap::new();
    };
    let manifests = live_manifests(&directory);
    nodes
        .into_iter()
        .map(|node| (format!("{KEY_PREFIX}{node}"), panel_document(&node, &manifests)))
        .collect()
}

#[cfg(test)]
#[path = "esp32_tests.rs"]
mod tests;
