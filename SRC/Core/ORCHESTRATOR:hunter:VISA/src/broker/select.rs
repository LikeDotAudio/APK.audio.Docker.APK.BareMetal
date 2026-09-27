// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What the decision is made from: the bench's own ini, a TCP probe, and the
//! command-line flags — and `select`, which puts them to `decide`.

use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use apkaudio_contracts::topics::{MQTT_DEFAULT_PORT, MQTT_LOOPBACK_HOST};
use ini::Ini;

use super::choice::{decide, Broker, Endpoint, PUBLIC_PROBE_TIMEOUT};
use super::modules::{node_directory, protocol_crate_dir};

/// What the bench's own ini says about its two brokers.
///
/// Returns the LOCAL endpoint and, if one is declared, the PUBLIC one.
///
/// A non-local `host` is NOT adopted. That line is the bench describing the
/// broker it owns; when it names somewhere else it is either a mistake or the
/// PLAN-35.03 defect coming back, and adopting it silently is exactly how a run
/// told to stay on the bench ended up on a public server. Saying "my public
/// broker is X" is what `public_host` is for, and it is a different sentence.
pub fn endpoints_from_ini(root: &Path) -> (Endpoint, Option<Endpoint>) {
    let mut local = Endpoint::new(MQTT_LOOPBACK_HOST, MQTT_DEFAULT_PORT);
    let mut public = None;

    let Some(path) = protocol_crate_dir(root, "mqtt").map(|d| d.join("config.ini")) else {
        println!("\u{2139}\u{fe0f}  [BROKER] no mqtt module crate under {}; using the loopback.", node_directory(root).display());
        return (local, public);
    };

    let Ok(conf) = Ini::load_from_file(&path) else {
        println!("ℹ️  [BROKER] {} not readable; using the loopback.", path.display());
        return (local, public);
    };
    let Some(section) = conf.section(Some("mqtt")) else {
        return (local, public);
    };

    if let Some(port) = section.get("tcp_port").and_then(|p| p.parse::<u16>().ok()) {
        local.port = port;
    }
    if let Some(host) = section.get("host").map(str::trim).filter(|h| !h.is_empty()) {
        if crate::mqtt::broker_is_local(host) {
            local.host = host.to_string();
        } else {
            println!(
                "🛑 [BROKER] {} names host {host} under [mqtt], which is not a broker this \
bench owns. That key is the LOCAL broker; ignoring it and using {}. Declare a public \
broker as `public_host` if that is what was meant.",
                path.display(),
                local.host
            );
        }
    }

    if let Some(host) = section.get("public_host").map(str::trim).filter(|h| !h.is_empty()) {
        let port = section
            .get("public_tcp_port")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(MQTT_DEFAULT_PORT);
        public = Some(Endpoint::new(host, port));
    }

    (local, public)
}

/// Can a socket be opened to this address inside the timeout?
///
/// Resolution is part of the answer and part of the cost: a name that does not
/// resolve is a broker that cannot be reached, and the resolver's own timeout
/// bounds the wait before `connect_timeout` ever runs.
pub fn reachable(endpoint: &Endpoint, timeout: Duration) -> bool {
    let Ok(addrs) = (endpoint.host.as_str(), endpoint.port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

/// The decision as this run makes it: the ini for the two addresses, the flags
/// for the operator's word, and a real socket for the probe.
pub fn select(root: &Path, args: &crate::cli::Args, host_from_operator: bool) -> Broker {
    let (mut local, public) = endpoints_from_ini(root);

    // A port given on the command line applies to the local broker too — the
    // operator naming 1884 means 1884, wherever this ends up pointing.
    if args.mqtt_port != MQTT_DEFAULT_PORT {
        local.port = args.mqtt_port;
    }

    let operator = host_from_operator
        .then(|| Endpoint::new(args.mqtt_host.trim(), args.mqtt_port));

    let public = args
        .public_host
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(|h| Endpoint::new(h, args.public_port))
        .or(public);

    // `--no-mqtt` opens no broker socket, and the probe is one: decided as a
    // local-only run, so nothing is dialled just to be ignored (LOOSE-no-mqtt).
    let probe_allowed = args.bus_agents().probe_public_broker;
    decide(operator, public, local, !probe_allowed, |endpoint| {
        println!("🔎 [BROKER] probing the public broker {endpoint} …");
        reachable(endpoint, PUBLIC_PROBE_TIMEOUT)
    })
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
