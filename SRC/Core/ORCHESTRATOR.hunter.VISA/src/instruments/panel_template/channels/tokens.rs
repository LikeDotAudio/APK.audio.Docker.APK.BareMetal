// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! How many channels a model has, and what one channel is called and wears.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// How many analog channels this model declares, or None if it says nothing.
pub(crate) fn channel_count(caps: &HashMap<String, Value>, model: &str) -> Option<u64> {
    caps.get(model)
        .and_then(|c| c.get("channels"))
        .and_then(|c| c.as_u64())
        .filter(|n| *n > 0)
}

/// What one channel is called, and what colour it wears.
///
/// The colours are the scope's own: channel 1 yellow, 2 green, 3 blue, 4 purple,
/// which is how every four-channel instrument on this bench paints its screen.
/// They live here rather than in the panel because a panel authored once cannot
/// carry a different colour per copy — and a trace, the strip that drives it and
/// the row that measures it must all be the same colour or the tab stops reading
/// as one channel.
pub(crate) fn channel_tokens(i: u64) -> BTreeMap<String, String> {
    const COLORS: [&str; 4] = ["#FFD400", "#3DDC4A", "#3D9BFF", "#B06CFF"];
    let mut t = BTreeMap::new();
    t.insert("n".to_string(), i.to_string());
    t.insert("chan".to_string(), i.to_string());
    t.insert("label".to_string(), format!("CH{i}"));
    t.insert(
        "color".to_string(),
        COLORS[((i as usize).saturating_sub(1)) % COLORS.len()].to_string(),
    );
    t
}
