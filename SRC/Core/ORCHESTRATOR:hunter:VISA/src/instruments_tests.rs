// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit tests for `instruments.rs` — roster merge, banking, chunking and panel construction.
//!
//! Lives beside its subject rather than inside it: `instruments.rs` is one of the
//! seven files the line-count ratchet holds shut, and a test module is not the
//! thing that ratchet exists to measure. Attached with `#[path]`, so this is
//! still `instruments::tests` and `use super::*` resolves exactly as before.

use super::*;

fn device(model: &str, resource: &str) -> Device {
    Device {
        serial: String::new(),
        dtype: "Power".into(),
        model: model.into(),
        resource: resource.into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0/Write".into(),
    }
}

#[test]
fn a_secondary_address_is_a_slot_but_a_primary_one_is_not() {
    // board 7, primary 30, SECONDARY 4 -> slot 4.
    assert_eq!(slot_of("TCPIP::44.44.44.111::gpib7,30,4::INSTR"), Some(4));
    // The scope's `6` is its own primary address, not a slot. Reading it as
    // one would stamp INST:NSEL 6 onto an instrument that has no slots.
    assert_eq!(slot_of("TCPIP::44.44.44.111::gpib7,6::INSTR"), None);
    assert_eq!(slot_of("TCPIP::44.44.44.66::INSTR"), None);
}

#[test]
fn modules_of_one_mainframe_share_a_chassis_key() {
    let a = chassis_of("TCPIP::44.44.44.111::gpib7,30,0::INSTR");
    let h = chassis_of("TCPIP::44.44.44.111::gpib7,30,7::INSTR");
    assert_eq!(a, h);
    // A standalone instrument is its own chassis of one.
    assert_ne!(a, chassis_of("TCPIP::44.44.44.111::gpib7,6::INSTR"));
    // Eight meters behind one gateway group by host instead.
    assert_eq!(host_of("TCPIP::44.44.44.111::gpib7,4::INSTR"), "44.44.44.111");
}


/// The repository's own instrument library, for tests that need real
/// authored templates rather than a fixture that can drift from them.
///
/// The crate's own resolver, not a count of `..`. Four parents up was the
/// repository until `APK:DOCKERS/` was introduced, after which it named
/// `APK:DOCKERS/APK:BareMetal` — which holds no instrument library, so
/// `build` returned early and these tests reported `left: 0, right: 1`
/// (PLAN-302.01). A symlink to a library that is not there is indistinguishable
/// from a broken binder, which is why they must resolve it the way the binary
/// does rather than restate it.
fn repository_root() -> PathBuf {
    crate::compiled_repository_root()
        .expect("these tests read the repository this crate was compiled out of")
}

/// The instrument library that ships, resolved the way the binary resolves it.
///
/// Not a restated `<root>/…/Instruments:VISA`: the tree is a stack across the
/// `APK:PODS/` split from the root, and a symlink built by restating the
/// path pointed at nothing — which reads here as a device that produced no
/// console, not as a link that could not be followed.
fn shipped_library() -> PathBuf {
    crate::library_root(&repository_root())
}

/// Stage every shipped control surface under a temporary root, and return it.
///
/// Every surface, not just the VISA bench: a family's panel lives in the crate
/// that speaks its protocol, so a fixture holding only `Instruments:VISA` sees
/// thirteen families where the binary sees twenty-five, and every console test
/// passes by having nothing to build.
///
/// The `gui/` DIRECTORIES ALONE, not the crates around them, and this is the
/// point of the function rather than an optimisation. Linking whole crates puts
/// a `config.ini` in the staged tree, `broker::node_directory` then recognises
/// it as the node, and `merge_roster` reads the bench's real 55 devices into a
/// fixture that asserts on a count of one. A test that builds the shipped
/// templates must not also inherit the shipped ROSTER.
///
/// Symlinked rather than copied so the test reads the templates that ship.
fn stage_baremetal(temporary: &Path) -> PathBuf {
    let source = crate::baremetal_root(&repository_root());
    let staged = temporary.join("APK:PODS").join("APK:BareMetal").join("SRC");
    std::fs::create_dir_all(&staged).unwrap();
    std::os::unix::fs::symlink(shipped_library(), staged.join("Instruments:VISA")).unwrap();

    let mut link = |relative: &Path| {
        let target = staged.join(relative);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(source.join(relative), target).unwrap();
    };
    // THE SAME WALK `template_roots` DOES, and it has to be: this stages the
    // tree that function will then be pointed at, so a crate it stages and a
    // crate the walk finds must be the same set. It was a one-level scan plus
    // `Vendors/`, which is what the walk itself was until 2026-09-07 -- and
    // when the walk learned about group folders, this fixture went on staging
    // seven crates while the manifest read from the real tree declared
    // thirteen. `build` then found no template for six families and the test
    // failed naming the manifest, which was the one thing that was right.
    fn stage_crates(directory: &Path, relative: &Path, depth: usize,
                    link: &mut impl FnMut(&Path)) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            let here = relative.join(entry.file_name());
            if path.join("gui").is_dir() {
                link(&here.join("gui"));
                continue;
            }
            if depth + 1 < MAX_TEMPLATE_DEPTH {
                stage_crates(&path, &here, depth + 1, link);
            }
        }
    }
    stage_crates(&source, Path::new(""), 0, &mut link);
    staged
}

fn cast_device() -> Device {
    Device {
        serial: String::new(),
        dtype: "chromecast".into(),
        model: "Chromecast".into(),
        resource: "44.44.44.50".into(),
        write_topic:
            "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Write".into(),
    }
}

#[test]
fn the_library_is_found_by_its_current_name_and_its_container_name() {
    let temporary = std::env::temp_dir().join(format!("oa-lib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);

    // A source checkout: the bench is its own data repository in the pod, and
    // the pre-split spelling beside it must lose.
    let checkout = temporary.join("APK:PODS").join("POD:APK").join("APK:data:INSTRUMENTS").join("SRC");
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::create_dir_all(
        temporary.join("APK:PODS").join("APK:BareMetal").join("SRC").join("Instruments:VISA"),
    ).unwrap();
    assert_eq!(
        crate::library_root(&temporary),
        checkout,
        "the current name must win on a source checkout",
    );

    // The container, where the Dockerfile copies that tree to /app/Instruments.
    let image = temporary.join("image");
    std::fs::create_dir_all(image.join("Instruments")).unwrap();
    assert_eq!(crate::library_root(&image), image.join("Instruments"));

    // Neither on disk: the container layout is the fallback, and the caller
    // reports a missing manifest rather than silently building nothing.
    let bare = temporary.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    assert_eq!(crate::library_root(&bare), bare.join("Instruments"));

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn a_control_is_pointed_at_the_topic_its_own_agent_listens_on() {
    let device = cast_device();
    let mut panel = json!({
        "blocks": {
            "Level": {"fields": {
                "volume": {"type": "_CustomFader", "device_control": "Volume"},
                "mute":   {"type": "_HighVisButton", "device_control": "Mute"},
                "name":   {"type": "_TextInput", "device_state": "friendly_name"},
                // Carries neither marker: it must keep the folder-derived
                // topic the renderer gives it, not be captured by either binder.
                "plain":  {"type": "_GuiLabel"},
            }},
        }
    });
    let base = device.write_topic.strip_suffix("/Write").unwrap();
    assert_eq!(bind_control(&mut panel, base), 2);
    assert_eq!(bind_state(&mut panel, base), 1);

    let f = &panel["blocks"]["Level"]["fields"];
    assert_eq!(
        f["volume"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Volume")
    );
    assert_eq!(
        f["mute"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Mute")
    );
    // A readout reads the very topic the browse agent already retained —
    // nothing new is published for a console to show what a device IS.
    assert_eq!(
        f["name"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/friendly_name")
    );
    assert_eq!(f["plain"].get("topic"), None);
    // Leaf-publishing agents get no `field`: the leaf IS the value.
    assert_eq!(f["name"].get("field"), None);
}

#[test]
fn a_visa_readout_reads_one_key_of_the_device_object() {
    // A VISA device is one retained JSON object at its node, with no leaf per
    // field, so the readout binds the node and names the key it shows.
    let device = device("34401A", "TCPIP::44.44.44.222::gpib7,5::INSTR");
    let mut panel = json!({
        "fields": {
            "model":  {"type": "_TextInput", "device_state": "model"},
            "online": {"type": "_SmartLight", "device_state": "connected"},
        }
    });
    let base = device.write_topic.strip_suffix("/Write").unwrap();
    assert_eq!(bind_state(&mut panel, base), 2);

    let node = "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0";
    let f = &panel["fields"];
    assert_eq!(f["model"]["topic"], json!(node));
    assert_eq!(f["model"]["field"], json!("model"));
    assert_eq!(f["online"]["topic"], json!(node));
    assert_eq!(f["online"]["field"], json!("connected"));
}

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

/// Every family the tree AUTHORS, and the manifest that declares it — read off
/// the disk rather than through `template_roots`.
///
/// UNBOUNDED ON PURPOSE, and the one walk in this file that must NOT agree with
/// the walk under test. The test below compares the two, and a helper that
/// restated `MAX_TEMPLATE_DEPTH` would be comparing that function with itself:
/// it would pass however far a crate had moved, which is the state the suite
/// was already in.
///
/// `target/` is pruned because it is 300 MB of build output holding no authored
/// panel. Nothing else is — "somewhere nobody thought to look" is the whole of
/// what is being measured.
fn families_authored_on_disk(baremetal: &Path) -> BTreeMap<String, PathBuf> {
    fn walk(directory: &Path, found: &mut BTreeMap<String, PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            let name = entry.file_name();
            if name == "target" || name == "node_modules" || name == ".git" { continue }
            if name == "gui" {
                let manifest = path.join("manifest.json");
                if let Some(Value::Object(declared)) = read_panel(&manifest) {
                    for key in declared.keys() {
                        // `_note` and its kin are prose for whoever edits the
                        // file; `read_manifest` drops them for the same reason.
                        if key.starts_with('_') { continue }
                        found.entry(key.clone()).or_insert_with(|| manifest.clone());
                    }
                }
                continue;
            }
            walk(&path, found);
        }
    }

    let mut found = BTreeMap::new();
    walk(baremetal, &mut found);
    found
}

/// A family authored anywhere under the node root is a family the walk reaches.
///
/// THE DISK IS THE AUTHORITY, and that is the whole of this test.
/// `every_authored_device_family_actually_stamps_a_console` above takes its
/// family list FROM `read_manifest`, so a crate root the walk cannot see
/// contributes no family, is asserted about nothing, and the suite stays green
/// while that crate's consoles go dark. That is not hypothetical: `AUDIO/` and
/// `CLOCK/` arrived on 2026-09-04 and `Protocol/` on 2026-09-07, and measured
/// against this tree the pre-repair walk reached 8 of 14 roots and 20 of 28
/// families — avb, dante, dante_channels, midi, nmos, ptp, Serial_Port and
/// Unknown_Instrument were gone, with every test in this file passing over it.
///
/// The cost of that silence is not an empty panel. A family with no template
/// builds no device, a device that is not built is not in `wanted`, and `prune`
/// deletes every stamped folder that is not: 55 console folders and 110 tracked
/// files were prune bait for any pass that built anything. PLAN-649.01, carved
/// by PLAN-566.01 whose offline rebuild is what made the deletion visible.
///
/// So this fails whenever a manifest exists that the walk cannot reach — a
/// fourth reorg, a group folder one level deeper, or the bound raised in one of
/// the three places the template walk is written and not the other two.
#[test]
fn every_manifest_authored_on_disk_is_one_the_template_walk_reaches() {
    let root = repository_root();
    let authored = families_authored_on_disk(&crate::baremetal_root(&root));
    // The yardstick has to fail when it measures nothing, or it agrees with
    // everything. Twelve `gui/manifest.json` declare fourteen families here —
    // one fewer of each since `avb` left with `PLUGIN:audio:AVB`, which did not
    // become a stack when the plugins became repositories.
    assert!(
        authored.len() >= 14,
        "only {} authored family(ies) found under the node root — the walk that \
         measures the other walk has itself stopped working",
        authored.len(),
    );

    let manifest = read_manifest(&root).expect("some manifest.json must declare a family");
    let reached = manifest.as_object().unwrap();
    let unreachable: Vec<String> = authored
        .iter()
        .filter(|(family, _)| !reached.contains_key(*family))
        .map(|(family, declared_in)| format!("{family} — {}", declared_in.display()))
        .collect();
    assert!(
        unreachable.is_empty(),
        "{} authored family(ies) sit where `template_roots` cannot see them, so \
         every console they have already stamped is prune bait:\n  {}",
        unreachable.len(),
        unreachable.join("\n  "),
    );
}

/// The check above has teeth: a crate past the bound is NAMED, not dropped.
///
/// It asserts that two walks agree, and two walks agree just as readily when
/// neither of them finds anything — so the fourth reorg is staged here and the
/// disagreement is required to show up. `MAX_TEMPLATE_DEPTH` is read rather
/// than restated: if the bound moves, this fixture must move one level with it.
#[test]
fn a_crate_buried_past_the_depth_bound_is_reported_rather_than_going_dark() {
    let temporary = std::env::temp_dir().join(format!("oa-reach-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    let baremetal = temporary.join("APK:PODS").join("APK:BareMetal").join("SRC");

    // `<node>/GROUP/<crate>/gui` — the shape `AUDIO/` and `CLOCK/` introduced,
    // and the one the walk learned to reach.
    let reachable = baremetal.join("GROUP").join("Audio:Fixture").join("gui");
    std::fs::create_dir_all(&reachable).unwrap();
    std::fs::write(
        reachable.join("manifest.json"),
        r#"{"_note": "prose, not a family", "reachable_family": {"tree": "7_Device_Consoles"}}"#,
    ).unwrap();

    // One group deeper than the bound allows: this is the next reorg.
    let buried = baremetal
        .join("GROUP").join("SUB").join("DEEPER").join("Audio:Buried").join("gui");
    std::fs::create_dir_all(&buried).unwrap();
    std::fs::write(
        buried.join("manifest.json"),
        r#"{"buried_family": {"tree": "7_Device_Consoles"}}"#,
    ).unwrap();

    let authored = families_authored_on_disk(&baremetal);
    assert!(authored.contains_key("reachable_family"));
    assert!(authored.contains_key("buried_family"), "the disk walk finds it wherever it is");
    assert!(!authored.contains_key("_note"), "an underscore key is prose, not a family");

    let manifest = read_manifest(&temporary).expect("the reachable crate declares one");
    let reached = manifest.as_object().unwrap();
    assert!(reached.contains_key("reachable_family"), "a group folder must be descended into");
    assert!(
        !reached.contains_key("buried_family"),
        "MAX_TEMPLATE_DEPTH is {}; if the bound moved, this fixture has to move with it",
        MAX_TEMPLATE_DEPTH,
    );

    // Which is exactly the difference the test above reports rather than swallows.
    let unreachable: Vec<String> = authored
        .keys()
        .filter(|family| !reached.contains_key(*family))
        .cloned()
        .collect();
    assert_eq!(unreachable, vec!["buried_family".to_string()]);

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

#[test]
fn the_roster_keeps_a_bench_that_a_scan_missed() {
    let temporary = std::env::temp_dir().join(format!("oa-roster-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // A NODE, not a bare directory: `roster_path` resolves through
    // `broker::node_directory`, which accepts a candidate only when it actually holds
    // a module crate. The fixture used to build `APK:BareMetal/backend/Core`,
    // the level that dissolved on 2026-09-04 -- so it agreed with a resolver
    // that was answering with a path nothing was under.
    // That sentence quotes the dead level DELIBERATELY -- it is the whole point
    // of the sentence -- and stays counted by `check_baremetal_stale_paths.py`,
    // declared here rather than exempted in the pattern. The fixture BELOW
    // builds the live shape; do not repoint the two at each other. PLAN-861.02.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                // Two meters the bench owns. Only one answers today.
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR",  "type": "DMM", "model": "34401A", "dev": 0},
                {"resource": "TCPIP::1.1.1.1::gpib7,11::INSTR", "type": "DMM", "model": "34401A", "dev": 1},
            ]
        })).unwrap(),
    ).unwrap();

    let live = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "TCPIP::1.1.1.1::gpib7,11::INSTR".into(),
        // A scan that found only this one would have called it Dev0.
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];

    let merged = merge_roster(&temporary, &live);

    // The meter that stayed silent is still on the bench.
    assert_eq!(merged.len(), 2, "a scan missing a device must not drop it");
    let quiet = merged.iter().find(|d| d.resource.ends_with("gpib7,4::INSTR")).unwrap();
    assert!(quiet.write_topic.ends_with("/Dev74/Write"), "{}", quiet.write_topic);

    // And the one that answered is named for its address, NOT for the order
    // this scan heard it in — otherwise every panel bound to Dev711 would
    // quietly start reading Dev74's meter.
    let loud = merged.iter().find(|d| d.resource.ends_with("gpib7,11::INSTR")).unwrap();
    assert!(loud.write_topic.ends_with("/Dev711/Write"),
            "address-derived name lost: {}", loud.write_topic);

    // A device nobody listed is adopted, and written down.
    let newcomer = vec![Device {
        serial: String::new(),
        dtype: "Load".into(), model: "6060B".into(),
        resource: "TCPIP::1.1.1.1::gpib7,22::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Load/6060B/Dev0/Write".into(),
    }];
    let merged = merge_roster(&temporary, &newcomer);
    assert_eq!(merged.len(), 3);
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "a newly found instrument is recorded");
    assert!(rows.iter().any(|r| r["model"] == json!("6060B")));

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn a_roster_row_with_no_address_is_refused_rather_than_carried() {
    // THE ROW THAT GREW A CONSOLE. `bench.json` carried
    // `{"resource": "", "type": "Spectrum", "model": "unknown", "host": ""}`
    // and every check was blind to it: the resource gate matches VISA-shaped
    // strings and an empty string is not one, and the inventory rule is "a row
    // WITH an address declares a network". It built a tab for a spectrum
    // analyser, model unknown, at no address, whose Write topic nothing could
    // be listening on -- there is no instrument for an agent to bind.
    // PLAN-879.01.
    let temporary = std::env::temp_dir()
        .join(format!("oa-roster-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR", "type": "DMM",
                 "model": "34401A", "dev": 0},
                // No address, no host. Not the same thing as `addressable:
                // false`, which says the address is known and unreachable.
                {"resource": "", "type": "Spectrum", "model": "unknown",
                 "dev": 0, "host": ""},
            ]
        })).unwrap(),
    ).unwrap();

    let merged = merge_roster(&temporary, &[]);

    assert_eq!(merged.len(), 1, "the addressless row must not become a device");
    assert!(merged.iter().all(|d| !d.resource.is_empty()));
    assert!(merged.iter().all(|d| d.model != "unknown"),
            "a console was about to be built for an instrument at no address");

    // AND THE MEASURING ROW BESIDE IT IS UNTOUCHED. A gate that drops the bad
    // row by dropping the pass is not a gate, it is an outage.
    let kept = &merged[0];
    assert_eq!(kept.model, "34401A");
    assert!(kept.write_topic.ends_with("/Dev74/Write"), "{}", kept.write_topic);

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn the_route_table_becomes_the_networks_this_host_is_on() {
    // A fixture `/proc/net/route`, byte-for-byte as the kernel prints it on a
    // little-endian host: the address fields are network byte order read back
    // as a native word, so `00002C2C` is 44.44.0.0. A build host's real table
    // says nothing about the bench, which is why the parse is split out.
    const TABLE: &str = concat!(
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n",
        "enp12s0\t00000000\t012C2C2C\t0003\t0\t0\t100\t00000000\t0\t0\t0\n",
        "enp12s0\t00002C2C\t00000000\t0001\t0\t0\t100\t0000FFFF\t0\t0\t0\n",
        "docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n",
        "enp12s0\t0000A8C0\t00000000\t0001\t0\t0\t100\t0000FFFF\t0\t0\t0\n",
        "enp12s0\t0064A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n",
    );

    let networks = roster::parse_routes(TABLE);
    // Four, not five: the first row is the DEFAULT route — RTF_GATEWAY, zero
    // mask — and a network this host can reach is not a network it is on.
    assert_eq!(networks.len(), 4, "{networks:?}");

    // The bench, and the CIDR every addressed row in `bench.json` declares.
    assert_eq!(roster::network_for("44.44.44.111", &networks).as_deref(), Some("44.44.0.0/16"));
    assert_eq!(roster::network_for("172.17.0.9", &networks).as_deref(), Some("172.17.0.0/16"));

    // LONGEST PREFIX WINS. 192.168.100.7 is inside both the /16 and the /24,
    // and the /24 is the one a person would have written down.
    assert_eq!(roster::network_for("192.168.100.7", &networks).as_deref(), Some("192.168.100.0/24"));
    assert_eq!(roster::network_for("192.168.7.7", &networks).as_deref(), Some("192.168.0.0/16"));

    // Reached through a gateway, or not an address at all: no answer, and the
    // caller writes no `network` rather than a guessed one.
    assert_eq!(roster::network_for("10.0.0.1", &networks), None);
    assert_eq!(roster::network_for("bench-gpib.local", &networks), None);
    assert_eq!(roster::network_for("GPIB0", &networks), None);
    assert_eq!(roster::network_for("44.44.44", &networks), None);
    assert_eq!(roster::network_for("44.44.44.256", &networks), None);
}

#[test]
fn an_appended_row_declares_its_network_or_honestly_declares_none() {
    let temporary = std::env::temp_dir().join(format!("oa-roster-net-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]
").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({ "schemaVersion": 1, "devices": [] })).unwrap(),
    ).unwrap();

    let found = vec![
        // A resource whose second `::` field is not an address at all.
        Device {
            serial: String::new(),
            dtype: "DMM".into(), model: "34401A".into(),
            resource: "GPIB0::22::INSTR".into(),
            write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
        },
        // ...and one reached through a gateway rather than off an interface.
        Device {
            serial: String::new(),
            dtype: "Load".into(), model: "6060B".into(),
            resource: "TCPIP::203.0.113.9::gpib7,22::INSTR".into(),
            write_topic: "APK.audio/System/Protocols/visa/Device/Load/6060B/Dev0/Write".into(),
        },
    ];
    merge_roster(&temporary, &found);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in rows {
        // TEST-NET-3 and a bare `GPIB0`: no interface on any host contains
        // either, so the column is ABSENT. Never `null`, never a guess — a
        // wrong CIDR passes "an addressed row declares a network" and fails
        // "the network contains the host", which is the harder failure to read.
        assert!(row.get("network").is_none(), "guessed a network: {row}");
    }

    // The other half, and it has to be asked of this host rather than of a
    // fixture: the wiring. An address inside one of this host's own interface
    // ranges must come back written down, under the key `bench.json` uses.
    // Skipped where there is no such range — a container with no route table
    // is the ordinary case for the orchestrator, and it is the case the
    // assertions above already cover.
    let networks = roster::local_networks();
    // A range with room in it: a /31 or a host route has no address to build
    // that is not the base itself, and this half of the test would then be
    // asserting about an address outside every range — which is the other half.
    let roomy = networks.iter().copied().find(|(_, mask)| mask.count_ones() <= 30);
    if let Some((base, mask)) = roomy {
        let inside = base | (!mask & 0xff).max(1);
        let host = format!("{}.{}.{}.{}", inside >> 24 & 255, inside >> 16 & 255,
                           inside >> 8 & 255, inside & 255);
        let expected = roster::network_for(&host, &networks)
            .expect("an address built inside a local range is inside it");
        let near = vec![Device {
            serial: String::new(),
            dtype: "Scope".into(), model: "DSOX1204G".into(),
            resource: format!("TCPIP::{host}::INSTR"),
            write_topic: "APK.audio/System/Protocols/visa/Device/Scope/DSOX1204G/Dev0/Write".into(),
        }];
        merge_roster(&temporary, &near);
        let saved: Value = serde_json::from_str(
            &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
        let row = saved["devices"].as_array().unwrap().iter()
            .find(|r| r["model"] == json!("DSOX1204G")).expect("the scope was appended");
        assert_eq!(row["network"], json!(expected), "{row}");
    }

    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn the_merge_writes_state_json_beside_the_roster() {
    // `bench.json`'s own `_comment` names `state.json` and, until PLAN-947.01,
    // nothing wrote one — `ls` on the fixture's Database/ directory held only
    // the roster. This is the merge becoming the writer that comment promised.
    let temporary = std::env::temp_dir().join(format!("oa-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR",  "type": "DMM", "model": "34401A", "dev": 0},
                {"resource": "TCPIP::1.1.1.1::gpib7,11::INSTR", "type": "DMM", "model": "34401A", "dev": 1},
            ]
        })).unwrap(),
    ).unwrap();

    let live = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "TCPIP::1.1.1.1::gpib7,11::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];
    merge_roster(&temporary, &live);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(state_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "one row per resource the roster knows, not per answer");

    // The one this scan found: a live word, from the token, never "offline".
    let loud = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,11::INSTR")).unwrap();
    assert_eq!(loud["status"], json!("identified"));
    assert!(loud["checked"].as_str().is_some_and(|s| !s.is_empty()));

    // The one this scan missed: unconfirmed, not a tested absence — the
    // scan's own doc comment rules out calling a miss "offline" here.
    let quiet = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,4::INSTR")).unwrap();
    assert_eq!(quiet["status"], json!("unknown"));

    // No probe in this fixture, which is the ordinary case (a container with no
    // checkout mounted). The row carries no `detail` at all rather than a
    // placeholder word — absence is the honest form of "nobody measured".
    assert!(quiet.get("detail").is_none(), "no probe, no detail: {quiet}");

    let _ = std::fs::remove_dir_all(&temporary);
}

/// `unknown` was five situations wearing one word. The probe can tell four of
/// them apart, and this is that verdict reaching the file — PLAN-1025.01.
///
/// The stub stands in for `probe_bench_addresses.py` on purpose: the real one
/// pings the bench, so a test that ran it would assert about tonight's LAN
/// instead of about the fold. What IS asserted is the whole contract between
/// them — the script is found at the path the merge looks in, executed rather
/// than interpreted (so `and is executable` means something), its `instruments`
/// array is joined to the roster on `resource`, the verdict lands verbatim in
/// its own vocabulary, and an `identified` row is left alone.
#[test]
fn an_unknown_row_carries_the_probe_s_finer_verdict_when_the_probe_can_run() {
    let temporary = std::env::temp_dir().join(format!("oa-detail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::create_dir_all(temporary.join(".apk.scripts")).unwrap();

    // Shell, not Python: the merge EXECUTES the file, so the shebang is the
    // interpreter and the test needs no interpreter of its own.
    let probe = temporary.join(".apk.scripts/probe_bench_addresses.py");
    std::fs::write(
        &probe,
        "#!/bin/sh\ncat <<'JSON'\n{\"networks\": [\"lo:1.1.1.0/24\"], \"instruments\": [\n\
         {\"folder\": \"4_DMM/34401A_1-1-1-1-gpib7-4\", \"resource\": \"TCPIP::1.1.1.1::gpib7,4::INSTR\", \"verdict\": \"gateway-only\"},\n\
         {\"folder\": \"4_DMM/34401A_1-1-1-1-gpib7-11\", \"resource\": \"TCPIP::1.1.1.1::gpib7,11::INSTR\", \"verdict\": \"absent\"}\n]}\nJSON\n",
    ).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR",  "type": "DMM", "model": "34401A", "dev": 0},
                {"resource": "TCPIP::1.1.1.1::gpib7,11::INSTR", "type": "DMM", "model": "34401A", "dev": 1},
            ]
        })).unwrap(),
    ).unwrap();

    let live = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "TCPIP::1.1.1.1::gpib7,11::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];
    merge_roster(&temporary, &live);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(state_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();

    // The sweep missed it, and now the file says WHICH kind of miss: the
    // gateway in front of it answered and the instrument behind it did not.
    // That is a different next action from `absent`, and telling those two
    // apart is the whole of this plan.
    let quiet = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,4::INSTR")).unwrap();
    assert_eq!(quiet["status"], json!("unknown"), "status stays the token's word");
    assert_eq!(quiet["detail"], json!("gateway-only"), "the probe's verdict, verbatim");

    // Answered by a VISA transaction this pass. The probe's `absent` for the
    // same resource is the weaker measurement and must not be written beside a
    // stronger one it contradicts.
    let loud = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,11::INSTR")).unwrap();
    assert_eq!(loud["status"], json!("identified"));
    assert!(loud.get("detail").is_none(), "an identified row takes no second verdict: {loud}");

    let _ = std::fs::remove_dir_all(&temporary);
}

/// Two boxes of one model, found by two sweeps, must not land on one topic.
///
/// `Protocol-visa`'s `resource_manager.rs` counts `Dev<n>` per `(category,
/// model)` over ONE sweep's enumeration order, so the meter behind the GPIB
/// gateway and the meter on the local card BOTH arrive as `Dev0`. Appending
/// that verbatim is how 8 of the 28 Write topics under `7_Device_Consoles`
/// came to be claimed by two or three consoles — every button on the losing
/// panel driving the winning instrument. PLAN-519.01.
///
/// `Dev<id>` is now read off the instrument (`apkaudio_bench::dev_id`), so there
/// is no index to hand out or to collide over — but the guarantee is the same.
/// Three things are asserted, and the third is the one that makes the first two
/// safe: the newcomer is named for ITS OWN address, the listed row is named for
/// its own (the old counter migrated), and a serial shared by two addresses is
/// ONE identity, so the 33210A answering at three addresses still holds a single
/// `Dev<serial>` between them.
#[test]
fn a_second_box_of_the_same_model_never_shares_a_write_topic() {
    let temporary = std::env::temp_dir()
        .join(format!("apkaudio-roster-collide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // A NODE, not a bare directory — `roster_path` resolves through
    // `broker::node_directory`, which takes a candidate only when it holds a
    // module crate. Same fixture as `the_roster_keeps_a_bench_that_a_scan_missed`.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR", "type": "DMM",
                 "model": "34401A", "dev": 0},
                // One generator, three addresses, one serial — see the header.
                {"resource": "TCPIP::1.1.1.1::160::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
                {"resource": "TCPIP::1.1.1.1::171::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
            ]
        })).unwrap(),
    ).unwrap();

    // A DIFFERENT meter, on the local GPIB card, whose own sweep called it Dev0.
    let newcomer = vec![Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: "GPIB0::22::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    }];
    let merged = merge_roster(&temporary, &newcomer);

    let listed = merged.iter().find(|d| d.resource.ends_with("gpib7,4::INSTR")).unwrap();
    assert!(listed.write_topic.ends_with("/DMM/34401A/Dev74/Write"),
            "a listed row must be named for its own address: {}", listed.write_topic);
    let fresh = merged.iter().find(|d| d.resource == "GPIB0::22::INSTR").unwrap();
    assert!(fresh.write_topic.ends_with("/DMM/34401A/Dev022/Write"),
            "the newcomer is not named for its own address: {}", fresh.write_topic);
    assert_ne!(listed.write_topic, fresh.write_topic,
               "two boxes of one model share one Write topic");

    // Not just in memory — the record has to carry it, and the listed row's old
    // counter (`"dev": 0`) is migrated to the name, not left to disagree.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    let row = rows.iter().find(|r| r["resource"] == json!("GPIB0::22::INSTR")).unwrap();
    assert_eq!(row["dev"], json!("Dev022"), "the newcomer's name was not written down");
    let old = rows.iter().find(|r| r["resource"] == json!("TCPIP::1.1.1.1::gpib7,4::INSTR")).unwrap();
    assert_eq!(old["dev"], json!("Dev74"), "the old counter was not migrated");

    // The two addresses on one serial are one identity and hold one name —
    // naming by address must not split a box that is deliberately shared.
    // And since identity is the serial, they are ONE device, not two consoles.
    let generators: Vec<&Device> = merged.iter().filter(|d| d.dtype == "Generator").collect();
    assert_eq!(generators.len(), 1, "one serial, one instrument");
    for g in &generators {
        assert!(g.write_topic.ends_with("/Generator/33210A/DevMY48000299/Write"),
                "one instrument at two addresses was split: {}", g.write_topic);
    }

    let _ = std::fs::remove_dir_all(&temporary);
}

/// One resource named twice in ONE sweep is one row, and two are still two.
///
/// `merge_roster`'s append loop de-duplicates against `listed`, and `listed`
/// has to GROW as that loop runs — it used to be filled only from the rows
/// already on disk, so a resource the record had never seen that appeared twice
/// in a single sweep was appended twice, each append taking a free index, which
/// is two `Dev<n>` and two consoles for one box. 14 of the 52 rows in
/// `bench.json` were one interface address written over and over. PLAN-650.01.
///
/// The line that fixes it reads naturally as a de-duplication against the FILE,
/// which is what it used to be, so a refactor puts the old spelling back
/// without anything going red. This is that red. PLAN-878.01.
///
/// ASSERTED ON THE WRITTEN ROSTER, not only on the returned vector: the file is
/// what the next scan reads, and a merge that answered cleanly in memory while
/// writing the repeat down would leave the collision for tomorrow. The negative
/// is asserted beside it — two genuinely different addresses in one sweep are
/// still two rows — so the guard cannot be satisfied by dropping the append.
#[test]
fn one_resource_twice_in_one_sweep_is_one_row_and_two_addresses_are_two() {
    let temporary = std::env::temp_dir()
        .join(format!("apkaudio-roster-repeat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // The node fixture — `roster_path` resolves through `broker::node_directory`,
    // which takes a candidate only when it holds a module crate.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    // No roster on disk at all: every row below is one the record has never
    // seen, which is the only case the append loop's own de-duplication can be
    // measured in. A row already on file is caught by the earlier pass.
    let sweep = |resource: &str| Device {
        serial: String::new(),
        dtype: "DMM".into(),
        model: "34401A".into(),
        resource: resource.to_string(),
        write_topic: "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
    };
    // The repeat is not adjacent to itself on purpose: a guard that only
    // compared each row with the one before it would pass on a sorted sweep and
    // fail on the enumeration order a real scan produces.
    let found = vec![
        sweep("TCPIP::44.44.44.222::gpib7"),
        sweep("GPIB0::22::INSTR"),
        sweep("TCPIP::44.44.44.222::gpib7"),
    ];
    let merged = merge_roster(&temporary, &found);

    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    let repeats: Vec<&Value> = rows
        .iter()
        .filter(|r| r["resource"] == json!("TCPIP::44.44.44.222::gpib7"))
        .collect();
    assert_eq!(repeats.len(), 1,
               "one resource was written down {} times: {rows:#?}", repeats.len());

    // The negative. Two addresses that are genuinely two boxes stay two rows,
    // and they hold two different names — one row each is not enough if both
    // rows claim one `Dev<id>`.
    assert_eq!(rows.len(), 2, "the two distinct addresses did not both survive: {rows:#?}");
    let names: BTreeSet<&str> = rows
        .iter()
        .filter_map(|r| r["dev"].as_str())
        .collect();
    assert_eq!(names.len(), 2, "two boxes share one Dev name: {rows:#?}");

    // And the same shape in the returned vector, which is what `build` stamps
    // consoles from — one folder per row.
    let addresses: BTreeSet<&str> = merged.iter().map(|d| d.resource.as_str()).collect();
    assert_eq!(merged.len(), addresses.len(), "the merge returned a resource twice");

    let _ = std::fs::remove_dir_all(&temporary);
}

/// A second address for a box the bench already knows is not a second box.
///
/// PLAN-519.01 made the sweep's `Dev<n>` a suggestion, so a colliding newcomer
/// takes a free index. That is right for two boxes and WRONG for one box at two
/// addresses — the 33210A answers at `.160`, `.162` and `.171` and is one
/// instrument, so a fourth address for it must be the same device (today one
/// `Dev<serial>`) the other three already are rather than become a fifth generator. Until PLAN-787.01 `Device`
/// carried no serial, so the roster could not tell those two cases apart and the
/// operator joined them by typing `MY48000299` into two rows by hand.
///
/// The placeholder half is asserted here too, and it is the half that makes the
/// join safe: this bench has eight 34401As all answering serial `0`, and a join
/// that trusted the field would make them one meter with seven dead panels.
#[test]
fn one_box_at_a_second_address_is_one_device_and_a_placeholder_serial_joins_nothing() {
    let temporary = std::env::temp_dir()
        .join(format!("apkaudio-roster-serial-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    // A NODE, not a bare directory — `roster_path` resolves through
    // `broker::node_directory`, which takes a candidate only when it holds a
    // module crate. Same fixture as the two roster tests above.
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "devices": [
                {"resource": "TCPIP::1.1.1.1::160::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
                {"resource": "TCPIP::1.1.1.1::171::INSTR", "type": "Generator",
                 "model": "33210A", "dev": 0, "serial": "MY48000299"},
                // A meter with no serial of its own, holding Dev0.
                {"resource": "TCPIP::1.1.1.1::gpib7,4::INSTR", "type": "DMM",
                 "model": "34401A", "dev": 0},
            ]
        })).unwrap(),
    ).unwrap();

    let found = vec![
        // The SAME generator, on a third address this record has never seen,
        // and its own sweep counted it out as Dev0 — which is also the index
        // its own serial already holds.
        Device {
            dtype: "Generator".into(), model: "33210A".into(),
            resource: "TCPIP::1.1.1.1::162::INSTR".into(),
            serial: "MY48000299".into(),
            write_topic:
                "APK.audio/System/Protocols/visa/Device/Generator/33210A/Dev0/Write".into(),
        },
        // A DIFFERENT meter, whose *IDN? answered `0` in the serial field.
        // `0` is the query failing politely, and joining on it would put this
        // box onto gpib7,4's console.
        Device {
            dtype: "DMM".into(), model: "34401A".into(),
            resource: "GPIB0::22::INSTR".into(),
            serial: "0".into(),
            write_topic:
                "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev0/Write".into(),
        },
    ];
    let merged = merge_roster(&temporary, &found);

    // One generator, ONE device, at the address it answered at — with no hand
    // edit. Identity is the serial, so the three addresses are one console.
    let generators: Vec<&Device> = merged.iter().filter(|d| d.dtype == "Generator").collect();
    assert_eq!(generators.len(), 1, "one serial is one instrument");
    assert_eq!(generators[0].resource, "TCPIP::1.1.1.1::162::INSTR",
               "the device is where it answered, not where it used to be");
    for g in &generators {
        assert!(g.write_topic.ends_with("/Generator/33210A/DevMY48000299/Write"),
                "one instrument at three addresses was split: {}", g.write_topic);
    }

    // And the placeholder did NOT join: two meters, two names.
    let meters: Vec<&Device> = merged.iter().filter(|d| d.dtype == "DMM").collect();
    assert_eq!(meters.len(), 2);
    let fresh = meters.iter().find(|d| d.resource == "GPIB0::22::INSTR").unwrap();
    assert!(fresh.write_topic.ends_with("/DMM/34401A/Dev022/Write"),
            "serial '0' was believed and two meters became one: {}", fresh.write_topic);
    assert_ne!(meters[0].write_topic, meters[1].write_topic,
               "two meters share one Write topic");

    // The record has to carry the join, or the next scan allocates over it.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(roster_path(&temporary)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    let third = rows.iter()
        .find(|r| r["resource"] == json!("TCPIP::1.1.1.1::162::INSTR")).unwrap();
    assert_eq!(third["dev"], json!("DevMY48000299"),
               "the joined address was not written down under its serial's name");
    assert_eq!(third["serial"], json!("MY48000299"), "the serial did not reach the record");
    // A placeholder is never written down as if it were an identity.
    let meter = rows.iter().find(|r| r["resource"] == json!("GPIB0::22::INSTR")).unwrap();
    assert!(meter.get("serial").is_none(), "'0' was recorded as a serial: {meter}");

    let _ = std::fs::remove_dir_all(&temporary);
}


#[test]
fn a_bank_bar_is_named_for_its_slot_not_its_model_counter() {
    let mk = |model: &str, slot: u32, devn: u32| {
        let mut t = BTreeMap::new();
        t.insert("n".to_string(), (devn + 1).to_string());
        (t, Device {
            serial: String::new(),
            dtype: "Power".into(),
            model: model.into(),
            resource: format!("TCPIP::44.44.44.111::gpib7,30,{slot}::INSTR"),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/Power/{model}/Dev{devn}/Write"
            ),
        })
    };
    // One mainframe, three models, and slot 3 empty.
    let members = vec![mk("66101A", 0, 0), mk("66102A", 1, 0), mk("66102A", 2, 1),
                       mk("66104A", 4, 0), mk("66104A", 7, 3)];
    let names = bank_names(&members);
    // Keyed as BankBars parses a reading topic: "<model>/<device>".
    assert_eq!(names["66101A/Dev0"], json!("CH1 · 66101A"));
    // Two 66102As both counted from Dev0 by model — the slot tells them apart.
    assert_eq!(names["66102A/Dev0"], json!("CH2 · 66102A"));
    assert_eq!(names["66102A/Dev1"], json!("CH3 · 66102A"));
    // The empty slot is not closed up: nothing is called CH4 here.
    assert_eq!(names["66104A/Dev0"], json!("CH5 · 66104A"));
    assert_eq!(names["66104A/Dev3"], json!("CH8 · 66104A"));
    assert!(!names.values().any(|v| v == &json!("CH4 · 66104A")));

    // A STANDALONE instrument has no slot, so it is named for the address
    // it answers at. Eight meters on two gateways, and the label is the one
    // written on the front of each: gpib7,11 is gpib7,11 wherever it sorts.
    let meter = |host: &str, gpib: &str, devn: u32| {
        (BTreeMap::new(), Device {
            serial: String::new(),
            dtype: "DMM".into(),
            model: "34401A".into(),
            resource: format!("TCPIP::{host}::{gpib}::INSTR"),
            write_topic: format!(
                "APK.audio/System/Protocols/visa/Device/DMM/34401A/Dev{devn}/Write"
            ),
        })
    };
    let meters = vec![meter("44.44.44.111", "gpib7,4", 0),
                      meter("44.44.44.111", "gpib7,11", 1),
                      meter("44.44.44.222", "gpib7,1", 4)];
    let m = bank_names(&meters);
    assert_eq!(m["34401A/Dev0"], json!("111 · gpib7,4"));
    assert_eq!(m["34401A/Dev1"], json!("111 · gpib7,11"));
    // Same GPIB number, different gateway — the host tail keeps them apart.
    assert_eq!(m["34401A/Dev4"], json!("222 · gpib7,1"));
    assert!(!m.values().any(|v| v.as_str().unwrap_or("").starts_with("CH")));
}

#[test]
fn two_generators_at_two_addresses_group_by_type() {
    let a = "TCPIP::44.44.44.162::INSTR";
    let b = "TCPIP::44.44.44.33::INSTR";
    // Neither shares a box nor a gateway, so both of the older axes put
    // each one in a group of one — and a group of one is dropped.
    assert_ne!(group_key("chassis", "Generator", a), group_key("chassis", "Generator", b));
    assert_ne!(group_key("host", "Generator", a), group_key("host", "Generator", b));
    // The LINK page is a view over the bench, and there they meet.
    assert_eq!(group_key("type", "Generator", a), group_key("type", "Generator", b));
    // …but only with instruments of their own type.
    assert_ne!(group_key("type", "Generator", a), group_key("type", "DMM", b));
}

#[test]
fn the_slug_distinguishes_identical_models() {
    // This bench has eight 34401As all reporting serial "0", so the model
    // alone would name all eight the same thing.
    let a = device_slug("34401A", "TCPIP::44.44.44.111::gpib7,4::INSTR");
    let b = device_slug("34401A", "TCPIP::44.44.44.111::gpib7,11::INSTR");
    assert_ne!(a, b);
    // Everything non-alphanumeric in the resource tail collapses to a dash;
    // only the model/tail join is an underscore. (The Python docstring
    // renders this as `34401A_44-44-44-111_gpib7-4`, which its own code does
    // not produce — the generated folders on disk carry the dash.)
    assert_eq!(a, "34401A_44-44-44-111-gpib7-4");
    // No resource at all falls back to the bare model.
    assert_eq!(device_slug("N9340B", ""), "N9340B");
}

#[test]
fn substitution_rewrites_key_names_as_well_as_values() {
    // The key is the panel's identity in the frontend tree, so eight copies
    // named `PSU_Module_${n}` must become eight DIFFERENT names.
    let mut tokens = BTreeMap::new();
    tokens.insert("n".to_string(), "3".to_string());
    let doc = json!({ "PSU_Module_${n}": { "label": "Module ${n}" } });
    let out = substitute(&doc, &tokens);
    assert!(out.get("PSU_Module_3").is_some());
    assert_eq!(out["PSU_Module_3"]["label"], "Module 3");

    // An unknown token is left alone rather than blanked — a `<value>` SCPI
    // placeholder must survive to KOMAND's own substitution pass.
    let out = substitute(&json!({"cmd": "VOLT ${unknown}"}), &tokens);
    assert_eq!(out["cmd"], "VOLT ${unknown}");
}

#[test]
fn every_handler_gets_its_target_model_and_slot() {
    let mut caps = HashMap::new();
    caps.insert("66104A".to_string(), json!({ "model": "66104A" }));
    let doc = json!({
        "Panel": { "fields": { "v": { "komand_handler": { "verb": "set" } } } }
    });
    let (bound, handlers) = prepare(
        &doc,
        &device("66104A", "TCPIP::44.44.44.111::gpib7,30,4::INSTR"),
        None,
        &caps,
    );
    assert_eq!(handlers.0, 1);
    let h = &bound["Panel"]["fields"]["v"]["komand_handler"];
    assert_eq!(h["model"], "66104A");
    assert!(h["target"].as_str().unwrap().ends_with("/Write"));
    // SCPI channels are 1-based, the GPIB secondary address is 0-based —
    // slot 4 addresses itself as channel 5.
    assert_eq!(h["params"]["chan"], "5");
}

#[test]
fn a_marked_block_becomes_one_strip_per_channel() {
    // The scope's amplitude tab is ONE channel strip in the panel file. The
    // 4-channel Rigol must get four of them, each driving its own channel.
    let mut doc = json!({ "AMPLITUDE": { "blocks": {
        "Trigger": { "label": "Trigger" },
        "Channel_${n}": {
            "label": "${label}",
            "fields": { "scale": {
                "color": "${color}",
                "komand_handler": { "command": "Set_Channel_Scale" },
            } },
        },
    }}});
    repeat_channels(&mut doc, "DS1104Z", Some(4));
    let blocks = &doc["AMPLITUDE"]["blocks"];

    for i in 1..=4 {
        let strip = &blocks[format!("Channel_{i}")];
        assert_eq!(strip["label"], format!("CH{i}"));
        // The index is what turns `:CHANnel<n>:SCALe` into this channel's
        // knob; without it all four strips drive channel one.
        let params = &strip["fields"]["scale"]["komand_handler"]["params"];
        assert_eq!(params["n"], i.to_string());
        assert_eq!(params["chan"], i.to_string());
    }
    // Distinct colours, and the unmarked block untouched.
    assert_ne!(blocks["Channel_1"]["fields"]["scale"]["color"],
               blocks["Channel_2"]["fields"]["scale"]["color"]);
    assert_eq!(blocks["Trigger"]["label"], "Trigger");
    assert!(blocks.get("Channel_${n}").is_none());
}

#[test]
fn a_marked_array_entry_repeats_too_and_a_two_channel_scope_gets_two() {
    // The DATASET graph names one series per channel, and an array entry has
    // no key to carry the mark — so the mark is inside it.
    let mut doc = json!({ "DATASET": { "blocks": { "G": { "fields": { "g": {
        "traces": [{ "id": "CH${n}", "komand_listen": "waveform_${n}/samples" }],
    }}}}}});
    repeat_channels(&mut doc, "54641D", Some(2));
    let traces = doc["DATASET"]["blocks"]["G"]["fields"]["g"]["traces"]
        .as_array()
        .expect("still an array");
    assert_eq!(traces.len(), 2);
    assert_eq!(traces[0]["komand_listen"], "waveform_1/samples");
    assert_eq!(traces[1]["id"], "CH2");
}

#[test]
fn a_model_with_no_channel_count_loses_the_strip_rather_than_showing_a_token() {
    // `${n}` left on screen is a widget that lies about which channel it
    // drives, and a knob that writes `:CHANnel${n}:SCALe` writes nothing.
    let mut doc = json!({ "AMPLITUDE": { "blocks": {
        "Trigger": { "label": "Trigger" },
        "Channel_${n}": { "label": "${label}" },
    }}});
    repeat_channels(&mut doc, "TBS2000B", None);
    let blocks = &doc["AMPLITUDE"]["blocks"];
    assert!(blocks.get("Trigger").is_some());
    assert_eq!(blocks.as_object().unwrap().len(), 1);
}

/// EVERY AUTHORED SHEET THAT NAMES AN ADDRESS NAMES THE NETWORK IT IS ON.
///
/// `bench.json` asks every addressed row for the CIDR its host sits inside, and
/// PLAN-815.01 is the plan about a row that wrote an address and no network.
/// A `<Model>.gui` sheet can declare a `resource` too — that is the whole of
/// `declared_devices` — and until PLAN-1031.01 nothing asked the same question
/// of it.
///
/// THE REASON IT WENT UNASKED IS THE SHAPE OF THE SWEEP, not the rule. The gate
/// that held this walked `*.json`; a `.gui` file is JSON content under a name
/// that is not `.json`, so 181 of them were never opened — the same blind spot
/// `*.generated-by-apkaudio` sat in for the life of that gate (PLAN-932.01).
/// One `.gui` in the tree declares an address today and it does carry its
/// network; the plan was carved for the 182nd, which would have added one in
/// silence. `*.komand` (16) and `*.old` (24) declare no address at all — one
/// `.komand` mentions a resource inside a bench NOTE, which is prose and not a
/// declaration — so there is nothing to widen for them and this comment is that
/// finding, recorded so the next reader does not re-run the same sweep from
/// zero.
///
/// AGAINST THE REAL TREE, because a fixture agrees with whoever wrote it. The
/// gate this replaces is gone with the script folder it lived in; `cargo test`
/// is what runs now.
#[test]
fn every_gui_sheet_that_declares_an_address_declares_its_network() {
    let root = crate::repository_root();
    let library = crate::library_root(&root);
    assert!(library.is_dir(), "no instrument library at {}", library.display());

    let mut sheets = 0usize;
    let mut addressed = 0usize;
    let mut silent: Vec<String> = vec![];
    let mut stack = vec![library.clone()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().map_or(true, |e| e != "gui") {
                continue;
            }
            sheets += 1;
            let Ok(body) = std::fs::read_to_string(&path) else { continue };
            let Ok(document) = serde_json::from_str::<Value>(&body) else {
                // A `.gui` that is not JSON is a different defect and not this
                // test's; it is counted as a sheet and skipped, not passed over
                // in silence.
                silent.push(format!("{} does not parse as JSON", path.display()));
                continue;
            };
            let Some(declared) = document.get("declared") else { continue };
            if declared.get("resource").and_then(Value::as_str).unwrap_or("").is_empty() {
                continue;
            }
            addressed += 1;
            let network = declared.get("network").and_then(Value::as_str).unwrap_or("");
            if network.is_empty() {
                silent.push(format!(
                    "{} declares a resource and no network",
                    path.display()
                ));
            }
        }
    }

    assert!(sheets > 100, "only {sheets} .gui sheets found under {}", library.display());
    assert!(
        silent.is_empty(),
        "a sheet names an address without naming the network it is on:\n  {}",
        silent.join("\n  ")
    );
    // Not a ceiling, a floor: the one authored declaration in this tree is the
    // case this test exists to keep honest, and a run that found zero of them
    // is a run that proved nothing.
    assert!(addressed >= 1, "no .gui sheet declares an address, so nothing was checked");
}

#[test]
fn an_instrument_that_never_answers_is_declared_rather_than_discovered() {
    // The HP 3235 matrix takes commands and answers none, so `*IDN?` gets
    // nothing and no scan can see it. Its sheet says where it is instead,
    // and names the command that puts it in a known state — resolved
    // through the model's OWN vocabulary, so the address lives in the sheet
    // and the words live in the KOMAND table.
    let temporary = std::env::temp_dir().join(format!("oa-declared-{}", std::process::id()));
    // The library's own layout: the family folder is `INSTRUMENT:Router`, and
    // the type the sheet declares is still the bare `Router`.
    let directory = temporary.join("Instruments").join("INSTRUMENT:Router").join("3235");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("3235.gui"), r#"{
        "model": "3235", "type": "Router", "manufacturer": "HP",
        "declared": {
            "resource": "TCPIP::44.44.44.222::gpib7,10::INSTR",
            "listen_only": true,
            "on_connect": ["Open_All", "No_Such_Command"]
        }
    }"#).unwrap();
    std::fs::write(directory.join("3235.komand"),
        r#"{"do": {"Open_All": {"scpi": "OPEN 000-999"}}}"#).unwrap();

    let found = declared_devices(&temporary);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].resource, "TCPIP::44.44.44.222::gpib7,10::INSTR");
    assert_eq!(found[0].dtype, "Router");
    assert!(found[0].listen_only, "the heartbeat must know not to probe it");
    // The real command resolved; the fictional one was dropped with a
    // complaint rather than sent as its own name.
    assert_eq!(found[0].on_connect, vec!["OPEN 000-999".to_string()]);

    // A sheet with no resource is a declaration of nothing.
    std::fs::write(directory.join("3235.gui"),
        r#"{"model": "3235", "type": "Router", "declared": {"listen_only": true}}"#).unwrap();
    assert!(declared_devices(&temporary).is_empty());
    let _ = std::fs::remove_dir_all(&temporary);
}

#[test]
fn a_readout_widget_is_pointed_at_the_reply_topic() {
    let caps = HashMap::new();
    let doc = json!({ "P": { "fields": { "m": { "komand_readout": true } } } });
    let (bound, _) = prepare(&doc, &device("66104A", ""), None, &caps);
    assert_eq!(
        bound["P"]["fields"]["m"]["topic"],
        "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0/Read"
    );
}

#[test]
fn domains_come_from_the_model_not_the_template() {
    // The 8V module and the 60V module share one template; only the model's
    // capability sheet can tell the widgets apart.
    let mut caps = HashMap::new();
    caps.insert(
        "66104A".to_string(),
        json!({ "model": "66104A", "domains": { "volt": { "min": 0, "max": 60 } } }),
    );
    let doc = json!({ "P": { "fields": { "v": { "komand_domain": "volt" } } } });
    let (bound, _) = prepare(&doc, &device("66104A", ""), None, &caps);
    assert_eq!(bound["P"]["fields"]["v"]["domain"]["max"], 60);
}

#[test]
fn chunking_splits_banks_and_all_means_one_group() {
    let items = vec![1, 2, 3, 4, 5];
    assert_eq!(chunk(&items, &json!("all")), vec![vec![1, 2, 3, 4, 5]]);
    assert_eq!(chunk(&items, &json!(2)), vec![vec![1, 2], vec![3, 4], vec![5]]);
    let empty: Vec<i32> = vec![];
    assert!(chunk(&empty, &json!("all")).is_empty());
}

#[test]
fn template_key_order_becomes_tab_order() {
    // Alphabetically `amplitude` precedes `bandwidth`, so this test only
    // means anything because serde_json is built with preserve_order: the
    // point is that the AUTHORED order wins, whatever it is.
    let doc: Value =
        serde_json::from_str(r#"{"zulu": {"type": "OcaBin"}, "alpha": {"type": "OcaBin"}}"#)
            .unwrap();
    let keys: Vec<&String> = doc.as_object().unwrap().keys().collect();
    assert_eq!(keys, vec!["zulu", "alpha"], "key order was not preserved");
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

/// The refusal is the whole safety of the flag: `build` prunes stamped folders
/// this pass did not produce, so a rebuild from an empty list would DELETE the
/// console tree rather than leave it alone.
#[test]
fn rebuilding_from_no_stamps_refuses_rather_than_pruning() {
    let temporary = std::env::temp_dir().join(format!("oa-norebuild-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:FrontEnd").join("Gui_Frames")).unwrap();
    stage_baremetal(&temporary);

    assert!(devices_from_stamps(&temporary).is_empty());
    let refused = rebuild_from_stamps(&temporary);
    assert!(refused.is_err(), "an empty stamp walk must refuse, not rebuild");
    assert!(
        refused.unwrap_err().contains("refusing to rebuild"),
        "the refusal must say why, so the operator does not reach for --force",
    );

    let _ = std::fs::remove_dir_all(&temporary);
}

/// PLAN-1029.01. `apkaudio-orchestrator v0.1.0` is the only thing a rebuild has
/// ever said about the binary writing the tree, and that string has never
/// changed — so an operator could not tell a fresh build from one predating a
/// pruning rule. The binary's own mtime can, and this is the decision behind the
/// line, taken apart from the filesystem that supplies it.
#[test]
fn a_binary_older_than_its_own_sources_says_so() {
    use std::time::{Duration, SystemTime};
    let built = SystemTime::UNIX_EPOCH + Duration::from_secs(1_757_000_000);

    // Source written a minute after the build: stale, and the sentence counts it.
    let note = super::stale_binary_note(Some(built), Some(built + Duration::from_secs(60)));
    assert!(note.as_deref().unwrap().contains("60s BEFORE"), "{note:?}");

    // Built after the source it compiled: nothing to say.
    assert_eq!(super::stale_binary_note(Some(built + Duration::from_secs(60)), Some(built)), None);

    // THE ONE-SECOND FLOOR. A build and the file it compiled routinely share a
    // timestamp, and a warning on every fresh build is a warning nobody reads.
    assert_eq!(super::stale_binary_note(Some(built), Some(built)), None);
    assert_eq!(
        super::stale_binary_note(Some(built), Some(built + Duration::from_millis(999))),
        None
    );

    // The container carries the binary and no sources; a missing half is not a
    // reason to refuse to rebuild a console tree.
    assert_eq!(super::stale_binary_note(Some(built), None), None);
    assert_eq!(super::stale_binary_note(None, Some(built)), None);
}


/// A roster fixture node with `rows`, returning its root.
fn roster_fixture(tag: &str, rows: Value) -> PathBuf {
    let temporary = std::env::temp_dir().join(format!("apkaudio-roster-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Protocol-mqtt")).unwrap();
    std::fs::write(temporary.join("APK:BareMetal/Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    std::fs::create_dir_all(temporary.join("APK:BareMetal/Core/Database")).unwrap();
    std::fs::write(
        roster_path(&temporary),
        serde_json::to_string_pretty(&json!({"schemaVersion": 1, "devices": rows})).unwrap(),
    ).unwrap();
    temporary
}

fn generator(resource: &str, serial: &str) -> Device {
    Device {
        dtype: "Generator".into(), model: "33210A".into(),
        resource: resource.into(), serial: serial.into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Generator/33210A/Dev0/Write".into(),
    }
}

/// DHCP moved the 33210A from .155 to .152 and gave .155 to a Chromecast. The
/// roster follows the SERIAL: the row is rewritten to .152, keeps its name (a
/// LAN instrument is `Dev<serial>`, so the move does not rename it), and the
/// old address is not presented as current anywhere.
#[test]
fn a_roster_row_follows_its_serial_to_a_new_address() {
    let root = roster_fixture("relocate", json!([
        {"resource": "TCPIP::44.44.44.155::INSTR", "type": "Generator", "model": "33210A",
         "dev": 0, "host": "44.44.44.155", "serial": "MY48000299"},
    ]));
    let merged = merge_roster(&root, &[generator("TCPIP::44.44.44.152::INSTR", "MY48000299")]);

    assert_eq!(merged.len(), 1, "moved, not appended as a second generator");
    assert_eq!(merged[0].resource, "TCPIP::44.44.44.152::INSTR");
    assert!(merged[0].write_topic.ends_with("/Generator/33210A/DevMY48000299/Write"),
            "{}", merged[0].write_topic);

    let saved: Value = serde_json::from_str(&std::fs::read_to_string(roster_path(&root)).unwrap()).unwrap();
    let rows = saved["devices"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["resource"], json!("TCPIP::44.44.44.152::INSTR"));
    assert_eq!(rows[0]["host"], json!("44.44.44.152"));
    assert_eq!(rows[0]["dev"], json!("DevMY48000299"));

    let state: Value = serde_json::from_str(&std::fs::read_to_string(state_path(&root)).unwrap()).unwrap();
    let row = &state["devices"][0];
    assert_eq!(row["resource"], json!("TCPIP::44.44.44.152::INSTR"));
    assert_eq!(row["status"], json!("identified"));
    assert_eq!(row["resource_is_current"], json!(true));

    let _ = std::fs::remove_dir_all(&root);
}

/// The N9340B is not on the network at all. Its row stays (rows are never
/// deleted) but its address is the LAST KNOWN one, and nothing says otherwise:
/// state.json marks it not current, and its console folder is named for the
/// serial rather than an address it no longer has.
#[test]
fn an_absent_instrument_keeps_its_row_but_not_a_current_address() {
    let root = roster_fixture("absent", json!([
        {"resource": "TCPIP0::192.168.1.188::INSTR", "type": "Spectrum", "model": "N9340B",
         "dev": 1, "host": "192.168.1.188", "serial": "CN09004321"},
    ]));
    let merged = merge_roster(&root, &[]);
    assert_eq!(merged.len(), 1);
    let state: Value = serde_json::from_str(&std::fs::read_to_string(state_path(&root)).unwrap()).unwrap();
    assert_eq!(state["devices"][0]["status"], json!("unknown"));
    assert_eq!(state["devices"][0]["resource_is_current"], json!(false));
    assert_eq!(device_folder_slug(&merged[0]), "N9340B_CN09004321",
               "the folder must not carry an address the box no longer has");

    let _ = std::fs::remove_dir_all(&root);
}

/// A DIFFERENT box answering at a listed address is not the row's instrument:
/// it neither marks the row identified nor relabels it, and it is appended as
/// itself.
#[test]
fn another_box_at_a_listed_address_is_not_the_listed_instrument() {
    let root = roster_fixture("usurped", json!([
        {"resource": "TCPIP::44.44.44.33::INSTR", "type": "Generator", "model": "33210A",
         "dev": 0, "host": "44.44.44.33", "serial": "MY48000299"},
    ]));
    let merged = merge_roster(&root, &[generator("TCPIP::44.44.44.33::INSTR", "MY00000001")]);
    assert_eq!(merged.len(), 2, "the newcomer is its own instrument");
    let newcomer = merged.iter().find(|d| d.serial == "MY00000001").unwrap();
    assert!(newcomer.write_topic.ends_with("/DevMY00000001/Write"), "{}", newcomer.write_topic);
    let old = merged.iter().find(|d| d.serial == "MY48000299").unwrap();
    assert_ne!(old.write_topic, newcomer.write_topic, "two boxes share one Write topic");

    let state: Value = serde_json::from_str(&std::fs::read_to_string(state_path(&root)).unwrap()).unwrap();
    let rows = state["devices"].as_array().unwrap();
    let old = rows.iter().find(|r| r["serial"] == json!("MY48000299")).unwrap();
    assert_eq!(old["status"], json!("unknown"), "{old}");
    let new = rows.iter().find(|r| r["serial"] == json!("MY00000001")).unwrap();
    assert_eq!(new["status"], json!("identified"), "{new}");

    let _ = std::fs::remove_dir_all(&root);
}

/// A row that never recorded a serial learns it from the box answering at its
/// address — and from then on follows the serial.
#[test]
fn a_serial_less_row_learns_its_serial_and_then_follows_it() {
    let root = roster_fixture("learn", json!([
        {"resource": "TCPIP::44.44.44.66::INSTR", "type": "Spectrum", "model": "N9340B",
         "dev": 0, "host": "44.44.44.66"},
    ]));
    let analyser = |resource: &str| Device {
        dtype: "Spectrum".into(), model: "N9340B".into(), resource: resource.into(),
        serial: "CN03480580".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Spectrum/N9340B/Dev0/Write".into(),
    };
    merge_roster(&root, &[analyser("TCPIP::44.44.44.66::INSTR")]);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(roster_path(&root)).unwrap()).unwrap();
    assert_eq!(saved["devices"][0]["serial"], json!("CN03480580"));

    let merged = merge_roster(&root, &[analyser("TCPIP::44.44.44.70::INSTR")]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].resource, "TCPIP::44.44.44.70::INSTR");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(roster_path(&root)).unwrap()).unwrap();
    assert_eq!(saved["devices"][0]["resource"], json!("TCPIP::44.44.44.70::INSTR"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_visa_folder_is_named_for_its_serial_and_a_serial_less_one_for_its_address() {
    let mut d = generator("TCPIP::44.44.44.152::INSTR", "MY48000299");
    assert_eq!(device_folder_slug(&d), "33210A_MY48000299");
    d.serial = String::new();
    assert_eq!(device_folder_slug(&d), device_slug("33210A", "TCPIP::44.44.44.152::INSTR"));
    // Not a VISA device: unchanged, whatever its serial.
    let cast = Device {
        dtype: "Speaker".into(), model: "Google_Home_Mini".into(), resource: "44.44.44.160".into(),
        serial: "abc123".into(), write_topic: "APK.audio/System/Protocols/cast/x/Write".into(),
    };
    assert_eq!(device_folder_slug(&cast), device_slug("Google_Home_Mini", "44.44.44.160"));
}

/// The bench family's folder is `INSTRUMENT:<Family>` and its panel is in
/// `gui/`; the NAME the template is asked for stays bare. A bare folder (a
/// pre-prefix tree, or a crate root's `gui/dante/`) still resolves.
#[test]
fn a_family_folder_is_prefixed_and_its_name_is_not() {
    let temporary = std::env::temp_dir().join(format!("oa-family-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    let prefixed = temporary.join("INSTRUMENT:DMM").join("gui");
    std::fs::create_dir_all(&prefixed).unwrap();
    std::fs::create_dir_all(temporary.join("dante")).unwrap();

    assert_eq!(family_directory(&temporary, "DMM"), temporary.join("INSTRUMENT:DMM"));
    assert_eq!(family_directory(&temporary, "dante"), temporary.join("dante"));
    assert_eq!(family_directory(&temporary, "Nothing"), temporary.join("Nothing"));

    // And against the shipped library: every bench family's panel is found in
    // its prefixed folder's `gui/`, asked for by its bare name.
    let root = repository_root();
    let dmm = template(&root, "DMM", "");
    assert!(dmm.is_file(), "no DMM panel at {}", dmm.display());
    assert!(dmm.ends_with("INSTRUMENT:DMM/gui/DMM.json"), "{}", dmm.display());
    let _ = std::fs::remove_dir_all(&temporary);
}
