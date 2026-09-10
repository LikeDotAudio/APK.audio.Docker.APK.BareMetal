// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Where NetBox's answers go on the DataBus, and in what envelope.
//!
//! WHAT THIS OWNS. The topic each leaf is addressed by, the sanitisation that
//! makes an address with a colon and dots a legal topic level, and the one
//! envelope every payload wears. It builds strings and `serde_json::Value`s and
//! NOTHING else: no broker client, no socket, no clock. That is what makes the
//! topic grammar testable without a bus and without a NetBox.
//!
//! THE FAMILY IS NOT NEW. `APK.audio/System/Protocols/{proto}/{...path}` is
//! already in the grammar, and `Core/orchestrator/src/broker.rs`'s
//! `protocol_token()` reads this crate's folder — `apkaudio-netbox` — as the
//! token `netbox`, which is what `mqtt.rs`'s `module_topic()` defaults the
//! published config to. So the family here is the one the orchestrator was
//! already going to choose rather than a second opinion about it, and
//! `parses_as_the_protocols_family` below is that claim as a test.
//!
//! WHY `Device/` FOR A SERVER. It is the path head `apkaudio-netgear`,
//! `apkaudio-trendnet`, `apkaudio-visa` and `apkaudio-ptp` already use for a
//! thing on the far end of a wire, and a NetBox reached over HTTP is exactly
//! that. Minting a second head — `Server/`, `Service/` — to say the same thing
//! about a different kind of far end would put one idea in the grammar twice.
//!
//! WHY THE HOST IS SANITISED AND NOT VALIDATED. `http://127.0.0.1:8081` is not
//! a legal topic level — `is_segment` is `[A-Za-z0-9_-]+` — so a raw base URL
//! would parse back as `unknown` and no family would ever be asserted about it.
//! It is coerced by the one house sanitiser rather than rejected, because
//! refusing to publish a NetBox whose address contains a colon would refuse
//! every NetBox there is.
//!
//! WHY EVERY LEAF IS RETAINED. An inventory does not change while this agent is
//! not running, and a display that opens an hour later must be told the last
//! thing NetBox actually said rather than nothing at all.
//!
//! NOTHING HERE WRITES TO NETBOX. This module addresses the bus; `sync.rs` is
//! the only module that sends anything to NetBox, and it is not reached from
//! the agent that uses this file.

use apkaudio_contracts::topics::{is_segment, sanitize_segment, TopicError, ROOT};
use serde_json::{json, Value};

/// The protocol token this crate is addressed by, and it is not a free choice:
/// it is what `broker::protocol_token("apkaudio-netbox")` returns, so the
/// folder name and this constant agree by construction rather than by memory.
pub const PROTO: &str = "netbox";

/// The path head under the protocol: a thing on the far end of a wire.
pub const DEVICE_HEAD: &str = "Device";

/// Every leaf one NetBox publishes, in publication order.
///
/// A CLOSED SET OF FOUR. `state` is first deliberately: it is the only leaf
/// that can be published when NetBox is unreachable or refusing, and a reader
/// that finds `inventory` without `state` beside it has been told a set of
/// counts with no idea how old they are.
///
/// ALL FOUR ARE PUBLISHED ON EVERY GOOD TICK, and that is the difference from
/// `apkaudio-trendnet`'s optional `vlans`. There is no such thing as a NetBox
/// without a `dcim/devices/` route, so a leaf missing here is a fault and never
/// a fact about the far end — see `dcim.rs`'s header on why a zero count is a
/// complete answer rather than an absent one.
pub const LEAVES: [&str; 4] = ["state", "status", "inventory", "devices"];

/// The leaves that need a credential. `state` does not, which is why an agent
/// with no token still publishes something rather than going dark.
pub const CREDENTIALLED_LEAVES: [&str; 3] = ["status", "inventory", "devices"];

/// `APK.audio/System/Protocols/netbox/Device/{host}/{leaf}`.
///
/// `host` is coerced, `leaf` is not: a leaf is a literal from [`LEAVES`] and a
/// leaf that needed coercing would be a typo, not an address.
pub fn device_topic(host: &str, leaf: &str) -> Result<String, TopicError> {
    let segment = sanitize_segment(authority(host));
    if !is_segment(&segment) {
        return Err(TopicError { what: "netbox host", value: host.to_string() });
    }
    if !is_segment(leaf) {
        return Err(TopicError { what: "netbox leaf", value: leaf.to_string() });
    }
    Ok(format!("{ROOT}/System/Protocols/{PROTO}/{DEVICE_HEAD}/{segment}/{leaf}"))
}

/// The address without its scheme: `http://127.0.0.1:8081` -> `127.0.0.1:8081`.
///
/// WHY THE SCHEME IS DROPPED BEFORE SANITISING. It survives sanitisation as
/// `http___`, so the topic level came out `http___127_0_0_1_8081` — legal, and
/// four characters of noise on every display, in a position where
/// `apkaudio-netgear` and `apkaudio-trendnet` put a bare address. The scheme is
/// not part of WHICH NetBox this is: two URLs differing only in it are the same
/// server, and would otherwise occupy two branches.
///
/// The full URL is still carried, unchanged, in the payload's `host` field —
/// this trims the ADDRESS, never the record of what was asked.
fn authority(host: &str) -> &str {
    match host.find("://") {
        Some(at) => &host[at + 3..],
        None => host,
    }
}

/// Every NetBox, every leaf — what a display subscribes to.
pub fn device_wildcard() -> String {
    format!("{ROOT}/System/Protocols/{PROTO}/{DEVICE_HEAD}/+/+")
}

/// The one envelope. `data` is what `dcim.rs` built, UNMODIFIED, so a consumer
/// of this topic reads exactly what a consumer of `netbox-cli`'s stdout reads.
/// Rewriting it here would be a second dialect of the same inventory.
pub fn envelope(host: &str, leaf: &str, at_ms: i64, data: Value) -> Value {
    json!({
        "host": host,
        "leaf": leaf,
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-netbox",
        "transport": "http-rest",
        "data": data,
    })
}

/// What the agent says about a NetBox it could not read.
///
/// `credential` IS CARRIED SEPARATELY FROM `error`, and that is the whole
/// reason this function takes two arguments. A refused token and a dead stack
/// both leave the inventory unreadable, but one is fixed by minting a key and
/// the other by starting a container. A display given only a message string has
/// to parse English to tell them apart; given this flag, it does not.
pub fn unreachable(host: &str, at_ms: i64, why: &str, credential: bool) -> Value {
    json!({
        "host": host,
        "leaf": "state",
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-netbox",
        "transport": "http-rest",
        "reachable": false,
        "credential": credential,
        "error": why,
    })
}

/// What it says when NetBox answered and the leaves below it are fresh.
///
/// `credentialled` is false for a run with no token: the web application is up
/// and `state` is honest about it, while `status`, `inventory` and `devices`
/// were never asked. That is the shape `netbox_probe.py` already reports at a
/// terminal, said on the bus.
pub fn reachable(host: &str, at_ms: i64, leaves: &[&str], credentialled: bool) -> Value {
    json!({
        "host": host,
        "leaf": "state",
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-netbox",
        "transport": "http-rest",
        "reachable": true,
        "credentialled": credentialled,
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
        let topic = device_topic("127.0.0.1:8081", "inventory").unwrap();
        assert_eq!(
            topic,
            "APK.audio/System/Protocols/netbox/Device/127_0_0_1_8081/inventory"
        );
        match parse(&topic) {
            ParsedTopic::Protocols { proto, path } => {
                assert_eq!(proto, "netbox");
                assert_eq!(path, vec!["Device", "127_0_0_1_8081", "inventory"]);
            }
            other => panic!("{topic} parsed as {other:?}, not the Protocols family"),
        }
    }

    /// Every declared leaf, not just the one the test above happened to pick.
    #[test]
    fn every_leaf_parses() {
        for leaf in LEAVES {
            let topic = device_topic("127.0.0.1:8081", leaf).unwrap();
            assert!(
                matches!(parse(&topic), ParsedTopic::Protocols { .. }),
                "{topic} is not in the Protocols family"
            );
        }

        let mut declared = LEAVES.to_vec();
        let count = declared.len();
        declared.sort_unstable();
        declared.dedup();
        assert_eq!(declared.len(), count, "two leaves share a name");
    }

    /// `state` is the leaf that needs no credential, and it must not appear in
    /// the credentialled set. If it did, an agent with no token would publish
    /// nothing at all and a live NetBox would look dead.
    #[test]
    fn the_state_leaf_needs_no_credential() {
        assert!(!CREDENTIALLED_LEAVES.contains(&"state"));
        assert_eq!(LEAVES[0], "state");
        for leaf in CREDENTIALLED_LEAVES {
            assert!(LEAVES.contains(&leaf), "{leaf} is credentialled but not declared");
        }
        assert_eq!(CREDENTIALLED_LEAVES.len() + 1, LEAVES.len());
    }

    /// A full base URL is coerced, not rejected — it is what a caller actually
    /// holds, and it lands on the same branch a bare address does.
    ///
    /// THE SCHEME IS DROPPED. It used to survive as `http___`, putting four
    /// characters of noise in the position sibling crates fill with an address,
    /// and splitting one server across two branches for callers who spelled it
    /// differently.
    #[test]
    fn a_base_url_is_coerced_not_rejected() {
        assert!(!is_segment("http://127.0.0.1:8081"));
        let topic = device_topic("http://127.0.0.1:8081", "state").unwrap();
        assert!(matches!(parse(&topic), ParsedTopic::Protocols { .. }));
        assert_eq!(
            topic,
            "APK.audio/System/Protocols/netbox/Device/127_0_0_1_8081/state"
        );
        assert!(!topic.contains("http"));
    }

    /// Two spellings of one server are one branch. A bare address, an `http://`
    /// URL and an `https://` one all address the same NetBox.
    #[test]
    fn the_scheme_is_not_part_of_which_netbox_this_is() {
        let bare = device_topic("127.0.0.1:8081", "state").unwrap();
        assert_eq!(device_topic("http://127.0.0.1:8081", "state").unwrap(), bare);
        assert_eq!(device_topic("https://127.0.0.1:8081", "state").unwrap(), bare);
        assert_eq!(authority("netbox.local"), "netbox.local");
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
        let body = json!({ "objects": 0, "counts": { "devices": 0 } });
        let wrapped = envelope("127.0.0.1:8081", "inventory", 1_757_000_000_000, body.clone());
        assert_eq!(wrapped["data"], body);
        assert_eq!(wrapped["host"], "127.0.0.1:8081");
        assert_eq!(wrapped["atMs"], 1_757_000_000_000i64);
        assert_eq!(wrapped["source"], "apkaudio-netbox");
        assert_eq!(wrapped["transport"], "http-rest");
    }

    /// The distinction `state` exists to carry: a refused token is not an
    /// outage. A display reading `credential` never has to parse English.
    #[test]
    fn a_refusal_and_an_outage_are_told_apart_on_the_wire() {
        let refused = unreachable("h", 1, "403 on status/", true);
        let down = unreachable("h", 1, "cannot reach", false);
        assert_eq!(refused["credential"], json!(true));
        assert_eq!(down["credential"], json!(false));
        assert_eq!(refused["reachable"], json!(false));
    }

    /// A tokenless run is reachable and says so, with nothing claimed about the
    /// inventory. This is `netbox_probe.py`'s exit-0-with-no-token case.
    #[test]
    fn a_tokenless_run_is_reachable_and_claims_nothing() {
        let up = reachable("h", 1, &[], false);
        assert_eq!(up["reachable"], json!(true));
        assert_eq!(up["credentialled"], json!(false));
        assert_eq!(up["published"], json!([] as [&str; 0]));
    }

    /// `state.published` is the tick's own list, never `LEAVES`.
    #[test]
    fn the_published_list_is_the_ticks_own() {
        let up = reachable("h", 1, &["status", "inventory"], true);
        assert_eq!(up["published"], json!(["status", "inventory"]));
        assert_ne!(up["published"], json!(LEAVES));
    }

    /// This crate must never address another vendor's branch.
    #[test]
    fn the_branch_is_this_vendors_own() {
        assert_eq!(device_wildcard(), "APK.audio/System/Protocols/netbox/Device/+/+");
        let topic = device_topic("127.0.0.1:8081", "devices").unwrap();
        assert!(!topic.contains("netgear"));
        assert!(!topic.contains("trendnet"));
    }
}
