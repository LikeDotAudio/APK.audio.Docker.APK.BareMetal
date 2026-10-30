// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The TRACKED rosters, read off disk: one serial per `Dev`, and every `dev`
//! is the name `merge_roster` itself would write. LOOSE-bench-json-dup-serials.
//!
//! The merge tests prove the merge never puts two boxes on one name. Nothing
//! proved the files in the checkout obey it: they are hand-edited, and once the
//! old `check.sh deviceguis` lane retired nobody looked. On 2026-10-30 both
//! copies still carried the per-model counters PLAN-519.01 retired, so
//! Generator `0` held the 33210A (MY48000299) and the 33220A (MY44044028) and
//! Oscilloscope `1` held the 54641D (MY42000785) and the DS1104Z
//! (DS1ZA00000001) — two serials on one index, which is eight buttons driving
//! somebody else's instrument the moment anything keys on `(type, dev)`.

use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Both copies `bench.json` lives in: the one `roster_path` reads at run time
/// and the curated one under `DATABASE:storage:JSON`.
fn tracked_rosters() -> Vec<PathBuf> {
    let core = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    vec![
        core.join("Database/bench.json"),
        core.join("DATABASE:storage:JSON/bench.json"),
    ]
}

/// Every (path, type, dev, serial, resource) a roster row declares.
fn rows(path: &std::path::Path) -> Vec<(String, String, String, String)> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let doc: Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()));
    doc["devices"]
        .as_array()
        .unwrap_or_else(|| panic!("{} has no devices array", path.display()))
        .iter()
        // A row with no resource is skipped by the merge (PLAN-879.01) and
        // names no topic; it has nothing to collide over.
        .filter(|r| r["resource"].as_str().is_some_and(|s| !s.trim().is_empty()))
        .map(|r| {
            let dev = match &r["dev"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (
                r["type"].as_str().unwrap_or("").to_string(),
                dev,
                real_serial(r["serial"].as_str().unwrap_or("")),
                r["resource"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn every_tracked_dev_is_the_name_the_merge_writes() {
    let mut wrong = Vec::new();
    for path in tracked_rosters() {
        for (dtype, dev, serial, resource) in rows(&path) {
            let want = apkaudio_bench::dev_id::dev_id(&resource, &serial);
            if dev != want {
                wrong.push(format!("{}: {dtype} {resource} has dev {dev}, the merge writes {want}",
                                   path.display()));
            }
        }
    }
    assert!(wrong.is_empty(), "stale `dev` in a tracked roster:\n{}", wrong.join("\n"));
}

#[test]
fn no_two_serials_share_one_dev_in_a_tracked_roster() {
    let mut clashes = Vec::new();
    for path in tracked_rosters() {
        let mut by_dev: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        for (dtype, dev, serial, _) in rows(&path) {
            if !serial.is_empty() {
                by_dev.entry((dtype, dev)).or_default().insert(serial.to_ascii_uppercase());
            }
        }
        for ((dtype, dev), serials) in by_dev {
            if serials.len() > 1 {
                clashes.push(format!("{}: {dtype} {dev} holds {serials:?}", path.display()));
            }
        }
    }
    assert!(clashes.is_empty(),
            "two instruments on one Dev in a tracked roster:\n{}", clashes.join("\n"));
}

/// The gate can still go red: the 2026-10-30 shape, Generator `0` holding two
/// serials, is refused by the same grouping.
#[test]
fn the_two_serials_on_one_index_shape_is_caught() {
    let mut by_dev: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for (dtype, dev, serial) in [("Generator", "0", "MY48000299"), ("Generator", "0", "MY44044028")] {
        by_dev.entry((dtype.into(), dev.into())).or_default().insert(serial.into());
    }
    assert!(by_dev.values().any(|s| s.len() > 1));
    assert_ne!(apkaudio_bench::dev_id::dev_id("TCPIP::44.44.44.162::INSTR", "MY48000299"),
               apkaudio_bench::dev_id::dev_id("TCPIP::44.44.44.33::INSTR", "MY44044028"));
}
