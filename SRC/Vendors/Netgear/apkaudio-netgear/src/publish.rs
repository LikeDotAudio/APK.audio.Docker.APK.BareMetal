// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Where a switch's answers go on the DataBus, and in what envelope.
//!
//! WHAT THIS OWNS. The topic each leaf is addressed by, the sanitisation that
//! makes a dotted IP a legal topic level, and the one envelope every payload
//! wears. It builds strings and `serde_json::Value`s and NOTHING else: no
//! broker client, no HTTP, no clock of its own. That is what makes the topic
//! grammar testable without a bus and without a switch, which is the whole
//! reason it is a module rather than four `format!`s inside the agent loop.
//!
//! THE FAMILY IS NOT NEW, AND THAT WAS THE FINDING. PLAN-365.01 said a topic
//! family had to be invented before anything could publish. It did not:
//! `APK.audio/System/Protocols/{proto}/{...path}` has been in the grammar all
//! along, and `orchestrator/src/mqtt.rs`'s `module_topic()` would DEFAULT this
//! crate to `APK.audio/System/Protocols/netgear` the moment it could see the
//! folder. So the family is the one the orchestrator was already going to
//! choose, `Device/` is the path head `apkaudio-visa` and `apkaudio-ptp`
//! already use for a thing on the far end of a wire, and `check.sh contracts`
//! needs no change. `parses_as_the_protocols_family` below is that claim as a
//! test rather than as prose.
//!
//! WHY THE HOST IS SANITISED AND NOT VALIDATED. `10.201.100.164` is not a legal
//! topic level -- `is_segment` is `[A-Za-z0-9_-]+` -- so a raw host would parse
//! back as `unknown` and no family would ever be asserted about it. It is
//! coerced by the one house sanitiser rather than rejected, because refusing to
//! publish a switch whose address contains a dot would refuse to publish every
//! switch there is.
//!
//! WHY EVERY LEAF IS RETAINED. A port that is down stays down while this agent
//! is not running, and a display that opens an hour later must be told the last
//! thing the switch actually said rather than nothing at all. This is the same
//! rule `agent_state` states for a state word and the opposite of the one
//! `agent_counters` states for a sample: these are conclusions, not samples.

use apkaudio_contracts::topics::{is_segment, sanitize_segment, TopicError, ROOT};
use serde_json::{json, Value};

/// The protocol token this crate is addressed by. It is the token
/// `broker::protocol_token()` would return for a folder named `apkaudio-netgear`
/// and the lower-cased default `module_topic()` builds a topic from, so the two
/// agree by construction rather than by memory.
pub const PROTO: &str = "netgear";

/// The path head under the protocol: a thing on the far end of a wire, which is
/// how `apkaudio-visa` and `apkaudio-midi` already spell it.
pub const DEVICE_HEAD: &str = "Device";

/// Every leaf one switch publishes, and the CLI subcommand behind each.
///
/// A CLOSED set, in publication order. `state` is first deliberately: it is the
/// only leaf that can be published when the switch is unreachable, and a reader
/// that finds `ports-vendor` without `state` beside it has been told a port
/// table with no idea how old it is.
///
/// `ports-vendor` IS SPELLED THAT WAY BECAUSE THIS CRATE DOES NOT DECODE. See
/// `230_📐📡🤝 Standards and Protocols/SWITCH_PORTS_ROW.md`: a leaf named `ports`
/// promises the decoded row `apkaudio-trendnet` builds out of MIB-II, where
/// every key is a name this repository chose. What goes out here is the
/// M4350's own body, whose keys NETGEAR chose and whose firmware may respell
/// them without saying so, and two crates answering the same question in the
/// same topic position with different words is the fault PLAN-759.01 named. The
/// `-vendor` suffix is the whole of the promise: pass-through, read at your own
/// risk. `device`, `poe` and `neighbors` are pass-throughs too and are NOT yet
/// renamed — that document says so out loud rather than leaving it implied.
/// Every leaf this agent publishes under a switch. `agent.rs`'s `reads` table
/// is where they are fetched; this is the list a consumer may expect, and the
/// two are held to each other by `leaves_match_the_reads_table` below.
pub const LEAVES: [&str; 9] = [
    "state",
    "device",
    "ports-vendor",
    "ports-config",
    "poe",
    "neighbors",
    "lag",
    "networks",
    "profile-templates",
];

/// `APK.audio/System/Protocols/netgear/Device/{host}/{leaf}`.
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

/// The one envelope. `data` is the switch's own body, UNMODIFIED — including
/// its `resp` wrapper — so a consumer of this topic reads exactly what a
/// consumer of `netgear-cli`'s stdout reads. Rewriting it here would be a
/// second dialect of the same switch, which is the defect `api.rs` was written
/// against one layer down.
pub fn envelope(host: &str, leaf: &str, at_ms: i64, data: Value) -> Value {
    json!({
        "host": host,
        "leaf": leaf,
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-netgear",
        "data": data,
    })
}

/// What the agent says about one switch when it could not log in. Published to
/// the `state` leaf so a stale `ports-vendor` table is never the newest thing on
/// the bus about a switch that has gone away.
pub fn unreachable(host: &str, at_ms: i64, why: &str) -> Value {
    json!({
        "host": host,
        "leaf": "state",
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-netgear",
        "reachable": false,
        "error": why,
    })
}

/// What it says when the login succeeded and the reads below it are fresh.
pub fn reachable(host: &str, at_ms: i64, leaves: &[&str]) -> Value {
    json!({
        "host": host,
        "leaf": "state",
        "at": apkaudio_contracts::time::iso_from_unix_ms(at_ms),
        "atMs": at_ms,
        "source": "apkaudio-netgear",
        "reachable": true,
        "published": leaves,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use apkaudio_contracts::topics::{parse, ParsedTopic};

    /// The claim PLAN-365.01 turned on: no contracts change is needed, because
    /// the grammar already parses this. If this ever fails, a family really
    /// does have to be declared and step 1 of that plan is back.
    #[test]
    fn parses_as_the_protocols_family() {
        let topic = device_topic("10.201.100.164", "ports-vendor").unwrap();
        assert_eq!(
            topic,
            "APK.audio/System/Protocols/netgear/Device/10_201_100_164/ports-vendor"
        );
        match parse(&topic) {
            ParsedTopic::Protocols { proto, path } => {
                assert_eq!(proto, "netgear");
                assert_eq!(path, vec!["Device", "10_201_100_164", "ports-vendor"]);
            }
            other => panic!("{topic} parsed as {other:?}, not the Protocols family"),
        }
    }

    /// LEAVES AND THE READS TABLE ARE ONE LIST IN TWO PLACES, and this is the
    /// one that says so. `agent.rs` fetches; this file declares what a consumer
    /// may expect. A leaf fetched and not declared is a topic nothing documents;
    /// a leaf declared and not fetched is a topic that never arrives, and a
    /// display waiting on it waits forever. `state` is the one declared leaf
    /// with no read behind it, because `poll_once` publishes it itself.
    #[test]
    fn leaves_match_the_reads_table() {
        let agent = include_str!("agent.rs");
        let table = agent
            .split_once("let reads: [(&str, &str); ")
            .expect("agent.rs no longer declares a `reads` table")
            .1;
        let table = table.split_once("];").expect("unterminated `reads` table").0;

        let mut fetched: Vec<&str> = vec![];
        for line in table.lines() {
            let line = line.trim();
            if !line.starts_with("(\"") {
                continue; // a comment, or the array's own header
            }
            let name = line[2..].split('"').next().expect("malformed reads entry");
            fetched.push(name);
        }
        assert!(fetched.len() >= 8, "only {} read(s) parsed out of agent.rs", fetched.len());

        for leaf in fetched.iter() {
            assert!(
                LEAVES.contains(leaf),
                "agent.rs fetches `{leaf}` and LEAVES does not declare it"
            );
        }
        for leaf in LEAVES {
            assert!(
                leaf == "state" || fetched.contains(&leaf),
                "LEAVES declares `{leaf}` and agent.rs fetches nothing for it"
            );
        }
    }

    /// AND THE DISPLAY READS THEM. `OS.SWITCH_BUS_READS` in
    /// `APK:OS/Network/switch-bus/switch-bus.js` maps each leaf to the action
    /// the store files it under, and `switchBusApply` DROPS a leaf the map does
    /// not name — deliberately, so the store never holds a shape no renderer
    /// knows. That makes a leaf added on the Rust side and not the JavaScript
    /// side silent: it arrives and is discarded. The cross-language checker
    /// that held the pair was deleted with its folder on 2026-09-10, so the
    /// assertion lives here now, where `cargo test` runs it. PLAN-792.01.
    #[test]
    fn leaves_are_read_by_the_display() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../../..")
            .canonicalize()
            .expect("no checkout above this crate");
        let path = root.join(
            "APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/Network/switch-bus/switch-bus.js",
        );
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("switch-bus.js is not at {}: {e}", path.display()));
        let map = source
            .split_once("OS.SWITCH_BUS_READS = {")
            .expect("switch-bus.js no longer declares OS.SWITCH_BUS_READS")
            .1;
        let map = map.split_once("};").expect("unterminated SWITCH_BUS_READS").0;

        for leaf in LEAVES {
            // `state` is the agent's liveness and is read by `switchBusApply`'s
            // own branch, not through the leaf map.
            if leaf == "state" {
                continue;
            }
            assert!(
                map.contains(&format!("'{leaf}'")),
                "the agent publishes `{leaf}` and switch-bus.js drops it — \
                 add it to OS.SWITCH_BUS_READS"
            );
        }
    }

    /// Every declared leaf, not just the one the test above happened to pick —
    /// a leaf that parsed `unknown` would be a topic no family owns.
    #[test]
    fn every_leaf_parses() {
        for leaf in LEAVES {
            let topic = device_topic("10.201.100.184", leaf).unwrap();
            assert!(
                matches!(parse(&topic), ParsedTopic::Protocols { .. }),
                "{topic} is not in the Protocols family"
            );
        }
    }

    /// A raw dotted address would parse `unknown`; the sanitiser is what stops
    /// that, and this asserts the coercion rather than trusting it.
    #[test]
    fn a_dotted_address_is_coerced_not_rejected() {
        assert!(!is_segment("10.201.100.164"));
        assert!(device_topic("10.201.100.164", "poe").is_ok());
        // A host:port, which is how a stub or a non-default port arrives.
        assert_eq!(
            device_topic("127.0.0.1:18080", "state").unwrap(),
            "APK.audio/System/Protocols/netgear/Device/127_0_0_1_18080/state"
        );
    }

    /// A host that sanitises to nothing must not silently address the topic
    /// one level shorter — an empty level collapses a path.
    #[test]
    fn a_nameless_host_still_makes_a_legal_level() {
        let topic = device_topic("///", "state").unwrap();
        assert!(matches!(parse(&topic), ParsedTopic::Protocols { .. }));
    }

    #[test]
    fn the_envelope_carries_the_body_unmodified() {
        let body = json!({ "resp": { "respCode": 0 }, "portStatus": [1, 2, 3] });
        let wrapped = envelope("10.0.0.1", "ports-vendor", 1_757_000_000_000, body.clone());
        assert_eq!(wrapped["data"], body);
        assert_eq!(wrapped["host"], "10.0.0.1");
        assert_eq!(wrapped["atMs"], 1_757_000_000_000i64);
    }

    #[test]
    fn the_wildcard_covers_a_real_topic() {
        assert_eq!(
            device_wildcard(),
            "APK.audio/System/Protocols/netgear/Device/+/+"
        );
    }

    /// The ruling in `SWITCH_PORTS_ROW.md` as a test rather than as prose: this
    /// crate passes a vendor body through untouched, so it must not take the
    /// leaf name that promises a decoded row.
    #[test]
    fn the_pass_through_leaf_does_not_claim_the_decoded_name() {
        assert!(!LEAVES.contains(&"ports"), "{LEAVES:?}");
        assert!(LEAVES.contains(&"ports-vendor"), "{LEAVES:?}");
    }
}
