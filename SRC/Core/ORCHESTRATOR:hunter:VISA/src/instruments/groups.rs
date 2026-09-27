// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Deciding which devices form which group views, and writing each one.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use regex::Regex;
use serde_json::{json, Value};

use super::identity::{device_folder_slug, device_slug, group_key, slot_of, Device};
use super::panel_template::{channel_tokens, chunk};
use super::repeat::repeat_unit;
use super::stamps::write_stamp;
use super::trees::{out_root, write_panel};

/// Emit the group views declared for one instrument type.
///
/// `over: "devices"` repeats across the instruments sharing a mainframe — the
/// bank of 8, the quads, the pairs. `over: "channels"` repeats within a single
/// instrument, once per channel its model declares, which is the same shape: two
/// 54641Ds and a 4-channel Rigol are three devices whose panels differ only in
/// how many identical channel strips they carry.
pub(super) fn build_group_panels(
    root: &Path,
    // Written, where `root` is read — see `build_into`.
    into: &Path,
    itype: &str,
    spec: &Value,
    tab: &str,
    devices: &[Device],
    caps: &HashMap<String, Value>,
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
                instances.push((device_folder_slug(device), members));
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
                // Slot order where there are slots, address order otherwise, so
                // a bank reads left-to-right the way the rack is wired rather
                // than in whatever order discovery happened to answer.
                members.sort_by(|a, b| {
                    (slot_of(&a.resource).unwrap_or(0), &a.resource)
                        .cmp(&(slot_of(&b.resource).unwrap_or(0), &b.resource))
                });
                if members.len() < 2 {
                    continue; // a "bank" of one is just the device's own panel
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
            // Root key carries the slug: four pair-panels off one mainframe are
            // four panels, not one panel claiming to exist four times.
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

            let out_directory = out_root(into).join(tab).join(gname).join(&slug);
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
