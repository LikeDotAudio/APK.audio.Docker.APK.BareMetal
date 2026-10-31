// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `topics`: the rebuild rule and where the Hunters table publishes.

use super::*;

/// The hunters table publishes where the AUTHORED live tables publish.
///
/// `System/Gui/Discovered` is not admitted by the topic grammar — every one of
/// its live topics classifies as `unknown` — and it has survived only because
/// every frame naming it is generated and untracked, so the layout validator
/// never read one. `hunters.json` is tracked and authored, so it is read, and
/// the first thing it would have been told is that its topic does not parse.
/// Moving this constant back under `LIVE_TABLE_PREFIX` fails the contracts
/// lane, not this test — this test is here so the reason is not re-discovered.
#[test]
fn the_hunters_table_is_not_published_under_the_undeclared_root() {
    assert_eq!(HUNTERS_TOPIC.as_str(), "APK.audio/Gui/Hunters");
    assert!(
        !HUNTERS_TOPIC.starts_with(LIVE_TABLE_PREFIX.as_str()),
        "the grammar does not admit {}, and this table is read by a tracked frame",
        *LIVE_TABLE_PREFIX
    );
    // Its digest key cannot collide with a protocol category, which shares the
    // map: no category name can contain a NUL.
    assert!(HUNTERS_DIGEST_KEY.contains('\0'));
}

/// The panel builder rebuilds on a LIVE scan-state announcement and on nothing
/// else (PLAN-3316.01 step 6.6): the VISA scan asks for a redraw by announcing,
/// so a reconnect's retained replay of the same topic must not redraw, and no
/// other topic may.
#[test]
fn only_a_live_scan_state_announcement_asks_for_a_rebuild() {
    const STATE: &str = "APK.audio/System/Protocols/visa/Scan/State";
    assert!(super::announces_a_rebuild(STATE, false));
    assert!(!super::announces_a_rebuild(STATE, true), "a retained replay is state, not a request");
    assert!(!super::announces_a_rebuild("APK.audio/System/Protocols/visa/Scan/Log", false));
    assert!(!super::announces_a_rebuild("APK.audio/System/Protocols/visa/Device/Rescan", false));
}
