// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-smpte2138` — SMPTE ST 2138 protobuf codec.
//!
//! **This crate is a PyO3 extension shim around a real protobuf codec.** The
//! recipe in `codec::parameter_for` — the `Param` this crate puts on the wire —
//! compiles in the default feature set, because `self_test` asserts it and
//! `self_test` is never gated; only the `St2138Codec` pyclass that hands the
//! encoded bytes to Python sits behind the `python` feature, which is NOT
//! enabled by default. Build with `--features python` to get the Python-facing
//! half.
//!
//! Until PLAN-883.01 the sentence here said a default build produced an empty
//! library. It was true of `build.rs`, which returned before compiling a single
//! `.proto` unless the feature was on, so there was no `st2138::Param` for
//! anything to assert and the crate's one real check was recorded `skipped` by
//! default. `prost-build` is unconditional now: it needs a `protoc` on the host,
//! and both images that build this workspace already install one.
//!
//! (The `cargo new` template `add()` that used to sit here has been removed: a
//! function asserting 2 + 2 as the crate's public entry point misrepresented the
//! crate as unimplemented.)
//!
//! ONE lint is allowed crate-wide and it is not this crate's code:
//! `unsafe_op_in_unsafe_fn` fires inside pyo3's `#[pymethods]` expansion in
//! `codec` -- the same one line `Protocol-aes70` and `Protocol-mqtt` carry,
//! named rather than blanketed so the compiler keeps reporting everything else.
#![allow(unsafe_op_in_unsafe_fn)]

// NOT gated: the codec's recipe is plain Rust over the prost-generated types
// and `self_test` reads a `Param` through it. Only the `St2138Codec` pyclass
// inside it is. PLAN-883.01.
pub mod codec;

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
