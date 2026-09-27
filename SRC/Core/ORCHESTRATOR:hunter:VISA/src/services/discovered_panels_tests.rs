// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `discovered_panels::panel_output`: a source checkout's frame tree
//! is never where the Discovered mirror writes (PLAN-3391.01) — and neither is
//! its node's `state.json` or `bench.json` (LOOSE-state-json).

use std::path::{Path, PathBuf};

use super::{is_checkout, panel_output};

/// A fresh directory with `dirs` made under it.
fn fixture(name: &str, dirs: &[&str]) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("apkaudio-panel-output-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for dir in dirs {
        std::fs::create_dir_all(root.join(dir)).expect("fixture dir");
    }
    root
}

/// The run that wrote 165 generated files into the thin client: a checkout,
/// no directory named. It must write nowhere.
#[test]
fn a_checkout_writes_no_panel_files() {
    let root = fixture("checkout", &[
        "PODS/POD:THIN/web:Frontend-Assets/SRC/FrontEnd/Gui_Frames",
    ]);
    assert!(is_checkout(&root));
    assert_eq!(panel_output(&root, None), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// The older split's name is a checkout too.
#[test]
fn a_legacy_checkout_writes_no_panel_files() {
    let root = fixture("legacy", &["APK:PODS"]);
    assert_eq!(panel_output(&root, None), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// The node: `/app` holds `FrontEnd/` (the `gui-frames` volume) and the staged
/// `APK:DOCKERS/` configs, and no pods. It keeps writing its own tree — this is
/// the path the live Node-BareMetal depends on.
#[test]
fn the_image_layout_still_writes_its_own_tree() {
    let root = fixture("image", &["FrontEnd/Gui_Frames", "APK:DOCKERS/APK:BareMetal"]);
    assert!(!is_checkout(&root), "APK:DOCKERS alone is the image, not a checkout");
    assert_eq!(panel_output(&root, None), Some(root.clone()));
    let _ = std::fs::remove_dir_all(&root);
}

/// A named scratch directory wins on either layout.
#[test]
fn a_named_directory_is_where_the_panels_go() {
    let root = fixture("named", &["PODS"]);
    let scratch = Path::new("/tmp/apkaudio-panels-scratch");
    assert_eq!(panel_output(&root, Some(scratch)), Some(scratch.to_path_buf()));
    let _ = std::fs::remove_dir_all(&root);
}

/// And the real one: the repository this binary was compiled out of is a
/// checkout, so a plain run from it writes nothing into the thin client.
#[test]
fn the_repository_this_was_built_from_is_a_checkout() {
    let Some(root) = crate::compiled_repository_root() else {
        // Built somewhere with no checkout beside it (the image's build stage).
        return;
    };
    assert!(is_checkout(&root), "{} holds the pods", root.display());
    assert_eq!(panel_output(&root, None), None);
}

// ── The node's own files follow the panels (LOOSE-state-json) ────────────────
//
// A `--panels-into` run built into the scratch directory and still rewrote
// the checkout's `Core/Database/state.json` (and `bench.json`, when a device
// was new), because the roster merge wrote beside where it READ.

const STATE: &str = "Core/Database/state.json";
const ROSTER: &str = "Core/Database/bench.json";

/// A node at `root` itself (a `Core` workspace is what marks it), holding a
/// one-row roster, with `dirs` made beside it.
fn node(name: &str, dirs: &[&str]) -> PathBuf {
    let root = fixture(name, dirs);
    std::fs::create_dir_all(root.join("Core/Database")).unwrap();
    std::fs::write(root.join("Core/Cargo.toml"), "[workspace]\n").unwrap();
    std::fs::write(
        root.join(ROSTER),
        r#"{"schemaVersion": 1, "devices": [{"resource": "TCPIP::1.1.1.1::INSTR", "type": "DMM", "model": "34401A", "dev": 0}]}"#,
    )
    .unwrap();
    root
}

/// A live VISA answer the roster has never seen, so the merge appends a row
/// and has a `bench.json` to write as well as a `state.json`.
fn newcomer() -> Vec<crate::instruments::Device> {
    vec![crate::instruments::Device {
        dtype: "Generator".into(),
        model: "33210A".into(),
        resource: "TCPIP::2.2.2.2::INSTR".into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Generator/33210A/Dev0/Write".into(),
        serial: "MY00000042".into(),
    }]
}

#[test]
fn a_build_into_a_scratch_directory_writes_the_node_s_state_there_and_not_in_the_root() {
    let root = node("state-scratch", &["PODS"]);
    let scratch = fixture("state-scratch-into", &[]);
    let roster_before = std::fs::read(root.join(ROSTER)).unwrap();

    crate::instruments::build_into(&root, &scratch, &newcomer());

    assert!(!root.join(STATE).exists(), "the checkout's state.json must not be written");
    assert_eq!(std::fs::read(root.join(ROSTER)).unwrap(), roster_before,
               "the checkout's bench.json must not be written");
    assert!(scratch.join(STATE).is_file(), "the scratch run's state lands beside its panels");
    let copied = std::fs::read_to_string(scratch.join(ROSTER)).unwrap();
    assert!(copied.contains("TCPIP::2.2.2.2::INSTR"), "the appended roster goes to scratch: {copied}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn a_checkout_building_into_itself_writes_no_state() {
    let root = node("state-checkout", &["PODS"]);
    assert!(is_checkout(&root));
    crate::instruments::build_into(&root, &root, &newcomer());
    assert!(!root.join(STATE).exists(), "a checkout run is not the node's liveness");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_node_building_into_itself_still_writes_its_state() {
    let root = node("state-node", &["FrontEnd/Gui_Frames"]);
    assert!(!is_checkout(&root));
    crate::instruments::build_into(&root, &root, &newcomer());
    assert!(root.join(STATE).is_file(), "the node's own run keeps writing state.json");
    let _ = std::fs::remove_dir_all(&root);
}
