// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `trendnet-cli` — ask one TRENDnet web-smart switch one question, print JSON,
//! exit.
//!
//! WHAT THIS OWNS. Argument parsing, one `snmp::Session`, and the JSON on
//! stdout. It holds no loop, no broker connection and no state between runs.
//!
//! WHAT IT IS FOR, AND IT IS TWO THINGS. First, the bench instrument: `walk`
//! and `get` take a raw OID, which is how a question about this switch gets
//! SETTLED BY MEASUREMENT rather than by a datasheet. `mib.rs`'s header says
//! there is no `neighbors` leaf because nothing has established that a
//! TEG-240WS answers LLDP-MIB; `trendnet-cli --host … walk 1.0.8802.1.1.2` is
//! how that stops being an open question, and the day it answers is the day the
//! leaf is worth having. Second, the thing a script or a route can call for one
//! table without holding a bus subscription.
//!
//! STDOUT IS JSON AND ONLY JSON. Every log line, every warning and every
//! failure goes to stderr, because the caller of this program is as likely to
//! be `jq` as a human. A failure is `{"error": "…"}` on stderr and exit 1 —
//! never a partial object on stdout, which is the shape that makes a parser
//! report a syntax error for what was actually an unreachable switch.
//!
//! THE COMMUNITY MAY COME IN ON ARGV HERE, AND MUST NOT IN THE AGENT. This
//! process lives for one question; a daemon's argv sits readable in
//! `/proc/<pid>/cmdline` for as long as it runs. That is the same split
//! `apkaudio-netgear` makes between its CLI's `-p` and its agent's environment.

use apkaudio_trendnet::{mib, snmp};
use clap::{Parser, Subcommand};
use std::time::Duration;

#[derive(Parser)]
#[command(name = "trendnet-cli")]
#[command(about = "Read a TRENDnet web-smart switch over SNMPv2c and print JSON")]
struct Cli {
    /// The switch. An address, optionally `host:port`; port 161 when unwritten.
    #[arg(short = 'H', long)]
    host: String,

    /// The SNMPv2c read community. `public` is the factory default on this
    /// range, and it is a default here rather than a required argument because
    /// a switch that has never been configured is exactly the one somebody
    /// points this at first.
    #[arg(short = 'c', long)]
    community: Option<String>,

    /// Seconds to wait for one datagram. Three, because a switch on the same
    /// LAN answers in milliseconds or not at all — and the walk behind `ports`
    /// makes hundreds of these, so a long timeout on an absent switch is a
    /// command that appears to hang.
    #[arg(long, default_value_t = 3)]
    timeout: u64,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The system group: description, name, location, uptime, interface count.
    Device,
    /// The interface table: one row per port.
    Ports,
    /// The 802.1Q static VLAN table: one row per VLAN, plus the bridge-port to
    /// ifIndex mapping the rows are numbered in.
    Vlans,
    /// One object, by OID. `1.3.6.1.2.1.1.5.0` is the switch's own name.
    Get {
        /// Dotted, with or without a leading dot.
        oid: String,
    },
    /// Every object under an OID, in lexical order.
    Walk {
        /// Dotted, with or without a leading dot.
        oid: String,
        /// Stop after this many objects. A guard against walking the whole MIB
        /// by mistake, not a page size — there is no continuation.
        #[arg(long, default_value_t = 256)]
        limit: usize,
    },
}

/// The read community: argv, then the environment, then the factory default.
///
/// Both spellings are read because `SNMP_COMMUNITY` is what a shell that
/// already talks to other agents will have set, and `TRENDNET_COMMUNITY` is
/// what a bench with two vendors on two communities needs.
fn community(from_argv: Option<String>) -> String {
    from_argv
        .or_else(|| std::env::var("TRENDNET_COMMUNITY").ok())
        .or_else(|| std::env::var("SNMP_COMMUNITY").ok())
        .unwrap_or_else(|| "public".to_string())
}

fn main() {
    let cli = Cli::parse();

    let session = match snmp::Session::open(
        &cli.host,
        &community(cli.community),
        Duration::from_secs(cli.timeout.max(1)),
    ) {
        Ok(session) => session,
        Err(why) => fail(&why),
    };

    let answer = match &cli.command {
        Command::Device => mib::device(&session),
        Command::Ports => mib::ports(&session),
        // A switch with no Q-BRIDGE-MIB is not an error and must not exit 1:
        // the switch answered, it simply has no such table. Stdout stays JSON
        // and says which of the two happened, because `{"count": 0}` alone
        // would read as a switch with 802.1Q enabled and nothing configured.
        Command::Vlans => mib::vlans(&session).map(|table| {
            table.unwrap_or_else(|| {
                serde_json::json!({
                    "count": 0,
                    "vlans": [],
                    "notImplemented": "Q-BRIDGE-MIB dot1qVlanStaticTable (1.3.6.1.2.1.17.7.1.4.3)",
                })
            })
        }),
        Command::Get { oid } => snmp::oid_from_dotted(oid).and_then(|oid| {
            session.get(&oid).map(|binding| {
                serde_json::json!({
                    "oid": snmp::oid_to_dotted(&binding.oid),
                    "value": binding.value.to_json(),
                })
            })
        }),
        Command::Walk { oid, limit } => snmp::oid_from_dotted(oid).and_then(|root| {
            session.walk(&root, *limit).map(|bindings| {
                serde_json::json!({
                    "root": snmp::oid_to_dotted(&root),
                    "count": bindings.len(),
                    "objects": bindings
                        .iter()
                        .map(|binding| serde_json::json!({
                            "oid": snmp::oid_to_dotted(&binding.oid),
                            "value": binding.value.to_json(),
                        }))
                        .collect::<Vec<_>>(),
                })
            })
        }),
    };

    match answer {
        Ok(value) => println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default()),
        Err(why) => fail(&why),
    }
}

/// `{"error": "…"}` on stderr and exit 1. Never on stdout — see the header.
fn fail(why: &str) -> ! {
    eprintln!("{}", serde_json::json!({ "error": why }));
    std::process::exit(1);
}
