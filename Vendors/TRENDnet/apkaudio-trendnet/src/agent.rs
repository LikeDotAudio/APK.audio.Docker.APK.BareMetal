// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `trendnet-agent` — the half of this crate that talks to the DataBus.
//!
//! WHAT THIS OWNS. One long-lived process for one switch: a broker connection,
//! a poll interval, and the retained topics under
//! `APK.audio/System/Protocols/trendnet/Device/{host}/`. It is the thing that
//! makes a port going down on the new switch visible to a display that is not
//! standing in front of the front panel counting LEDs.
//!
//! THREE TOPICS OR FOUR, AND BOTH ARE A COMPLETE READ. `state`, `device` and
//! `ports` are MIB-II and a switch answering SNMP at all answers them. `vlans`
//! is Q-BRIDGE-MIB, which is standard but OPTIONAL, so a switch whose agent
//! does not implement it must report `listening` with three topics rather than
//! `partial` forever. That is why the required reads are counted separately
//! from the published ones below: an optional leaf that is legitimately absent
//! is not allowed to put a permanent fault on this agent's own state topic.
//!
//! WHAT IT MUST NOT DO. It must not encode BER itself: every read goes through
//! `snmp::Session`, the same one `trendnet-cli` uses. It must not WRITE to a
//! switch — `snmp.rs` has no SetRequest and this has no path to one; a VLAN, a
//! port description and a mirror session are outward-facing changes to real
//! hardware. And it must not be started by `trendnet-cli` growing a `--daemon`
//! flag: that would be a second program wearing the first one's name.
//!
//! THE COMMUNITY COMES FROM THE ENVIRONMENT, NEVER ARGV, and that is the one
//! place this deliberately disagrees with `trendnet-cli`. The CLI lives for one
//! question; a daemon's argv sits readable in `/proc/<pid>/cmdline` for as long
//! as it runs. `TRENDNET_COMMUNITY` is the spelling, with `SNMP_COMMUNITY` read
//! as the second one for a bench that has already set it.
//!
//! AND IT IS NOT MUCH OF A SECRET. SNMPv2c sends the community in clear text in
//! every datagram, so this hides it from a process listing and from nothing
//! else. It is kept off argv anyway, because the alternative is a habit that
//! costs nothing here and costs everything the next time the credential is a
//! real one. The genuine control is the switch's own SNMP view: give this agent
//! a READ-ONLY community, because a read-only community is the only thing that
//! makes "this crate cannot write" true from the switch's side rather than
//! only from ours.
//!
//! THE EXIT CODE IS ABOUT THE AGENT, NOT THE SWITCH. A switch that does not
//! answer is a fact this process successfully published, so it exits 0 with
//! `reachable: false` on the bus. Only a local failure — a socket that will not
//! open — exits 1, and it does so the way `trendnet-cli` does: `{"error": "…"}`
//! on stderr.
//!
//! ONE PROCESS, ONE SWITCH. The inventory is not read here. Two switches are
//! two processes with two `--host` arguments, so an unreachable one cannot
//! stall the other inside a shared loop and a supervisor can restart exactly
//! the one that died. NOTHING ON THIS BENCH IS THAT SUPERVISOR YET —
//! `agents.json` starts no per-switch agent and `rig_up.sh` starts no vendor
//! binary, which is PLAN-392.01, carved against `netgear-agent` and true of
//! this one the moment it existed. Until that plan closes, this runs from a
//! shell or from compose and stops when the shell does.

use apkaudio_contracts::agent_state::{agent_topic, AgentReport, AGENT_LEAF_STATE};
use apkaudio_contracts::topics::MQTT_DEFAULT_PORT;
use apkaudio_trendnet::{mib, publish, snmp};
use clap::Parser;
use rumqttc::{Client, LastWill, MqttOptions, QoS};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Parser)]
#[command(name = "trendnet-agent")]
#[command(about = "Publish one TRENDnet web-smart switch's system and port tables to the DataBus")]
struct Cli {
    /// The switch. An address, optionally `host:port`.
    #[arg(short = 'H', long)]
    host: String,

    /// Broker host. Loopback, because that is where the bench's broker is.
    #[arg(long, default_value = "127.0.0.1")]
    broker: String,

    #[arg(long, default_value_t = MQTT_DEFAULT_PORT)]
    broker_port: u16,

    /// Seconds between polls. Thirty rather than a display's five: this is a
    /// retained conclusion every subscriber shares, and one poll is a few
    /// hundred UDP round trips at a switch's management CPU — which is the
    /// slowest processor in the rack and the one that also serves the web UI.
    #[arg(long, default_value_t = 30)]
    interval: u64,

    /// Seconds to wait for one datagram.
    #[arg(long, default_value_t = 3)]
    timeout: u64,

    /// Poll once and exit. What a smoke test and a measurement harness want;
    /// the loop is what a bench wants.
    #[arg(long)]
    once: bool,
}

/// The read community, from the environment only. See the header.
///
/// DEFAULTED RATHER THAN REQUIRED, and this is the opposite of what
/// `netgear-agent` does with its password — deliberately. A missing password
/// there means every login fails and the agent blames the switch, so it must
/// stop. `public` here is not a guess at a secret: it is the factory setting on
/// this range, it is what a switch that has never been touched answers to, and
/// an agent that refused to start without it would refuse on the one switch it
/// would certainly have worked against.
fn community() -> String {
    std::env::var("TRENDNET_COMMUNITY")
        .or_else(|_| std::env::var("SNMP_COMMUNITY"))
        .unwrap_or_else(|_| "public".to_string())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn main() {
    let cli = Cli::parse();
    let community = community();

    // The client id carries the switch, because several of these run side by
    // side and a shared id makes the broker disconnect all but one in a loop.
    let client_id = format!(
        "apkaudio-trendnet-{}",
        apkaudio_contracts::topics::sanitize_segment(&cli.host)
    );
    let mut options = MqttOptions::new(client_id, &cli.broker, cli.broker_port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((user, secret)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(user, secret);
    }
    // The will is the agent's own state and not the switch's: if this process
    // dies, what stops being true is that anybody is asking. The switch's last
    // known port table stays retained on purpose.
    if let Ok(topic) = agent_topic(publish::PROTO, AGENT_LEAF_STATE) {
        options.set_last_will(LastWill::new(topic, "unavailable", QoS::AtLeastOnce, true));
    }

    let (client, mut connection) = Client::new(options, 32);
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            publish::PROTO,
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    eprintln!(
        "🔀 [TRENDNET] {} -> {}:{} {}",
        cli.host,
        cli.broker,
        cli.broker_port,
        apkaudio_contracts::broker_auth::describe()
    );

    let timeout = Duration::from_secs(cli.timeout.max(1));
    loop {
        poll_once(&client, &cli.host, &community, timeout);
        if cli.once {
            break;
        }
        std::thread::sleep(Duration::from_secs(cli.interval.max(1)));
    }

    // `Agent/state` ends this run at `unavailable`, and that is the LAST WILL
    // firing rather than a clean goodbye — the same measured behaviour
    // `netgear-agent` records. It is the honest answer for both shapes: after a
    // `--once` run nobody is asking this switch anything, and after a killed
    // daemon nobody is either. The switch's own leaves stay retained
    // underneath: what stopped being true is that an agent is watching, not
    // what the switch last said.
    let _ = client.disconnect();
    std::thread::sleep(Duration::from_millis(500));
}

/// One socket, two required reads plus one optional, and three or four retained
/// publishes.
///
/// A READ THAT FAILS DOES NOT ABORT THE TICK. A switch that answers the system
/// group and refuses the interface table is a switch with a restricted SNMP
/// view, not a dead one, and dropping the good leaf because of the other is how
/// a display goes blank for a reason nobody can see. The failures land in
/// `state`.
fn poll_once(client: &Client, host: &str, community: &str, timeout: Duration) {
    let at = now_ms();

    // Opened per tick rather than held: a `connect`ed UDP socket caches a route
    // and an ARP entry, and a switch that moves ports — which is the whole
    // subject of this agent — is a switch whose neighbour entry goes stale. One
    // socket per thirty seconds costs nothing and cannot go quietly deaf.
    let session = match snmp::Session::open(host, community, timeout) {
        Ok(session) => session,
        Err(why) => {
            eprintln!("❌ [TRENDNET] {host}: {why}");
            send(client, host, "state", publish::unreachable(host, at, &why));
            return;
        }
    };

    let required: [(&str, fn(&snmp::Session) -> Result<Value, String>); 2] =
        [("device", mib::device), ("ports", mib::ports)];

    let mut published: Vec<&str> = Vec::new();
    let mut required_read = 0usize;
    let mut first_failure: Option<String> = None;
    for (leaf, read) in required {
        match read(&session) {
            Ok(body) => {
                send(client, host, leaf, publish::envelope(host, leaf, at, body));
                published.push(leaf);
                required_read += 1;
            }
            Err(why) => {
                eprintln!("⚠️  [TRENDNET] {host} {leaf}: {why}");
                first_failure.get_or_insert(format!("{leaf}: {why}"));
            }
        }
    }

    // The optional leaf, and its absence is SILENT ON PURPOSE. `Ok(None)` is a
    // switch whose agent has no Q-BRIDGE-MIB -- a fact about the firmware, not
    // a fault -- so nothing is published and nothing is logged, because a
    // warning every thirty seconds about a table that will never appear is a
    // log nobody reads. Only a read that FAILED is worth a line.
    match mib::vlans(&session) {
        Ok(Some(body)) => {
            send(client, host, "vlans", publish::envelope(host, "vlans", at, body));
            published.push("vlans");
        }
        Ok(None) => {}
        Err(why) => {
            eprintln!("⚠️  [TRENDNET] {host} vlans: {why}");
            first_failure.get_or_insert(format!("vlans: {why}"));
        }
    }

    // A switch that answered NOTHING is not a partial read, it is a switch that
    // is not there — a wrong community, a firewalled 161, or a box that is off.
    // Saying `reachable: true` with an empty `published` list would put the
    // fault on the display rather than on the switch.
    if published.is_empty() {
        let why = first_failure.unwrap_or_else(|| "no leaf could be read".to_string());
        send(client, host, "state", publish::unreachable(host, at, &why));
    } else {
        send(client, host, "state", publish::reachable(host, at, &published));
    }

    // The agent's own account of itself, on the same leaves every other hunter
    // uses, so `System/Protocols/+/Agent/+` sees this one too.
    // COUNTED AGAINST THE REQUIRED READS, NOT AGAINST EVERYTHING PUBLISHED. A
    // switch with no Q-BRIDGE-MIB answers both MIB-II reads and is `listening`;
    // measuring against `published.len()` instead would report every such
    // switch `partial` on every tick for as long as it is racked.
    let detail = format!(
        "{host}: {required_read} of {} required leaves, {} published",
        required.len(),
        published.len()
    );
    let report = if required_read == required.len() {
        AgentReport::listening(publish::PROTO, &detail)
    } else if published.is_empty() {
        AgentReport::unavailable(publish::PROTO, &detail)
    } else {
        AgentReport::partial(publish::PROTO, &detail)
    };
    if let Ok(report) = report {
        if let Ok(publications) = report.on([host]).publications() {
            for (topic, payload, retain) in publications {
                let _ = client.publish(topic, QoS::AtLeastOnce, retain, payload);
            }
        }
    }
}

/// Retained, always — see `publish.rs`'s header for why. A topic that cannot be
/// built is a programming error rather than a switch problem, so it is said out
/// loud instead of dropped.
fn send(client: &Client, host: &str, leaf: &str, payload: Value) {
    match publish::device_topic(host, leaf) {
        Ok(topic) => {
            let _ = client.publish(topic, QoS::AtLeastOnce, true, payload.to_string());
        }
        Err(e) => eprintln!("❌ [TRENDNET] cannot address {host}/{leaf}: {e}"),
    }
}
