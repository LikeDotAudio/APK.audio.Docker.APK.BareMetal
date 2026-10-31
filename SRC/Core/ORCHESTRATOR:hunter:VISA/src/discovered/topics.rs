// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Every topic string the Discovered mirror reads or writes, and the one rule
//! about them: which message asks for a rebuild.

use std::sync::LazyLock;

use apkaudio_contracts::topics;

use super::presence_status;

// BUILT BY THE CONTRACT, NOT SPELLED HERE (SDK/contracts audit BM-06). Each is
// a `LazyLock<String>` because the builders validate at run time; every input
// below is a literal segment, so a failure would be a contract change and
// panics at first use rather than publishing somewhere new.
fn built(topic: Result<String, topics::TopicError>) -> String {
    topic.expect("a contract builder refused a literal segment")
}

/// Where live table rows are published, one retained topic per category —
/// the contract's `guiDiscovered` family root.
pub static LIVE_TABLE_PREFIX: LazyLock<String> = LazyLock::new(|| {
    let all = topics::gui_discovered_wildcard();
    all.strip_suffix("/#").map(str::to_string).unwrap_or(all)
});

pub(super) static RESCAN_TOPIC: LazyLock<String> =
    LazyLock::new(|| built(topics::protocols("visa", &["Device", "Rescan"])));
pub(super) static CLEAR_TOPIC: LazyLock<String> =
    LazyLock::new(|| built(topics::protocols("visa", &["Device", "Clear"])));
pub(super) static SCAN_STATE_TOPIC: LazyLock<String> =
    LazyLock::new(|| built(topics::protocols("visa", &["Scan", "State"])));

/// Does this message ask the panel builder to rebuild? (PLAN-3316.01 step 6.6)
///
/// A LIVE scan-state announcement does, and nothing else. The VISA scan used to
/// hold this `Mirror` and call `build_async` itself, which tied the one thing
/// that must leave the orchestrator (VISA) to the one thing that stays (the
/// panel builder). The scan already announced every transition on this topic,
/// so the announcement IS the request: `scanning` at the start of a pass, again
/// after the warm start, and `idle` when the pass has settled its rows. The
/// retained replay is state and never a request — a reconnect must not rebuild.
pub(crate) fn announces_a_rebuild(topic: &str, retained: bool) -> bool {
    topic == SCAN_STATE_TOPIC.as_str() && !retained
}

/// The whole protocol tree in ONE filter, rather than one filter per agent.
///
/// Two reasons, and the first is a bug this cost real time to find. Subscribing
/// to a dozen filters at once did not reliably take: the first ten were honoured
/// and the rest silently were not, so `avb` and `ptp` — last in the list — never
/// received a single message and their tabs simply never appeared. No error was
/// raised anywhere, by the client or the broker. One filter cannot be partially
/// applied.
///
/// The second reason is that the per-agent list was duplicated knowledge. Every
/// entry had to match a branch in `ingest`, so adding an agent meant editing two
/// places and a missing tab was the only symptom of forgetting the second. The
/// filter is now broad and `ingest` alone decides what is a device: anything
/// that is not `.../Device/...` or `.../Stream/...` falls straight through.
///
/// `SCAN_STATE_TOPIC` and `CLEAR_TOPIC` both live under this prefix, so they
/// come along with it.
pub(super) static SUBSCRIPTIONS: LazyLock<[String; 4]> = LazyLock::new(|| [
    topics::protocols_wildcard(),
    // Device STATUS (PLAN-3318.01): one retained presence document per device,
    // written on a transition only, so this adds a replay and then silence.
    presence_status::SUBSCRIPTION.clone(),
    // Our own output tree, narrowed to exactly the legacy `<category>/config`
    // topics we exist to delete. `Discovered/#` would also replay every table we
    // publish — tens of kilobytes of rows we already have, read back for nothing.
    format!("{}/+/config", *LIVE_TABLE_PREFIX),
    // Every ESP32 board's heartbeat: which boards present a panel
    // (instruments::esp32). Retained, one per board, beaten rarely.
    crate::instruments::esp32::HEARTBEAT_SUBSCRIPTION.clone(),
]);

/// The fleet table of hunters: `Gui/Discovered/Hunters`, one row per AGENT.
///
/// The per-family `Agent` block (`panels.rs`) answers "what did THIS protocol's agent
/// say", and it is the wrong shape for the question the Protocols display
/// exists to ask — *which agents are hunting, and on which interface*. Answering
/// that from the per-family blocks means opening twenty-three panels and
/// reading a property table in each. So the same facts are pivoted once, here,
/// into one row per agent on one live topic.
///
/// NOT under `LIVE_TABLE_PREFIX`, and that is deliberate. `System/Gui/Discovered`
/// is where the GENERATED per-family panels put their rows, and the topic
/// grammar does not admit it — `topic_grammar.classify` returns `None` for
/// every one of its twenty-three live topics. It has survived only because
/// every frame naming it is untracked, so the layout validator never read one.
/// The two other AUTHORED live tables — `build_capture_points.py` and
/// `build_captures.py` — publish to `APK.audio/Gui/CapturePoints/{category}`
/// and `APK.audio/Gui/Captures/{key}`, which the grammar does admit. This is an
/// authored panel's table, so it goes where the authored tables go.
///
/// Widening the grammar to admit `System/Gui/Discovered` is worth doing and is
/// not this table's job: it is a three-language change (`builders.ts`,
/// `match-rules.ts`, `topics.rs`, the vector corpus and the emitted JSON) and
/// it belongs to whoever owns the topic roots.
pub(super) static HUNTERS_TOPIC: LazyLock<String> =
    LazyLock::new(|| built(topics::gui(&["Hunters"])));

/// The key this table's digest is filed under in `live_table_digests`, which is
/// keyed by category rather than by topic. Distinct from every category name a
/// protocol could have, because the map is shared with the device tables.
pub(super) const HUNTERS_DIGEST_KEY: &str = "\u{0}Hunters";

/// The live table behind the Protocols strip's `Controllable` tab.
///
/// Beside `Gui/Hunters` for the same reason and under the same root: it is an
/// AUTHORED panel's table, and authored tables go under `APK.audio/Gui/`.
pub(super) static CONTROLLABLE_TOPIC: LazyLock<String> =
    LazyLock::new(|| built(topics::gui(&["Controllable"])));

/// Its digest key. A leading NUL for the same reason `HUNTERS_DIGEST_KEY` has
/// one — `live_table_digests` is keyed by category, and no category can spell
/// this.
pub(super) const CONTROLLABLE_DIGEST_KEY: &str = "\u{0}Controllable";

#[cfg(test)]
#[path = "topics_tests.rs"]
mod tests;
