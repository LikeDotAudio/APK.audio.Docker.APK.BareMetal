// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Per-device instrument panels — one control surface per discovered instrument.
//!
//! The Rust port of `build_instrument_panels.py`. Authored panels live in
//! `Instruments/`, alongside each model's KOMAND vocabulary — a control surface
//! and the commands behind it are two halves of one declaration. This module
//! stamps ONE INSTANCE PER DISCOVERED DEVICE into the frontend tree: eight
//! 34401As on the bench become eight tabs, each bound to its own VISA resource,
//! rather than one hand-placed tab bound to no instrument in particular.
//!
//! An instrument type is TWO authored files and no folders:
//!
//! ```text
//! <Type>/<Type>.json     the instrument      — stamped once per device
//! <Type>/<Type>_N.json   N of the instrument — the block that repeats
//! ```
//!
//! A device panel's sub-tab structure comes from the instrument file's
//! top-level keys, so the tree the author edits is flat and the tree the UI
//! renders is not. That makes key ORDER load-bearing throughout this module —
//! see the `preserve_order` note in Cargo.toml.
//!
//! Generated output is data, and pruned when a device disappears. It is NOT
//! gitignored: 394 files under `7_Device_Consoles` alone are tracked, across
//! 151 stamped device folders. So a layout change here lands as a diff of
//! hundreds of generated files, and the tree on disk must be rebuilt in the
//! same commit as the code that changes its shape — the display reads
//! `APK:OS/system/trees/<display>.json`, written by
//! `.apk.scripts/build_os_manifests.py` and not by a scan.
//!
//! THAT REBUILD DOES NOT NEED A BROKER. `build` is a pure function of its
//! `&[Device]` slice — it holds no client and reads no bus; only its production
//! caller (`Discovered::build()`) needs MQTT. And the slice is already on disk:
//! `write_stamp` records all four `Device` fields into every generated folder's
//! `STAMP`, so the tree is its own device list. `devices_from_stamps` reads it
//! back and `rebuild_from_stamps` — reached as `--rebuild-consoles` — calls
//! `build` with it and never constructs a `Mirror`. Use that to land a template
//! change with the rig down (PLAN-566.01); it refuses an empty walk, because
//! `prune` would take the tree with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::discovered::{Collected, Fields};
mod panel_template;
mod panels;
mod repeat;
mod scpi;

// The roster, carved out under PLAN-343.01 — a CHILD module; see its header.
#[path = "roster.rs"]
mod roster;
use roster::{merge_roster, roster_path};

pub(crate) use panels::{build_group_panels, instantiate, prune, read_panel, write_stamp};
pub(crate) use repeat::bank_names;
pub(crate) use scpi::komand_scpi;

use panel_template::{
    apply_domains, bind_control, bind_node, bind_readout, bind_state,
    chunk, prune_unbindable, repeat_channels, substitute, with_komand_names,
};

/// The topic root every VISA instrument's Write topic starts with.
const VISA_TOPIC_ROOT: &str = "APK.audio/System/Protocols/visa/";

/// Marker file identifying a generated device folder.
const STAMP: &str = ".generated-by-apkaudio";

/// One discovered instrument, as the builder needs it.
#[derive(Clone, Debug)]
pub struct Device {
    pub dtype: String,
    pub model: String,
    pub resource: String,
    pub write_topic: String,
    pub serial: String,
}

/// Every root a family's authored files may live under, VISA bench first.
const MAX_TEMPLATE_DEPTH: usize = 3;

fn template_roots(root: &Path) -> Vec<PathBuf> {
    fn crates_in(directory: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            if path.join("gui").is_dir() {
                out.push(path);
                continue;
            }
            if depth + 1 < MAX_TEMPLATE_DEPTH {
                crates_in(&path, depth + 1, out);
            }
        }
    }

    let mut roots = vec![crate::library_root(root)];
    let mut crates: Vec<PathBuf> = Vec::new();
    crates_in(&crate::baremetal_root(root), 0, &mut crates);
    crates.sort();
    roots.extend(crates.into_iter().map(|c| c.join("gui")));
    roots
}

/// Where a family's own files are, or None if no root declares it.
fn template_root_for(root: &Path, itype: &str) -> Option<PathBuf> {
    template_roots(root).into_iter().find(|r| r.join(itype).is_dir())
}

/// Every family declaration, merged across the roots in `template_roots` order.
fn read_manifest(root: &Path) -> Option<Value> {
    let mut merged = serde_json::Map::new();
    for base in template_roots(root) {
        let Some(Value::Object(entries)) = read_panel(&base.join("manifest.json")) else { continue };
        for (key, value) in entries {
            if key.starts_with('_') { continue }
            merged.entry(key).or_insert(value);
        }
    }
    (!merged.is_empty()).then(|| Value::Object(merged))
}

fn komand_root(root: &Path) -> PathBuf {
    crate::library_root(root)
}

/// Output root for by-type instrument panels: the Instruments tab.
fn out_root(root: &Path) -> PathBuf {
    tree_root(root, INSTRUMENT_TREE)
}

/// The frame tree the bench's own panels are written into.
const INSTRUMENT_TREE: &str = "1_Instruments/left_100";

/// The frame tree behind the Device Consoles display — ONE TAB PER DEVICE.
const CONSOLE_TREE: &str = "7_Device_Consoles";

fn tree_root(root: &Path, tree: &str) -> PathBuf {
    let mut path = crate::frontend_root(root).join("Gui_Frames");
    for segment in tree.split('/') {
        path = path.join(segment);
    }
    path
}

fn slot_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)gpib\d+,(\d+),(\d+)").unwrap())
}

fn chassis_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(gpib\d+,\d+),\d+").unwrap())
}

// ── Instrument facts ─────────────────────────────────────────────────────────

/// What each model IS, from `Instruments/<Family>/<Model>/model.json`.
fn load_capabilities(root: &Path) -> HashMap<String, Value> {
    let mut caps = HashMap::new();
    let komand = komand_root(root);
    let Ok(families) = std::fs::read_dir(&komand) else {
        return caps;
    };
    let mut families: Vec<_> = families.flatten().map(|e| e.path()).collect();
    families.sort();
    for family in families {
        let Ok(models) = std::fs::read_dir(&family) else {
            continue;
        };
        let mut models: Vec<_> = models.flatten().map(|e| e.path()).collect();
        models.sort();
        for model_directory in models {
            let Some(path) = std::fs::read_dir(&model_directory).ok().and_then(|rd| {
                let mut hits: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().map_or(false, |e| e == "gui"))
                    .collect();
                hits.sort();
                hits.into_iter().next()
            }) else {
                continue;
            };
            let Some(dir_name) = model_directory.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let key = dir_name.splitn(2, '_').last().unwrap_or(dir_name).to_string();
            if let Ok(body) = std::fs::read_to_string(&path) {
                if let Ok(value) = serde_json::from_str::<Value>(&body) {
                    caps.entry(key).or_insert(with_komand_names(value, &model_directory));
                }
            }
        }
    }
    caps
}

/// An instrument that is wired to the bench but cannot be discovered.
pub struct Declared {
    pub dtype: String,
    pub model: String,
    pub manufacturer: String,
    pub notes: String,
    pub resource: String,
    pub listen_only: bool,
    pub on_connect: Vec<String>,
}

/// Instruments declared in their own capability sheet rather than found.
pub fn declared_devices(root: &Path) -> Vec<Declared> {
    let mut out = Vec::new();
    for (model, caps) in load_capabilities(root) {
        let Some(d) = caps.get("declared") else { continue };
        let Some(resource) = d.get("resource").and_then(|r| r.as_str()) else {
            println!("[instrument-gui] {model} declares itself with no resource — skipped");
            continue;
        };
        let Some(dtype) = caps.get("type").and_then(|t| t.as_str()) else {
            println!("[instrument-gui] {model} is declared but names no type — skipped");
            continue;
        };
        let on_connect = d
            .get("on_connect")
            .and_then(|v| v.as_array())
            .map(|names| {
                names.iter().filter_map(|n| n.as_str()).filter_map(|name| {
                    match komand_scpi(root, &model, name) {
                        Some(scpi) => Some(scpi),
                        None => {
                            println!("[instrument-gui] {model} names '{name}' on connect, \
                                      and its KOMAND table has no such command — skipped");
                            None
                        }
                    }
                }).collect()
            })
            .unwrap_or_default();

        out.push(Declared {
            dtype: dtype.to_string(),
            manufacturer: caps.get("manufacturer").and_then(|m| m.as_str())
                .unwrap_or("").to_string(),
            notes: caps.get("notes").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            resource: resource.to_string(),
            listen_only: d.get("listen_only") == Some(&Value::Bool(true)),
            on_connect,
            model,
        });
    }
    out.sort_by(|a, b| (&a.dtype, &a.model).cmp(&(&b.dtype, &b.model)));
    out
}

/// Mainframe slot from a VISA resource, or None if the device isn't in one.
fn slot_of(resource: &str) -> Option<u32> {
    slot_re()
        .captures(resource)
        .and_then(|c| c.get(2))
        .and_then(|m| m.as_str().parse().ok())
}

/// Key identifying the mainframe a device is plugged into.
fn chassis_of(resource: &str) -> String {
    chassis_re().replace_all(resource, "$1").into_owned()
}

/// The instrument's host, for grouping things that share a bench but not a box.
fn host_of(resource: &str) -> String {
    resource
        .split("::")
        .nth(1)
        .unwrap_or(resource)
        .to_string()
}

/// Which devices a group view gathers, by the manifest's `by` axis.
fn group_key(axis: &str, itype: &str, resource: &str) -> String {
    match axis {
        "host" => host_of(resource),
        "type" | "all" => itype.to_string(),
        _ => chassis_of(resource),
    }
}

/// Folder name for one device — this becomes its tab label.
fn device_slug(model: &str, resource: &str) -> String {
    let tail = resource.replace("TCPIP::", "").replace("::INSTR", "");
    let tail = Regex::new(r"[^A-Za-z0-9]+")
        .unwrap()
        .replace_all(&tail, "-")
        .trim_matches('-')
        .to_string();
    let slug = if tail.is_empty() {
        model.to_string()
    } else {
        format!("{model}_{tail}")
    };
    Regex::new(r"[^A-Za-z0-9_.-]+")
        .unwrap()
        .replace_all(&slug, "_")
        .into_owned()
}

// ── Template binding ─────────────────────────────────────────────────────────

/// Bind one panel document to one device: tokens, limits, topics, slot.
fn prepare(
    document: &Value,
    device: &Device,
    tokens: Option<&BTreeMap<String, String>>,
    caps_by_model: &HashMap<String, Value>,
) -> (Value, (usize, usize)) {
    let slot = slot_of(&device.resource);
    let empty = Value::Object(Map::new());
    let caps = caps_by_model.get(&device.model).unwrap_or(&empty);

    let mut marks = tokens.cloned().unwrap_or_default();
    marks.entry("model".into()).or_insert_with(|| device.model.clone());
    marks.entry("resource".into()).or_insert_with(|| device.resource.clone());
    marks.entry("family".into()).or_insert_with(|| device.dtype.clone());
    marks
        .entry("slug".into())
        .or_insert_with(|| device_slug(&device.model, &device.resource));
    marks
        .entry("slot".into())
        .or_insert_with(|| slot.map(|s| s.to_string()).unwrap_or_else(|| "-".into()));

    let mut document = prune_unbindable(substitute(document, &marks), caps);
    apply_domains(&mut document, caps);

    let mut parameters = BTreeMap::new();
    if let Some(chan) = marks.get("chan") {
        parameters.insert("chan".to_string(), chan.clone());
        parameters.insert("n".to_string(), chan.clone());
    } else if let Some(s) = slot {
        parameters.insert("chan".to_string(), (s + 1).to_string());
        parameters.insert("n".to_string(), (s + 1).to_string());
    }

    let (mut writes, mut reads) = (bind_node(&mut document, &device.write_topic, &device.model, &parameters), 0);

    if let Some(base) = device.write_topic.strip_suffix("/Write") {
        reads += bind_readout(&mut document, &format!("{base}/Read"));
        writes += bind_control(&mut document, base);
        reads += bind_state(&mut document, base);
    }
    (document, (writes, reads))
}

// ── Files ────────────────────────────────────────────────────────────────────

/// Path of one of an instrument's two authored files.
fn template(root: &Path, itype: &str, suffix: &str) -> PathBuf {
    let leaf = |base: PathBuf| base.join(itype).join(format!("{itype}{suffix}.json"));
    template_root_for(root, itype)
        .map(leaf)
        .unwrap_or_else(|| leaf(crate::library_root(root)))
}

/// Every device the console tree already remembers — the inverse of `write_stamp`.
pub fn devices_from_stamps(root: &Path) -> Vec<Device> {
    let out = tree_root(root, CONSOLE_TREE);
    let mut found: BTreeMap<String, Device> = BTreeMap::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_dir() {
            continue;
        }
        let stamp = entry.path().join(STAMP);
        if !stamp.is_file() {
            continue;
        }
        let Some(body) = read_panel(&stamp) else { continue };
        let field = |key: &str| body.get(key).and_then(|v| v.as_str()).map(str::to_string);
        let (Some(dtype), Some(model), Some(resource), Some(write_topic)) = (
            field("type"),
            field("model"),
            field("resource"),
            field("write_topic"),
        ) else {
            continue;
        };
        let key = entry
            .path()
            .strip_prefix(&out)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| model.clone());
        let serial = roster::real_serial(&field("serial").unwrap_or_default());
        found.insert(key, Device { dtype, model, resource, write_topic, serial });
    }
    found.into_values().collect()
}

/// Rebuild the console tree from the stamps already on disk, with no bus.
pub fn rebuild_from_stamps(root: &Path) -> Result<(usize, usize), String> {
    let devices = devices_from_stamps(root);
    if devices.is_empty() {
        return Err(format!(
            "no {STAMP} stamps under {} — refusing to rebuild, because a rebuild \
             from an empty device list PRUNES the console tree rather than leaving \
             it alone",
            tree_root(root, CONSOLE_TREE).display(),
        ));
    }
    let recovered = devices.len();
    println!(
        "[instrument-gui] apkaudio-orchestrator v{} — rebuilding {recovered} device console(s) from {STAMP} stamps — no broker",
        env!("CARGO_PKG_VERSION")
    );
    let (panels, built) = build(root, &devices);

    let survivors: BTreeSet<String> = devices_from_stamps(root)
        .into_iter()
        .map(|d| d.resource)
        .collect();
    let lost: Vec<&Device> = devices
        .iter()
        .filter(|d| !survivors.contains(&d.resource))
        .collect();
    for device in &lost {
        println!(
            "[instrument-gui] ⚠ lost {} ({}) — its console was pruned; the family \
             declares no reachable template",
            device.model, device.dtype,
        );
    }
    if !lost.is_empty() {
        println!(
            "[instrument-gui] ⚠ {} of {recovered} stamped device(s) did not survive the \
             rebuild — do NOT commit this tree until the 'no template for type' lines \
             above are answered",
            lost.len(),
        );
    }
    Ok((panels, built))
}

pub fn build(root: &Path, devices: &[Device]) -> (usize, usize) {
    let (visa, others): (Vec<Device>, Vec<Device>) = devices
        .iter()
        .cloned()
        .partition(|d| d.write_topic.starts_with(VISA_TOPIC_ROOT));
    let mut roster = merge_roster(root, &visa);
    roster.extend(others);
    let devices = &roster[..];
    let Some(manifest) = read_manifest(root) else {
        println!("[instrument-gui] no family declared by any manifest.json under {} \
                  or the BareMetal crates", crate::library_root(root).display());
        return (0, 0);
    };
    let caps = load_capabilities(root);

    let mut wanted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let (mut written, mut built) = (0, 0);
    let mut by_type: BTreeMap<String, Vec<Device>> = BTreeMap::new();

    for device in devices {
        by_type.entry(device.dtype.clone()).or_default().push(device.clone());
        let Some(spec) = manifest.get(&device.dtype) else {
            println!(
                "[instrument-gui] no template for type '{}' — {} skipped",
                device.dtype, device.model
            );
            continue;
        };
        let tab = spec.get("tab").and_then(|t| t.as_str()).unwrap_or("");
        let home = spec.get("tree").and_then(|t| t.as_str()).unwrap_or(INSTRUMENT_TREE);
        let slug = device_slug(&device.model, &device.resource);

        let mut targets: Vec<(&str, String)> = vec![(CONSOLE_TREE, slug.clone())];
        if home != CONSOLE_TREE {
            targets.push((home, format!("{tab}/{slug}")));
        }

        let mut any = false;
        for (tree, rel) in &targets {
            let out_directory = tree_root(root, tree).join(rel);
            if out_directory.is_dir() {
                let _ = std::fs::remove_dir_all(&out_directory);
            }
            let (panels, counts) = instantiate(root, &device.dtype, &out_directory, device, &caps);
            if panels == 0 {
                continue;
            }
            write_stamp(
                &out_directory,
                &json!({
                    "type": device.dtype,
                    "model": device.model,
                    "resource": device.resource,
                    "write_topic": device.write_topic,
                    "serial": device.serial,
                }),
            );
            wanted.entry((*tree).to_string()).or_default().insert(rel.clone());
            written += panels;
            any = true;
            println!("[instrument-gui] {tree}/{rel} — {panels} panel(s), {} write / \
                      {} read topic(s)", counts.0, counts.1);
        }
        if any {
            built += 1;
        }
    }

    for (dtype, group_devices) in &by_type {
        let Some(spec) = manifest.get(dtype) else { continue };
        if spec.get("groups").and_then(|g| g.as_array()).map(|g| g.is_empty()) != Some(false) {
            continue;
        }
        let tab = spec.get("tab").and_then(|t| t.as_str()).unwrap_or("");
        let (gw, gb, gwanted) = build_group_panels(root, dtype, spec, tab, group_devices, &caps);
        written += gw;
        built += gb;
        wanted.entry(INSTRUMENT_TREE.to_string()).or_default().extend(gwanted);
    }

    if wanted.is_empty() {
        println!("[instrument-gui] nothing discovered yet — keeping the panels already on disk");
    } else {
        for (tree, paths) in &wanted {
            prune(root, tree, paths);
        }
    }
    (written, built)
}

fn first_field(fields: &Fields, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(raw) = fields.get(*key) else { continue };
        let one = raw.split(',').next().unwrap_or(raw.as_str()).trim();
        if one.is_empty() || one == "N/A" {
            continue;
        }
        return Some(one.replace(' ', "_"));
    }
    None
}

pub fn console_types(
    root: &Path,
    categories: impl Iterator<Item = String>,
) -> BTreeMap<String, String> {
    let manifest = read_manifest(root);
    let authored = |key: &str| manifest.as_ref().and_then(|m| m.get(key)).is_some();

    let mut types = BTreeMap::new();
    for category in categories {
        if authored(&category) {
            types.insert(category.clone(), category);
        } else {
            let family = crate::discovered::family_of(&category);
            if authored(family) {
                types.insert(category, family.to_string());
            }
        }
    }
    types
}

pub fn devices_from_collected(root: &Path, collected: &Collected) -> Vec<Device> {
    let types = console_types(root, collected.keys().cloned());
    let mut devices = Vec::new();

    for (category, blocks) in collected {
        let Some(dtype) = types.get(category) else { continue };

        for (block, fields) in blocks {
            let Some(prefix) = fields.get("_topic_prefix") else {
                continue;
            };
            let fallback = block.replace(' ', "_");
            devices.push(Device {
                dtype: dtype.clone(),
                model: first_field(fields, &["model", "friendly_name", "device", "service",
                                             "printer", "stream", "instance"])
                    .unwrap_or_else(|| fallback.clone()),
                resource: first_field(fields, &["resource", "addresses", "address", "hostname",
                                                 "host", "source", "mac"])
                    .unwrap_or(fallback),
                serial: roster::real_serial(&first_field(fields, &["serial"]).unwrap_or_default()),
                write_topic: format!("{prefix}/Write"),
            });
        }
    }

    for category in collected.keys().filter(|c| !types.contains_key(*c)) {
        println!("[instrument-gui] no console authored for '{category}' — its devices are listed in Discovered but have no control surface");
    }
    devices
}

#[cfg(test)]
#[path = "../instruments_tests.rs"]
mod tests;
