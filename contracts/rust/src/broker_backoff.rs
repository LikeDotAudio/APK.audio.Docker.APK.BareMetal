// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! WHAT A REFUSED CONNECT COSTS — the one place a reconnect is paced.
//!
//! `broker_auth` decides who an agent is to the broker. This module decides
//! what happens when the broker says no, and it exists because the answer used
//! to be "immediately, forever".
//!
//! Measured on this bench 2026-08-30: an orchestrator started without
//! `.rig/broker.env` sourced against a broker with `allow_anonymous false`.
//! Every one of its ~20 agent threads connected, was refused, disconnected and
//! reconnected inside the same millisecond. `.rig/mosquitto.log` reached
//! **366 GiB growing at 24 GB/hour**, mosquitto held 97.5% of a core, and the
//! disk had nine hours left. Nothing was broken; nothing was retrying wrong in
//! a way any single agent could see. Twenty agents each doing the obvious
//! thing is what filled the disk.
//!
//! THE DISTINCTION THAT MATTERS: a refused CONNACK is not a transient fault.
//! A broker that is down comes back, and an agent should be beating at it when
//! it does — that is why the drain loops never break out. A broker that
//! *refused these credentials* will refuse them on the ten-millionth attempt
//! too, because the fault is in this process's environment and no amount of
//! retrying changes it. So the two back off on different curves, and the
//! refusal says so out loud on a schedule a human can read.
//!
//! NO CLIENT LIBRARY HERE, by the crate's hard rule (see Cargo.toml). [`drain`]
//! is generic over any `Iterator<Item = Result<T, E>>`, which is the shape
//! `rumqttc::Connection::iter()` happens to have — so the policy lives here
//! once and the transport stays in the agents, exactly as `broker_auth` splits
//! it. The caller supplies `is_refusal`, because only the caller knows its own
//! error type.

use std::time::Duration;

/// First wait after a transient failure. Short enough that a broker restart is
/// picked up without anyone noticing the gap.
pub const TRANSIENT_FIRST: Duration = Duration::from_millis(250);

/// Ceiling for a transient failure. A broker that has been down a while is
/// retried every few seconds, not every few milliseconds.
pub const TRANSIENT_CEILING: Duration = Duration::from_secs(5);

/// First wait after a refusal. Already two orders of magnitude above the
/// transient curve: a refusal is a configuration error, and the only thing
/// retrying it fast achieves is filling a log.
pub const REFUSAL_FIRST: Duration = Duration::from_secs(2);

/// Ceiling for a refusal. One attempt a minute is enough to notice that
/// somebody has fixed the environment and restarted the broker, and it is
/// 15,000 times slower than what filled 366 GiB.
pub const REFUSAL_CEILING: Duration = Duration::from_secs(60);

/// How often a persisting refusal is allowed to speak. It must be loud enough
/// to find and quiet enough to keep — the failure this replaces produced
/// 15,187 identical lines in two megabytes, which is the same thing as
/// producing none.
pub const REFUSAL_SPEAK_EVERY: Duration = Duration::from_secs(60);

/// The paced retry state for ONE connection.
///
/// Deliberately not `Copy` and deliberately owned by the loop that drives the
/// connection: two connections that shared a backoff would slow each other
/// down for faults neither of them had.
#[derive(Debug, Clone)]
pub struct Backoff {
    consecutive_refusals: u32,
    consecutive_transients: u32,
    /// Failures suppressed since the last time this backoff spoke. Reported in
    /// the next line it prints, so a quiet log still carries the true count.
    suppressed: u64,
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

impl Backoff {
    pub fn new() -> Self {
        Self { consecutive_refusals: 0, consecutive_transients: 0, suppressed: 0 }
    }

    /// A packet moved. The connection works, so every curve resets.
    ///
    /// Reset on the FIRST success rather than after a settling period: an agent
    /// that has just reconnected is the normal case, and making it carry a
    /// penalty from a broker restart it survived would be a bug wearing
    /// caution's clothes.
    pub fn on_success(&mut self) {
        self.consecutive_refusals = 0;
        self.consecutive_transients = 0;
        self.suppressed = 0;
    }

    /// A connect attempt failed. Returns how long to wait before letting the
    /// client try again, and — when it is time to say so — the line to print.
    ///
    /// `refused` is the caller's classification of its own error: true for a
    /// CONNACK that named a reason (not authorised, bad credentials, client id
    /// rejected), false for anything that might fix itself.
    pub fn on_failure(&mut self, refused: bool) -> Retry {
        if refused {
            self.consecutive_transients = 0;
            self.consecutive_refusals = self.consecutive_refusals.saturating_add(1);
            let wait = exponential(REFUSAL_FIRST, REFUSAL_CEILING, self.consecutive_refusals);
            // Speak on the first refusal, then once per REFUSAL_SPEAK_EVERY.
            // At the ceiling that is one line a minute; before the ceiling the
            // waits are short, so the modulo below is what throttles them.
            let speak = self.consecutive_refusals == 1 || wait >= REFUSAL_SPEAK_EVERY;
            if speak {
                let suppressed = std::mem::take(&mut self.suppressed);
                Retry { wait, message: Some(refusal_message(self.consecutive_refusals, suppressed, wait)) }
            } else {
                self.suppressed = self.suppressed.saturating_add(1);
                Retry { wait, message: None }
            }
        } else {
            self.consecutive_refusals = 0;
            self.consecutive_transients = self.consecutive_transients.saturating_add(1);
            let wait = exponential(TRANSIENT_FIRST, TRANSIENT_CEILING, self.consecutive_transients);
            // A broker being down is ordinary and is not this module's news to
            // report; the agent's own logging already says it is not connected.
            Retry { wait, message: None }
        }
    }

    /// Refusals seen in a row. Zero once anything succeeds.
    pub fn consecutive_refusals(&self) -> u32 {
        self.consecutive_refusals
    }
}

/// What the caller should do about one failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retry {
    /// Sleep this long before allowing the next connect attempt.
    pub wait: Duration,
    /// Print this, if present. Absent means the failure was throttled, not
    /// that it did not happen.
    pub message: Option<String>,
}

fn refusal_message(attempt: u32, suppressed: u64, wait: Duration) -> String {
    let also = if suppressed > 0 {
        format!(" ({suppressed} identical refusals suppressed since the last line)")
    } else {
        String::new()
    };
    format!(
        "the broker REFUSED this connection — attempt {attempt}{also}. \
         This is a configuration fault, not a network one: check {} and {} in \
         this process's environment (source .rig/broker.env). Retrying in {:?}.",
        crate::broker_auth::USERNAME_VARIABLE,
        crate::broker_auth::PASSWORD_VARIABLE,
        wait
    )
}

/// `first * 2^(n-1)`, clamped to `ceiling`, saturating rather than wrapping.
///
/// `n` is the attempt number and is 1-based, so the first failure waits
/// exactly `first`. Written with `u32::pow` on the multiplier rather than on
/// the Duration so a long outage cannot overflow into a short wait — which is
/// the failure mode that would turn a backoff back into a hot loop.
fn exponential(first: Duration, ceiling: Duration, attempt: u32) -> Duration {
    let shift = attempt.saturating_sub(1).min(32);
    let factor = 1u64.checked_shl(shift).unwrap_or(u64::MAX);
    let millis = (first.as_millis() as u64).saturating_mul(factor);
    Duration::from_millis(millis).min(ceiling)
}

/// One turn of a HAND-WRITTEN event loop: the event, or a paced failure.
///
/// For the loops that do real work with what they receive and therefore cannot
/// hand their body to [`drain`] as a closure — the ones shaped
/// `for event in connection.iter() { let Ok(..) = event else { continue }; … }`.
/// That `else { continue }` is the same defect as the bare drain wearing a
/// different sweater: it discards the error and asks the iterator for the next
/// one, which reconnects, immediately.
///
/// Returns `Some(event)` to be matched as before, or `None` after it has
/// already slept for the failure. Callers `continue` on `None`.
pub fn step<T, E>(
    agent: &str,
    backoff: &mut Backoff,
    event: Result<T, E>,
    is_refusal: impl Fn(&E) -> bool,
) -> Option<T> {
    match event {
        Ok(item) => {
            backoff.on_success();
            Some(item)
        }
        Err(error) => {
            let retry = backoff.on_failure(is_refusal(&error));
            if let Some(message) = retry.message {
                eprintln!("🔒 [{agent}] {message}");
            }
            std::thread::sleep(retry.wait);
            None
        }
    }
}

/// Drive a broker event iterator forever, pacing every reconnect.
///
/// This replaces the `for _ in connection.iter() {}` that appeared in 35 places
/// in this repository. That loop is correct about one thing and catastrophic
/// about another: it is right that the loop must never break — the iterator
/// yields reconnection attempts and a broker that is down is one this agent
/// should still be beating at — and it is wrong that it consumes a refusal at
/// whatever rate the kernel can open sockets.
///
/// It never returns. `is_refusal` classifies the caller's own error type;
/// `on_event` sees every successful event and is `|_| {}` for a pure drain.
pub fn drain<T, E>(
    agent: &str,
    events: impl Iterator<Item = Result<T, E>>,
    is_refusal: impl Fn(&E) -> bool,
    mut on_event: impl FnMut(T),
) {
    let mut backoff = Backoff::new();
    for event in events {
        if let Some(item) = step(agent, &mut backoff, event, &is_refusal) {
            on_event(item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_starts_seconds_apart_not_milliseconds() {
        // The whole defect in one assertion: the first refused connect must
        // not come back round inside the same millisecond.
        let mut backoff = Backoff::new();
        let first = backoff.on_failure(true);
        assert_eq!(first.wait, REFUSAL_FIRST);
        assert!(first.wait >= Duration::from_secs(1));
    }

    #[test]
    fn a_refusal_reaches_the_ceiling_and_stays_there() {
        let mut backoff = Backoff::new();
        let mut last = Duration::ZERO;
        for _ in 0..64 {
            last = backoff.on_failure(true).wait;
        }
        assert_eq!(last, REFUSAL_CEILING);
    }

    #[test]
    fn the_first_refusal_speaks_and_the_flood_does_not() {
        let mut backoff = Backoff::new();
        assert!(backoff.on_failure(true).message.is_some(), "the first refusal must say so");
        // The next few are inside the ramp and must be silent.
        let quiet = (0..4).filter(|_| backoff.on_failure(true).message.is_none()).count();
        assert_eq!(quiet, 4, "a ramping refusal must not print every attempt");
    }

    #[test]
    fn a_suppressed_count_is_carried_into_the_next_line() {
        let mut backoff = Backoff::new();
        backoff.on_failure(true); // speaks
        for _ in 0..3 {
            backoff.on_failure(true); // suppressed
        }
        // Walk to the ceiling, where it speaks again.
        let mut message = None;
        for _ in 0..64 {
            if let Some(m) = backoff.on_failure(true).message {
                message = Some(m);
                break;
            }
        }
        let message = message.expect("a persisting refusal must speak again");
        assert!(message.contains("suppressed"), "got: {message}");
    }

    #[test]
    fn a_refusal_names_the_variables_an_operator_has_to_set() {
        let mut backoff = Backoff::new();
        let message = backoff.on_failure(true).message.unwrap();
        assert!(message.contains("APK_MQTT_USERNAME"));
        assert!(message.contains("APK_MQTT_PASSWORD"));
        assert!(message.contains("broker.env"));
    }

    #[test]
    fn a_transient_fault_backs_off_far_more_gently() {
        // A broker restart must not cost the agent a minute of silence.
        let mut backoff = Backoff::new();
        assert_eq!(backoff.on_failure(false).wait, TRANSIENT_FIRST);
        assert!(TRANSIENT_CEILING < REFUSAL_CEILING);
    }

    #[test]
    fn a_transient_fault_is_not_announced() {
        let mut backoff = Backoff::new();
        for _ in 0..20 {
            assert!(backoff.on_failure(false).message.is_none());
        }
    }

    #[test]
    fn one_success_clears_the_penalty() {
        let mut backoff = Backoff::new();
        for _ in 0..10 {
            backoff.on_failure(true);
        }
        assert!(backoff.consecutive_refusals() > 0);
        backoff.on_success();
        assert_eq!(backoff.consecutive_refusals(), 0);
        // And the next failure starts from the bottom of the curve again.
        assert_eq!(backoff.on_failure(true).wait, REFUSAL_FIRST);
    }

    #[test]
    fn the_two_curves_do_not_contaminate_each_other() {
        let mut backoff = Backoff::new();
        for _ in 0..8 {
            backoff.on_failure(true);
        }
        // A transient failure after refusals is a different fault: it must not
        // inherit the refusal's minute-long wait.
        assert_eq!(backoff.on_failure(false).wait, TRANSIENT_FIRST);
    }

    #[test]
    fn a_very_long_outage_cannot_overflow_back_into_a_hot_loop() {
        // The regression that would silently restore the original defect.
        assert_eq!(exponential(REFUSAL_FIRST, REFUSAL_CEILING, u32::MAX), REFUSAL_CEILING);
        assert_eq!(exponential(TRANSIENT_FIRST, TRANSIENT_CEILING, u32::MAX), TRANSIENT_CEILING);
    }

    #[test]
    fn drain_paces_a_refusing_broker_instead_of_spinning() {
        // Twelve refusals through the real entry point. Unpaced this is what
        // wrote 366 GiB; paced, the first two waits alone exceed it.
        let events = std::iter::repeat_with(|| Err::<(), &str>("not authorised")).take(3);
        let started = std::time::Instant::now();
        drain("test", events, |_| true, |_| {});
        assert!(
            started.elapsed() >= REFUSAL_FIRST * 3,
            "drain returned in {:?} — it did not pace the refusals",
            started.elapsed()
        );
    }

    #[test]
    fn step_hands_back_the_event_and_swallows_only_the_failure() {
        let mut backoff = Backoff::new();
        assert_eq!(step("test", &mut backoff, Ok::<u8, &str>(7), |_| false), Some(7));
        assert_eq!(step("test", &mut backoff, Err::<u8, &str>("x"), |_| false), None);
    }

    #[test]
    fn step_paces_a_refusal_the_same_way_drain_does() {
        let mut backoff = Backoff::new();
        let started = std::time::Instant::now();
        assert_eq!(step("test", &mut backoff, Err::<u8, &str>("no"), |_| true), None);
        assert!(started.elapsed() >= REFUSAL_FIRST);
    }

    #[test]
    fn drain_hands_every_successful_event_to_its_caller() {
        let events = vec![Ok::<u8, &str>(1), Ok(2), Ok(3)].into_iter();
        let mut seen = Vec::new();
        drain("test", events, |_| false, |item| seen.push(item));
        assert_eq!(seen, vec![1, 2, 3]);
    }
}
