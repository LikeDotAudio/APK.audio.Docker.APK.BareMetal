// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for the Hunters pivot in `pivots`, held against `hunters.json` and the tree snapshot.

use super::*;
#[cfg(feature = "monorepo-parity")]
use crate::discovered::fixtures::{inlined_frame, PROTOCOLS_TREE};
#[cfg(feature = "monorepo-parity")]
use crate::discovered::topics::HUNTERS_TOPIC;
use crate::discovered::{ingest, State};

/// The frame the Hunters panel is drawn from, read at COMPILE TIME rather than
/// resolved at run time.
///
/// Five tests in this crate reach a sibling tree by counting `..` from
/// `CARGO_MANIFEST_DIR`, and all five fail today: the move under `APK:DOCKERS/`
/// put `APK:FrontEnd` and `APK:Softapps` beneath a different container root, so
/// four-parents-up stopped naming the repository and started naming
/// `APK:BareMetal`. `include_str!` cannot rot that way — the next folder
/// rename is a build error here rather than a panic on somebody's full run.
///
/// OPT-IN (`--features monorepo-parity`): the frame is WEB.Frontend-Assets',
/// and the default build of this repository reads no other repository's files.
#[cfg(feature = "monorepo-parity")]
const HUNTERS_FRAME: &str = include_str!(
    "../../../../../../../POD.THIN/WEB.Frontend-Assets/SRC/FrontEnd/Gui_Frames/5_Protocols/0_Hunters/hunters.json"
);

/// One table, four statements of it, held together in both directions.
///
/// `OcaTable` resolves a header to a row key by exact match and draws a header
/// it has no key for as an EMPTY CELL — no error, no log line, and it reads as
/// an agent that did not report. So a renamed column is shipped, not caught,
/// and the four places that name these columns can each drift alone:
///
///   PIVOT     `build_hunter_rows` — the keys the bus actually carries.
///   FRAME     `hunters.json` `headers` — the columns the panel draws.
///   TOPIC     `hunters.json` `topic` vs `HUNTERS_TOPIC` — the frame must
///             subscribe to what `publish_live_tables` retains, or the table is
///             permanently empty and nothing anywhere says why.
///   SNAPSHOT  `APK:OS/system/trees/Protocols.json` — the inlined cold-start
///             copy of the frame.
///
/// Both directions, because they are different failures: a header with no key
/// is a column that can only ever be blank, and a key with no header is a fact
/// the pivot computes that nothing ever shows.
///
/// The column is `finding` rather than `detail`: it answers what the agent
/// FOUND or why it found nothing, and `detail` is the leaf's name on the bus,
/// not the question. That is a naming decision this test now pins on all four.
#[cfg(feature = "monorepo-parity")]
#[test]
fn the_hunters_frame_topic_snapshot_and_pivot_agree_on_every_column() {
    let frame: serde_json::Value =
        serde_json::from_str(HUNTERS_FRAME).expect("hunters.json is not valid JSON");
    let table = &frame["Hunters"]["blocks"]["Hunters"];
    assert_eq!(
        table["type"], "OcaTable",
        "hunters.json no longer holds the table this test ties the pivot to"
    );

    assert_eq!(
        table["topic"].as_str(),
        Some(HUNTERS_TOPIC.as_str()),
        "the frame subscribes to a topic the orchestrator does not publish"
    );

    let headers: Vec<&str> = table["headers"]
        .as_array()
        .expect("the table declares no `headers` array")
        .iter()
        .map(|header| header.as_str().expect("a header is not a string"))
        .collect();
    assert!(!headers.is_empty(), "a table with no headers draws nothing");

    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/state", "listening", true);
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/detail", "2 UDP port(s), L2 yes", true);
    ingest(&mut state, "APK.audio/System/Protocols/ptp/Agent/interface", "enp5s0f0", true);

    let rows = build_hunter_rows(&state.agents);
    assert_eq!(rows.len(), 1, "one row per agent, not one per fact");

    for header in &headers {
        assert!(
            rows[0].contains_key(*header),
            "column `{header}` has no key in the row the pivot builds — it can only draw blank"
        );
    }
    // `_row_state` is the widget's three-value colour, derived here and
    // deliberately not a column. Everything else must be one.
    for key in rows[0].keys() {
        assert!(
            headers.contains(&key.as_str()) || key == "_row_state",
            "the pivot writes `{key}`, which hunters.json declares no column for"
        );
    }

    assert_eq!(rows[0]["agent"], "ptp");
    assert_eq!(rows[0]["state"], "listening");
    assert_eq!(rows[0]["interface"], "enp5s0f0");
    assert_eq!(rows[0]["finding"], "2 UDP port(s), L2 yes");

    let tree: serde_json::Value =
        serde_json::from_str(PROTOCOLS_TREE).expect("Protocols.json is not valid JSON");
    let inlined = inlined_frame(&tree, "Protocols/0_Hunters/hunters.json")
        .expect("the frame tree carries no node for hunters.json");
    assert_eq!(
        inlined, &frame,
        "APK:OS/system/trees/Protocols.json inlines a stale copy of hunters.json — \
         rebuild it with `python3 .apk.scripts/build_os_manifests.py`"
    );
}

/// One row per AGENT — the pivot the per-family `Agent` block cannot do.
///
/// The property/value block answers "what did the ptp agent say"; this answers
/// "which agents are hunting". The distinction is the whole reason the table
/// exists, and it is one `.map()` away from silently becoming the other.
#[test]
fn the_fleet_table_is_one_row_per_agent_not_one_per_fact() {
    let mut state = State::default();
    for (proto, word) in [("ptp", "listening"), ("avb", "listening"), ("dnssd", "unavailable")] {
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/state"), word, true);
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/detail"), "x", true);
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/interface"), "eth0", true);
    }
    let rows = build_hunter_rows(&state.agents);
    assert_eq!(rows.len(), 3, "three agents, nine facts, three rows");
    let agents: Vec<&str> = rows.iter().map(|r| r["agent"].as_str()).collect();
    assert_eq!(agents, ["avb", "dnssd", "ptp"], "BTreeMap order, so the table does not churn");
}

/// The colour is derived from the contract's vocabulary, and `partial` is amber.
///
/// `partial` was added to `AgentState` precisely because a half-open capture is
/// neither of the other two; collapsing it to `online` or `offline` here would
/// undo that at the only place a reader sees it.
#[test]
fn partial_is_amber_and_an_unadmitted_word_is_shown_as_itself() {
    let mut state = State::default();
    for (proto, word) in [
        ("ptp", "listening"),
        ("avb", "partial"),
        ("dnssd", "unavailable"),
        // A publisher that did not go through `agent_state.rs`.
        ("rogue", "up"),
    ] {
        ingest(&mut state, &format!("APK.audio/System/Protocols/{proto}/Agent/state"), word, true);
    }
    let rows = build_hunter_rows(&state.agents);
    let by_agent: std::collections::BTreeMap<&str, &Fields> =
        rows.iter().map(|r| (r["agent"].as_str(), r)).collect();

    assert_eq!(by_agent["ptp"]["_row_state"], "online");
    assert_eq!(by_agent["avb"]["_row_state"], "unknown", "partial is amber, not green");
    assert_eq!(by_agent["dnssd"]["_row_state"], "offline");

    // The word itself is never rewritten, so an undeclared publisher is visible
    // as an undeclared publisher rather than as ordinary bad news.
    assert_eq!(by_agent["rogue"]["state"], "up");
    assert_eq!(by_agent["rogue"]["_row_state"], "unknown");
}

/// An agent that names no interface leaves the cell EMPTY, never stale.
///
/// `agent_state.rs` clears the retained `interface` topic by publishing an
/// empty payload; the pivot must reproduce that as an empty cell rather than
/// omitting the key, or `OcaTable` has nothing to overwrite the previous row
/// with. `dnssd` is the real case: `mdns_sd` browses whatever it can join and
/// does not report which.
#[test]
fn an_agent_that_names_no_interface_gets_an_empty_cell() {
    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/dnssd/Agent/state", "listening", true);
    ingest(&mut state, "APK.audio/System/Protocols/dnssd/Agent/detail",
           "browsing _services._dns-sd._udp.local.", true);

    let rows = build_hunter_rows(&state.agents);
    assert_eq!(rows[0]["interface"], "", "absent, not missing");
    assert!(rows[0].contains_key("interface"));
}
