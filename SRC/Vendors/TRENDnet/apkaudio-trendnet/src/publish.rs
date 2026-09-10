// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Where a TRENDnet switch's answers go on the DataBus, and in what envelope.
//!
//! WHAT THIS OWNS. The topic each leaf is addressed by, the sanitisation that
//! makes a dotted IP a legal topic level, and the one envelope every payload
//! wears. It builds strings and `serde_json::Value`s and NOTHING else: no
//! broker client, no socket, no clock. That is what makes the topic grammar
//! testable without a bus and without a switch.
//!
//! THE FAMILY IS NOT NEW. `APK.audio/System/Protocols/{proto}/{...path}` is
//! already in the grammar, and `Core/orchestrator/src/broker.rs`'s
//! `protocol_token()` reads this crate's folder -- `apkaudio-trendnet` -- as
//! the token `trendnet`, which is what `mqtt.rs`'s `module_topic()` will
//! default the published config to. So the family here is the one the
//! orchestrator was already going to choose rather than a second opinion about
//! it, and `parses_as_the_protocols_family` below is that claim as a test.
//! `Device/` is the path head `apkaudio-netgear`, `apkaudio-visa` and
//! `apkaudio-ptp` already use for a thing on the far end of a wire.
//!
//! WHY THE HOST IS SANITISED AND NOT VALIDATED. `10.201.100.190` is not a legal
//! topic level -- `is_segment` is `[A-Za-z0-9_-]+` -- so a raw host would parse
//! back as `unknown` and no family would ever be asserted about it. It is
//! coerced by the one house sanitiser rather than rejected, because refusing to
//! publish a switch whose address contains a dot would refuse every switch
//! there is.
//!
//! WHY EVERY LEAF IS RETAINED. A port that is down stays down while this agent
//! is not running, and a display that opens an hour later must be told the last
//! thing the switch actually said rather than nothing at all.
//!
//! ONE HOST, ONE TOPIC BRANCH -- AND `apkaudio-netgear` IS A SIBLING, NOT A
//! RIVAL. The two crates publish under different protocol tokens, so a bench
//! carrying both a TEG-240WS and an M4350 has two branches and no collision,
//! even if somebody ever gives the two switches the same address on different
//! VLANs.

use apkaudio_contracts::topics::{is_segment, sanitize_segment, TopicError, ROOT};
use serde_json::{json, Value};

/// The protocol token this crate is addressed by, and it is not a free choice:
/// it is what `broker::protocol_token("apkaudio-trendnet")` returns, so the
/// folder name and this constant agree by construction rather than by memory.
pub const PROTO: &str = "trendnet";

/// The path head under the protocol: a thing on the far end of a wire.
pub const DEVICE_HEAD: &str = "Device";

/// Every leaf one switch CAN publish, in publication order.
///
/// A CLOSED SET OF FOUR, and `mib.rs`'s header states why there is no `poe` and
/// no `neighbors`. `state` is first deliberately: it is the only leaf that can
/// be published when the switch is unreachable, and a reader that finds `ports`
/// without `state` beside it has been told a port table with no idea how old it
/// is.
///
/// CAN, NOT WILL -- AND `vlans` IS THE ONE THAT MAKES THAT DISTINCTION REAL.
/// `state`, `device` and `ports` are MIB-II and appear on every switch that
/// answers at all. `vlans` is Q-BRIDGE-MIB, which is standard but optional, so
/// a switch whose agent does not implement it publishes three topics and not
/// four. That is why `state.published` names the leaves that were actually
/// written on this tick rather than repeating this constant: a subscriber
/// counting topics against `LEAVES` would read a legitimately absent `vlans` as
/// a switch half-read.
pub const LEAVES: [&str; 4] = ["state", "device", "ports", "vlans"];

/// `APK.audio/System/Protocols/trendnet/Device/{host}/{leaf}`.
///
/// `host` is coerced, `leaf` is not: a leaf is a literal from [`LEAVES`] and a
/// leaf that needed coercing would be a typo, not an address.
pub fn device_topic(host: &str, leaf: &str) -> Result<String, TopicError> {
    let segment = sanitize_segment(host);
    if !is_segment(&segment) {
        return Err(TopicError { what: "switch host", value: host.to_string() });
    }
    if !is_segment(leaf) {
        return Err(TopicError { what: "switch leaf", value: leaf.to_string() });
    }
    Ok(format!("{ROOT}/System/Protocols/{PROTO}/{DEVICE_HEAD}/{segment}/{leaf}"))
}

/// Every switch, every leaf — what a display subscribes to.
pub fn device_wildcard() -> String {
    format!("{ROOT}/System/Protocols/{PROTO}/{DEVICE_HEAD}/+/+")
}

/// The one envelope. `data` is what `mib.rs` built, UNMODIFIED, so a consumer
/// of this topic reads exactly what a consumer of `trendnet-cli`'s stdout
/// reads. Rewriting it here would be a second dialect of the same switch.
pub fn envelope(host: &str, leaf: &str, at_ms: i64, data: Value) -> Value {
    json!({
        "host": host,
        "leaf": leaf,
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-trendnet",
        "transport": "snmp-v2c",
        "data": data,
    })
}

/// What the agent says about one switch it could not read. Published to the
/// `state` leaf so a stale `ports` table is never the newest thing on the bus
/// about a switch that has gone away.
pub fn unreachable(host: &str, at_ms: i64, why: &str) -> Value {
    json!({
        "host": host,
        "leaf": "state",
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-trendnet",
        "transport": "snmp-v2c",
        "reachable": false,
        "error": why,
    })
}

/// What it says when the switch answered and the leaves below it are fresh.
pub fn reachable(host: &str, at_ms: i64, leaves: &[&str]) -> Value {
    json!({
        "host": host,
        "leaf": "state",
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-trendnet",
        "transport": "snmp-v2c",
        "reachable": true,
        "published": leaves,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use apkaudio_contracts::topics::{parse, ParsedTopic};

    /// No contracts change is needed, because the grammar already parses this.
    /// If this ever fails, a family really does have to be declared.
    #[test]
    fn parses_as_the_protocols_family() {
        let topic = device_topic("10.201.100.190", "ports").unwrap();
        assert_eq!(
            topic,
            "APK.audio/System/Protocols/trendnet/Device/10_201_100_190/ports"
        );
        match parse(&topic) {
            ParsedTopic::Protocols { proto, path } => {
                assert_eq!(proto, "trendnet");
                assert_eq!(path, vec!["Device", "10_201_100_190", "ports"]);
            }
            other => panic!("{topic} parsed as {other:?}, not the Protocols family"),
        }
    }

    /// Every declared leaf, not just the one the test above happened to pick.
    #[test]
    fn every_leaf_parses() {
        for leaf in LEAVES {
            let topic = device_topic("10.201.100.190", leaf).unwrap();
            assert!(
                matches!(parse(&topic), ParsedTopic::Protocols { .. }),
                "{topic} is not in the Protocols family"
            );
        }

        // The set is closed and it is four. A leaf `mib.rs` can read but that
        // is not declared here would be published to a topic no display
        // subscribes to by name, and a duplicate would make the count a lie.
        assert!(LEAVES.contains(&"vlans"), "the Q-BRIDGE leaf is not declared");
        let mut declared = LEAVES.to_vec();
        declared.sort_unstable();
        let count = declared.len();
        declared.dedup();
        assert_eq!(declared.len(), count, "two leaves share a name");
    }

    /// The optional leaf is addressable exactly like the required ones. A
    /// switch that DOES answer Q-BRIDGE-MIB must land beside its siblings and
    /// not one level along.
    #[test]
    fn the_optional_leaf_is_addressed_like_the_rest() {
        assert_eq!(
            device_topic("10.201.100.190", "vlans").unwrap(),
            "APK.audio/System/Protocols/trendnet/Device/10_201_100_190/vlans"
        );
    }

    /// `state.published` is the tick's own list, never `LEAVES`. A switch
    /// without Q-BRIDGE-MIB says three, and that is a complete read rather
    /// than a partial one.
    #[test]
    fn a_switch_without_q_bridge_publishes_three_and_says_so() {
        let up = reachable("10.201.100.190", 1_757_000_000_000, &["device", "ports"]);
        assert_eq!(up["published"], json!(["device", "ports"]));
        assert_ne!(up["published"], json!(LEAVES));
    }

    /// A raw dotted address would parse `unknown`; the sanitiser is what stops
    /// that. `host:port` is how a stub or a non-default agent port arrives.
    #[test]
    fn a_dotted_address_is_coerced_not_rejected() {
        assert!(!is_segment("10.201.100.190"));
        assert!(device_topic("10.201.100.190", "device").is_ok());
        assert_eq!(
            device_topic("127.0.0.1:16100", "state").unwrap(),
            "APK.audio/System/Protocols/trendnet/Device/127_0_0_1_16100/state"
        );
    }

    /// A host that sanitises to nothing must not silently address the topic one
    /// level shorter — an empty level collapses a path.
    #[test]
    fn a_nameless_host_still_makes_a_legal_level() {
        let topic = device_topic("///", "state").unwrap();
        assert!(matches!(parse(&topic), ParsedTopic::Protocols { .. }));
    }

    #[test]
    fn the_envelope_carries_the_body_unmodified() {
        let body = json!({ "count": 26, "ports": [{ "ifIndex": 1 }] });
        let wrapped = envelope("10.201.100.190", "ports", 1_757_000_000_000, body.clone());
        assert_eq!(wrapped["data"], body);
        assert_eq!(wrapped["host"], "10.201.100.190");
        assert_eq!(wrapped["atMs"], 1_757_000_000_000i64);
        assert_eq!(wrapped["source"], "apkaudio-trendnet");
    }

    /// This crate and `apkaudio-netgear` must never address the same topic for
    /// the same switch, whatever the inventory says.
    #[test]
    fn the_branch_is_this_vendors_own() {
        assert_eq!(device_wildcard(), "APK.audio/System/Protocols/trendnet/Device/+/+");
        assert!(!device_topic("10.0.0.1", "ports").unwrap().contains("netgear"));
    }
}
