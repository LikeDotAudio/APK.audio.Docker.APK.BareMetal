// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit tests for `instruments.rs` — roster merge, banking, chunking and panel construction.
//!
//! Lives beside its subject rather than inside it: `instruments.rs` is one of the
//! seven files the line-count ratchet holds shut, and a test module is not the
//! thing that ratchet exists to measure. Attached with `#[path]`, so this is
//! still `instruments::tests` and `use super::*` resolves exactly as before.

use super::*;
use crate::instruments::fixtures::{device, cast_device, repository_root, stage_baremetal};

#[test]
fn a_cast_tab_reaches_the_console_authored_for_its_family() {
    // The four `cast_*` categories are one protocol family, so one authored
    // console serves them all — otherwise every Cast tab would need its own
    // copy of the same panel.
    let mut collected = Collected::new();
    collected
        .entry("cast_Video_Cast".to_string())
        .or_default()
        .entry("Living Room".to_string())
        .or_default()
        .extend([
            ("friendly_name".to_string(), "Living Room".to_string()),
            ("model".to_string(), "Chromecast".to_string()),
            ("addresses".to_string(), "44.44.44.50, fe80::1%eth0".to_string()),
            (
                "_topic_prefix".to_string(),
                "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room".to_string(),
            ),
        ]);
    // A family nobody has authored a console for is skipped, not guessed at.
    collected
        .entry("ember".to_string())
        .or_default()
        .entry("Node 1".to_string())
        .or_default()
        .insert("_topic_prefix".to_string(), "APK.audio/System/Protocols/ember/Device/N1".into());

    let found = devices_from_collected(&repository_root(), &collected);
    assert_eq!(found.len(), 1, "only the authored family produces a device");
    let cast = &found[0];
    assert_eq!(cast.dtype, "chromecast", "the family names the template");
    assert_eq!(cast.model, "Chromecast");
    // `addresses` is a list; a folder named for all of it helps nobody.
    assert_eq!(cast.resource, "44.44.44.50");
    assert!(cast.write_topic.ends_with("/Living_Room/Write"));
}

#[test]
fn a_discovered_cast_device_gets_a_console_that_can_drive_it() {
    // End to end against the REAL authored library: discovery map in,
    // bound panel on disk out. A fixture template could pass this while the
    // shipped one is broken, which is the failure this is here to catch.
    let temporary = std::env::temp_dir().join(format!("oa-console-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:FrontEnd").join("Gui_Frames")).unwrap();
    stage_baremetal(&temporary);

    let (panels, built) = build(&temporary, &[cast_device()]);
    assert_eq!(built, 1, "the Cast device produced no console");
    assert!(panels >= 1);

    // It landed in the device-console tree, NOT among the bench instruments,
    // and flat: the device is tier 1, with no `7_Google_Cast` above it.
    let slug = device_slug("Chromecast", "44.44.44.50");
    let directory = temporary.join("APK:FrontEnd/Gui_Frames").join(CONSOLE_TREE).join(&slug);
    assert!(directory.is_dir(), "expected a console at {}", directory.display());
    assert!(
        !temporary.join("APK:FrontEnd/Gui_Frames/1_Instruments").exists(),
        "a television must not be filed on the bench",
    );

    let body = std::fs::read_to_string(directory.join("chromecast.json")).unwrap();
    // The volume fader addresses this device in particular — the whole point
    // of stamping one console per discovered thing.
    assert!(
        body.contains(
            "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Volume"
        ),
        "the fader is not bound to this device",
    );
    // And its identity readout reads the topic discovery already retained.
    assert!(body.contains(
        "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/status"
    ));

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn every_authored_device_family_actually_stamps_a_console() {
    // One representative device per family that claims its own tree, built
    // against the SHIPPED templates. A console template is JSON, so nothing
    // fails at compile time: a family added to the manifest with a typo in
    // its folder name, or a panel whose top-level key does not match, simply
    // produces no console and says so in a log nobody is reading. This is
    // the check that turns that into a failing test.
    let root = repository_root();
    let manifest = read_manifest(&root)
        .expect("some manifest.json must declare at least one family");
    let families: Vec<String> = manifest
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, spec)| spec.get("tree").is_some())
        .map(|(name, _)| name.clone())
        .collect();
    assert!(!families.is_empty(), "no device families are registered");

    let temporary = std::env::temp_dir().join(format!("oa-families-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:FrontEnd").join("Gui_Frames")).unwrap();
    stage_baremetal(&temporary);

    let devices: Vec<Device> = families
        .iter()
        .map(|family| Device {
            serial: String::new(),
            dtype: family.clone(),
            model: format!("Test_{family}"),
            resource: "10.0.0.9".into(),
            write_topic: format!(
                "APK.audio/System/Protocols/{family}/Device/Test_{family}/Write"
            ),
        })
        .collect();

    let (panels, built) = build(&temporary, &devices);
    assert_eq!(
        built,
        families.len(),
        "{} of {} families produced a console — check the template folder \
         names against the manifest",
        built,
        families.len(),
    );
    assert!(panels >= built);

    // Every one of them bound its identity readout to the device's own
    // retained discovery topic. A console that renders but reads nothing is
    // the failure this asserts against.
    for family in &families {
        let slug = device_slug(&format!("Test_{family}"), "10.0.0.9");
        // Flat: the device folder sits directly in the console tree, with
        // no family tab above it. See CONSOLE_TREE.
        let path = temporary
            .join("APK:FrontEnd")
            .join("Gui_Frames")
            .join(CONSOLE_TREE)
            .join(&slug)
            .join(format!("{family}.json"));
        let body = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        // A leaf under the prefix, or — for a family whose device is ONE
        // document (`"device_doc": true`: sap, avb) — the prefix itself as a
        // whole topic. This loop reached no family at all until the checkout
        // lookup followed `PODS/` (2026-09-25), so the second shape was never
        // asked about.
        let prefix = format!("APK.audio/System/Protocols/{family}/Device/Test_{family}");
        assert!(
            body.contains(&format!("{prefix}/")) || body.contains(&format!("\"{prefix}\"")),
            "{family}'s console is not bound to its device",
        );
    }

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn a_bench_instrument_gets_a_console_and_keeps_its_bench_tab() {
    // The bug this pins: Device Consoles promised "every thing the scan
    // found" and showed the network half only, because the VISA types name
    // no `tree` and fell to INSTRUMENT_TREE. It is a TWO-placement rule and
    // both halves are load-bearing — dropping the second would empty the
    // Instruments tab, whose group views only mean anything beside the
    // instruments they gang.
    let temporary = std::env::temp_dir().join(format!("oa-bothtrees-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:FrontEnd").join("Gui_Frames")).unwrap();
    stage_baremetal(&temporary);

    let resource = "TCPIP::1.1.1.1::gpib7,4::INSTR";
    let (_, built) = build(
        &temporary,
        &[Device {
            serial: String::new(),
            dtype: "DMM".into(),
            model: "34401A".into(),
            resource: resource.into(),
            write_topic: format!("{VISA_TOPIC_ROOT}Device/DMM/34401A/Dev0/Write"),
        }],
    );
    assert_eq!(built, 1, "one meter is one device however many tabs it earns");

    let slug = device_slug("34401A", resource);
    let frames = temporary.join("APK:FrontEnd").join("Gui_Frames");

    // Flat in the console tree: the device IS tier 1, no family tab above.
    let console = frames.join(CONSOLE_TREE).join(&slug);
    assert!(console.is_dir(), "no console at {}", console.display());
    assert!(
        console.join(STAMP).is_file(),
        "an unstamped folder is one prune cannot ever collect",
    );
    // Tier 2 is the template's own top-level keys — the sub-device
    // information and config tabs, unchanged by the move.
    assert!(console.join("0_DMM_Instrument").is_dir());
    assert!(console.join("1_Setup").is_dir());

    // And still filed by type on the bench.
    let bench = frames.join(INSTRUMENT_TREE).join("4_DMM").join(&slug);
    assert!(bench.is_dir(), "no bench panel at {}", bench.display());
    assert!(bench.join("0_DMM_Instrument").is_dir());

    // The family tab is gone from the console tree — not merely unused.
    assert!(
        !frames.join(CONSOLE_TREE).join("4_DMM").exists(),
        "the console tree must stay flat",
    );

    let _ = std::fs::remove_dir_all(&temporary);
}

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
