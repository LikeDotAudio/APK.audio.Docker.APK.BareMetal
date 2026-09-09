// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Panel instantiation, group panel writing, panel file I/O, and pruning.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Map, Value};

use super::{
    device_slug, group_key, out_root, prepare, slot_of, template, tree_root, Device, STAMP,
};
use super::panel_template::{
    channel_count, channel_tokens, chunk, repeat_channels,
};
use super::repeat::repeat_unit;

pub(crate) fn read_panel(path: &Path) -> Option<Value> {
    let body = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&body) {
        Ok(v) => Some(v),
        Err(e) => {
            println!("[instrument-gui] skipping malformed {}: {e}", path.display());
            None
        }
    }
}

pub(crate) fn write_panel(path: &Path, document: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(document) {
        Ok(body) => {
            if let Err(e) = std::fs::write(path, body) {
                println!("[instrument-gui] could not write {}: {e}", path.display());
            }
        }
        Err(e) => println!("[instrument-gui] could not serialize {}: {e}", path.display()),
    }
}

pub(crate) fn write_stamp(directory: &Path, body: &Value) {
    let _ = std::fs::create_dir_all(directory);
    if let Ok(text) = serde_json::to_string_pretty(body) {
        let _ = std::fs::write(directory.join(STAMP), text);
    }
}

pub(crate) fn instantiate(
    root: &Path,
    itype: &str,
    out_directory: &Path,
    device: &Device,
    caps: &std::collections::HashMap<String, Value>,
) -> (usize, (usize, usize)) {
    let path = template(root, itype, "");
    let Some(document) = read_panel(&path) else {
        println!("[instrument-gui] template missing: {}", path.display());
        return (0, (0, 0));
    };
    let Some(entries) = document.as_object() else {
        return (0, (0, 0));
    };

    let channels = channel_count(caps, &device.model);

    if entries.len() == 1 {
        let (mut bound, counts) = prepare(&document, device, None, caps);
        repeat_channels(&mut bound, &device.model, channels);
        write_panel(&out_directory.join(format!("{itype}.json")), &bound);
        return (1, counts);
    }

    let (mut panels, mut counts) = (0, (0, 0));
    for (i, (tab, node)) in entries.iter().enumerate() {
        let stack: Map<String, Value> = if node.get("type").map(|t| t.is_string()) == Some(true) {
            let mut m = Map::new();
            m.insert(tab.clone(), node.clone());
            m
        } else {
            node.as_object().cloned().unwrap_or_default()
        };
        for (j, (name, panel)) in stack.iter().enumerate() {
            let mut one = Map::new();
            one.insert(name.clone(), panel.clone());
            let (mut bound, n) = prepare(&Value::Object(one), device, None, caps);
            repeat_channels(&mut bound, &device.model, channels);
            write_panel(
                &out_directory.join(format!("{i}_{tab}")).join(format!("{j}_{name}.json")),
                &bound,
            );
            counts = (counts.0 + n.0, counts.1 + n.1);
            panels += 1;
        }
    }
    (panels, counts)
}

pub(crate) fn build_group_panels(
    root: &Path,
    itype: &str,
    spec: &Value,
    tab: &str,
    devices: &[Device],
    caps: &std::collections::HashMap<String, Value>,
) -> (usize, usize, BTreeSet<String>) {
    let (mut written, mut built) = (0, 0);
    let mut wanted = BTreeSet::new();

    let groups = spec.get("groups").and_then(|g| g.as_array()).cloned().unwrap_or_default();
    for group in &groups {
        let gname = group.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let mut instances: Vec<(String, Vec<(BTreeMap<String, String>, Device)>)> = Vec::new();

        if group.get("over").and_then(|o| o.as_str()) == Some("channels") {
            for device in devices {
                let channels = caps
                    .get(&device.model)
                    .and_then(|c| c.get("channels"))
                    .and_then(|c| c.as_u64());
                let Some(n) = channels.filter(|n| *n > 0) else {
                    println!(
                        "[instrument-gui] {} declares no channel count in its KOMAND model.json — {gname} skipped",
                        device.model
                    );
                    continue;
                };
                let members = (1..=n).map(|i| (channel_tokens(i), device.clone())).collect();
                instances.push((device_slug(&device.model, &device.resource), members));
            }
        } else {
            let axis = group.get("by").and_then(|b| b.as_str()).unwrap_or("chassis");
            let mut chassis: BTreeMap<String, Vec<Device>> = BTreeMap::new();
            for device in devices {
                chassis
                    .entry(group_key(axis, itype, &device.resource))
                    .or_default()
                    .push(device.clone());
            }
            for (key, mut members) in chassis {
                members.sort_by(|a, b| {
                    (slot_of(&a.resource).unwrap_or(0), &a.resource)
                        .cmp(&(slot_of(&b.resource).unwrap_or(0), &b.resource))
                });
                if members.len() < 2 {
                    continue;
                }
                let size = group.get("size").cloned().unwrap_or_else(|| json!("all"));
                for (index, part) in chunk(&members, &size).into_iter().enumerate() {
                    let tagged = part
                        .into_iter()
                        .enumerate()
                        .map(|(i, d)| {
                            let mut t = BTreeMap::new();
                            t.insert("n".to_string(), (i + 1).to_string());
                            t.insert("label".to_string(), d.model.clone());
                            (t, d)
                        })
                        .collect();
                    let slug = device_slug(gname, &key);
                    let name = if size.as_str() == Some("all") {
                        slug
                    } else {
                        format!("{slug}_{}", index + 1)
                    };
                    instances.push((name, tagged));
                }
            }
        }

        for (slug, members) in instances {
            let root_key = Regex::new(r"[^A-Za-z0-9]+")
                .unwrap()
                .replace_all(&slug, "_")
                .into_owned();
            let station_id = group
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("50.100.0.0");
            let (document, counts) =
                repeat_unit(root, itype, group, &members, station_id, &root_key, caps);
            let Some(document) = document else { continue };

            let out_directory = out_root(root).join(tab).join(gname).join(&slug);
            if out_directory.is_dir() {
                let _ = std::fs::remove_dir_all(&out_directory);
            }
            write_panel(&out_directory.join("group.json"), &document);
            write_stamp(
                &out_directory,
                &json!({ "group": gname, "members": members.len() }),
            );
            wanted.insert(format!("{tab}/{gname}/{slug}"));
            written += 1;
            built += 1;
            println!("[instrument-gui] {tab}/{gname}/{slug} — {} unit(s), {} write \
                      / {} read topic(s)", members.len(), counts.0, counts.1);
        }
    }
    (written, built, wanted)
}

pub(crate) fn prune(root: &Path, tree: &str, wanted: &BTreeSet<String>) {
    let out = tree_root(root, tree);
    if !out.is_dir() {
        return;
    }

    let mut stale = Vec::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_dir() || !entry.path().join(STAMP).is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&out) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if !wanted.contains(&rel) {
            stale.push((rel, entry.path().to_path_buf()));
        }
    }
    for (rel, path) in stale {
        let _ = std::fs::remove_dir_all(&path);
        println!("[instrument-gui] pruned {rel}");
    }

    let mut dirs: Vec<PathBuf> = walkdir::WalkDir::new(&out)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.path().to_path_buf())
        .collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for directory in dirs {
        if directory == out {
            continue;
        }
        if std::fs::read_dir(&directory).map(|mut e| e.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(&directory);
        }
    }
}
