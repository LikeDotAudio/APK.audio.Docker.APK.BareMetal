// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `stamps.rs` — the stamp round trip.

use super::*;
use crate::instruments::build::build;
use crate::instruments::fixtures::{device, cast_device, stage_baremetal};

/// The stamps are the device list, and this is what makes the offline rebuild
/// trustworthy enough to land a ~110-file generated diff from.
///
/// `write_stamp` records all four `Device` fields beside every generated
/// folder, so `devices_from_stamps` is the exact inverse of the write that
/// produced them. Build a tree from a canned slice, walk the stamps back, and
/// the recovered list must equal the input — otherwise `--rebuild-consoles`
/// would silently produce a DIFFERENT tree than the one on disk. PLAN-566.01.
#[test]
fn the_console_stamps_round_trip_back_into_the_device_list() {
    let temporary = std::env::temp_dir().join(format!("oa-roundtrip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:FrontEnd").join("Gui_Frames")).unwrap();
    stage_baremetal(&temporary);

    // THE CANNED METER CARRIES THE NAME ITS ADDRESS GIVES IT. `build` runs every
    // VISA device through `merge_roster`, which names it `Dev<id>` from where it
    // is (`apkaudio_bench::dev_id`) whatever topic it arrived with — gpib7,4 is
    // `Dev74`. The helper's `Dev0` only ever matched because the old per-model
    // counter happened to hand a lone meter 0.
    let mut meter = device("66104A", "TCPIP::44.44.44.111::gpib7,4::INSTR");
    meter.write_topic = "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev74/Write".into();
    let wanted = vec![cast_device(), meter];
    let (_, built) = build(&temporary, &wanted);
    assert_eq!(built, wanted.len(), "not every canned device got a console");

    let recovered = devices_from_stamps(&temporary);
    let key = |d: &Device| {
        (d.dtype.clone(), d.model.clone(), d.resource.clone(), d.write_topic.clone())
    };
    let mut expected: Vec<_> = wanted.iter().map(key).collect();
    let mut actual: Vec<_> = recovered.iter().map(key).collect();
    expected.sort();
    actual.sort();
    assert_eq!(
        actual, expected,
        "the stamps did not read back as the devices that wrote them",
    );

    // A second build from the RECOVERED list must reproduce the same tree —
    // that is the property `--rebuild-consoles` actually relies on, and it is
    // stronger than the field comparison above.
    let before = console_tree_fingerprint(&temporary);
    let (_, rebuilt) = build(&temporary, &recovered);
    assert_eq!(rebuilt, wanted.len());
    assert_eq!(
        console_tree_fingerprint(&temporary),
        before,
        "a rebuild from the stamps did not reproduce the tree byte-for-byte",
    );

    let _ = std::fs::remove_dir_all(&temporary);
}

/// Every path and byte under the console tree, so two builds can be compared
/// as trees rather than as counts. A count is equal when a panel moved.
fn console_tree_fingerprint(root: &Path) -> Vec<(String, Vec<u8>)> {
    let out = crate::frontend_root(root).join("Gui_Frames").join(CONSOLE_TREE);
    let mut all = Vec::new();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(&out).unwrap().to_string_lossy().into_owned();
        all.push((rel, std::fs::read(entry.path()).unwrap_or_default()));
    }
    all.sort();
    all
}
