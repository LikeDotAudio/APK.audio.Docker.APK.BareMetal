// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `choice`: the order — operator, then public-if-it-answers, then local.

use super::*;

fn local() -> Endpoint {
    Endpoint::new("127.0.0.1", 1883)
}

fn public() -> Endpoint {
    Endpoint::new("test.mosquitto.org", 1883)
}

/// The whole point of the change: reachable public wins, every time.
#[test]
fn the_public_broker_is_preferred_when_it_answers() {
    let choice = decide(None, Some(public()), local(), false, |_| true);
    assert_eq!(choice.how, Chosen::Public);
    assert_eq!(choice.at, public());
    assert!(choice.is_public());
}

/// And the other half of it: an outage is loopback traffic, not silence.
#[test]
fn an_unreachable_public_broker_falls_back_to_local() {
    let choice = decide(None, Some(public()), local(), false, |_| false);
    assert_eq!(choice.how, Chosen::LocalFallback);
    assert_eq!(choice.at, local());
    assert!(!choice.is_public());
}

/// PLAN-35.03's property, unchanged: an explicit host is not a preference
/// to be weighed against a policy. It is the answer.
#[test]
fn an_explicit_operator_host_is_never_probed_or_overruled() {
    let probed = std::cell::Cell::new(false);
    let choice = decide(
        Some(Endpoint::new("10.0.0.9", 1883)),
        Some(public()),
        local(),
        false,
        |_| {
            probed.set(true);
            true
        },
    );
    assert_eq!(choice.how, Chosen::Operator);
    assert_eq!(choice.at.host, "10.0.0.9");
    assert!(!probed.get(), "the public broker must not be probed when the operator has said");
    assert!(!choice.is_public(), "10.0.0.9 is a broker the bench owns");
}

#[test]
fn local_only_does_not_touch_the_public_broker() {
    let probed = std::cell::Cell::new(false);
    let choice = decide(None, Some(public()), local(), true, |_| {
        probed.set(true);
        true
    });
    assert_eq!(choice.how, Chosen::LocalOnly);
    assert_eq!(choice.at, local());
    assert!(!probed.get(), "--local-only must not open a socket to a public broker");
}

#[test]
fn a_bench_that_declares_no_public_broker_stays_home() {
    let choice = decide(None, None, local(), false, |_| true);
    assert_eq!(choice.how, Chosen::LocalUndeclared);
    assert_eq!(choice.at, local());
}

/// An operator who points --mqtt-host at a public broker has disclosed by
/// hand, and the banner must still say so.
#[test]
fn an_operator_named_public_host_still_reads_as_public() {
    let choice = decide(Some(public()), None, local(), false, |_| false);
    assert!(choice.is_public());
}
