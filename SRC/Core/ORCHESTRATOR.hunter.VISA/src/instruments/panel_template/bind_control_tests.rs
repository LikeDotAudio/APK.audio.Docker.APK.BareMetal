// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `bind_control.rs` — a control is pointed at the topic its own agent listens on.

use super::*;
use serde_json::json;
use crate::instruments::fixtures::cast_device;
use super::super::bind_state::bind_state;

#[test]
fn a_control_is_pointed_at_the_topic_its_own_agent_listens_on() {
    let device = cast_device();
    let mut panel = json!({
        "blocks": {
            "Level": {"fields": {
                "volume": {"type": "_CustomFader", "device_control": "Volume"},
                "mute":   {"type": "_HighVisButton", "device_control": "Mute"},
                "name":   {"type": "_TextInput", "device_state": "friendly_name"},
                // Carries neither marker: it must keep the folder-derived
                // topic the renderer gives it, not be captured by either binder.
                "plain":  {"type": "_GuiLabel"},
            }},
        }
    });
    let base = device.write_topic.strip_suffix("/Write").unwrap();
    assert_eq!(bind_control(&mut panel, base), 2);
    assert_eq!(bind_state(&mut panel, base), 1);

    let f = &panel["blocks"]["Level"]["fields"];
    assert_eq!(
        f["volume"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Volume")
    );
    assert_eq!(
        f["mute"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Control/Mute")
    );
    // A readout reads the very topic the browse agent already retained —
    // nothing new is published for a console to show what a device IS.
    assert_eq!(
        f["name"]["topic"],
        json!("APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/friendly_name")
    );
    assert_eq!(f["plain"].get("topic"), None);
    // Leaf-publishing agents get no `field`: the leaf IS the value.
    assert_eq!(f["name"].get("field"), None);
}
