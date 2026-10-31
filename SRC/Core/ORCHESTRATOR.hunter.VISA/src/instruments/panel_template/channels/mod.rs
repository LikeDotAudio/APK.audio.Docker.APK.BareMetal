// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Channel repetition — a scope tab authored once and stamped once per channel.
//!
//! Six cooperating walks, one file each. Only `channel_count`, `channel_tokens`
//! and `repeat_channels` are named outside this folder.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

mod arrays;
mod ask_every;
mod copies;
mod marked;
mod repeat;
mod tokens;

pub(crate) use repeat::repeat_channels;
pub(crate) use tokens::{channel_count, channel_tokens};
