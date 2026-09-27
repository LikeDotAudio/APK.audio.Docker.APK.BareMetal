// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `modules::walk`: the descent, against fixtures and against this repository.

use super::*;
use crate::broker::fixtures::scratch;
use crate::repository_root;

/// THE TEST THAT WOULD HAVE CAUGHT 091bcc9f, and the reason the two above
/// it did not: they write the ini themselves, so they only ever prove the
/// reader agrees with the test about where the file is. Both were green
/// through the whole window in which `endpoints_from_ini` read nothing at
/// all. This one asks the REPOSITORY instead, and a folder rename moves the
/// answer under it.
#[test]
fn every_protocol_crate_in_this_repository_resolves_by_its_token() {
    let root = repository_root();
    let modules = module_dirs(&root);
    assert!(
        !modules.is_empty(),
        "{} holds no module crate -- this test is asserting against the real tree",
        node_directory(&root).display()
    );

    let mut found = 0usize;
    for path in &modules {
        let name = module_name(path).unwrap();
        let token = protocol_token(name)
            .unwrap_or_else(|| panic!("{name} was walked as a module and carries no token"));
        found += 1;
        let resolved = protocol_crate_dir(&root, token)
            .unwrap_or_else(|| panic!("{name} declares token `{token}` and did not resolve"));
        assert!(resolved.is_dir(), "{} is not a directory", resolved.display());
    }

    // A floor, not an equality: crates get added. Zero is the failure this
    // exists to name -- a loop that matches nothing reads as an empty tree.
    assert!(found >= 20, "only {found} protocol crates matched; the folder naming has moved again");
}

/// THE DEFECT ITSELF, and `cargo test` reproduces the launch for free:
/// a test binary runs with `cwd` set to the crate directory, which is
/// exactly how `rust.py` starts the orchestrator. A root read from there
/// built `<crate>/APK:BareMetal/backend/ComProtocols`, a path that has
/// never existed, and every reader below it failed quietly (PLAN-285.01).
#[test]
fn the_root_is_the_repository_and_not_the_directory_this_was_started_in() {
    let working = std::env::current_dir().unwrap();
    // The module WALK, not the node alone: the crates are in the plugin pod
    // beside the node since every stack became a repository, and the node
    // on a checkout holds none of them.
    if !module_dirs(&working).is_empty() {
        // Started from the repository root, so both answers agree and there
        // is nothing here to tell apart. Not a failure -- the launcher is
        // simply not the one this test is about.
        return;
    }
    let root = repository_root();
    assert_ne!(root, working);
    assert!(
        !module_dirs(&root).is_empty(),
        "{:?} hold no module crate; the root did not survive the launch",
        module_roots(&root)
    );
}

/// Both spellings of MacLookup are on disk after 091bcc9f. The live one wins.
#[test]
fn a_current_folder_outranks_a_legacy_one_of_the_same_token() {
    let directory = scratch("both-spellings");
    let node = directory.join("APK:BareMetal");
    for folder in ["apkaudio-fake", "Protocol-fake"] {
        std::fs::create_dir_all(node.join(folder)).unwrap();
        std::fs::write(node.join(folder).join("config.ini"), "[fake]\n").unwrap();
    }
    assert_eq!(protocol_crate_dir(&directory, "fake"), Some(node.join("Protocol-fake")));
    let _ = std::fs::remove_dir_all(&directory);
}

/// The vendor crates are one level further down, and until 2026-09-05
/// nothing that walked this tree went there: `chromecast` published 150
/// retained topics from a folder both the publisher and the census reported
/// as not existing.
#[test]
fn a_vendor_crate_is_a_module_too() {
    let directory = scratch("vendor-depth");
    let node = directory.join("APK:BareMetal");
    std::fs::create_dir_all(node.join("Protocol-mqtt")).unwrap();
    std::fs::write(node.join("Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    let vendor = node.join("Vendors/Google/Discovery:ChromeCast");
    std::fs::create_dir_all(&vendor).unwrap();
    std::fs::write(vendor.join("config.ini"), "[chromecast]\n").unwrap();

    assert_eq!(module_dirs(&directory), vec![node.join("Protocol-mqtt"), vendor.clone()]);
    assert_eq!(protocol_crate_dir(&directory, "chromecast"), Some(vendor));
    let _ = std::fs::remove_dir_all(&directory);
}

/// EVERY STACK ITS OWN REPOSITORY: the crates are `<pod>/APK:plugin:<NAME>/SRC`
/// beside the node, not under it, and a vendor crate is one level further
/// down in its stack's `SRC/`. The node still resolves — it holds `Core/` and
/// no module — and the walk reaches the pod from it.
#[test]
fn the_plugin_pod_beside_the_node_is_walked_too() {
    let directory = scratch("pod-stacks");
    let pod = directory.join("APK:PODS").join(PLUGIN_POD);
    let node = pod.join("APK:BareMetal/SRC");
    std::fs::create_dir_all(node.join("Core")).unwrap();
    std::fs::write(node.join("Core/Cargo.toml"), "[workspace]\n").unwrap();
    let mqtt = pod.join("APK:lib:MQTT/SRC");
    std::fs::create_dir_all(&mqtt).unwrap();
    std::fs::write(mqtt.join("config.ini"), "[mqtt]\n").unwrap();
    let vendor = pod.join("APK:plugin:CHROMECAST/SRC/Discovery:ChromeCast");
    std::fs::create_dir_all(&vendor).unwrap();
    std::fs::write(vendor.join("config.ini"), "[chromecast]\n").unwrap();
    // Not a module: the builder's plane is not one, and a target dir is skipped.
    let builder = pod.join("APK:plugins:Build/SRC");
    std::fs::create_dir_all(&builder).unwrap();
    std::fs::write(builder.join("config.ini"), "[build]\n").unwrap();

    assert_eq!(node_directory(&directory), node);
    assert_eq!(module_dirs(&directory), vec![mqtt.clone(), vendor.clone()]);
    assert_eq!(module_name(&mqtt), Some("APK:lib:MQTT"));
    assert_eq!(protocol_crate_dir(&directory, "mqtt"), Some(mqtt));
    assert_eq!(protocol_crate_dir(&directory, "chromecast"), Some(vendor));
    let _ = std::fs::remove_dir_all(&directory);
}
