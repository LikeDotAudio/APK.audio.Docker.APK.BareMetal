// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! netbox's self test — the URL shapes, the leaf set and the slug rule hold.
//!
//! Owns: the checks THIS crate can make about itself, and nothing about how
//! they are asked for. The contract in `apkaudio_contracts::self_test` owns the
//! two inputs, the withdrawal they perform and the words the answer may carry;
//! this file owns what is actually true.
//!
//! WHY IT IS A PLAIN FUNCTION AND NOT A BUS LOOP
//!
//! Eleven of the crates in this workspace link no MQTT client, so whatever runs
//! their self test is not them — for the in-process protocol crates it is the
//! orchestrator. A function over the crate's own machinery is runnable by that
//! supervisor, by `cargo test`, and by a person at a terminal, and none of the
//! three needs a broker to be up. PLAN-459.01.
//!
//! WHAT A CHECK HERE MAY DO
//!
//! At [`Depth::Own`], nothing that leaves the process: no socket, no file
//! outside what is baked in at compile time, no clock it does not control.
//! Anything that reaches the host or the network is [`Depth::Device`], and the
//! contract records it as `skipped` when the run did not ask for it — so a
//! check filed at the wrong depth is caught rather than quietly performed.
//!
//! THAT MATTERS MORE HERE THAN IN THE SWITCH CRATES. This crate can WRITE. A
//! check that reached NetBox at the wrong depth would not merely be slow, it
//! would put rows in the inventory of record every time a supervisor asked a
//! routine question. Nothing below constructs a `sync::Writer` that is not a
//! dry run.

use apkaudio_contracts::self_test::{Check, Depth, Report};

/// The topic segment this crate owns — the `{proto}` in
/// `APK.audio/System/Protocols/{proto}/…`, and the name its report is filed
/// under. It must match the section in `config.ini`, which is what
/// `config_section_still_names_this_module` below asserts.
pub const MODULE: &str = "netbox";

/// This crate's `config.ini`, baked in at compile time.
///
/// Read from the binary rather than from disk because a self test must not
/// depend on the working directory it was launched from — the orchestrator
/// starts these agents in-process from `/app`, and a check that passed at a
/// terminal and failed under the supervisor would be worse than no check.
const CONFIG_INI: &str = include_str!("../config.ini");

/// Everything this crate can prove about itself at `depth`.
pub fn self_test(depth: Depth) -> Report {
    let mut report = Report::new(MODULE, depth);

    // Every crate answers these two. The first proves this crate can address
    // its own mailbox at all; the second proves the name it addresses it with
    // is the one the config walk publishes it under.
    report.record(Check::from_result(
        "landing_spots_build",
        Depth::Own,
        "both inputs and all three readbacks address a legal topic",
        landing_spots(),
    ));
    report.record(Check::from_result(
        "config_section_still_names_this_module",
        Depth::Own,
        "config.ini declares this module under the name the bus knows it by",
        config_declares_module(),
    ));

    report.record(Check::from_result(
        "every_leaf_addresses_a_legal_topic",
        Depth::Own,
        "all four leaves build a topic in the Protocols family",
        every_leaf_addresses(),
    ));
    report.record(Check::from_result(
        "state_needs_no_credential",
        Depth::Own,
        "the one leaf publishable without a token is not in the credentialled set",
        if !crate::publish::CREDENTIALLED_LEAVES.contains(&"state")
            && crate::publish::LEAVES[0] == "state"
        {
            Ok(())
        } else {
            Err("the credential-free leaf is no longer first, or is credentialled")
        },
    ));
    report.record(Check::from_result(
        "an_api_path_gets_its_trailing_slash",
        Depth::Own,
        "NetBox redirects a path without one, and a redirect drops the token",
        {
            // Built against a client that has sent nothing — construction
            // opens no socket, which is what keeps this check at Own depth.
            let client = crate::api::Client::new(crate::api::DEFAULT_BASE, "");
            let devices = crate::dcim::COLLECTIONS
                .iter()
                .all(|(_, path)| path.ends_with('/') && !path.starts_with('/'));
            if devices && !client.has_token() {
                Ok(())
            } else {
                Err("a declared collection path is not written from the API root")
            }
        },
    ));
    report.record(Check::from_result(
        "a_slug_is_never_empty",
        Depth::Own,
        "the make thirteen records on this bench carry still slugs to something legal",
        {
            // `-` is what a dnssd hunter publishes when it does not know the
            // make. An empty slug is a 400 from NetBox naming a field the
            // caller never set.
            let awkward = ["-", "", "   ", "!!!", "Ω"];
            match awkward.iter().find(|raw| crate::sync::slug(raw).is_empty()) {
                None => Ok(()),
                Some(raw) => Err(format!("{raw:?} slugged to nothing")),
            }
        },
    ));
    report.record(Check::from_result(
        "an_overlong_id_is_refused_not_truncated",
        Depth::Own,
        "a deviceId past the name column cannot silently merge two instruments",
        {
            // A DRY-RUN writer, always — see the module header. This reaches
            // no socket: the refusal happens before any request is built.
            let writer = crate::sync::Writer::new(crate::api::DEFAULT_BASE, "", "", "x", true);
            let long = format!("dnssd:{}", "a".repeat(crate::sync::NAME_MAX));
            let wrote = writer.write_record(&serde_json::json!({ "deviceId": long }));
            if wrote.outcome == crate::sync::Outcome::Refused {
                Ok(())
            } else {
                Err(format!("an overlong deviceId was {}", wrote.outcome.word()))
            }
        },
    ));

    report
}

/// The four self-test topics, built. An error here is a module name that
/// stopped being a legal topic segment — which would silently detach this
/// crate from its own mailbox rather than fail anywhere visible.
fn landing_spots() -> Result<(), String> {
    use apkaudio_contracts::self_test as st;
    st::engage_topic(MODULE).map_err(|e| format!("{e:?}"))?;
    st::run_topic(MODULE).map_err(|e| format!("{e:?}"))?;
    apkaudio_contracts::baremetal_io::module_incoming(MODULE, st::LEAF_RESULT)
        .map_err(|e| format!("{e:?}"))?;
    apkaudio_contracts::baremetal_io::module_incoming(MODULE, st::LEAF_REPORT)
        .map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// Every declared leaf builds a topic. A leaf that does not is published to
/// nothing, and nothing anywhere fails.
fn every_leaf_addresses() -> Result<(), String> {
    for leaf in crate::publish::LEAVES {
        crate::publish::device_topic(crate::api::DEFAULT_BASE, leaf)
            .map_err(|e| format!("{leaf}: {e:?}"))?;
    }
    Ok(())
}

/// Does `config.ini` open with `[netbox]`?
///
/// The drift this catches is quiet and total: `orchestrator/src/mqtt.rs` walks
/// this directory, parses each `config.ini` and publishes it retained under the
/// section's own name. A section renamed without its crate puts this agent's
/// configuration on the bus under a name nothing reads, and every display goes
/// on showing the last good copy.
fn config_declares_module() -> Result<(), String> {
    let wanted = format!("[{MODULE}]");
    if CONFIG_INI.lines().any(|line| line.trim() == wanted) {
        Ok(())
    } else {
        Err(format!("config.ini does not declare {wanted}"))
    }
}

/// The same self test, across a workspace boundary.
///
/// The supervisor that collects these lives in the `Core` workspace, which has
/// its OWN lockfile and shares one `target/` with this one. A `Report` handed
/// across that line is only the same type while the two locks agree everywhere
/// below `apkaudio-contracts`, and when they stop agreeing the compiler says so
/// in a message that names neither the lockfile nor the workspace. So the
/// boundary is a serialization boundary and this is the only door through it:
/// a depth word in, JSON out, nothing but `&str` and `String` crossing.
pub fn self_test_json(depth_word: &str) -> String {
    apkaudio_contracts::self_test::run_as_json(MODULE, depth_word, self_test)
}

#[cfg(test)]
mod tests {
    use super::*;
    use apkaudio_contracts::self_test::Verdict;

    /// The self test passes against the crate it is part of. If this fails,
    /// the crate is broken — which is the entire point of it existing.
    #[test]
    fn the_self_test_passes_against_this_build() {
        let report = self_test(Depth::Own);
        assert_eq!(report.verdict(), Verdict::Pass, "{}", report.headline());
    }

    /// A run that did not ask for the far end does not touch it. Every check
    /// filed at `Depth::Device` comes back `skipped`, by the contract rather
    /// than by this crate remembering to skip it.
    ///
    /// THIS ONE GUARDS A WRITE. See the module header: a check that reached
    /// NetBox at the wrong depth would put rows in the inventory of record.
    #[test]
    fn a_self_depth_run_reaches_no_netbox() {
        let report = self_test(Depth::Own);
        for check in report.checks() {
            if check.depth == Depth::Device {
                assert_eq!(
                    check.outcome,
                    apkaudio_contracts::self_test::Outcome::Skipped,
                    "{} ran at self depth",
                    check.name
                );
            }
        }
    }

    /// The name this crate files its report under is the name the bus knows it
    /// by. A crate reporting under a name nothing subscribes to is a self test
    /// that passes into the void.
    #[test]
    fn the_module_name_is_a_legal_topic_segment() {
        assert!(apkaudio_contracts::topics::is_segment(MODULE));
        assert_eq!(landing_spots(), Ok(()));
    }

    /// The module name and the protocol token are one word. They are declared
    /// in two files and a rename that moves one is a crate publishing under a
    /// name its own self test does not use.
    #[test]
    fn the_module_name_is_the_protocol_token() {
        assert_eq!(MODULE, crate::publish::PROTO);
    }

    /// The door the supervisor uses answers the same thing the typed function
    /// does. Two answers to one question is the failure a second entry point
    /// invites, so the two are tied together here rather than trusted.
    #[test]
    fn the_json_door_answers_what_the_typed_one_does() {
        let typed = self_test(Depth::Own);
        let parsed = apkaudio_contracts::self_test::Report::from_json(&self_test_json("self"))
            .expect("the door emits a report this crate can read back");
        assert_eq!(parsed.verdict(), typed.verdict());
        assert_eq!(parsed.counts(), typed.counts());
        assert_eq!(parsed.headline(), typed.headline());
    }
}
