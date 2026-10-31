// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `presence_status`: the presence join's effect on rows.

use super::*;
use apkaudio_contracts::presence;
use crate::discovered::rows::{row_state, rows_for, status::unix_now};
use crate::discovered::{ingest, presence_status};

const METRO: &str = "APK.audio/System/Protocols/dante/Device/Metro16";

const METRO_PRESENCE: &str = "APK.audio/Discovery/dante/dante:Metro16";

fn metro_state() -> State {
    let mut state = State::default();
    ingest(&mut state, &format!("{METRO}/name"), "Metro16", true);
    ingest(&mut state, &format!("{METRO}/last_online"), presence::ONLINE_NOW, true);
    ingest(&mut state, &format!("{METRO}/presence_topic"), METRO_PRESENCE, true);
    state
}

fn folded(state: &State) -> Collected {
    let mut collected = state.collected.clone();
    presence_status::fold(&mut collected, state);
    collected
}

/// The link is not a column, and the document is not a row.
#[test]
fn presence_link_and_document_are_not_device_fields() {
    let mut state = metro_state();
    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":null,"lastDiscovered":"2026-09-17T06:00:00.000Z"}"#,
        true,
    );
    let row = &state.collected["dante"]["Metro16"];
    assert!(!row.contains_key("presence_topic"));
    assert_eq!(state.collected.len(), 1, "no row for the Discovery topic itself");
    assert!(state.presence.contains_key(METRO_PRESENCE));
}

/// A hunter still asserting `-1` does not outvote the tracker's offline.
#[test]
fn presence_decides_row_state_over_the_hunters_own_fields() {
    let mut state = metro_state();
    let now = unix_now();
    assert_eq!(row_state(&folded(&state)["dante"]["Metro16"], now), "online", "no document yet: hunter's -1");

    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":"2026-09-17T09:00:05.000Z","lastDiscovered":"2026-09-17T08:58:35.000Z"}"#,
        true,
    );
    let collected = folded(&state);
    let row = &collected["dante"]["Metro16"];
    assert_eq!(row_state(row, now), "offline");
    let (_, rows) = rows_for("dante", &collected["dante"], false);
    assert!(rows[0]["last_seen"].starts_with("offline since "), "{}", rows[0]["last_seen"]);

    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T10:00:00.000Z","lastOffline":"2026-09-17T09:00:05.000Z","lastDiscovered":"2026-09-17T10:00:00.000Z"}"#,
        true,
    );
    assert_eq!(row_state(&folded(&state)["dante"]["Metro16"], now), "online");
}

/// A stream row finds the presence its HOST is kept under.
#[test]
fn presence_a_stream_row_reads_its_hosts_link() {
    let mut state = State::default();
    ingest(&mut state, "APK.audio/System/Protocols/ravenna/Device/node1/Stream_A/name", "Stream A", true);
    ingest(
        &mut state,
        "APK.audio/System/Protocols/ravenna/Device/node1/presence_topic",
        "APK.audio/Discovery/ravenna/ravenna:node1",
        true,
    );
    ingest(
        &mut state,
        "APK.audio/Discovery/ravenna/ravenna:node1",
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":"2026-09-17T07:00:00.000Z","lastDiscovered":null}"#,
        true,
    );
    let collected = folded(&state);
    let row = collected["ravenna"].values().next().unwrap();
    assert_eq!(row[presence_status::STATE_FIELD], "offline");
}

/// Hidden, so a table never grows a column for the join.
#[test]
fn presence_fields_are_hidden_columns() {
    let mut state = metro_state();
    ingest(
        &mut state,
        METRO_PRESENCE,
        r#"{"lastOnline":"2026-09-17T06:00:00.000Z","lastOffline":null,"lastDiscovered":null}"#,
        true,
    );
    let collected = folded(&state);
    let (headers, _) = rows_for("dante", &collected["dante"], false);
    assert!(headers.iter().all(|h| !h.starts_with("_presence")), "{headers:?}");
}
