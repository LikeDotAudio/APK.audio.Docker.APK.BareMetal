// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit tests for `instruments.rs` — roster merge, banking, chunking and panel construction.
//!
//! Lives beside its subject rather than inside it: `instruments.rs` is one of the
//! seven files the line-count ratchet holds shut, and a test module is not the
//! thing that ratchet exists to measure. Attached with `#[path]`, so this is
//! still `instruments::tests` and `use super::*` resolves exactly as before.

use super::*;
