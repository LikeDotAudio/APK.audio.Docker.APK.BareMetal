// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `library.rs` — the library root, the template walk and its depth bound, the INSTRUMENT: prefix.

use super::*;
use std::collections::BTreeMap;
use crate::instruments::fixtures::repository_root;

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

/// The bench family's folder is `INSTRUMENT.<Family>` and its panel is in
/// `gui/`; the NAME the template is asked for stays bare. A bare folder (a
/// pre-prefix tree, or a crate root's `gui/dante/`) still resolves.
#[test]
fn a_family_folder_is_prefixed_and_its_name_is_not() {
    let temporary = std::env::temp_dir().join(format!("oa-family-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    let prefixed = temporary.join("INSTRUMENT.DMM").join("gui");
    std::fs::create_dir_all(&prefixed).unwrap();
    std::fs::create_dir_all(temporary.join("dante")).unwrap();

    assert_eq!(family_directory(&temporary, "DMM"), temporary.join("INSTRUMENT.DMM"));
    assert_eq!(family_directory(&temporary, "dante"), temporary.join("dante"));
    assert_eq!(family_directory(&temporary, "Nothing"), temporary.join("Nothing"));

    // And against the shipped library: every bench family's panel is found in
    // its prefixed folder's `gui/`, asked for by its bare name.
    let root = repository_root();
    let dmm = template(&root, "DMM", "");
    assert!(dmm.is_file(), "no DMM panel at {}", dmm.display());
    assert!(dmm.ends_with("INSTRUMENT.DMM/gui/DMM.json"), "{}", dmm.display());
    let _ = std::fs::remove_dir_all(&temporary);
}
