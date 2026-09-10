// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The fenced-JSON rule `build_grabbag` reads widget documents by, asserted.
//!
//! This was a loose `test_regex.rs` in the crate root — a `fn main()` beside
//! `Cargo.toml`, compiled by no target, holding its own second copy of the
//! fenced-json regex and running it over a path hard-coded as four `..` hops
//! into a `libControl/faders/Fader/Readme.md` beneath a top-level `APK:FrontEnd`.
//! Three faults in one line: that file does not exist, the `..` hops resolved against
//! whatever directory the operator happened to be in, and `APK:FrontEnd` stopped
//! being a top-level directory at the `APK:DOCKERS/APK:audio:WebPortal/`
//! reorganisation. Its `.unwrap()` meant running it could only panic.
//!
//! It now calls `super::extract_readme_json` — the function `build_grabbag`
//! actually calls — so the rule is asserted once rather than transcribed twice,
//! and it reads its input from string literals rather than from disk, for the
//! reason `families_tests` does: a test that had to find a document could only
//! assert the rule where a document happened to survive. That no widget
//! `Readme.md` survives anywhere under `libControl` today is PLAN-1130.01, not
//! this module's business.

use super::extract_readme_json;

/// The shape a widget document carries: prose, one fenced `json` block, prose.
const WIDGET_DOC: &str = "# Fader\n\nWhat it is.\n\n```json\n{\"Fader\": {\"kind\": \"fader\"}}\n```\n\nWhat it is not.\n";

#[test]
fn extracts_the_fenced_block_from_a_widget_document() {
    let value = extract_readme_json(WIDGET_DOC).expect("a well-formed fenced json block must parse");
    assert_eq!(value["Fader"]["kind"], "fader");
}

/// The `(?s)` in the pattern is load-bearing: a widget block is many lines, and
/// without it `.` stops at the first newline and the capture is empty.
#[test]
fn spans_newlines_inside_the_block() {
    let doc = "```json\n{\n  \"a\": 1,\n  \"b\": [2, 3]\n}\n```\n";
    let value = extract_readme_json(doc).expect("a multi-line block must parse");
    assert_eq!(value["b"][1], 3);
}

/// Only the `json`-tagged fence counts. A widget document that shows a JSX or
/// shell example must not have it read as its schema.
#[test]
fn ignores_fences_that_are_not_tagged_json() {
    assert!(extract_readme_json("```jsx\n<Fader />\n```\n").is_none());
    assert!(extract_readme_json("```\n{\"a\": 1}\n```\n").is_none());
}

/// A document with no block at all, and one whose block is not JSON, both answer
/// `None` rather than panicking — which is the whole difference from the
/// `.unwrap()` this module replaced.
#[test]
fn declines_rather_than_panics_on_absent_or_malformed_input() {
    assert!(extract_readme_json("# Fader\n\nNo block here.\n").is_none());
    assert!(extract_readme_json("").is_none());
    assert!(extract_readme_json("```json\n{not json,}\n```\n").is_none());
}

/// **The grab-bag has to actually contain something.**
///
/// A LEG WHOSE YIELD IS ZERO MUST FAIL SOMETHING — PLAN-1130.01 step 3, and the
/// reason both of `build_grabbag`'s legs could point at directories that do not
/// exist for as long as they did. `/api/grabbag` answered `components: []` on
/// every request and nothing anywhere said so: an endpoint serving an empty
/// list reads exactly like a bench with no widgets.
///
/// A FLOOR, NOT AN EXACT COUNT. The tree holds 43 `sample.json` today and a
/// widget added or retired must not turn this red; what must turn it red is the
/// walk finding NOTHING, which is what a moved tree or a renamed marker file
/// does. Ten is well under the real number and well over an accident.
///
/// Skipped rather than failed where there is no checkout under the binary, the
/// way `main_tests` skips: the container carries no source tree to walk.
#[test]
fn the_grabbag_serves_components_rather_than_an_empty_list() {
    let Some(root) = crate::compiled_repository_root() else {
        return; // the container's case; no tree to walk.
    };
    let bag = super::build_grabbag(&root);
    let components = bag["components"]
        .as_array()
        .expect("the grab-bag must carry a `components` array");
    assert!(
        components.len() >= 10,
        "the grab-bag served {} component(s) — every leg of build_grabbag is \
         walking a directory that is not there",
        components.len(),
    );
    // AND THEY HAVE TO BE ADDRESSABLE. A component with no name is one the
    // picker cannot list, so a leg that found files and parsed nothing out of
    // them would still be caught here rather than counted as a success.
    assert!(
        components
            .iter()
            .all(|c| c["name"].as_str().is_some_and(|n| !n.is_empty())),
        "a component reached the grab-bag with no name",
    );
}
