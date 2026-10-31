// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `modules::names`: the taxonomy — which names are modules and what token each carries.

use super::*;

#[test]
fn a_folder_that_is_not_a_protocol_crate_yields_no_token() {
    assert_eq!(protocol_token("Protocol-mqtt"), Some("mqtt"));
    assert_eq!(protocol_token("Protocol-AVB-Milan"), Some("AVB-Milan"));
    assert_eq!(protocol_token("apkaudio-MacLookup"), Some("MacLookup"));
    assert_eq!(protocol_token("target"), None);
    assert_eq!(protocol_token("Cargo.lock"), None);
    assert_eq!(protocol_token("Protocol-"), None);
    // Not open-ended: an arbitrary hyphenated folder is not a protocol.
    assert_eq!(protocol_token("some-other-thing"), None);
}

/// The 2026-09-04 flatten, which moved four kinds onto `:` and left the rest
/// on `-`. A reader that knew one separator saw half the tree, and the half
/// it could not see published 493 retained topics.
#[test]
fn a_colon_is_as_good_a_separator_as_a_hyphen() {
    assert_eq!(protocol_token("Audio:AES70"), Some("AES70"));
    assert_eq!(protocol_token("CLOCK:PTP"), Some("PTP"));
    assert_eq!(protocol_token("Discovery:dnssd"), Some("dnssd"));
    assert_eq!(protocol_token("Discovery.ChromeCast"), Some("ChromeCast"));
    // The kind is case-folded; the token is not, because it is a topic.
    assert_eq!(protocol_token("clock:PTP"), Some("PTP"));
    // The taxonomy stays closed. `APK:audio:komand` is the definition plane
    // and not a wire protocol, `Storage:MQTT` is a Python agent, and
    // `Baremetal.Manager` is this node's supervisor -- none of them has a
    // module's config.ini contract and none may be published as one.
    assert_eq!(protocol_token("APK:audio:komand"), None);
    assert_eq!(protocol_token("Storage:MQTT"), None);
    assert_eq!(protocol_token("Baremetal.Manager"), None);
    assert_eq!(protocol_token("Audio:"), None);
}

/// A stack's name carries its token after the SECOND colon, and only the
/// planes that hold modules count.
#[test]
fn a_stack_name_yields_the_token_after_its_plane() {
    assert_eq!(protocol_token("APK:plugin:DANTE"), Some("DANTE"));
    assert_eq!(protocol_token("APK:lib:MQTT"), Some("MQTT"));
    assert_eq!(protocol_token("APK:plugins:Build"), None);
    assert_eq!(protocol_token("APK:data:INSTRUMENTS"), None);
    assert_eq!(protocol_token("APK:web:Frontend-Assets"), None);
    assert_eq!(protocol_token("APK:plugin:"), None);
    // Without the prefix, as today's stacks are named.
    assert_eq!(protocol_token("PLUGIN.DANTE"), Some("DANTE"));
    assert_eq!(protocol_token("LIB.MQTT"), Some("MQTT"));
    assert_eq!(protocol_token("plugins:Build"), None);
}
