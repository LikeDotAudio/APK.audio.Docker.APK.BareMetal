// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit tests for `main.rs` — browsable_host across loopback, LAN and public addresses.
//!
//! Lives beside its subject rather than inside it: `main.rs` is one of the
//! seven files the line-count ratchet holds shut, and a test module is not the
//! thing that ratchet exists to measure. Attached with `#[path]`, so this is
//! still `main::url_tests` and `use super::*` resolves exactly as before.

use super::browsable_host;
use std::net::IpAddr;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

/// The regression this exists for.
///
/// The default bind is loopback, and the URL used to come from the default
/// route instead — so the orchestrator opened `http://44.44.44.175:8000`
/// at a listener sitting on `127.0.0.1:8000`. The page could not load, and
/// nothing about the server was actually wrong.
#[test]
fn a_loopback_bind_is_never_advertised_as_a_lan_address() {
    assert_eq!(browsable_host(ip("127.0.0.1")), "localhost");
    assert_eq!(browsable_host(ip("::1")), "localhost");
}

/// Bound to everything: the browser is on this host, so `localhost` is the
/// name that cannot fail. The LAN address is printed beside it, not opened.
#[test]
fn binding_every_interface_still_opens_localhost() {
    assert_eq!(browsable_host(ip("0.0.0.0")), "localhost");
    assert_eq!(browsable_host(ip("::")), "localhost");
}

/// A specific address was somebody's decision. Honour it verbatim —
/// including picking the RIGHT interface on a multi-homed host, which the
/// default-route guess could not do.
#[test]
fn an_explicit_address_is_used_as_given() {
    assert_eq!(browsable_host(ip("44.44.44.175")), "44.44.44.175");
    assert_eq!(browsable_host(ip("44.44.44.44")), "44.44.44.44");
}

/// THE ROOT MUST HOLD WHAT THE ROOT IS FOR, and nothing else here was checking it.
///
/// `compiled_repository_root` qualified its answer with the node directory — a tree
/// in the SAME stack as this crate — so after `APK:DOCKERS/` was introduced it
/// passed its own marker while naming a directory that carried none of the four
/// trees below. The binary went on serving from it: `frontend_root` made an
/// unserved `FrontEnd/` that `create_dir_all` was happy to create, `library_root`
/// found no templates, and the served trees mounted nothing. The five
/// tests that failed were reading the same wrong root, and repointing only those
/// would have left the binary wrong and silent (PLAN-302.01).
///
/// So this asserts the resolution the process actually performs, on the tree it
/// was compiled out of. It is skipped rather than failed where that tree is gone
/// — the container, which resolves `None` here and falls back to `/app`.
///
/// **It walks `SERVED_TREES`.** It used to call `os_root` and `softapps_root` —
/// accessors the binary had stopped using — so it checked two trees by a route
/// the process does not take and never named the third, which turned out to be
/// broken. PLAN-343.01.
#[test]
fn the_resolved_root_carries_every_tree_this_process_serves() {
    let Some(root) = super::compiled_repository_root() else {
        return; // no source checkout under this binary; the container's case.
    };
    let served = crate::served_trees::SERVED_TREES
        .iter()
        .map(|(directory, _mount)| {
            crate::served_trees::served_tree(&root, directory)
        });
    for resolved in [
        super::frontend_root(&root),
        super::library_root(&root),
        super::broker::node_directory(&root),
    ]
    .into_iter()
    .chain(served)
    {
        assert!(
            resolved.is_dir(),
            "{} is not on disk — the root resolved to a directory that does not hold it",
            resolved.display(),
        );
    }
    // The front end in particular, because a MISSING one is not what broke:
    // `frontend_root` falls back to `<root>/FrontEnd` and the panels land in a
    // tree nothing serves, which is a silent success rather than an error.
    assert!(
        super::frontend_root(&root).join("Gui_Frames").is_dir(),
        "the fallback was taken on a source checkout; panels would be written where nothing serves",
    );
}

/// THE GATEWAY'S DOOR IS A SECOND ADDRESS, NOT A WIDER ONE (PLAN-3314.01).
/// `--bind` / `APK_FRAMES_BIND` takes a comma list, so the node can answer on
/// loopback AND the docker bridge gateway without binding every interface.
#[test]
fn the_bind_list_is_comma_separated_and_defaults_to_loopback_alone() {
    use clap::Parser;
    use crate::cli::BindTarget;
    let default = crate::cli::Args::parse_from(["apkaudio-orchestrator"]);
    assert_eq!(default.bind, vec![BindTarget::Ip(ip("127.0.0.1"))]);
    let two = crate::cli::Args::parse_from(["apkaudio-orchestrator", "--bind", "127.0.0.1,172.17.0.1"]);
    assert_eq!(two.bind, vec![BindTarget::Ip(ip("127.0.0.1")), BindTarget::Ip(ip("172.17.0.1"))]);
}

/// THE BRIDGE GATEWAY IS READ, NOT TYPED (PLAN-3361.01). `docker0` resolves to
/// whatever address the daemon gave it, and a host without one keeps loopback.
#[test]
fn an_interface_name_binds_whatever_address_that_interface_has() {
    use clap::Parser;
    use crate::cli::{resolve_binds, BindTarget};
    let args = crate::cli::Args::parse_from(["apkaudio-orchestrator", "--bind", "127.0.0.1,docker0"]);
    assert_eq!(args.bind[1], BindTarget::Interface("docker0".into()));
    let moved = [("lo".to_string(), ip("127.0.0.1")),
                 ("docker0".to_string(), ip("fe80::1")),
                 ("docker0".to_string(), ip("10.9.0.1"))];
    assert_eq!(resolve_binds(&args.bind, &moved), vec![ip("127.0.0.1"), ip("10.9.0.1")]);
    let no_docker = [("lo".to_string(), ip("127.0.0.1"))];
    assert_eq!(resolve_binds(&args.bind, &no_docker), vec![ip("127.0.0.1")]);
}

/// An optional door that cannot open (TEST-NET-1 is never a local address,
/// as the bridge gateway is not on a host without docker0) is skipped; the
/// operator's loopback door still serves.
#[tokio::test]
async fn an_address_that_cannot_bind_after_the_first_is_skipped() {
    let bound = super::bind_listeners(&[ip("127.0.0.1"), ip("192.0.2.1")], 0).await;
    assert_eq!(bound.len(), 1);
    assert_eq!(bound[0].0, ip("127.0.0.1"));
}

/// …but the FIRST address failing is the old fatal case: nothing is served
/// on the extras alone, because the extras are not the operator's door.
#[tokio::test]
async fn the_first_address_failing_binds_nothing() {
    let bound = super::bind_listeners(&[ip("192.0.2.1"), ip("127.0.0.1")], 0).await;
    assert!(bound.is_empty());
}

/// The manifest main() declares parses, names this agent and claims the port
/// agents.json polls (ROAD-3478) — the two must not drift apart.
#[test]
fn the_compiled_in_manifest_is_the_port_the_roster_polls() {
    let manifest = apkaudio_contracts::embedded_manifest!().expect("agent.toml parses");
    assert_eq!(manifest.name, "orchestrator");
    assert_eq!(manifest.config_reads, None, "no config.ini section: unread_config_keys is null");
    let roster: serde_json::Value =
        serde_json::from_str(include_str!("../../../agents.json")).expect("agents.json parses");
    let entry = roster["agents"].as_array().unwrap().iter().find(|a| a["id"] == "orchestrator").unwrap();
    assert_eq!(entry["telemetry"]["port"], u64::from(manifest.telemetry_port));
}
