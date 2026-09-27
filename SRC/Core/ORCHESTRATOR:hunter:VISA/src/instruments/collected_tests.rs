// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `collected.rs` — the mirror → device adapter.

use super::*;
use crate::instruments::fixtures::repository_root;

#[test]
fn a_cast_tab_reaches_the_console_authored_for_its_family() {
    // The four `cast_*` categories are one protocol family, so one authored
    // console serves them all — otherwise every Cast tab would need its own
    // copy of the same panel.
    let mut collected = Collected::new();
    collected
        .entry("cast_Video_Cast".to_string())
        .or_default()
        .entry("Living Room".to_string())
        .or_default()
        .extend([
            ("friendly_name".to_string(), "Living Room".to_string()),
            ("model".to_string(), "Chromecast".to_string()),
            ("addresses".to_string(), "44.44.44.50, fe80::1%eth0".to_string()),
            (
                "_topic_prefix".to_string(),
                "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room".to_string(),
            ),
        ]);
    // A family nobody has authored a console for is skipped, not guessed at.
    collected
        .entry("ember".to_string())
        .or_default()
        .entry("Node 1".to_string())
        .or_default()
        .insert("_topic_prefix".to_string(), "APK.audio/System/Protocols/ember/Device/N1".into());

    let found = devices_from_collected(&repository_root(), &collected);
    assert_eq!(found.len(), 1, "only the authored family produces a device");
    let cast = &found[0];
    assert_eq!(cast.dtype, "chromecast", "the family names the template");
    assert_eq!(cast.model, "Chromecast");
    // `addresses` is a list; a folder named for all of it helps nobody.
    assert_eq!(cast.resource, "44.44.44.50");
    assert!(cast.write_topic.ends_with("/Living_Room/Write"));
}
