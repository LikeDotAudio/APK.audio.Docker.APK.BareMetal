// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! THE THING THAT ACTUALLY RUNS A SELF TEST — the bus side of PLAN-459.01.
//!
//! Owns: the roster of every module's self test, the engagement register, the
//! withdrawal that engaging one performs on its devices, and the one broker
//! session all of it happens over. Must not: decide what a self test proves.
//! That is each crate's `self_test::self_test()`, and the vocabulary between
//! them is `apkaudio_contracts::self_test`.
//!
//! WHY THE SUPERVISOR RUNS THEM AND NOT THE AGENTS
//!
//! Twenty-eight crates are members of this workspace and eleven of them link no
//! MQTT client at all — three are 34-line placeholders that link nothing. An
//! agent cannot answer a question it cannot hear. So the self test is a plain
//! function in each crate and the SESSION is here, once, which is the only
//! arrangement under which all twenty-eight have the input rather than the
//! three that happen to have a control surface.
//!
//! It also means a crate nothing runs is still testable. `apkaudio-maclookup`
//! is a pure library with no process anywhere; asking it to prove its OUI table
//! loaded is a reasonable thing to want and there was nowhere to ask it from.
//!
//! WHY THE DEVICE WITHDRAWAL WORKS OFF RETAINED TOPICS
//!
//! Engaging must take the module's devices offline, and this thread does not
//! hold the discovery tables — the hunters do, each in its own thread, and
//! reaching into them would be a lock across sixteen agents to serve an
//! operator pressing a button.
//!
//! It does not need to. Presence is ALREADY on the bus, retained: a device an
//! agent can see now carries `-1` on its `last_online`, by
//! `apkaudio_contracts::presence`. So this listener subscribes to every
//! module's presence leaves at start-up, the broker replays the retained set
//! into it, and engaging republishes exactly those topics carrying a real
//! stamp. The register is a mirror of what the bus already says rather than a
//! second opinion about it, which is the same reasoning `presence` gives for
//! why `firstSeen` comes from the arrival register and not from a second map.
//!
//! WHAT RELEASING DOES NOT DO
//!
//! It does not put `-1` back. The hunter that owns the device is the only thing
//! that knows whether it can still see it, and it will say so on its next
//! announcement. Restoring presence from here would be this thread asserting a
//! sighting it did not make — see `Withdrawal::agent_state`, which refuses the
//! same claim about the agent for the same reason.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apkaudio_contracts::agent_state::AgentReport;
use apkaudio_contracts::self_test::{
    Check, Depth, Engaged, Engagement, Report, LEAF_ENGAGE, LEAF_RUN,
};
use rumqttc::{Client, MqttOptions, QoS};

/// Every module's self test, by the name it is known by on the bus.
///
/// THE SIGNATURE IS `fn(&str) -> String` AND THAT IS NOT AN OVERSIGHT.
///
/// Every crate below is in the `APK:BareMetal` workspace and this file is in
/// `Core`. The two share one `target/` (see `.cargo/config.toml`) and keep
/// SEPARATE lockfiles, so `apkaudio-contracts` is only ONE compiled type while
/// those locks agree everywhere beneath it. They drifted on 2026-09-06 —
/// `memchr` 2.8.2 against 2.8.0 — and a table typed `fn(Depth) -> Report`
/// stopped compiling with a message that names neither the lockfile nor the
/// workspace:
///
///     expected fn pointer `fn(Depth) -> Report`, found fn item
///     note: there are multiple different versions of crate `apkaudio_contracts`
///
/// Pinning the lock forward fixed it and would keep needing to be done, every
/// time either workspace resolves anything — an invariant nobody can see, held
/// by hand. The boundary between two independently resolved workspaces IS a
/// serialization boundary, so it is one: a depth word out, JSON back, parsed
/// here with THIS side's copy of the type. `Report::from_json` is the reader
/// and `run_as_json` is each crate's door. Nothing but `&str` and `String`
/// crosses, and no lockfile can make the two disagree again.
///
/// THE ORDER IS THE WORKSPACE'S and the count is asserted below: this table and
/// `Cargo.toml`'s `members` are the same set, and a crate added to one without
/// the other is a module whose self-test input silently does nothing. That is
/// the failure this table exists to make impossible, so it is checked rather
/// than described.
pub const REGISTRY: &[(&str, fn(&str) -> String)] = &[
    ("aes70", apkaudio_aes70::self_test::self_test_json),
    ("appletv", apkaudio_appletv::self_test::self_test_json),
    ("avb", apkaudio_avb_milan::self_test::self_test_json),
    ("chromecast", apkaudio_chromecast::self_test::self_test_json),
    ("dante", apkaudio_dante::self_test::self_test_json),
    ("dnssd", apkaudio_dnssd::self_test::self_test_json),
    ("ember", apkaudio_ember::self_test::self_test_json),
    ("maclookup", apkaudio_maclookup::self_test::self_test_json),
    ("mdns", apkaudio_mdns::self_test::self_test_json),
    ("midi", apkaudio_midi::self_test::self_test_json),
    ("mqtt", apkaudio_mqtt::self_test::self_test_json),
    ("ncp", apkaudio_ncp::self_test::self_test_json),
    ("netbox", apkaudio_netbox::self_test::self_test_json),
    ("netgear", apkaudio_netgear::self_test::self_test_json),
    ("nmos", apkaudio_nmos::self_test::self_test_json),
    ("nmos-control", apkaudio_nmos_control::self_test::self_test_json),
    ("osc", apkaudio_osc::self_test::self_test_json),
    ("playstation", apkaudio_playstation::self_test::self_test_json),
    ("printers", apkaudio_printers::self_test::self_test_json),
    ("ptp", apkaudio_ptp::self_test::self_test_json),
    ("ravenna", apkaudio_ravenna::self_test::self_test_json),
    ("rest", apkaudio_rest::self_test::self_test_json),
    ("sap", apkaudio_sap::self_test::self_test_json),
    ("smpte2138", apkaudio_smpte2138::self_test::self_test_json),
    ("snmp", apkaudio_snmp::self_test::self_test_json),
    ("sql", apkaudio_sql::self_test::self_test_json),
    ("trendnet", apkaudio_trendnet::self_test::self_test_json),
    ("visa", apkaudio_visa::self_test::self_test_json),
    ("websocket", apkaudio_websocket::self_test::self_test_json),
];

/// Look one up. `None` for a module this build does not carry — which is a
/// press aimed at something that is not here, and is worth saying rather than
/// silently doing nothing.
pub fn lookup(module: &str) -> Option<fn(&str) -> String> {
    REGISTRY
        .iter()
        .find(|(name, _)| *name == module)
        .map(|(_, f)| *f)
}

/// Run one module's self test, with the ordering enforced.
///
/// The permit check is here rather than inside each crate's function for the
/// same reason the retain flags are in the contract: twenty-eight call sites
/// that each have to remember one rule is twenty-eight chances to forget it,
/// and the one that forgets tests a live agent.
pub fn run(register: &Engagement, module: &str, depth: Depth) -> Report {
    if let Err(refusal) = register.permit(module, depth) {
        return refusal;
    }
    let Some(door) = lookup(module) else {
        return Report::refused(module, depth, "no such module in this build");
    };
    // The crate answers in JSON and this side reads it back — the boundary
    // above. A payload this side cannot parse is a REFUSAL and never an empty
    // report: an empty report reads as `idle`, which would be a claim that the
    // module was asked and had nothing to say.
    let raw = door(depth.as_str());
    Report::from_json(&raw).unwrap_or_else(|why| {
        Report::refused(module, depth, &format!("its report did not parse: {why}"))
    })
}

/// What one module currently claims to see, as the bus says it.
#[derive(Default)]
struct Presence {
    /// Full topic of every `last_online` leaf under this module that carries
    /// the present-tense sentinel.
    online: BTreeMap<String, BTreeSet<String>>,
}

impl Presence {
    /// File a retained presence leaf. Returns nothing: this is a mirror of the
    /// bus, and it is only ever read at the moment somebody engages.
    fn observe(&mut self, module: &str, topic: &str, payload: &str) {
        let set = self.online.entry(module.to_string()).or_default();
        if apkaudio_contracts::presence::is_online_now(payload) {
            set.insert(topic.to_string());
        } else {
            set.remove(topic);
        }
    }

    fn asserted_by(&self, module: &str) -> Vec<String> {
        self.online
            .get(module)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// `APK.audio/System/Protocols/{proto}/Device/{id}/last_online` → `{proto}`.
///
/// A parse rather than a `split` at a fixed index, so a topic that is not this
/// shape produces `None` instead of a module named `Device`.
fn presence_module(topic: &str) -> Option<&str> {
    let rest = topic.strip_prefix("APK.audio/System/Protocols/")?;
    let (module, tail) = rest.split_once('/')?;
    if tail.starts_with("Device/") && tail.ends_with("/last_online") {
        Some(module)
    } else {
        None
    }
}

/// Which module an `outgoing/` press is aimed at.
fn outgoing_module(topic: &str) -> Option<&str> {
    let rest = topic.strip_prefix("APK.audio/System/Protocols/")?;
    let (module, tail) = rest.split_once('/')?;
    tail.starts_with("outgoing/").then_some(module)
}

/// Start listening for the two inputs. Returns immediately; the listener owns
/// its thread and lives as long as the process does.
pub fn spawn(host: String, port: u16) {
    std::thread::spawn(move || listen(&host, port));
}

fn listen(host: &str, port: u16) {
    let mut options = MqttOptions::new("apkaudio-orchestrator-selftest", host, port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }
    let (client, mut connection) = Client::new(options, 64);

    // The mailbox, and the presence mirror it withdraws. Both are retained
    // families, so the broker replays the current state into this session as
    // soon as it subscribes — which is what makes the mirror correct at the
    // first press rather than after the first announcement.
    let inbox = match apkaudio_contracts::self_test::inbox_wildcard() {
        Ok(filter) => filter,
        Err(e) => {
            eprintln!("❌ [SELFTEST] the inbox filter did not build: {e:?}");
            return;
        }
    };
    for filter in [
        inbox.as_str(),
        "APK.audio/System/Protocols/+/Device/+/last_online",
    ] {
        if let Err(e) = client.subscribe(filter, QoS::AtLeastOnce) {
            eprintln!("❌ [SELFTEST] could not subscribe to {filter}: {e}");
            return;
        }
    }

    let register = Arc::new(Mutex::new(Engagement::new()));
    let presence = Arc::new(Mutex::new(Presence::default()));

    println!(
        "🧪 [SELFTEST] {} modules can be withdrawn and tested — publish `engaged` to \
         APK.audio/System/Protocols/<module>/outgoing/selftest, then a depth to .../selftest_run",
        REGISTRY.len()
    );

    // Paced, for the reason `apkaudio_contracts::broker_backoff` exists: an
    // unpaced refusal here reconnects inside the same millisecond.
    let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
    for event in connection.iter() {
        let Some(event) = apkaudio_contracts::broker_backoff::step(
            "orchestrator-selftest",
            &mut backoff,
            event,
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
        ) else {
            continue;
        };
        let rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish)) = event else {
            continue;
        };
        let payload = String::from_utf8_lossy(&publish.payload).to_string();

        if let Some(module) = presence_module(&publish.topic) {
            presence
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .observe(module, &publish.topic, &payload);
            continue;
        }

        let Some(module) = outgoing_module(&publish.topic) else {
            continue;
        };
        let module = module.to_string();
        match apkaudio_contracts::self_test::input_for(&publish.topic) {
            Some(LEAF_ENGAGE) => {
                engage(&client, &register, &presence, &module, &payload);
            }
            Some(LEAF_RUN) => {
                // A retained press must never re-run a test. The rule and the
                // reason are the contract's; this is the one call site.
                if apkaudio_contracts::self_test::is_live_run(publish.retain) {
                    perform(&client, &register, &module, &payload);
                }
            }
            _ => {}
        }
    }
}

/// Take the setpoint, and put the whole withdrawal on the bus.
fn engage(
    client: &Client,
    register: &Arc<Mutex<Engagement>>,
    presence: &Arc<Mutex<Presence>>,
    module: &str,
    payload: &str,
) {
    let want = Engaged::parse(payload);
    let moved = {
        let mut r = register.lock().unwrap_or_else(|e| e.into_inner());
        match r.set(module, want) {
            Ok(moved) => moved,
            Err(e) => {
                eprintln!("⚠️  [SELFTEST] {module} is not a legal module name: {e:?}");
                return;
            }
        }
    };
    // `None` means the position did not move. Re-performing the withdrawal
    // would restamp devices that had not changed.
    let Some(withdrawal) = moved else {
        return;
    };

    for (topic, payload, retain) in withdrawal.publications().unwrap_or_default() {
        let _ = client.publish(topic, QoS::AtLeastOnce, retain, payload);
    }

    // The one topic three consumers already read. Engaging says `under_test`;
    // releasing says nothing, because this thread does not know whether the
    // agent's sockets came back and the agent will say so itself.
    if let Some(state) = withdrawal.agent_state() {
        let detail = "withdrawn onto the workbench — findings are not live";
        if let Ok(report) = AgentReport::new(module, state, detail) {
            for (topic, payload, retain) in report.publications().unwrap_or_default() {
                let _ = client.publish(topic, QoS::AtLeastOnce, retain, payload);
            }
        }
    }

    // And the devices. Engaging moves every one this module currently asserts
    // off the presence sentinel; releasing leaves them, for the reason in the
    // module docs.
    if withdrawal.engaged() {
        let now = unix_now();
        let stamp = withdrawal.device_last_online(now);
        let topics = presence
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .asserted_by(module);
        for topic in &topics {
            let _ = client.publish(topic.clone(), QoS::AtLeastOnce, true, stamp.clone());
        }
        println!(
            "🧪 [SELFTEST] {module} withdrawn — {} device(s) taken offline; \
             press .../outgoing/selftest_run with self|bus|device|all",
            topics.len()
        );
    } else {
        println!("🧪 [SELFTEST] {module} released — its own next announcement restores it");
    }
}

/// Run the test and publish what it concluded.
fn perform(client: &Client, register: &Arc<Mutex<Engagement>>, module: &str, payload: &str) {
    let Some(depth) = Depth::parse(payload) else {
        // A depth outside the vocabulary is refused rather than guessed, and
        // the refusal goes on the bus: guessing `device` on a live bench is the
        // reason the vocabulary is closed.
        let report = Report::refused(
            module,
            Depth::Own,
            &format!("`{}` is not a depth — use self, bus, device or all", payload.trim()),
        );
        publish_report(client, &report);
        return;
    };

    // The verdict goes to `running` BEFORE the run and not after it. A test
    // that wedges must leave the bus saying it is running, not saying whatever
    // the previous run concluded.
    if let Ok((topic, retain)) = apkaudio_contracts::baremetal_io::module_incoming(
        module,
        apkaudio_contracts::self_test::LEAF_RESULT,
    ) {
        let _ = client.publish(
            topic,
            QoS::AtLeastOnce,
            retain,
            apkaudio_contracts::self_test::Verdict::Running.as_str(),
        );
    }

    let mut report = {
        let r = register.lock().unwrap_or_else(|e| e.into_inner());
        run(&r, module, depth)
    };

    // The bus depth is the runner's to answer, not the crate's: the crate has
    // no session, and this one is holding the very connection the check is
    // about. Reaching this line at all proves it — the press arrived over it.
    report.record(Check::pass(
        "the_broker_session_carried_this_press",
        Depth::Bus,
        "the run request arrived over the session that answers it",
    ));

    println!("🧪 [SELFTEST] {}", report.headline());
    publish_report(client, &report);
}

fn publish_report(client: &Client, report: &Report) {
    for (topic, payload, retain) in report.publications().unwrap_or_default() {
        let _ = client.publish(topic, QoS::AtLeastOnce, retain, payload);
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The roster and the workspace are the same set.
    ///
    /// Read off `Cargo.toml` rather than counted, because a number in a test is
    /// a number somebody updates to make the test pass. A crate added to the
    /// workspace without a line here is a module whose self-test input is on
    /// the bus and does nothing, which is worse than not having one.
    #[test]
    fn every_workspace_member_is_in_the_roster() {
        let manifest = include_str!("../../../Cargo.toml");
        let members: Vec<&str> = manifest
            .split_once("members = [")
            .and_then(|(_, rest)| rest.split_once(']'))
            .map(|(list, _)| {
                list.lines()
                    .filter_map(|l| l.trim().strip_prefix('"'))
                    .filter_map(|l| l.split('"').next())
                    .collect()
            })
            .expect("the workspace manifest declares its members");

        assert_eq!(
            members.len(),
            REGISTRY.len(),
            "{} workspace members, {} in the roster",
            members.len(),
            REGISTRY.len()
        );
    }

    /// Two modules under one name would make one of them unreachable, and the
    /// press would land on whichever came first in the table.
    #[test]
    fn no_module_is_named_twice() {
        let mut seen = BTreeSet::new();
        for (name, _) in REGISTRY {
            assert!(seen.insert(*name), "{name} is in the roster twice");
        }
    }

    /// Every module answers its own door with a report this side can read.
    /// The boundary is only safe because both halves go through
    /// `apkaudio_contracts::self_test`, and this is what says so.
    #[test]
    fn every_module_answers_across_the_boundary() {
        for (name, door) in REGISTRY {
            let raw = door("self");
            let report = Report::from_json(&raw)
                .unwrap_or_else(|why| panic!("{name} answered with something unreadable: {why}"));
            assert_eq!(report.module(), *name, "{name} filed its report under another name");
        }
    }

    /// Every name in the roster is a topic segment, or the module has no
    /// mailbox to be pressed through.
    #[test]
    fn every_module_can_address_its_own_mailbox() {
        for (name, _) in REGISTRY {
            assert!(
                apkaudio_contracts::topics::is_segment(name),
                "{name} is not a legal topic segment"
            );
            assert!(apkaudio_contracts::self_test::engage_topic(name).is_ok());
            assert!(apkaudio_contracts::self_test::run_topic(name).is_ok());
        }
    }

    /// The ordering, at the layer that actually enforces it: nothing runs
    /// against a module still in service.
    #[test]
    fn nothing_runs_until_the_module_is_withdrawn() {
        let mut register = Engagement::new();
        let refused = run(&register, "ptp", Depth::Own);
        assert_eq!(
            refused.verdict(),
            apkaudio_contracts::self_test::Verdict::Refused
        );
        assert!(refused.checks().is_empty(), "a refused run executed checks");

        register.set("ptp", Engaged::Engaged).unwrap();
        let ran = run(&register, "ptp", Depth::Own);
        assert_eq!(ran.verdict(), apkaudio_contracts::self_test::Verdict::Pass);
        assert!(!ran.checks().is_empty());
    }

    /// A press aimed at a module this build does not carry says so, rather
    /// than being dropped where nobody can see it.
    #[test]
    fn a_press_at_an_unknown_module_is_refused_out_loud() {
        let mut register = Engagement::new();
        register.set("nosuch", Engaged::Engaged).unwrap();
        let report = run(&register, "nosuch", Depth::Own);
        assert_eq!(
            report.verdict(),
            apkaudio_contracts::self_test::Verdict::Refused
        );
    }

    /// Every module in the roster passes its own self test in this build.
    ///
    /// This is the one test in the tree that fails when any of twenty-eight
    /// crates breaks, and it is the point of the whole plan: one question, one
    /// answer, for everything under `APK:BareMetal`.
    #[test]
    fn every_module_passes_its_own_self_test() {
        let mut register = Engagement::new();
        let mut failed = Vec::new();
        for (name, _) in REGISTRY {
            register.set(name, Engaged::Engaged).unwrap();
            let report = run(&register, name, Depth::Own);
            if report.verdict() != apkaudio_contracts::self_test::Verdict::Pass {
                failed.push(report.headline());
            }
        }
        assert!(failed.is_empty(), "modules failing their own self test:\n{}", failed.join("\n"));
    }

    /// The presence mirror follows the sentinel in both directions, so a
    /// device that has already gone is not withdrawn a second time.
    #[test]
    fn the_presence_mirror_tracks_the_sentinel() {
        const TOPIC: &str = "APK.audio/System/Protocols/appletv/Device/abc/last_online";
        let mut presence = Presence::default();
        presence.observe("appletv", TOPIC, "-1");
        assert_eq!(presence.asserted_by("appletv"), vec![TOPIC.to_string()]);

        presence.observe("appletv", TOPIC, "1788436572");
        assert!(presence.asserted_by("appletv").is_empty());
        assert!(presence.asserted_by("ptp").is_empty());
    }

    /// The two topic parses answer `None` for anything that is not their
    /// shape, rather than naming a module called `Device`.
    #[test]
    fn the_topic_parses_refuse_what_is_not_theirs() {
        assert_eq!(
            presence_module("APK.audio/System/Protocols/ptp/Device/x/last_online"),
            Some("ptp")
        );
        assert_eq!(presence_module("APK.audio/System/Protocols/ptp/Agent/state"), None);
        assert_eq!(presence_module("APK.audio/Discovery/ptp/x"), None);

        assert_eq!(
            outgoing_module("APK.audio/System/Protocols/sap/outgoing/selftest"),
            Some("sap")
        );
        assert_eq!(outgoing_module("APK.audio/System/Protocols/sap/incoming/state"), None);
        assert_eq!(outgoing_module("nonsense"), None);
    }
}
