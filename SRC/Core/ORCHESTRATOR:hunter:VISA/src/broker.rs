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

#[cfg(test)]
#[path = "broker/fixtures_tests.rs"]
mod fixtures;
