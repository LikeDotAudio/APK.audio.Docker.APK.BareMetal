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
            super::tree_in_root(&root, directory).unwrap_or_else(|| root.join(directory))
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
        super::frontend_root(&root).ends_with("APK:FrontEnd"),
        "the fallback was taken on a source checkout; panels would be written where nothing serves",
    );
}
