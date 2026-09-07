// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The TRENDnet web-smart switch half of this bench, as a library, so the two
//! binaries beside it cannot drift into two ideas of what a switch says.
//!
//! WHAT THIS OWNS. One SNMPv2c session (`snmp`), the set of objects worth
//! asking a switch for and what its answers mean (`mib`), and one topic grammar
//! plus payload envelope (`publish`). Nothing else: no inventory, no
//! credentials, no scheduling. Those belong to whoever launched a process.
//!
//! WHY A LIBRARY AT ALL. `trendnet-cli` answers one question and exits;
//! `trendnet-agent` holds a socket and puts what it learns on the DataBus. Both
//! must reach the wire through the SAME `snmp::Session`, because a second BER
//! encoder is a second place for a Counter32 read as a signed INTEGER -- the
//! defect `snmp.rs` carries a test against.
//!
//! THE SWITCH IS READ, NEVER WRITTEN. There is no SetRequest in `snmp.rs` and
//! no write path in either binary. A VLAN, a port description and a mirror
//! session are outward-facing changes to real hardware; they go through a path
//! where a human confirmed them, and nothing here is that path.

pub mod mib;
pub mod publish;
pub mod snmp;

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
