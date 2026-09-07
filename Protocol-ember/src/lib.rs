// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Ember+ BER tree parsing.
//!
//! ONE lint is allowed crate-wide and it is not this crate's code:
//! `unsafe_op_in_unsafe_fn` fires inside pyo3's `#[pymethods]` expansion in
//! `tree`. The six-lint blanket this replaced hid a redundant
//! `mut` and an elided lifetime.
#![allow(unsafe_op_in_unsafe_fn)]
//! `apkaudio-ember` — Ember+ (Lawo) tree model.
//!
//! **This crate is a PyO3 extension shim.** Its real implementation lives in the
//! sibling module(s) below and is gated behind the `python` feature, which is NOT
//! enabled by default. A default `cargo build` therefore produces an empty library
//! — that is expected, not missing code. Build with `--features python` to compile
//! the implementation.
//!
//! (The `cargo new` template `add()` that used to sit here has been removed: a
//! function asserting 2 + 2 as the crate's public entry point misrepresented the
//! crate as unimplemented.)
// NOTE: `pyo3` is an optional dependency enabled only by the `python` feature,
// so it must not be imported at crate root ungated — doing so made
// `cargo check -p apkaudio-ember` fail without the feature. The real module below
// carries its own gated imports. (This was latent: CI checks only `apkaudio-komand`
// in this workspace, so a whole crate failing to compile went unnoticed.)

#[cfg(feature = "python")]
pub mod tree;

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
