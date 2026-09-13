// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Netgear M4350 half of this bench, as a library, so the two binaries
//! beside it cannot drift into two ideas of what a switch says.
//!
//! WHAT THIS OWNS. One authenticated session (`api`) and one topic grammar
//! plus payload envelope (`publish`). Nothing else: no inventory, no
//! credentials, no scheduling. Those belong to whoever launched a process.
//!
//! WHY A LIBRARY AT ALL. `netgear-cli` answers one question and exits;
//! `netgear-agent` holds a session and puts what it learns on the DataBus.
//! Both must reach the wire through the SAME `api::Client`, because `api.rs`'s
//! header states the reason — a 200 is not a success, the `resp` envelope is
//! the verdict — and a second HTTP path is a second place to get that wrong.
//! A `#[path]`-included module would have compiled the same source twice and
//! given the tests nowhere to live; this gives both one.
//!
//! The CLI's subcommand surface is a public contract with
//! `APK:OS/netgear_switches.py`. Nothing here may move it.
pub mod api;
pub mod publish;

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
