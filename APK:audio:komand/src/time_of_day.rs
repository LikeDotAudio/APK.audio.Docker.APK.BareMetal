// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The generator that says what time it is.
//!
//! OWNS two things and no wire: the agent's idea of the OFFICIAL clock, and the
//! decimal string that turns an instant into a frequency the way PLAN-458.01
//! defines it. It holds no MQTT client, sends no SCPI, and knows nothing about
//! instruments — `mqtt.rs` subscribes, `verbs::set` sends, and this decides
//! what number.
//!
//! WHERE THE TIME COMES FROM. `APK:Softapps/TIME/NRC Time Signal` is the only
//! thing on this bench that has measured its own clock against NRC's, and since
//! PLAN-352.01 it publishes that measurement: one retained `APK.audio/Time/Mark`
//! per scheduling pass. This reads ONE field of it — `offsetMs` — and adds it to
//! the local clock.
//!
//! It deliberately does not read `nextMarkEpochMs` or `computedAt`, which are
//! the obvious fields and the wrong ones. Both are INSTANTS, and the mark is
//! RETAINED: a subscriber connecting an hour later is handed an hour-old instant
//! and would discipline itself to it, confidently, and be an hour out. `offsetMs`
//! is a measured quantity rather than a moment, so a stale copy of it is still
//! very nearly true — which is exactly the property a retained topic needs.
//!
//! `measured: false` means the signal never reached `/api/time` and its offset is
//! null: the page was placing every edge perfectly against a browser's own clock
//! and calling it NRC. That is not a discipline and this does not pretend it is
//! — the offset stays `None` and the agent runs on its own clock, saying so.
//!
//! A TICK, NOT A MARK. The frequency is issued on this agent's own one-second
//! interval, never on arrival of a mark. The signal publishes a mark per
//! scheduling pass and stops entirely when its browser tab is closed, and a
//! generator that freezes at 14:31 because somebody shut a laptop is worse than
//! one that drifts.
//!
//! MUST NOT MULTIPLY. The frequency leaves as a DECIMAL STRING and 13.0490335
//! has no exact binary form, so `khz_decimal` shifts a decimal point through an
//! integer count of microhertz. `converters::apply_converter` learned this the
//! hard way: 2057.515 MHz went out as `:FREQuency:CENTer 2057514999.9999998`.

use apkaudio_contracts::time::time_of_day_micro_hz;
use std::time::{SystemTime, UNIX_EPOCH};

/// The Time Signal's retained mark, and the whole `timeMark` family: the
/// contract declares `APK.audio/Time/Mark` with no variable segment and no
/// sibling, retain class `retained-state` (PLAN-452.01). Spelled here rather
/// than built because the family is one constant and `apkaudio_contracts`
/// agrees with this string — `topics::time_mark()`.
pub const MARK_TOPIC: &str = "APK.audio/Time/Mark";

/// The value a `Frequency_Presets` button publishes to ARM this. Not a
/// frequency, so it never reaches `khz_to_hz`; `mqtt.rs` takes it out of the
/// SET path before a converter ever sees it.
pub const ARM_VALUE: &str = "tod";

pub struct Clock {
    /// Official minus local, in milliseconds. `None` until a mark says it was
    /// measured — the agent still runs, on its own clock, and says which.
    offset_ms: Option<i64>,
    /// Minutes east of UTC. Time of day is a WALL-CLOCK reading and the bus is
    /// ISO-8601 UTC by contract; this is where the two meet. An offset rather
    /// than a zone name because the crate that owns the conversion may not
    /// carry a tz database — see `contracts/rust/src/time.rs`.
    utc_offset_minutes: i64,
    marks: u64,
}

impl Clock {
    pub fn new(utc_offset_minutes: i64) -> Self {
        Clock { offset_ms: None, utc_offset_minutes, marks: 0 }
    }

    /// Read a mark. Returns true when it moved the discipline, so the caller
    /// can say so once rather than on every pass.
    pub fn ingest_mark(&mut self, payload: &str) -> bool {
        let mark: serde_json::Value = match serde_json::from_str(payload) {
            Ok(d) => d,
            Err(_) => return false,
        };
        self.marks += 1;
        // Both halves, and both are required: an offset that was never measured
        // is the browser's own clock wearing NRC's name.
        let measured = mark.get("measured").and_then(|v| v.as_bool()).unwrap_or(false);
        let offset = mark.get("offsetMs").and_then(|v| v.as_f64());
        let next = match (measured, offset) {
            (true, Some(ms)) => Some(ms.round() as i64),
            _ => None,
        };
        let moved = next != self.offset_ms;
        self.offset_ms = next;
        moved
    }

    /// Has an offset actually been measured, or is this the local clock?
    pub fn measured(&self) -> bool {
        self.offset_ms.is_some()
    }

    pub fn marks(&self) -> u64 {
        self.marks
    }

    fn now_unix_ms(&self) -> i64 {
        let local = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        local + self.offset_ms.unwrap_or(0)
    }

    /// This instant as a frequency, in kHz, as the decimal string the panel's
    /// `khz_to_hz` converter expects — the same units the eighteen constant
    /// presets beside it publish.
    pub fn khz_decimal(&self) -> String {
        khz_from_micro_hz(time_of_day_micro_hz(self.now_unix_ms(), self.utc_offset_minutes))
    }
}

/// Microhertz → kHz as an exact decimal string: the point moves nine places,
/// and nothing is ever divided.
fn khz_from_micro_hz(micro_hz: i64) -> String {
    let whole = micro_hz / 1_000_000_000;
    let frac = micro_hz % 1_000_000_000;
    let s = format!("{whole}.{frac:09}");
    let s = s.trim_end_matches('0');
    s.trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four readings PLAN-458.01 names, carried all the way to the string
    /// the instrument is actually sent.
    #[test]
    fn a_time_becomes_the_frequency_that_reads_as_that_time() {
        for (micro_hz, khz) in [
            (12_049_000_000i64, "12.049"),      // 12:49:00.000 → 12 049 Hz
            (13_049_033_500, "13.0490335"),     // 13:49:33.500 → 13 049.0335 Hz
            (23_059_059_999, "23.059059999"),   // 23:59:59.999 — the last of the day
            (19_059_999, "0.019059999"),        // 00:19:59.999 — still below hearing
            (0, "0"),                           // midnight is DC
        ] {
            assert_eq!(khz_from_micro_hz(micro_hz), khz, "{micro_hz} µHz");
        }
    }

    /// The seam, end to end: what this module produces must survive the
    /// converter the panel declares and arrive as the Hz the map promised.
    /// Two exact strings, no float anywhere between them.
    #[test]
    fn the_khz_decimal_survives_the_panels_own_converter() {
        for (micro_hz, hz) in [
            (12_049_000_000i64, "12049"),
            (13_049_033_500, "13049.0335"),
            (23_059_059_999, "23059.059999"),
            (19_059_999, "19.059999"),
            (0, "0"),
        ] {
            let khz = khz_from_micro_hz(micro_hz);
            let sent = crate::converters::apply_converter("khz_to_hz", Some(&serde_json::json!(khz)));
            assert_eq!(sent, serde_json::json!(hz), "{micro_hz} µHz went out as {sent}");
        }
    }

    /// The subscription and the contract agree, proved rather than asserted.
    /// `MARK_TOPIC` is a `const` and cannot call a builder, so this is the only
    /// thing standing between the two spellings — and a family declared in one
    /// file and subscribed by a literal in another is exactly the drift the
    /// `timeMark` family was declared to stop (PLAN-452.01).
    #[test]
    fn the_topic_this_subscribes_is_the_one_the_contract_declares() {
        assert_eq!(MARK_TOPIC, apkaudio_contracts::topics::time_mark());
    }

    /// The retained-mark trap, asserted rather than described: an unmeasured
    /// mark must leave the agent undisciplined rather than confidently wrong.
    #[test]
    fn an_unmeasured_mark_is_not_a_discipline() {
        let mut c = Clock::new(0);
        c.ingest_mark(r#"{"measured": false, "offsetMs": null, "nextMarkEpochMs": 1788698940000}"#);
        assert!(!c.measured());
        c.ingest_mark(r#"{"measured": true, "offsetMs": -37.4}"#);
        assert!(c.measured());
        assert_eq!(c.marks(), 2);
    }
}
