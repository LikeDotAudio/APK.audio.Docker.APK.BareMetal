// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `netbox-cli` — ask the bench's NetBox one question, print JSON, exit.
//!
//! WHAT THIS OWNS. Argument parsing, one `api::Client`, and the JSON on stdout.
//! It holds no loop, no broker connection and no state between runs.
//!
//! WHAT IT IS FOR, AND IT IS TWO THINGS. First, the bench instrument: `get`
//! takes a raw API path, which is how a question about this NetBox gets
//! SETTLED BY MEASUREMENT rather than by reading upstream's documentation —
//! `netbox-cli get dcim/racks/` is what establishes what a route actually
//! answers on the version we are running. Second, the thing a script or a
//! route can call for one table without holding a bus subscription.
//!
//! STDOUT IS JSON AND ONLY JSON. Every log line, every warning and every
//! failure goes to stderr, because the caller of this program is as likely to
//! be `jq` as a human. A failure is `{"error": …}` on stderr and a non-zero
//! exit — never a partial object on stdout, which is the shape that makes a
//! parser report a syntax error for what was actually a refused token.
//!
//! THE EXIT CODES ARE `netbox_probe.py`'S, deliberately, because the two
//! programs answer the same question and a bench script should not have to
//! learn a second vocabulary:
//!
//!     0  it answered
//!     1  nothing answered — the stack is down, or it is not at this address
//!     2  it answered and refused — a credential problem, which is not an outage
//!
//! THE TOKEN COMES FROM THE ENVIRONMENT AND NOT FROM ARGV, even here where the
//! process is short-lived. A NetBox token is a durable bearer credential rather
//! than a switch's read community, and a shell history holding one is a
//! credential leak that outlives the command.

use apkaudio_netbox::{api, dcim};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "netbox-cli")]
#[command(about = "Read the bench's NetBox over its REST API and print JSON")]
struct Cli {
    /// The NetBox base URL.
    #[arg(long, default_value = api::DEFAULT_BASE)]
    netbox: String,

    /// Rows per page for the list commands.
    #[arg(long, default_value_t = dcim::DEFAULT_PAGE)]
    limit: usize,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Is a NetBox answering here. Needs NO token — `/login/` is the one page
    /// an unauthenticated client may see, and this asks only that.
    Alive,
    /// Version, plugins, and how many rq workers are actually running.
    Status,
    /// How many of each collection there are — the cheapest complete answer to
    /// "what is on the bench".
    Inventory,
    /// The device rows.
    Devices,
    /// The sites.
    Sites,
    /// The racks.
    Racks,
    /// The IP addresses.
    Ips,
    /// One API path, verbatim. `dcim/racks/` is a list; `status/` is not.
    /// This is the bench instrument — see the header.
    Get {
        /// Written from the API root, without the leading `api/`.
        path: String,
    },
}

fn main() {
    let cli = Cli::parse();
    let client = api::Client::new(&cli.netbox, &api::token_from_environment());

    // `alive` is separated because it is the ONE question that needs no
    // credential, and answering it must not depend on having one.
    if matches!(cli.command, Command::Alive) {
        match client.alive() {
            Ok(()) => {
                print(&serde_json::json!({
                    "netbox": client.base(),
                    "alive": true,
                    "tokenPresent": client.has_token(),
                }));
                std::process::exit(0);
            }
            Err(err) => fail(&err),
        }
    }

    let answer = match &cli.command {
        Command::Alive => unreachable!("handled above"),
        Command::Status => dcim::status(&client),
        Command::Inventory => dcim::inventory(&client),
        Command::Devices => dcim::devices(&client, cli.limit),
        Command::Sites => dcim::sites(&client, cli.limit),
        Command::Racks => dcim::racks(&client, cli.limit),
        Command::Ips => dcim::ip_addresses(&client, cli.limit),
        Command::Get { path } => client.get(path, &[("limit", &cli.limit.to_string())]),
    };

    match answer {
        Ok(value) => print(&value),
        Err(err) => fail(&err),
    }
}

fn print(value: &serde_json::Value) {
    println!("{}", serde_json::to_string_pretty(value).unwrap_or_default());
}

/// `{"error": …}` on stderr, and the exit code that says WHICH failure it was.
/// Never on stdout — see the header.
fn fail(err: &api::Error) -> ! {
    eprintln!(
        "{}",
        serde_json::json!({ "error": err.why(), "credential": err.is_credential() })
    );
    // 2 for a refusal, 1 for everything else — `netbox_probe.py`'s codes.
    std::process::exit(match err {
        api::Error::Refused(_) => 2,
        api::Error::Unreachable(_) => 1,
        api::Error::Failed(_) => 2,
    })
}
