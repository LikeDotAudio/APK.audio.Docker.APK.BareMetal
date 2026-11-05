// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `build.rs` — a Cast console, every family stamps, the two bench placements.

use super::*;
use crate::instruments::identity::device_slug;
use crate::instruments::stamps::STAMP;
use crate::instruments::fixtures::{cast_device, repository_root, stage_baremetal};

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

    // Every page of the console: the family's own, then Info and System Admin.
    let body = console_text(&directory);
    assert!(body.contains("\"info\"") && body.contains("\"system_admin\""), "no Info / System Admin page");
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
            .join(&slug);
        let body = console_text(&path);
        assert!(!body.is_empty(), "{}: no pages", path.display());
        assert!(body.contains("\"system_admin\""), "{family}'s console has no System Admin page");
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
            write_topic: format!("{}Device/DMM/34401A/Dev0/Write", *VISA_TOPIC_ROOT),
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

/// Every panel file under a device's console folder, concatenated — the
/// family's own pages and the Info / System Admin pages every device gets.
fn console_text(directory: &std::path::Path) -> String {
    let mut out = String::new();
    let mut stack = vec![directory.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().map(|x| x == "json").unwrap_or(false) {
                out.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
            }
        }
    }
    out
}
