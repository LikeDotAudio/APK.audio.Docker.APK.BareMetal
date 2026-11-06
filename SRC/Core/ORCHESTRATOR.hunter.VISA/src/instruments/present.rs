// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Every device presents its own panel — retained, on the bus.
//!
//! `build_into` binds each discovered device to its family's template
//! (`INSTRUMENTS/INSTRUMENT.<Family>/gui/`) and stamps the result into this
//! node's frame trees. Those trees used to reach a browser only by being
//! COMMITTED to the thin client — 151 device folders under `7_Device_Consoles`,
//! a bench of them under `1_Instruments/left_100`, and a 2 MB snapshot of each —
//! so a meter that left the bench kept its tab until somebody regenerated and
//! committed hundreds of files.
//!
//! Now the stamped folders are this node's working copy and nothing more. After
//! every build, each device's panel is published RETAINED at
//!
//! ```text
//! APK.audio/System/Gui/Panels/<key>
//! { "key", "folder", "device": {type, model, resource, write_topic, serial},
//!   "placements": [ { "at": "Device_Consoles",   "frames": [{path, content}, …] },
//!                   { "at": "Instruments/4_DMM", "frames": [ … ] } ] }
//! ```
//!
//! and a device whose folder was pruned has its topic emptied — which is how
//! MQTT deletes a retained message, and how the device's tab leaves every shell
//! at once. The shell grafts these into any frames display whose display.json
//! names `"panels"` (OS/Apps/Frames/bus-panels).
//!
//! Only CHANGED panels are republished: the payload's text is the fingerprint,
//! so an idle bench puts nothing on the wire. What has been published is kept
//! in `PRESENTED_LEDGER` (the node's state directory, else beside the trees), so
//! a restarted node still knows which retained topics are its own to clear.
//!
//! The Discovered tabs ride the same pass (`discovered::presented`,
//! PLAN-3427.01): every panel this node writes is on the bus, and the files are
//! read by nobody else.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::{tree_root, CONSOLE_TREE, INSTRUMENT_TREE, STAMP};

/// Where every device panel is retained. The shell's
/// `OS.PANELS_TOPIC_ROOT` must say the same.
pub const PANELS_TOPIC_ROOT: &str = apkaudio_contracts::topics::GUI_PANELS_ROOT;

/// The keys this node has published, so a restart can clear the ones whose
/// device went while it was down.
const PRESENTED_LEDGER: &str = ".presented-panels.json";

/// A tree this module presents, and the placement name the shell matches a
/// display's `"panels"` against.
const TREES: [(&str, &str); 2] = [(CONSOLE_TREE, "Device_Consoles"), (INSTRUMENT_TREE, "Instruments")];

/// `{key: payload}` for every stamped device folder under `root`'s trees.
///
/// A device stamped into both trees is ONE key with two placements. The key is
/// the device folder's own name — its slug — which is what the flat console
/// tree already holds; a stamped folder that is only in the bench tree (a group
/// view such as `4_DMM/0_Bank_All`) is keyed by its path with `/` as `__`,
/// because two families each have a `0_Bank_All` and a topic segment holds no
/// `/`.
pub fn panel_documents(root: &Path) -> BTreeMap<String, Value> {
    let mut stamped: Vec<(&str, String, PathBuf)> = Vec::new();
    for (tree, at) in TREES {
        let out = tree_root(root, tree);
        for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
            if !entry.file_type().is_dir() || !entry.path().join(STAMP).is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(&out) else { continue };
            let rel = rel.to_string_lossy().replace('\\', "/");
            stamped.push((at, rel, entry.path().to_path_buf()));
        }
    }

    let consoles: BTreeSet<String> = stamped
        .iter()
        .filter(|(at, _, _)| *at == "Device_Consoles")
        .map(|(_, rel, _)| rel.clone())
        .collect();

    // The manifests' generated `bim` keys: which BIM part each device type / model is
    // (ROAD-3565, owner ruling 2026-11-05 — the panel names its part).
    let manifest = super::library::read_manifest(root).unwrap_or(Value::Null);
    let mut documents: BTreeMap<String, Value> = BTreeMap::new();
    for (at, rel, directory) in stamped {
        let (parent, folder) = match rel.rsplit_once('/') {
            Some((parent, leaf)) => (parent.to_string(), leaf.to_string()),
            None => (String::new(), rel.clone()),
        };
        let key = if at == "Device_Consoles" || consoles.contains(&folder) {
            folder.clone()
        } else {
            rel.replace('/', "__")
        };
        let placement = json!({
            "at": if parent.is_empty() { at.to_string() } else { format!("{at}/{parent}") },
            "frames": frames_in(&directory),
        });
        let document = documents.entry(key.clone()).or_insert_with(|| {
            json!({
                "key": key,
                "folder": folder,
                "device": with_part(read_stamp(&directory), &manifest),
                "placements": [],
            })
        });
        if let Some(list) = document.get_mut("placements").and_then(Value::as_array_mut) {
            list.push(placement);
        }
    }
    documents
}

/// Every panel this node presents this pass, `{key: payload}`, each one signed
/// with this node's presenter id (`super::orphans`) so a later run — or a run
/// whose ledger was lost — can tell its own retained panels from another node's.
pub fn all_documents(root: &Path) -> BTreeMap<String, Value> {
    let mut documents = panel_documents(root);
    // And the Discovered tabs, the other panels this node writes (PLAN-3427.01).
    // Their keys all start `Discovered-`, which no device folder's slug does.
    documents.extend(crate::discovered::presented::panel_documents(root));
    // And every ESP32 board whose heartbeat says online, from the DATA.ESP32
    // manifests (`esp32.rs`). Keys start `ESP32-`; a board gone is a key gone,
    // which the loop below clears like any other.
    documents.extend(super::esp32::panel_documents());
    let me = super::orphans::presenter_id(root);
    for document in documents.values_mut() {
        if let Some(map) = document.as_object_mut() {
            map.insert(super::orphans::PRESENTER_FIELD.to_string(), Value::String(me.clone()));
        }
    }
    documents
}

/// Publish what changed, clear what went. Returns `(published, cleared)`.
///
/// `ledger` is `{key: payload text}` for what is on the broker now; it is
/// loaded from disk the first time and written back after every pass.
pub fn present(
    client: &rumqttc::Client,
    root: &Path,
    ledger: &mut Option<BTreeMap<String, String>>,
) -> (usize, usize) {
    let ledger = ledger.get_or_insert_with(|| load_ledger(root));
    let documents = all_documents(root);
    let (mut published, mut cleared) = (0, 0);

    for (key, document) in &documents {
        let Ok(text) = serde_json::to_string(document) else { continue };
        if ledger.get(key) == Some(&text) {
            continue;
        }
        let topic = panel_topic(key);
        match client.publish(topic.as_str(), rumqttc::QoS::AtLeastOnce, true, text.clone().into_bytes()) {
            Ok(()) => {
                ledger.insert(key.clone(), text);
                published += 1;
            }
            Err(e) => println!("⚠️  [instrument-gui] could not present {key}: {e}"),
        }
    }

    let gone: Vec<String> = ledger.keys().filter(|k| !documents.contains_key(*k)).cloned().collect();
    for key in gone {
        let topic = panel_topic(&key);
        if client.publish(topic.as_str(), rumqttc::QoS::AtLeastOnce, true, Vec::<u8>::new()).is_ok() {
            ledger.remove(&key);
            cleared += 1;
        }
    }

    save_ledger(root, ledger);
    (published, cleared)
}

/// The contract's `gui_panels` topic for `key`. A VISA slug may carry a `.`
/// (`device_slug` keeps them), which MQTT accepts and the contract's segment
/// rule does not; such a key keeps the topic it has always had, under the
/// contract's own root, rather than losing its panel.
pub(super) fn panel_topic(key: &str) -> String {
    apkaudio_contracts::topics::gui_panels(key).unwrap_or_else(|_| format!("{PANELS_TOPIC_ROOT}/{key}"))
}

/// Every `.json` under a device folder, as `{path, content}` relative to it, in
/// the order the server's walk would list them — numeric prefixes numerically,
/// so `10_x` follows `9_x` rather than `1_x`.
fn frames_in(directory: &Path) -> Vec<Value> {
    let mut files: Vec<(String, PathBuf)> = walkdir::WalkDir::new(directory)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| e.path().extension().map_or(false, |x| x == "json"))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(directory).ok()?.to_string_lossy().replace('\\', "/");
            Some((rel, e.path().to_path_buf()))
        })
        .collect();
    files.sort_by(|a, b| natural_key(&a.0).cmp(&natural_key(&b.0)));
    files
        .into_iter()
        .filter_map(|(rel, path)| {
            let body = std::fs::read_to_string(&path).ok()?;
            let content: Value = serde_json::from_str(&body).ok()?;
            Some(json!({ "path": rel, "content": content }))
        })
        .collect()
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Chunk {
    Number(u64),
    Text(String),
}

fn natural_key(text: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut digits = String::new();
    let mut letters = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            if !letters.is_empty() {
                out.push(Chunk::Text(std::mem::take(&mut letters).to_lowercase()));
            }
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push(Chunk::Number(std::mem::take(&mut digits).parse().unwrap_or(u64::MAX)));
            }
            letters.push(c);
        }
    }
    if !digits.is_empty() {
        out.push(Chunk::Number(digits.parse().unwrap_or(u64::MAX)));
    }
    if !letters.is_empty() {
        out.push(Chunk::Text(letters.to_lowercase()));
    }
    out
}

/// A model folded the way the BIM generator keys it: lower case, letters and digits only.
pub(crate) fn fold_model(model: &str) -> String {
    model.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// The stamp's device section with its BIM part, when the family's manifest entry names one:
/// the model's own part (`bim.models`), else the family's protocol part (`bim.part`). A
/// reader fetches the part's protocols and roles from `/api/bim/parts/<id>`.
pub(crate) fn with_part(mut device: Value, manifest: &Value) -> Value {
    let itype = device.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
    let model = device.get("model").and_then(Value::as_str).unwrap_or_default().to_string();
    let bim = manifest.get(&itype).and_then(|e| e.get("bim"));
    let part = bim
        .and_then(|b| b.get("models"))
        .and_then(|m| m.get(fold_model(&model)))
        .or_else(|| bim.and_then(|b| b.get("part")))
        .and_then(Value::as_str)
        .map(str::to_string);
    if let (Some(part), Some(map)) = (part, device.as_object_mut()) {
        map.insert("part".to_string(), Value::String(part));
    }
    device
}

fn read_stamp(directory: &Path) -> Value {
    std::fs::read_to_string(directory.join(STAMP))
        .ok()
        .and_then(|body| serde_json::from_str(&body).ok())
        .unwrap_or(Value::Null)
}

/// The node's state directory, when it has one (`APK_STATE_DIRECTORY`, set in
/// the image to the `baremetal-state` volume).
const STATE_DIRECTORY_ENV: &str = "APK_STATE_DIRECTORY";

/// Where the ledger lives: the node's STATE directory when it has one, so it
/// outlives a recreate — the panel tree beside it is a scratch working copy
/// since the `gui-frames` volume went (PLAN-3427.01), and a ledger lost with it
/// would leave a device that left while the node was down retained for ever.
/// Beside the trees otherwise (a checkout run's scratch directory, the tests).
pub(super) fn ledger_path(root: &Path) -> PathBuf {
    match std::env::var(STATE_DIRECTORY_ENV) {
        Ok(dir) if !dir.trim().is_empty() => PathBuf::from(dir.trim()).join(PRESENTED_LEDGER.trim_start_matches('.')),
        _ => crate::frontend_root(root).join("Gui_Frames").join(PRESENTED_LEDGER),
    }
}

/// Only the KEYS survive a restart — the payloads are re-read from the trees —
/// so a reloaded ledger republishes every panel once and clears the rest.
fn load_ledger(root: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(ledger_path(root))
        .ok()
        .and_then(|body| serde_json::from_str::<Vec<String>>(&body).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|key| (key, String::new()))
        .collect()
}

fn save_ledger(root: &Path, ledger: &BTreeMap<String, String>) {
    let keys: Vec<&String> = ledger.keys().collect();
    let path = ledger_path(root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(body) = serde_json::to_string_pretty(&keys) {
        if let Err(e) = std::fs::write(&path, body) {
            println!("⚠️  [instrument-gui] could not write {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_presented_device_names_its_bim_part() {
        let manifest = json!({"DMM": {"bim": {"models": {"34401a": "keysight/34401a"}}},
                              "sap": {"bim": {"part": "protocol/sap"}}});
        let dmm = with_part(json!({"type": "DMM", "model": "34401A"}), &manifest);
        assert_eq!(dmm["part"], "keysight/34401a");
        assert_eq!(with_part(json!({"type": "sap", "model": "Desk preMO"}), &manifest)["part"], "protocol/sap");
        assert!(with_part(json!({"type": "Load", "model": "6060B"}), &manifest).get("part").is_none());
    }

    fn stamp(dir: &Path, body: Value) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(STAMP), body.to_string()).unwrap();
    }

    #[test]
    fn a_device_in_both_trees_is_one_key_with_two_placements() {
        let root = std::env::temp_dir().join(format!("oa-present-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let trees = crate::frontend_root(&root).join("Gui_Frames");
        let console = trees.join("7_Device_Consoles/34401A_GPIB0-22");
        let bench = trees.join("1_Instruments/left_100/4_DMM/34401A_GPIB0-22");
        let group = trees.join("1_Instruments/left_100/4_DMM/0_Bank_All");
        for (dir, name) in [(&console, "a"), (&bench, "b")] {
            stamp(dir, json!({"type": "DMM", "model": "34401A"}));
            std::fs::create_dir_all(dir.join("10_Setup")).unwrap();
            std::fs::create_dir_all(dir.join("2_Measure")).unwrap();
            std::fs::write(dir.join("10_Setup/x.json"), format!("{{\"{name}\":1}}")).unwrap();
            std::fs::write(dir.join("2_Measure/y.json"), "{}").unwrap();
        }
        stamp(&group, json!({}));
        std::fs::write(group.join("bank.json"), "{}").unwrap();

        let docs = panel_documents(&root);
        assert_eq!(docs.len(), 2, "{docs:#?}");

        let meter = &docs["34401A_GPIB0-22"];
        let at: Vec<&str> = meter["placements"].as_array().unwrap().iter()
            .map(|p| p["at"].as_str().unwrap()).collect();
        assert_eq!(at, ["Device_Consoles", "Instruments/4_DMM"], "the bench tree's own root is not a placement");
        let paths: Vec<&str> = meter["placements"][0]["frames"].as_array().unwrap().iter()
            .map(|f| f["path"].as_str().unwrap()).collect();
        assert_eq!(paths, ["2_Measure/y.json", "10_Setup/x.json"], "numeric prefixes sort numerically");
        assert_eq!(meter["device"]["model"], "34401A");

        let bank = &docs["4_DMM__0_Bank_All"];
        assert_eq!(bank["folder"], "0_Bank_All");
        assert_eq!(bank["placements"][0]["at"], "Instruments/4_DMM");
        let _ = std::fs::remove_dir_all(&root);
    }
}
