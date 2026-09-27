// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! WHERE THIS RUN PUBLISHES — the public broker first, the local one behind it.
//!
//! The bench has two brokers and has never had a policy about them. It had a
//! default (`--mqtt-host`, loopback since PLAN-35.03), a config file that named
//! a different one, and a shell watching a third — and the way you found out
//! which had won was by reading the log after the fact. This module is the one
//! place that decides, once, before anything is published, and says so out loud.
//!
//! THE ORDER, and it is deliberate:
//!
//!   1. THE OPERATOR. `--mqtt-host` / `MQTT_HOST` given on the command line is
//!      somebody saying where the data goes. It is not probed, not second
//!      guessed, and nothing below can overrule it. That property is what
//!      PLAN-35.03 was about and it survives intact.
//!
//!   2. THE PUBLIC BROKER, when the bench declares one (`public_host` in
//!      Protocol-mqtt/config.ini) and it answers a TCP connect inside
//!      PUBLIC_PROBE_TIMEOUT. This is the bench choosing to be visible from
//!      outside the building: the DataBus window's PUBLIC pane watches
//!      `APK.audio/#` on exactly this broker, and an agent that never publishes
//!      there is an agent that pane can never show as running.
//!
//!   3. THE LOCAL BROKER, when the public one does not answer. An outage
//!      becomes loopback traffic rather than no traffic.
//!
//! WHAT THIS COSTS, because it is the reverse of what Protocol-mqtt/config.ini
//! said until today and the reason it said it has not gone away. Publishing to
//! a public unauthenticated broker is a DISCLOSURE: the protocol configs carry
//! this shop's hostnames, addresses and ports, and retained means they persist
//! up there with no process keeping them alive. That is now an operator
//! decision rather than an accident — it happens because `public_host` is
//! declared in the ini, it is announced on every boot, and `--local-only` turns
//! it off. Host telemetry (this machine's hostname, CPU, RAM, load) is still
//! held back unless `--public-telemetry` says otherwise: see main.rs.
//!
//! The probe is a plain TCP connect and NOT an MQTT session. "Can I open a
//! socket to it" is the whole question at this point — a broker that accepts
//! the connection and then refuses CONNACK is a different failure, and rumqttc
//! reconnects on its own once the agents are up.

mod choice;
mod modules;
mod select;

pub use choice::Broker;
pub use modules::{module_dirs, module_name, node_directory, protocol_crate_dir, protocol_token};
pub use select::select;

// The inline tests still reach their subjects through `use super::*`.
#[cfg(test)]
use {
    apkaudio_contracts::topics::MQTT_LOOPBACK_HOST,
    choice::{decide, Chosen, Endpoint},
    modules::{holds_a_module, module_roots, PLUGIN_POD},
    select::endpoints_from_ini,
    std::path::{Path, PathBuf},
};

#[cfg(test)]
mod broker_choice_tests {
    use super::*;

    fn local() -> Endpoint {
        Endpoint::new("127.0.0.1", 1883)
    }

    fn public() -> Endpoint {
        Endpoint::new("test.mosquitto.org", 1883)
    }

    /// The whole point of the change: reachable public wins, every time.
    #[test]
    fn the_public_broker_is_preferred_when_it_answers() {
        let choice = decide(None, Some(public()), local(), false, |_| true);
        assert_eq!(choice.how, Chosen::Public);
        assert_eq!(choice.at, public());
        assert!(choice.is_public());
    }

    /// And the other half of it: an outage is loopback traffic, not silence.
    #[test]
    fn an_unreachable_public_broker_falls_back_to_local() {
        let choice = decide(None, Some(public()), local(), false, |_| false);
        assert_eq!(choice.how, Chosen::LocalFallback);
        assert_eq!(choice.at, local());
        assert!(!choice.is_public());
    }

    /// PLAN-35.03's property, unchanged: an explicit host is not a preference
    /// to be weighed against a policy. It is the answer.
    #[test]
    fn an_explicit_operator_host_is_never_probed_or_overruled() {
        let probed = std::cell::Cell::new(false);
        let choice = decide(
            Some(Endpoint::new("10.0.0.9", 1883)),
            Some(public()),
            local(),
            false,
            |_| {
                probed.set(true);
                true
            },
        );
        assert_eq!(choice.how, Chosen::Operator);
        assert_eq!(choice.at.host, "10.0.0.9");
        assert!(!probed.get(), "the public broker must not be probed when the operator has said");
        assert!(!choice.is_public(), "10.0.0.9 is a broker the bench owns");
    }

    #[test]
    fn local_only_does_not_touch_the_public_broker() {
        let probed = std::cell::Cell::new(false);
        let choice = decide(None, Some(public()), local(), true, |_| {
            probed.set(true);
            true
        });
        assert_eq!(choice.how, Chosen::LocalOnly);
        assert_eq!(choice.at, local());
        assert!(!probed.get(), "--local-only must not open a socket to a public broker");
    }

    #[test]
    fn a_bench_that_declares_no_public_broker_stays_home() {
        let choice = decide(None, None, local(), false, |_| true);
        assert_eq!(choice.how, Chosen::LocalUndeclared);
        assert_eq!(choice.at, local());
    }

    /// An operator who points --mqtt-host at a public broker has disclosed by
    /// hand, and the banner must still say so.
    #[test]
    fn an_operator_named_public_host_still_reads_as_public() {
        let choice = decide(Some(public()), None, local(), false, |_| false);
        assert!(choice.is_public());
    }
}

#[cfg(test)]
mod ini_reading_tests {
    use super::*;

    fn write_ini(dir: &Path, body: &str) {
        let path = dir.join("APK:BareMetal/Protocol-mqtt");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("config.ini"), body).unwrap();
    }

    /// The repository this crate is compiled out of — now the program's own
    /// answer rather than a second copy of it. `cargo test` runs with `cwd` set
    /// to the crate directory, which is exactly the launch these tests are
    /// about, so reading it through `crate::repository_root` is also the proof.
    use crate::repository_root;

    fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("apk-broker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn a_declared_public_broker_is_read() {
        let directory = scratch("declared");
        write_ini(&directory, "[mqtt]\nhost = 127.0.0.1\ntcp_port = 1883\npublic_host = test.mosquitto.org\npublic_tcp_port = 1883\n");
        let (local, public) = endpoints_from_ini(&directory);
        assert_eq!(local, Endpoint::new("127.0.0.1", 1883));
        assert_eq!(public, Some(Endpoint::new("test.mosquitto.org", 1883)));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The PLAN-35.03 defect, tested where it now lives: `host` naming a public
    /// broker is a mistake, not a declaration, and must not be adopted.
    #[test]
    fn a_public_host_under_the_local_key_is_refused() {
        let directory = scratch("misplaced");
        write_ini(&directory, "[mqtt]\nhost = test.mosquitto.org\ntcp_port = 1883\n");
        let (local, public) = endpoints_from_ini(&directory);
        assert_eq!(local.host, MQTT_LOOPBACK_HOST);
        assert_eq!(public, None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// THE TEST THAT WOULD HAVE CAUGHT 091bcc9f, and the reason the two above
    /// it did not: they write the ini themselves, so they only ever prove the
    /// reader agrees with the test about where the file is. Both were green
    /// through the whole window in which `endpoints_from_ini` read nothing at
    /// all. This one asks the REPOSITORY instead, and a folder rename moves the
    /// answer under it.
    #[test]
    fn every_protocol_crate_in_this_repository_resolves_by_its_token() {
        let root = repository_root();
        let modules = module_dirs(&root);
        assert!(
            !modules.is_empty(),
            "{} holds no module crate -- this test is asserting against the real tree",
            node_directory(&root).display()
        );

        let mut found = 0usize;
        for path in &modules {
            let name = module_name(path).unwrap();
            let token = protocol_token(name)
                .unwrap_or_else(|| panic!("{name} was walked as a module and carries no token"));
            found += 1;
            let resolved = protocol_crate_dir(&root, token)
                .unwrap_or_else(|| panic!("{name} declares token `{token}` and did not resolve"));
            assert!(resolved.is_dir(), "{} is not a directory", resolved.display());
        }

        // A floor, not an equality: crates get added. Zero is the failure this
        // exists to name -- a loop that matches nothing reads as an empty tree.
        assert!(found >= 20, "only {found} protocol crates matched; the folder naming has moved again");
    }

    /// The mqtt crate specifically, because `endpoints_from_ini` is the one
    /// reader that names a single crate rather than sweeping the folder.
    #[test]
    fn the_mqtt_crate_resolves_and_carries_the_ini_the_broker_reads() {
        let ini = protocol_crate_dir(&repository_root(), "mqtt")
            .expect("no mqtt module crate at the node root")
            .join("config.ini");
        assert!(ini.is_file(), "{} is missing", ini.display());
    }

    /// THE DEFECT ITSELF, and `cargo test` reproduces the launch for free:
    /// a test binary runs with `cwd` set to the crate directory, which is
    /// exactly how `rust.py` starts the orchestrator. A root read from there
    /// built `<crate>/APK:BareMetal/backend/ComProtocols`, a path that has
    /// never existed, and every reader below it failed quietly (PLAN-285.01).
    #[test]
    fn the_root_is_the_repository_and_not_the_directory_this_was_started_in() {
        let working = std::env::current_dir().unwrap();
        // The module WALK, not the node alone: the crates are in the plugin pod
        // beside the node since every stack became a repository, and the node
        // on a checkout holds none of them.
        if !module_dirs(&working).is_empty() {
            // Started from the repository root, so both answers agree and there
            // is nothing here to tell apart. Not a failure -- the launcher is
            // simply not the one this test is about.
            return;
        }
        let root = repository_root();
        assert_ne!(root, working);
        assert!(
            !module_dirs(&root).is_empty(),
            "{:?} hold no module crate; the root did not survive the launch",
            module_roots(&root)
        );
    }

    /// Both spellings of MacLookup are on disk after 091bcc9f. The live one wins.
    #[test]
    fn a_current_folder_outranks_a_legacy_one_of_the_same_token() {
        let directory = scratch("both-spellings");
        let node = directory.join("APK:BareMetal");
        for folder in ["apkaudio-fake", "Protocol-fake"] {
            std::fs::create_dir_all(node.join(folder)).unwrap();
            std::fs::write(node.join(folder).join("config.ini"), "[fake]\n").unwrap();
        }
        assert_eq!(protocol_crate_dir(&directory, "fake"), Some(node.join("Protocol-fake")));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_folder_that_is_not_a_protocol_crate_yields_no_token() {
        assert_eq!(protocol_token("Protocol-mqtt"), Some("mqtt"));
        assert_eq!(protocol_token("Protocol-AVB-Milan"), Some("AVB-Milan"));
        assert_eq!(protocol_token("apkaudio-MacLookup"), Some("MacLookup"));
        assert_eq!(protocol_token("target"), None);
        assert_eq!(protocol_token("Cargo.lock"), None);
        assert_eq!(protocol_token("Protocol-"), None);
        // Not open-ended: an arbitrary hyphenated folder is not a protocol.
        assert_eq!(protocol_token("some-other-thing"), None);
    }

    /// The 2026-09-04 flatten, which moved four kinds onto `:` and left the rest
    /// on `-`. A reader that knew one separator saw half the tree, and the half
    /// it could not see published 493 retained topics.
    #[test]
    fn a_colon_is_as_good_a_separator_as_a_hyphen() {
        assert_eq!(protocol_token("Audio:AES70"), Some("AES70"));
        assert_eq!(protocol_token("CLOCK:PTP"), Some("PTP"));
        assert_eq!(protocol_token("Discovery:dnssd"), Some("dnssd"));
        assert_eq!(protocol_token("Discovery:ChromeCast"), Some("ChromeCast"));
        // The kind is case-folded; the token is not, because it is a topic.
        assert_eq!(protocol_token("clock:PTP"), Some("PTP"));
        // The taxonomy stays closed. `APK:audio:komand` is the definition plane
        // and not a wire protocol, `Storage:MQTT` is a Python agent, and
        // `Baremetal:Manager` is this node's supervisor -- none of them has a
        // module's config.ini contract and none may be published as one.
        assert_eq!(protocol_token("APK:audio:komand"), None);
        assert_eq!(protocol_token("Storage:MQTT"), None);
        assert_eq!(protocol_token("Baremetal:Manager"), None);
        assert_eq!(protocol_token("Audio:"), None);
    }

    /// THE NODE IS THE DIRECTORY THAT HOLDS THE CRATES, and a directory that
    /// kept the name and lost them is not it. Both halves are asserted here,
    /// because the old `backend_dir` passed the first and there was no second:
    /// it returned a path whose only qualification was its spelling, and that
    /// path had been empty since the flatten.
    #[test]
    fn the_node_is_the_directory_that_holds_the_crates() {
        let directory = scratch("node-dir");
        let node = directory.join("APK:BareMetal");
        std::fs::create_dir_all(node.join("Protocol-mqtt")).unwrap();
        std::fs::write(node.join("Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
        assert_eq!(node_directory(&directory), node);

        // The same tree one stack across AND one level down, which is where a
        // checkout keeps it since the stacks were cut into `SRC/` and `Docker/`.
        // The fixture builds the shape the expectation names: it used to write
        // the crate at the pre-split level and then assert the post-split
        // answer, so it asked `node_directory` for a directory that holds no
        // crates -- which is the one thing this test exists to refuse.
        // PLAN-788.01.
        let split = scratch("node-dir-split");
        let across = split.join("APK:PODS/APK:BareMetal/SRC/Protocol-mqtt");
        std::fs::create_dir_all(&across).unwrap();
        std::fs::write(across.join("config.ini"), "[mqtt]\n").unwrap();
        assert_eq!(node_directory(&split), split.join("APK:PODS/APK:BareMetal/SRC"));

        // A folder with the right name and no crates in it loses to nothing --
        // there is no better candidate -- but it must not read as populated.
        //
        // THE PATH THE NEXT LINE BUILDS IS DEAD ON PURPOSE AND STAYS COUNTED.
        // It is the dissolved level, constructed as a NEGATIVE FIXTURE: this
        // assertion is the proof that a directory carrying the old shape and no
        // crates does not satisfy `holds_a_module`. Repointing it at a live path
        // would delete the test. `check_baremetal_stale_paths.py` counts it and is
        // right to -- that ratchet must not judge whether a mention is a defect, so
        // a mention kept on purpose is declared HERE, beside the code, and never
        // exempted in `baremetal_module_facts.py:STALE_PATHS`. PLAN-861.02.
        let empty = scratch("node-dir-empty");
        std::fs::create_dir_all(empty.join("APK:BareMetal/backend/ComProtocols")).unwrap();
        assert!(!holds_a_module(&node_directory(&empty)));

        for directory in [directory, split, empty] {
            let _ = std::fs::remove_dir_all(&directory);
        }
    }

    /// The vendor crates are one level further down, and until 2026-09-05
    /// nothing that walked this tree went there: `chromecast` published 150
    /// retained topics from a folder both the publisher and the census reported
    /// as not existing.
    #[test]
    fn a_vendor_crate_is_a_module_too() {
        let directory = scratch("vendor-depth");
        let node = directory.join("APK:BareMetal");
        std::fs::create_dir_all(node.join("Protocol-mqtt")).unwrap();
        std::fs::write(node.join("Protocol-mqtt/config.ini"), "[mqtt]\n").unwrap();
        let vendor = node.join("Vendors/Google/Discovery:ChromeCast");
        std::fs::create_dir_all(&vendor).unwrap();
        std::fs::write(vendor.join("config.ini"), "[chromecast]\n").unwrap();

        assert_eq!(module_dirs(&directory), vec![node.join("Protocol-mqtt"), vendor.clone()]);
        assert_eq!(protocol_crate_dir(&directory, "chromecast"), Some(vendor));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A stack's name carries its token after the SECOND colon, and only the
    /// planes that hold modules count.
    #[test]
    fn a_stack_name_yields_the_token_after_its_plane() {
        assert_eq!(protocol_token("APK:plugin:DANTE"), Some("DANTE"));
        assert_eq!(protocol_token("APK:lib:MQTT"), Some("MQTT"));
        assert_eq!(protocol_token("APK:plugins:Build"), None);
        assert_eq!(protocol_token("APK:data:INSTRUMENTS"), None);
        assert_eq!(protocol_token("APK:web:Frontend-Assets"), None);
        assert_eq!(protocol_token("APK:plugin:"), None);
        // Without the prefix, as today's stacks are named.
        assert_eq!(protocol_token("PLUGIN:DANTE"), Some("DANTE"));
        assert_eq!(protocol_token("lib:MQTT"), Some("MQTT"));
        assert_eq!(protocol_token("plugins:Build"), None);
    }

    /// EVERY STACK ITS OWN REPOSITORY: the crates are `<pod>/APK:plugin:<NAME>/SRC`
    /// beside the node, not under it, and a vendor crate is one level further
    /// down in its stack's `SRC/`. The node still resolves — it holds `Core/` and
    /// no module — and the walk reaches the pod from it.
    #[test]
    fn the_plugin_pod_beside_the_node_is_walked_too() {
        let directory = scratch("pod-stacks");
        let pod = directory.join("APK:PODS").join(PLUGIN_POD);
        let node = pod.join("APK:BareMetal/SRC");
        std::fs::create_dir_all(node.join("Core")).unwrap();
        std::fs::write(node.join("Core/Cargo.toml"), "[workspace]\n").unwrap();
        let mqtt = pod.join("APK:lib:MQTT/SRC");
        std::fs::create_dir_all(&mqtt).unwrap();
        std::fs::write(mqtt.join("config.ini"), "[mqtt]\n").unwrap();
        let vendor = pod.join("APK:plugin:CHROMECAST/SRC/Discovery:ChromeCast");
        std::fs::create_dir_all(&vendor).unwrap();
        std::fs::write(vendor.join("config.ini"), "[chromecast]\n").unwrap();
        // Not a module: the builder's plane is not one, and a target dir is skipped.
        let builder = pod.join("APK:plugins:Build/SRC");
        std::fs::create_dir_all(&builder).unwrap();
        std::fs::write(builder.join("config.ini"), "[build]\n").unwrap();

        assert_eq!(node_directory(&directory), node);
        assert_eq!(module_dirs(&directory), vec![mqtt.clone(), vendor.clone()]);
        assert_eq!(module_name(&mqtt), Some("APK:lib:MQTT"));
        assert_eq!(protocol_crate_dir(&directory, "mqtt"), Some(mqtt));
        assert_eq!(protocol_crate_dir(&directory, "chromecast"), Some(vendor));
        let _ = std::fs::remove_dir_all(&directory);
    }
}
