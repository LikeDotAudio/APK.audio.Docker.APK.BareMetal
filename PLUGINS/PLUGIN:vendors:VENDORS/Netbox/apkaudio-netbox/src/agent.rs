// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `netbox-agent` — the half of this crate that talks to the DataBus.
//!
//! WHAT THIS OWNS. One long-lived process for one NetBox: a broker connection,
//! a poll interval, and the retained topics under
//! `APK.audio/System/Protocols/netbox/Device/{host}/`. It is the thing that
//! makes the bench's inventory of record readable by a display that does not
//! hold a NetBox session of its own.
//!
//! IT READS AND IT DOES NOT WRITE, and that is enforced by the credential
//! rather than by this file's good intentions. The agent is handed the READ
//! key, which NetBox answers 403 to on any POST — measured on this bench. A
//! daemon polling on a timer must never be able to change the inventory of
//! record: `netbox-sync` is the program that writes, it is a separate binary,
//! and it is the one that reads `NETBOX_API_TOKEN_WRITE`.
//!
//! FOUR TOPICS, OR ONE. `state` needs no credential and is always published;
//! `status`, `inventory` and `devices` need one. So an agent started with no
//! token publishes `state` saying `reachable: true, credentialled: false` and
//! stops there — which is the honest report, and is what `netbox_probe.py`
//! already prints at a terminal for the same situation. Going dark instead
//! would make a healthy stack look like a dead one.
//!
//! A ZERO COUNT IS A COMPLETE READ. A fresh NetBox answers `count: 0` to every
//! collection, and that is an inventory nobody has filled in — not a partial
//! read and not a fault. `dcim.rs`'s header carries the measurement; the
//! consequence here is that `published.len()` is compared against the leaves
//! that were ASKED, never against how many rows came back.
//!
//! THE POLL IS SLOW ON PURPOSE. An inventory of record changes when a person
//! changes it, which is a scale of minutes at the very fastest. Sixty seconds
//! against a Django application that also serves the UI a person may be typing
//! into is already generous; a display wanting five-second data wants
//! `apkaudio-trendnet`, not this.
//!
//! THE EXIT CODE IS ABOUT THE AGENT, NOT ABOUT NETBOX. A NetBox that is down is
//! a fact this process successfully published, so it exits 0 with
//! `reachable: false` on the bus. Only a local failure exits 1.
//!
//! ONE PROCESS, ONE NETBOX. NOTHING ON THIS BENCH SUPERVISES IT YET —
//! `agents.json` starts no vendor binary and `rig_up.sh` starts none either,
//! which is PLAN-392.01, carved against `netgear-agent` and true of this one
//! the moment it existed. Until that plan closes, this runs from a shell or
//! from compose and stops when the shell does.

use apkaudio_contracts::agent_state::{agent_topic, AgentReport, AGENT_LEAF_STATE};
use apkaudio_contracts::topics::MQTT_DEFAULT_PORT;
use apkaudio_netbox::{api, dcim, publish};
use clap::Parser;
use rumqttc::{Client, LastWill, MqttOptions, QoS};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Parser)]
#[command(name = "netbox-agent")]
#[command(about = "Publish the bench's NetBox inventory to the DataBus")]
struct Cli {
    /// The NetBox base URL.
    #[arg(long, default_value = api::DEFAULT_BASE)]
    netbox: String,

    /// Broker host. Loopback, because that is where the bench's broker is.
    #[arg(long, default_value = "127.0.0.1")]
    broker: String,

    #[arg(long, default_value_t = MQTT_DEFAULT_PORT)]
    broker_port: u16,

    /// Seconds between polls. See the header for why sixty and not five.
    #[arg(long, default_value_t = 60)]
    interval: u64,

    /// Device rows per published page.
    #[arg(long, default_value_t = dcim::DEFAULT_PAGE)]
    limit: usize,

    /// Poll once and exit. What a smoke test and a measurement harness want;
    /// the loop is what a bench wants.
    #[arg(long)]
    once: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn main() {
    let cli = Cli::parse();
    // The READ key only. See the header: this binary must not be able to write.
    let client = api::Client::new(&cli.netbox, &api::token_from_environment());

    // The client id carries the address, because a second NetBox would be a
    // second process and a shared id makes the broker disconnect all but one
    // in a loop.
    let client_id = format!(
        "apkaudio-netbox-{}",
        apkaudio_contracts::topics::sanitize_segment(&cli.netbox)
    );
    let mut options = MqttOptions::new(client_id, &cli.broker, cli.broker_port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((user, secret)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(user, secret);
    }
    // The will is the agent's own state and not NetBox's: if this process dies,
    // what stops being true is that anybody is asking. The last known inventory
    // stays retained on purpose.
    if let Ok(topic) = agent_topic(publish::PROTO, AGENT_LEAF_STATE) {
        options.set_last_will(LastWill::new(topic, "unavailable", QoS::AtLeastOnce, true));
    }

    let (bus, mut connection) = Client::new(options, 32);
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            publish::PROTO,
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    eprintln!(
        "🔀 [NETBOX] {} -> {}:{} {}{}",
        cli.netbox,
        cli.broker,
        cli.broker_port,
        apkaudio_contracts::broker_auth::describe(),
        if client.has_token() { "" } else { " (no token — state only)" }
    );

    loop {
        poll_once(&bus, &client, cli.limit);
        if cli.once {
            break;
        }
        std::thread::sleep(Duration::from_secs(cli.interval.max(1)));
    }

    // `Agent/state` ends this run at `unavailable`, and that is the LAST WILL
    // firing rather than a clean goodbye — the same measured behaviour
    // `netgear-agent` and `trendnet-agent` record. It is the honest answer for
    // both shapes: after a `--once` run nobody is asking NetBox anything, and
    // after a killed daemon nobody is either.
    let _ = bus.disconnect();
    std::thread::sleep(Duration::from_millis(500));
}

/// One tick: the credential-free question, then the three that need a token.
///
/// A READ THAT FAILS DOES NOT ABORT THE TICK. A token scoped to DCIM and not
/// IPAM is a real configuration, not a dead NetBox, and dropping the good
/// leaves because of a bad one is how a display goes blank for a reason nobody
/// can see. The failures land in `state`.
fn poll_once(bus: &Client, client: &api::Client, limit: usize) {
    let at = now_ms();
    let host = client.base();

    // 1. Is anything there at all. No credential, so this is the one answer
    //    that is always available.
    if let Err(err) = client.alive() {
        eprintln!("❌ [NETBOX] {host}: {}", err.why());
        send(bus, host, "state", publish::unreachable(host, at, err.why(), err.is_credential()));
        report(bus, host, 0, 0, false);
        return;
    }

    // 2. A run with no token stops here, honestly, rather than going dark.
    if !client.has_token() {
        eprintln!("↩️  [NETBOX] {host}: up, but no token — nothing can be said about the inventory");
        send(bus, host, "state", publish::reachable(host, at, &[], false));
        report(bus, host, 0, 0, true);
        return;
    }

    // 3. What it is holding.
    type Read = fn(&api::Client) -> Result<Value, api::Error>;
    let asked: [(&str, Read); 2] = [("status", dcim::status), ("inventory", dcim::inventory)];

    let mut published: Vec<&str> = Vec::new();
    let mut first_failure: Option<String> = None;
    for (leaf, read) in asked {
        match read(client) {
            Ok(body) => {
                send(bus, host, leaf, publish::envelope(host, leaf, at, body));
                published.push(leaf);
            }
            Err(err) => {
                eprintln!("⚠️  [NETBOX] {host} {leaf}: {}", err.why());
                first_failure.get_or_insert(format!("{leaf}: {}", err.why()));
            }
        }
    }

    // `devices` takes the page size, so it is asked separately rather than
    // bent into the table above with an ignored argument.
    match dcim::devices(client, limit) {
        Ok(body) => {
            send(bus, host, "devices", publish::envelope(host, "devices", at, body));
            published.push("devices");
        }
        Err(err) => {
            eprintln!("⚠️  [NETBOX] {host} devices: {}", err.why());
            first_failure.get_or_insert(format!("devices: {}", err.why()));
        }
    }

    let wanted = publish::CREDENTIALLED_LEAVES.len();
    if published.is_empty() {
        // It answered `/login/` and refused everything else. That is a
        // credential problem — the token is the only thing that changed
        // between the two — and saying so is what stops somebody restarting a
        // healthy stack.
        let why = first_failure.unwrap_or_else(|| "no leaf could be read".to_string());
        send(bus, host, "state", publish::unreachable(host, at, &why, true));
    } else {
        send(bus, host, "state", publish::reachable(host, at, &published, true));
    }
    report(bus, host, published.len(), wanted, true);
}

/// The agent's own account of itself, on the same leaves every other hunter
/// uses, so `System/Protocols/+/Agent/+` sees this one too.
///
/// A TOKENLESS RUN IS `partial`, NOT `unavailable`. The stack is up and this
/// process is doing everything it was given the means to do; calling that
/// unavailable would put a fault on a container that is working. `wanted: 0`
/// is how that case reaches here.
fn report(bus: &Client, host: &str, got: usize, wanted: usize, alive: bool) {
    let detail = format!("{host}: {got} of {wanted} credentialled leaves");
    let state = if !alive {
        AgentReport::unavailable(publish::PROTO, &detail)
    } else if wanted == 0 || got < wanted {
        AgentReport::partial(publish::PROTO, &detail)
    } else {
        AgentReport::listening(publish::PROTO, &detail)
    };
    if let Ok(state) = state
        && let Ok(publications) = state.on([host]).publications()
    {
        for (topic, payload, retain) in publications {
            let _ = bus.publish(topic, QoS::AtLeastOnce, retain, payload);
        }
    }
}

/// Retained, always — see `publish.rs`'s header for why. A topic that cannot be
/// built is a programming error rather than a NetBox problem, so it is said out
/// loud instead of dropped.
fn send(bus: &Client, host: &str, leaf: &str, payload: Value) {
    match publish::device_topic(host, leaf) {
        Ok(topic) => {
            let _ = bus.publish(topic, QoS::AtLeastOnce, true, payload.to_string());
        }
        Err(e) => eprintln!("❌ [NETBOX] cannot address {host}/{leaf}: {e}"),
    }
}
