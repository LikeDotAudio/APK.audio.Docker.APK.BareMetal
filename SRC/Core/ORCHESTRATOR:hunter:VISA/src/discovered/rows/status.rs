// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! A row's verdict — `online`, `offline` or `unknown` — the `last_seen`
//! wording for a device still here, and the clock both read.

use std::time::{SystemTime, UNIX_EPOCH};

use apkaudio_contracts::presence;
use chrono::{Local, TimeZone};

use crate::discovered::{presence_status, Fields};

/// How recently a device must have answered to count as ONLINE.
///
/// Retained MQTT topics are the state store, so a device unplugged weeks ago
/// still has retained state and still appears in this table. Without an age
/// check every row looks equally current — which is how a table ends up showing
/// a month-old reading next to a live one with no visual difference.
///
/// This is now the FALLBACK reading, not the primary one. An agent that can see
/// a device says so directly, with `last_online = -1` — see
/// `apkaudio_contracts::presence`. The window still governs a real stamp,
/// which is what a retained topic left behind by an agent that died without
/// retracting looks like: nobody is asserting presence, so age is all there is.
const ONLINE_WINDOW_SECONDS: f64 = 15.0 * 60.0;

/// Classify a device row as `online` | `offline` | `unknown`.
///
/// Recency is the primary signal, because every agent publishes `last_online`.
/// `connected` is only published by the VISA agent (it means "*IDN? answered"),
/// so its ABSENCE must not count as offline — DNS-SD rows have no such field,
/// and treating missing as false marked every live service red.
///
/// An explicit `connected = 0` does override recency: a device probed seconds
/// ago that failed to answer is not online, however fresh the timestamp.
///
/// `unknown` is deliberate rather than folded into `offline`: a row with no
/// timestamp at all (a probe that half-answered) is a different situation from
/// one we know is stale, and colouring it red would assert more than we know.
pub fn row_state(fields: &Fields, now: f64) -> &'static str {
    let falsey = |k: &str| {
        matches!(
            fields.get(k).map(|v| v.trim()),
            Some("0") | Some("false") | Some("False")
        )
    };

    // The device's retained presence, when a hunter links this row to one
    // (PLAN-3318.01). The tracker holds the sighting clock first-hand and says
    // only transitions, so it is consulted ahead of the hunter's own fields.
    match fields.get(presence_status::STATE_FIELD).map(String::as_str) {
        Some("online") => return "online",
        Some("offline") => return "offline",
        _ => {}
    }

    // Explicit negative from an agent that actually measures it.
    if falsey("connected") {
        return "offline";
    }
    // The VISA heartbeat's verdict: the instrument's transport stopped answering
    // repeated probes. Distinct from `connected`, which records whether *IDN?
    // ever answered — an instrument can be identified and later unplugged, and
    // only this notices within 30s instead of waiting out the online window.
    if falsey("reachable") {
        return "offline";
    }
    // The trust window. A VISA document is present only while its last
    // identity-proving answer is younger than VERIFIED_TTL_SECS; the hunter
    // demotes it when that lapses, and this reads the same rule off the stamp
    // so a hunter that died cannot leave a row green.
    if let Some(at) = fields
        .get(apkaudio_bench::device_doc::VERIFIED_AT)
        .and_then(|v| v.trim().parse::<f64>().ok())
    {
        if now - at > apkaudio_bench::device_doc::VERIFIED_TTL_SECS as f64 {
            return "offline";
        }
    }

    match fields.get("last_online").map(|v| v.trim()) {
        None | Some("") => "unknown",
        // The agent's own present-tense assertion, and the only one consulted.
        // It holds the device's `valid_time`, its mDNS lease or its probe result
        // first-hand and retracts the whole subtree when that lapses, so a `-1`
        // still on the broker means a device an agent can currently see.
        // Inferring the same fact from a timestamp's age would be a second
        // opinion about something already known, and the restamping it needs is
        // what makes a hunter republish its whole attribute set every few
        // seconds.
        Some(raw) if presence::is_online_now(raw) => "online",
        Some(raw) => match raw.parse::<f64>() {
            Err(_) => "unknown",
            Ok(ts) => {
                let age = now - ts;
                if (0.0..=ONLINE_WINDOW_SECONDS).contains(&age) {
                    "online"
                } else {
                    "offline"
                }
            }
        },
    }
}

/// `last_seen` for a device an agent can currently see: `since 14:36 (4h 12m)`.
///
/// The clock is shown as well as the elapsed time because they answer different
/// questions — "how long has this been up" and "did it come up when I power
/// cycled the rack at 14:30". The date is added once the spell began on another
/// day, since a bare `since 14:36` on a device up for a week is a lie by
/// omission and the elapsed half is the only thing that gives it away.
///
/// A device asserting presence with no readable `online_since` still gets an
/// honest row: it is here, and we do not know since when.
pub(in crate::discovered) fn render_online_for(online_since: &str, now: f64) -> String {
    let now_secs = if now > 0.0 { now as u64 } else { 0 };
    match presence::uptime_secs(online_since, now_secs) {
        None => "online now".to_string(),
        Some(secs) => {
            let began = online_since
                .parse::<f64>()
                .ok()
                .and_then(|s| Local.timestamp_opt(s as i64, 0).single());
            let elapsed = presence::render_uptime(secs);
            match began {
                None => format!("online now ({elapsed})"),
                Some(dt) => {
                    let same_day = Local
                        .timestamp_opt(now_secs as i64, 0)
                        .single()
                        .is_some_and(|n| n.date_naive() == dt.date_naive());
                    let stamp = if same_day {
                        dt.format("%H:%M").to_string()
                    } else {
                        dt.format("%Y-%m-%d %H:%M").to_string()
                    };
                    format!("since {stamp} ({elapsed})")
                }
            }
        }
    }
}

pub(in crate::discovered) fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
