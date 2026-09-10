// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! AgentHeartbeat wrapper — re-exports the generated types (gen/ is typify
//! output, never hand-edited) and adds the behavior half of the contract:
//! the H2 LWT helper. Twin of `contracts/src/heartbeat.ts`.

use serde::{Deserialize, Serialize};

pub use crate::gen::agent_heartbeat::{
    AgentHeartbeat, AgentHeartbeatAgent, AgentHeartbeatLastBeat, AgentHeartbeatStartedAt,
    AgentHeartbeatStatus,
};

type ConvErr = crate::gen::agent_heartbeat::error::ConversionError;

/// H3 — how often a live agent republishes, and how old a `lastBeat` may be
/// before a reader stops believing `status: "online"`.
///
/// These two numbers are one decision and they are declared together because
/// they were not: the shell's ledger carried `BUS_AGENT_STALE_MS = 65000` on a
/// comment claiming a 20 s beat, `orchestrator::beat::BEAT_INTERVAL` was 10 s,
/// and nothing on either side could see the other. An agent author sizing a
/// beat had nothing to size it against.
///
/// The invariant is `STALE_AFTER_MS > BEAT_INTERVAL_MS`, with enough slack that
/// a missed beat on a busy box does not blink an agent out — six beats here.
pub const BEAT_INTERVAL_MS: u64 = 10_000;
pub const STALE_AFTER_MS: u64 = 65_000;

/// Is a beat of this age still worth believing?
///
/// The reason this exists as a function rather than a comparison somebody
/// writes at each call site: a RETAINED liveness topic answers every new
/// subscriber with whatever was published last, and a `status: "online"` from a
/// process that died yesterday is the most misleading value an MQTT bus can
/// carry. `status` alone is never the answer — the age of the beat is the other
/// half, and a reader that consults one without the other is the defect.
pub fn beat_is_fresh(age_ms: u64) -> bool {
    age_ms <= STALE_AFTER_MS
}

/// H2 — the exact Last Will every connecting agent (and browser) registers.
/// `startedAt`/`lastBeat` are fixed at connect time; a delivered LWT means
/// "died no later than keepalive after lastBeat".
pub fn heartbeat_lwt(
    agent: &str,
    connected_at_iso: &str,
    partition: Option<&str>,
) -> Result<(String, AgentHeartbeat), String> {
    let topic = crate::topics::agents(agent).map_err(|e| e.to_string())?;
    let payload = AgentHeartbeat {
        agent: agent.parse().map_err(|e: ConvErr| e.to_string())?,
        host: None,
        last_beat: connected_at_iso.parse().map_err(|e: ConvErr| e.to_string())?,
        partition: partition.map(String::from),
        pid: None,
        schema_version: 1.0,
        started_at: connected_at_iso.parse().map_err(|e: ConvErr| e.to_string())?,
        status: AgentHeartbeatStatus::Offline,
        version: None,
    };
    Ok((topic, payload))
}

/// v0 (the wild west): today's browser Failover payload
/// (MqttProvider.jsx:85-93) — typed so tooling can NAME what it finds on the
/// bus. Never emitted by new code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyFailoverHeartbeatV0 {
    pub guid: String,
    pub full_id: String,
    pub partition: String,
    pub active: bool,
    pub start_ts: f64,
    pub timestamp: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A staleness window at or below the beat interval marks every healthy
    /// agent stale between its own beats. Asserted rather than commented,
    /// because the pair is only useful if changing one forces the other.
    #[test]
    fn stale_window_outlasts_the_beat() {
        assert!(STALE_AFTER_MS > BEAT_INTERVAL_MS);
        assert!(beat_is_fresh(BEAT_INTERVAL_MS));
        assert!(!beat_is_fresh(STALE_AFTER_MS + 1));
    }
}
