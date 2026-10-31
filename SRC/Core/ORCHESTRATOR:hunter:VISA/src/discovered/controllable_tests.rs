// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for the Controllable and All_Discovered pivots in `pivots`, held against `controllable.json`.

use super::*;
use crate::discovered::fixtures::fields;
#[cfg(feature = "monorepo-parity")]
use crate::discovered::fixtures::{inlined_frame, PROTOCOLS_TREE};
#[cfg(feature = "monorepo-parity")]
use crate::discovered::topics::CONTROLLABLE_TOPIC;

/// The frame the `Controllable` tab is drawn from. `include_str!` for the same
/// reason `HUNTERS_FRAME` is: a folder rename becomes a build error here rather
/// than a panic on somebody's full run.
///
/// OPT-IN (`--features monorepo-parity`): the frame is WEB.Frontend-Assets',
/// and the default build of this repository reads no other repository's files.
#[cfg(feature = "monorepo-parity")]
const CONTROLLABLE_FRAME: &str = include_str!(
    "../../../../../../../POD.THIN/WEB.Frontend-Assets/SRC/FrontEnd/Gui_Frames/5_Protocols/65_Controllable/controllable.json"
);

/// The same four-way tie the hunters table has, for the same reason.
///
///   PIVOT     `build_controllable_rows` — the keys the bus carries.
///   FRAME     `controllable.json` `headers` — the columns the panel draws.
///   TOPIC     frame `topic` vs `CONTROLLABLE_TOPIC`.
///   SNAPSHOT  `APK:OS/system/trees/Protocols.json` — the inlined cold-start copy.
///
/// `OcaTable` draws a header it has no key for as an empty cell and says
/// nothing, so a renamed column ships rather than failing — which on THIS table
/// would read as a device whose console could not be named.
///
/// Run against the shipped console library rather than a fixture: the whole
/// claim of this table is that a listed device has a panel that was actually
/// generated, and a fixture manifest could satisfy the column contract while
/// the shipped one lists a family nobody authored.
#[cfg(feature = "monorepo-parity")]
#[test]
fn the_controllable_frame_topic_snapshot_and_pivot_agree_on_every_column() {
    let frame: serde_json::Value =
        serde_json::from_str(CONTROLLABLE_FRAME).expect("controllable.json is not valid JSON");
    let table = &frame["Controllable"]["blocks"]["Controllable"];
    assert_eq!(
        table["type"], "OcaTable",
        "controllable.json no longer holds the table this test ties the pivot to"
    );
    assert_eq!(
        table["topic"].as_str(),
        Some(CONTROLLABLE_TOPIC.as_str()),
        "the frame subscribes to a topic the orchestrator does not publish"
    );

    let headers: Vec<&str> = table["headers"]
        .as_array()
        .expect("the table declares no `headers` array")
        .iter()
        .map(|header| header.as_str().expect("a header is not a string"))
        .collect();
    assert!(!headers.is_empty(), "a table with no headers draws nothing");

    let root = crate::compiled_repository_root()
        .expect("this test reads the repository the crate was compiled out of");

    // One family with an authored console, one without. DMM because there are
    // eight of them on this bench and it is the family the request came in
    // about; `ember` because nobody has drawn one.
    let mut collected = Collected::new();
    collected.entry("DMM".to_string()).or_default().insert(
        "TCPIP::44.44.44.111::gpib7,4::INSTR".to_string(),
        fields(&[
            ("model", "34401A"),
            ("resource", "TCPIP::44.44.44.111::gpib7,4::INSTR"),
            ("connected", "1"),
            ("last_online", "-1"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/DMM/Dev4"),
        ]),
    );
    collected.entry("ember".to_string()).or_default().insert(
        "Node 1".to_string(),
        fields(&[("_topic_prefix", "APK.audio/System/Protocols/ember/Device/N1")]),
    );

    let rows = build_controllable_rows(&root, &collected, false);
    assert_eq!(
        rows.len(),
        1,
        "a family with no authored console is not controllable and must not be listed"
    );

    for header in &headers {
        assert!(
            rows[0].contains_key(*header),
            "column `{header}` has no key in the row the pivot builds — it can only draw blank"
        );
    }
    // `_row_state` is the widget's colour and `_topic_prefix` is what GO joins
    // on. Both are read by OcaTable and neither is a column.
    for key in rows[0].keys() {
        assert!(
            headers.contains(&key.as_str()) || key == "_row_state" || key == "_topic_prefix",
            "the pivot writes `{key}`, which controllable.json declares no column for"
        );
    }

    assert_eq!(rows[0]["device"], "34401A");
    assert_eq!(rows[0]["console"], "DMM", "the console that will open, not the tab it was found on");
    assert_eq!(rows[0]["family"], "DMM");
    assert_eq!(rows[0]["address"], "TCPIP::44.44.44.111::gpib7,4::INSTR");

    let tree: serde_json::Value =
        serde_json::from_str(PROTOCOLS_TREE).expect("Protocols.json is not valid JSON");
    let inlined = inlined_frame(&tree, "Protocols/65_Controllable/controllable.json")
        .expect("the frame tree carries no node for controllable.json");
    assert_eq!(
        inlined, &frame,
        "APK:OS/system/trees/Protocols.json inlines a stale copy of controllable.json — \
         rebuild it with `python3 .apk.scripts/build_os_manifests.py`"
    );
}

/// Every row carries the prefix GO joins on, or it is not a row.
///
/// The table's claim is "you can open this". A row whose device recorded no
/// `_topic_prefix` has no topic for a console to bind and would draw a button
/// that could never do anything — which is worse than being absent, because the
/// absence is honest and the button is a promise.
#[test]
fn a_device_with_no_topic_prefix_is_not_called_controllable() {
    let root = crate::compiled_repository_root().expect("the repository this crate compiled from");

    let mut collected = Collected::new();
    let dmms = collected.entry("DMM".to_string()).or_default();
    dmms.insert(
        "with".to_string(),
        fields(&[
            ("model", "34401A"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/DMM/Dev4"),
        ]),
    );
    dmms.insert("without".to_string(), fields(&[("model", "34401A")]));

    let rows = build_controllable_rows(&root, &collected, false);
    assert_eq!(rows.len(), 1, "the row with nothing for GO to open was listed anyway");
    assert!(rows[0].contains_key("_topic_prefix"));
}

/// The All_Discovered pivot keeps the prefix, so its GO column exists at all.
///
/// `build_connection_map_rows` names seven columns and used to drop everything
/// else, underscore keys included — so the one table listing every discovered
/// device was the one table from which none of them could be opened. The seven
/// named columns are still the seven; this asserts the eighth, unnamed key
/// survives the pivot.
#[test]
fn the_all_discovered_pivot_carries_the_prefix_go_joins_on() {
    let mut collected = Collected::new();
    collected.entry("DMM".to_string()).or_default().insert(
        "one".to_string(),
        fields(&[
            ("model", "34401A"),
            ("resource", "TCPIP::44.44.44.111::gpib7,4::INSTR"),
            ("_topic_prefix", "APK.audio/System/Protocols/visa/Device/DMM/Dev4"),
        ]),
    );
    // A capture point or a MIDI port has none, and must not acquire one here.
    collected
        .entry("midi".to_string())
        .or_default()
        .insert("Port 1".to_string(), fields(&[("device", "Input Dev0")]));

    let rows = build_connection_map_rows(&collected, false);
    let dmm = rows.iter().find(|r| r["device"] == "34401A").expect("the meter row");
    assert_eq!(
        dmm["_topic_prefix"], "APK.audio/System/Protocols/visa/Device/DMM/Dev4",
        "the prefix was dropped and GO has nothing to open"
    );
    let midi = rows.iter().find(|r| r["device"] == "Input Dev0").expect("the port row");
    assert!(
        !midi.contains_key("_topic_prefix"),
        "a prefix was invented for a row that never had one"
    );
}
