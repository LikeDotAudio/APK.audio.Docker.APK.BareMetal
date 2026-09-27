// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `modules::node`: the node is the directory that holds the crates.

use super::*;
use crate::broker::fixtures::scratch;

/// THE NODE IS THE DIRECTORY THAT HOLDS THE CRATES, and a directory that
/// kept the name and lost them is not it. Both halves are asserted here,
/// because the old `backend_dir` passed the first and there was no second:
/// it returned a path whose only qualification was its spelling, and that
/// path had been empty since the flatten.
#[test]
fn the_node_is_the_directory_that_holds_the_crates() {
    let directory = scratch("node-dir");
    let node = directory.join("APK:BareMetal");
    std::fs::create_dir_all(node.join("Protocol-mqtt")).unwrap();
    std::fs::write(node.join("Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
    assert_eq!(node_directory(&directory), node);

    // The same tree one stack across AND one level down, which is where a
    // checkout keeps it since the stacks were cut into `SRC/` and `Docker/`.
    // The fixture builds the shape the expectation names: it used to write
    // the crate at the pre-split level and then assert the post-split
    // answer, so it asked `node_directory` for a directory that holds no
    // crates -- which is the one thing this test exists to refuse.
    // PLAN-788.01.
    let split = scratch("node-dir-split");
    let across = split.join("APK:PODS/APK:BareMetal/SRC/Protocol-mqtt");
    std::fs::create_dir_all(&across).unwrap();
    std::fs::write(across.join("config.ini"), "[mqtt]\n").unwrap();
    assert_eq!(node_directory(&split), split.join("APK:PODS/APK:BareMetal/SRC"));

    // A folder with the right name and no crates in it loses to nothing --
    // there is no better candidate -- but it must not read as populated.
    //
    // THE PATH THE NEXT LINE BUILDS IS DEAD ON PURPOSE AND STAYS COUNTED.
    // It is the dissolved level, constructed as a NEGATIVE FIXTURE: this
    // assertion is the proof that a directory carrying the old shape and no
    // crates does not satisfy `holds_a_module`. Repointing it at a live path
    // would delete the test. `check_baremetal_stale_paths.py` counts it and is
    // right to -- that ratchet must not judge whether a mention is a defect, so
    // a mention kept on purpose is declared HERE, beside the code, and never
    // exempted in `baremetal_module_facts.py:STALE_PATHS`. PLAN-861.02.
    let empty = scratch("node-dir-empty");
    std::fs::create_dir_all(empty.join("APK:BareMetal/backend/ComProtocols")).unwrap();
    assert!(!holds_a_module(&node_directory(&empty)));

    for directory in [directory, split, empty] {
        let _ = std::fs::remove_dir_all(&directory);
    }
}
