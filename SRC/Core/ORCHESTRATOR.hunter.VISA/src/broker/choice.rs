// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The broker decision itself: the addresses, how one came to be chosen, the
//! boot banner that says so, and `decide` — the order, with the network held at
//! arm's length.

use std::time::Duration;

/// How long the public broker gets to answer before this run falls back.
///
/// Short on purpose: this runs before the agents start, so every millisecond
/// here is a millisecond the bench is not discovering anything. A broker across
/// the internet that cannot complete a handshake in two and a half seconds is
/// not one this run should wait on.
pub const PUBLIC_PROBE_TIMEOUT: Duration = Duration::from_millis(2500);

/// One broker address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self { host: host.into(), port }
    }
}

impl std::fmt::Display for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

/// How the address below came to be the address. On screen at boot, because a
/// broker chosen by policy and a broker chosen by an operator are not the same
/// kind of fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen {
    /// `--mqtt-host` / `MQTT_HOST`. Nothing else was consulted.
    Operator,
    /// The declared public broker answered.
    Public,
    /// The declared public broker did not answer.
    LocalFallback,
    /// `--local-only`. The public broker was not probed.
    LocalOnly,
    /// No public broker is declared, so there was nothing to prefer.
    LocalUndeclared,
}

/// The decision, whole: where this run publishes and how it got there.
#[derive(Debug, Clone)]
pub struct Broker {
    pub at: Endpoint,
    pub how: Chosen,
    /// What the bench declares as its public broker, whether or not it answered.
    pub public: Option<Endpoint>,
    /// The broker on this box, which is where a fallback lands.
    pub local: Endpoint,
}

impl Broker {
    pub fn host(&self) -> &str {
        &self.at.host
    }

    pub fn port(&self) -> u16 {
        self.at.port
    }

    /// Is this run publishing somewhere anyone can subscribe to?
    ///
    /// `Chosen::Operator` is included when the address is not one this bench
    /// owns: an operator who points `--mqtt-host` at a public broker has made
    /// the same disclosure by hand, and the banner should say so either way.
    pub fn is_public(&self) -> bool {
        match self.how {
            Chosen::Public => true,
            Chosen::Operator => !crate::mqtt::broker_is_local(&self.at.host),
            _ => false,
        }
    }

    /// Said at boot, before a single publish. The one line that answers "where
    /// did this run's data actually go".
    pub fn announce(&self) {
        match self.how {
            Chosen::Operator => println!(
                "📡 [BROKER] {} — named by --mqtt-host/MQTT_HOST; no probe, no fallback.",
                self.at
            ),
            Chosen::Public => println!(
                "📡 [BROKER] {} — the declared PUBLIC broker answered; publishing there first. \
The bench's own broker {} is the fallback and is not published to on this run.",
                self.at, self.local
            ),
            Chosen::LocalFallback => println!(
                "📡 [BROKER] {} — the public broker {} did not answer in {}ms; fell back to local.",
                self.at,
                self.public.as_ref().map(|e| e.to_string()).unwrap_or_default(),
                PUBLIC_PROBE_TIMEOUT.as_millis()
            ),
            Chosen::LocalOnly => println!(
                "📡 [BROKER] {} — --local-only; the public broker was not contacted.",
                self.at
            ),
            Chosen::LocalUndeclared => println!(
                "📡 [BROKER] {} — no public_host declared in Protocol-mqtt/config.ini.",
                self.at
            ),
        }

        if self.is_public() {
            println!(
                "🌍 [BROKER] {} is PUBLIC and unauthenticated. Agent heartbeats, protocol \
configs (hostnames, addresses, ports) and discovered-device tables published by this run \
are readable by anyone and RETAINED. Host telemetry is held back unless --public-telemetry \
is given. --local-only keeps the whole run on the bench.",
                self.at.host
            );
        }
    }
}

/// The decision itself, with the network held at arm's length so it can be
/// tested without one.
pub fn decide(
    operator: Option<Endpoint>,
    public: Option<Endpoint>,
    local: Endpoint,
    local_only: bool,
    probe: impl Fn(&Endpoint) -> bool,
) -> Broker {
    if let Some(at) = operator {
        return Broker { at, how: Chosen::Operator, public, local };
    }

    if local_only {
        return Broker { at: local.clone(), how: Chosen::LocalOnly, public, local };
    }

    match public.clone() {
        None => Broker { at: local.clone(), how: Chosen::LocalUndeclared, public, local },
        Some(candidate) => {
            if probe(&candidate) {
                Broker { at: candidate, how: Chosen::Public, public, local }
            } else {
                Broker { at: local.clone(), how: Chosen::LocalFallback, public, local }
            }
        }
    }
}

#[cfg(test)]
#[path = "choice_tests.rs"]
mod tests;
