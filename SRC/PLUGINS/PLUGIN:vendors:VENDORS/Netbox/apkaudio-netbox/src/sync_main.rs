// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `netbox-sync` — every discovered instrument on this bench, written into
//! NetBox as a device.
//!
//! WHAT THIS OWNS. One broker subscription to `APK.audio/Discovery/+/+`, the
//! drain that decides when the retained backlog has been seen, and the summary
//! it prints. The mapping itself is `sync::Writer`, and every write goes
//! through it.
//!
//! ## Why it reads the bus and not the hunters
//!
//! Thirteen agents discover things on this bench — dnssd, chromecast, visa,
//! ptp, avb, printers, appletv, playstation — and every one of them already
//! publishes the SAME document, retained, at
//! `APK.audio/Discovery/{protocol}/{deviceId}`. That topic is the contract
//! `contracts/src/topics/tree.ts` declares and `device_publish.rs` writes; a
//! program that instead asked each hunter directly would be a fourteenth
//! opinion about what a sighting is, and would need a new integration for every
//! protocol added. Reading the bus means a hunter written next year lands in
//! NetBox with no change here.
//!
//! ## Retained means the backlog arrives at once
//!
//! Every one of those topics is retained, so subscribing delivers the whole
//! known bench in a burst and then goes quiet. That is why `--once` is not a
//! poll but a DRAIN: it takes what arrives, waits `--settle` seconds for the
//! burst to end, writes it, and exits. Without a settle window a subscriber
//! reliably sees the first few records and exits before the rest arrive — a
//! sync that silently does a third of its job.
//!
//! ## It writes, so it is deliberately hard to run by accident
//!
//! This is the only binary in the crate that changes NetBox. It needs
//! `NETBOX_API_TOKEN_WRITE`; the read key answers 403 to a POST, measured on
//! this bench, so running it with the wrong key fails loudly rather than
//! appearing to work. **`--dry-run` is the default posture of anybody sane**
//! and it is one flag away: it resolves every record, reports exactly what it
//! would create or change, and sends nothing.
//!
//! ## What it will never do
//!
//! It does not delete, and it does not retire a device that stopped being
//! discovered. A quiet network is not an empty rack — see `sync.rs`'s header.

use apkaudio_netbox::api;
use apkaudio_netbox::sync::{Outcome, Writer, Wrote};
use clap::Parser;
use rumqttc::{Client, Event, MqttOptions, Packet, QoS};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Every hunter's sighting, retained. The contract topic, not a guess.
const DISCOVERY_WILDCARD: &str = "APK.audio/Discovery/+/+";

#[derive(Parser)]
#[command(name = "netbox-sync")]
#[command(about = "Write every discovered instrument on the DataBus into NetBox as a device")]
struct Cli {
    /// The NetBox base URL.
    #[arg(long, default_value = api::DEFAULT_BASE)]
    netbox: String,

    /// Broker host. Loopback, because that is where the bench's broker is.
    #[arg(long, default_value = "127.0.0.1")]
    broker: String,

    /// Broker port.
    ///
    /// 1883 IS THE ONE CARRYING DISCOVERY on this bench — `Storage-Broker`,
    /// published on all interfaces. The two Mosquittos on 1884 and 1885 are the
    /// portal's and the manager's and carry no `Discovery/` tree, so a sync
    /// pointed at either finds nothing and correctly reports zero.
    #[arg(long, default_value_t = 1883)]
    broker_port: u16,

    /// The NetBox site everything discovered here is filed under.
    ///
    /// ONE SITE FOR THE BENCH. A site in NetBox is a physical place, and the
    /// protocol a thing was found over is not one — that goes on the device's
    /// own description.
    #[arg(long, default_value = "APK Bench")]
    site: String,

    /// Seconds of quiet that mean the retained burst is over. See the header:
    /// without this a drain reliably does a fraction of its job.
    #[arg(long, default_value_t = 3)]
    settle: u64,

    /// Give up waiting after this many seconds even if records keep arriving.
    #[arg(long, default_value_t = 60)]
    deadline: u64,

    /// Resolve and report, but send nothing. The safe way to see what a run
    /// would do — and the right first thing to run.
    #[arg(long)]
    dry_run: bool,

    /// Only this protocol. `--protocol visa` syncs the instruments and leaves
    /// the Chromecasts alone.
    #[arg(long)]
    protocol: Option<String>,
}

fn main() {
    let cli = Cli::parse();

    let read_token = api::token_from_environment();
    let write_token = std::env::var(api::WRITE_TOKEN_ENV).unwrap_or_default();
    // Checked BEFORE a single record is read, because the alternative is
    // draining the whole bus and then failing on the first write — a minute of
    // work to learn something knowable at once.
    if !cli.dry_run && write_token.trim().is_empty() {
        fail(&format!(
            "no write token. Export {} — the read key cannot create devices \
             (NetBox answers 403), or pass --dry-run to rehearse.",
            api::WRITE_TOKEN_ENV
        ));
    }

    let writer = Writer::new(&cli.netbox, &read_token, write_token.trim(), &cli.site, cli.dry_run);

    // Prove NetBox is there before subscribing. A sync that collects thirty-five
    // records and then discovers the stack is down has wasted the operator's
    // time and told them nothing they could not have been told immediately.
    if let Err(err) = api::Client::new(&cli.netbox, &read_token).alive() {
        fail(&format!("{}: {}", cli.netbox, err.why()));
    }

    eprintln!(
        "🔎 [NETBOX-SYNC] {}:{} {} -> {} site {:?}{}",
        cli.broker,
        cli.broker_port,
        DISCOVERY_WILDCARD,
        cli.netbox,
        cli.site,
        if cli.dry_run { "  (DRY RUN — nothing will be written)" } else { "" }
    );

    let records = drain(&cli);
    if records.is_empty() {
        eprintln!(
            "⚠️  [NETBOX-SYNC] no discovered instruments on {}:{}. Is a hunter running?",
            cli.broker, cli.broker_port
        );
    }

    let mut wrote: Vec<Wrote> = Vec::new();
    for (device_id, record) in &records {
        let one = writer.write_record(record);
        match one.outcome {
            Outcome::Refused => eprintln!("❌ [NETBOX-SYNC] {device_id}: {}", one.why.clone().unwrap_or_default()),
            Outcome::Created => eprintln!("✅ [NETBOX-SYNC] {device_id}: created"),
            Outcome::Updated => eprintln!("✏️  [NETBOX-SYNC] {device_id}: updated"),
            Outcome::Unchanged => {}
        }
        wrote.push(one);
    }

    let tally = |want: Outcome| wrote.iter().filter(|w| w.outcome == want).count();
    let summary = serde_json::json!({
        "netbox": cli.netbox,
        "site": cli.site,
        "dryRun": cli.dry_run,
        "discovered": records.len(),
        "created": tally(Outcome::Created),
        "updated": tally(Outcome::Updated),
        "unchanged": tally(Outcome::Unchanged),
        "refused": tally(Outcome::Refused),
        "devices": wrote.iter().map(Wrote::to_json).collect::<Vec<_>>(),
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap_or_default());

    // A refusal is a record that did NOT become a device, so the run did not do
    // what it was asked. Exit 2 rather than 0, so a script notices.
    if tally(Outcome::Refused) > 0 {
        std::process::exit(2);
    }
}

/// Every retained sighting, keyed by `deviceId` so a republish during the
/// drain replaces rather than duplicates.
///
/// The map is a `BTreeMap` and not a `HashMap` so the write order is stable
/// across runs — a diff of two `netbox-sync` outputs should show what changed
/// on the bench, not what order a hasher happened to pick.
fn drain(cli: &Cli) -> BTreeMap<String, Value> {
    let mut options = MqttOptions::new(
        format!("apkaudio-netbox-sync-{}", std::process::id()),
        &cli.broker,
        cli.broker_port,
    );
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((user, secret)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(user, secret);
    }

    let (client, mut connection) = Client::new(options, 64);
    if let Err(err) = client.subscribe(DISCOVERY_WILDCARD, QoS::AtLeastOnce) {
        fail(&format!("cannot subscribe to {DISCOVERY_WILDCARD}: {err}"));
    }

    let mut found: BTreeMap<String, Value> = BTreeMap::new();
    let started = Instant::now();
    let mut last_message = Instant::now();
    let settle = Duration::from_secs(cli.settle.max(1));
    let deadline = Duration::from_secs(cli.deadline.max(1));

    for event in connection.iter() {
        match event {
            Ok(Event::Incoming(Packet::Publish(publish))) => {
                last_message = Instant::now();
                // A retained topic is cleared by publishing an EMPTY payload to
                // it. That is a hunter saying the device is gone, not a record,
                // and parsing it would produce a spurious refusal.
                if publish.payload.is_empty() {
                    continue;
                }
                let Ok(record) = serde_json::from_slice::<Value>(&publish.payload) else {
                    eprintln!("⚠️  [NETBOX-SYNC] {} is not JSON, skipped", publish.topic);
                    continue;
                };
                let Some(device_id) = record.get("deviceId").and_then(Value::as_str) else {
                    eprintln!("⚠️  [NETBOX-SYNC] {} carries no deviceId, skipped", publish.topic);
                    continue;
                };
                if let Some(only) = &cli.protocol
                    && record.get("protocol").and_then(Value::as_str) != Some(only.as_str())
                {
                    continue;
                }
                found.insert(device_id.to_string(), record);
            }
            Ok(_) => {}
            Err(err) => {
                // A broker that is not there is worth saying once, rather than
                // spinning silently until the deadline.
                eprintln!("⚠️  [NETBOX-SYNC] broker: {err}");
                std::thread::sleep(Duration::from_millis(250));
            }
        }

        // The burst has ended, or we have waited long enough. Checked after
        // every event rather than on a timer so a quiet bus exits promptly.
        if !found.is_empty() && last_message.elapsed() >= settle {
            break;
        }
        if started.elapsed() >= deadline {
            eprintln!("⚠️  [NETBOX-SYNC] deadline reached with {} record(s)", found.len());
            break;
        }
    }

    let _ = client.disconnect();
    found
}

fn fail(why: &str) -> ! {
    eprintln!("{}", serde_json::json!({ "error": why }));
    std::process::exit(1)
}
