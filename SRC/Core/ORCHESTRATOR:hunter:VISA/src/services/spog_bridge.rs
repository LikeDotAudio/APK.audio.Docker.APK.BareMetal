// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! THE SPOG -> SAMPLER TRANSLATOR — one console's writes, arbitrated here and
//! republished in the sampler's own dialect.
//!
//! WHY IT IS HERE AND NOT IN EITHER APP. The two ends do not meet on the wire:
//! SPOG speaks protobuf on `SPOG/<path>/params/<slug>` with a merge manager
//! deciding who wins, and `SAMPLE and PLAY` speaks bare JSON on
//! `APK.audio/Gui/...` with last write wins. The owner ruled (PLAN-18.12) that
//! the translation lives at the orchestrator: the sampler ships as a static
//! bundle to a host with no broker, so a protobuf codec and a merge manager in
//! there would grow a bundle for a connection that cannot succeed where it
//! runs, and SPOG is vendored, so a translation inside it would be a fork.
//!
//! WHAT IT OWNS: subscribe, decode, arbitrate, republish. Retained, because
//! these are POSITIONS and not events -- a tab opened after the move was made
//! must come up showing the move, the same distinction `mqttBus.js` draws.
//!
//! WHAT IT MUST NOT DO:
//!   * Invent arithmetic. The trim <-> decibel conversion is stated once, in
//!     `oaEqFromTrim`/`oaEqToTrim`, and reaches this file as DATA in
//!     `spog_bridge.json`. `spog_bridge_tests.rs` asserts the data still agrees
//!     with the JavaScript, by reading the JavaScript.
//!   * Forward every write. A bridge that republishes each message it hears is
//!     not a translation, it is a way of LOSING QUIETLY: the sampler would end
//!     up on whichever console's packet arrived last while every SPOG console
//!     converged on the seat-rank winner. So the same window/resolve rule
//!     SPOG's `platform/merge/` applies is applied here, and only the resolved
//!     value goes out.
//!   * Publish back to SPOG. This is one-way on purpose; a return path is a
//!     second arbitration with no seat to speak from.
//!
//! THE LIMIT WORTH KNOWING. `seat` is not carried by the protobuf encoder --
//! `apkaudio_contracts::spog_envelope` documents the measurement -- so on a
//! protobuf bench every foreign proposal arrives with seat 0 and the fight is
//! settled by the `full_id` tie-break, exactly as it is inside a SPOG console
//! today (see `merge/seat.ts`'s Phase-2 note). The rank rule is implemented
//! anyway: it is the contract, it is live in the broker's `plaintext` mode, and
//! the day the rank reaches the wire this bridge already obeys it.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use apkaudio_contracts::spog_envelope::{self, SpogEnvelope};
use serde::Deserialize;
use serde_json::{json, Value};

/// The compiled-in mapping. An on-disk copy replaces it whole, which is what
/// makes adding a strip a data file rather than Rust -- the same arrangement
/// `families.rs` uses, and for the same reason.
const BUILT_IN: &str = include_str!("spog_bridge.json");

/// The agent name this bridge connects and logs under.
pub const AGENT: &str = "spog-bridge";

// ---------------------------------------------------------------------------
// The mapping, as data
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct Mapping {
    /// SPOG's topic root. Everything it publishes hangs under it.
    root: String,
    /// The arbitration window, in milliseconds. SPOG's own default is 140.
    window_ms: u64,
    /// SPOG channel number -> sampler pad index. Keyed by string because JSON
    /// object keys are strings and the file is meant to be hand-edited.
    strips: BTreeMap<String, usize>,
    /// Wire slug (`eq-hi`) -> where it lands and how it is scaled.
    params: BTreeMap<String, ParameterRoute>,
}

#[derive(Debug, Deserialize)]
struct ParameterRoute {
    /// The sampler topic, with `{pad}` standing in for the pad index.
    topic: String,
    #[serde(default)]
    scale: Option<Scale>,
}

/// A linear conversion with the input clamped first -- the shape
/// `oaEqFromTrim` has: clamp to 0..1, then map onto -18..+18 dB.
#[derive(Debug, Deserialize)]
struct Scale {
    #[serde(rename = "in")]
    input: [f64; 2],
    #[serde(rename = "out")]
    output: [f64; 2],
}

impl Scale {
    fn apply(&self, v: f64) -> f64 {
        let [lo, hi] = self.input;
        let clamped = v.max(lo.min(hi)).min(lo.max(hi));
        if (hi - lo).abs() < f64::EPSILON {
            return self.output[0];
        }
        let t = (clamped - lo) / (hi - lo);
        self.output[0] + t * (self.output[1] - self.output[0])
    }
}

static MAPPING: OnceLock<Mapping> = OnceLock::new();

/// Install the mapping, preferring an on-disk override.
///
/// Non-fatal in every failure mode and loud in each: without the override the
/// bridge behaves exactly as the shipped default describes, which is a working
/// bridge rather than a silent one.
pub fn install(root: &Path) {
    if MAPPING.get().is_some() {
        return;
    }
    let path = crate::library_root(root).join("spog-bridge.json");
    let from_disk = match std::fs::read_to_string(&path) {
        Ok(body) => match serde_json::from_str::<Mapping>(&body) {
            Ok(mapping) => {
                println!("ℹ️  [{AGENT}] mapping read from {}", path.display());
                Some(mapping)
            }
            Err(e) => {
                println!("⚠️  [{AGENT}] {} does not parse ({e}) — using the built-in mapping",
                         path.display());
                None
            }
        },
        Err(_) => None,
    };
    let _ = MAPPING.set(from_disk.unwrap_or_else(built_in));
}

fn built_in() -> Mapping {
    serde_json::from_str(BUILT_IN)
        .expect("spog_bridge.json is compiled in and must parse — it is a test failure if it does not")
}

/// The installed mapping, falling back to the compiled-in default.
pub fn mapping() -> &'static Mapping {
    MAPPING.get_or_init(built_in)
}

impl Mapping {
    pub fn window(&self) -> Duration {
        Duration::from_millis(self.window_ms)
    }

    /// The one subscription this bridge needs: every param under SPOG's root.
    pub fn subscription(&self) -> String {
        format!("{}/#", self.root)
    }

    /// A SPOG topic -> where its value belongs in the sampler.
    ///
    /// `SPOG/destinations/primary/prod-7/twists/audio/params/ch3-eq-hi`
    /// -> `APK.audio/Gui/DrumKit/2/eq/hiGain`.
    ///
    /// Returns `None` for anything that is not a mapped param, which is most of
    /// the bus: the bridge subscribes to a whole root and answers for four
    /// topics in it.
    pub fn destination(&self, topic: &str) -> Option<Destination<'_>> {
        let rest = topic.strip_prefix(&self.root)?.strip_prefix('/')?;
        let (_, slug) = rest.rsplit_once("/params/")?;
        // The param slug is `ch<n>-<key>`. topics.ts slug()s the console's
        // `ch3_eq_hi` on the way out, so underscores never reach the wire.
        let channel_and_key = slug.strip_prefix("ch")?;
        let split = channel_and_key.find('-')?;
        let (channel, key) = channel_and_key.split_at(split);
        let key = &key[1..];
        let pad = *self.strips.get(channel)?;
        let route = self.params.get(key)?;
        Some(Destination {
            topic: route.topic.replace("{pad}", &pad.to_string()),
            scale: route.scale.as_ref(),
        })
    }
}

/// Where one SPOG param lands, and how its value is converted on the way.
pub struct Destination<'a> {
    pub topic: String,
    scale: Option<&'a Scale>,
}

impl Destination<'_> {
    /// The sampler payload for one resolved value.
    ///
    /// `{"value": …}` rather than a bare scalar, because that is the shape
    /// `useMqttState` already stores and publishes (`masterVol`, `clickVol`);
    /// a bare number would be stored and re-published as one, and every widget
    /// bound to the topic reads `.value`.
    pub fn payload(&self, resolved: &Value) -> Option<String> {
        let converted = match (self.scale, resolved.as_f64()) {
            (Some(scale), Some(number)) => json!(scale.apply(number)),
            // A scaled topic that receives something that is not a number has
            // nothing to convert, and forwarding it raw would put a string on a
            // decibel control. Refuse, rather than guess.
            (Some(_), None) => return None,
            (None, _) => resolved.clone(),
        };
        serde_json::to_string(&json!({ "value": converted })).ok()
    }
}

// ---------------------------------------------------------------------------
// Arbitration -- a line-for-line mirror of vendor/spog/src/platform/merge/
// ---------------------------------------------------------------------------

/// One writer's bid inside a window. `merge/types.ts Proposal`.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub origin: String,
    pub label: String,
    pub value: Value,
    pub seat: i64,
    pub ts: u64,
    pub full_id: String,
}

impl Proposal {
    pub fn from_envelope(envelope: SpogEnvelope) -> Self {
        let origin = envelope.origin().to_string();
        Self {
            label: envelope
                .label
                .clone()
                .unwrap_or_else(|| format!("seat {}", &origin[..origin.len().min(4)])),
            origin,
            value: envelope.value,
            seat: envelope.seat,
            ts: envelope.ts,
            full_id: envelope.full_id,
        }
    }
}

/// `merge/sentinel.ts`: three JSON scalars are CONTROL, not data.
fn is_no_opinion(v: &Value) -> bool {
    v.is_null()
}
fn is_sentinel(v: &Value) -> bool {
    v.is_boolean() || is_no_opinion(v)
}
fn is_literal(v: &Value) -> bool {
    !is_sentinel(v)
}

/// What one window resolved to. `merge/resolve.ts Resolution`.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolution {
    pub resolved: Value,
    pub contested: bool,
    pub concordant: bool,
    /// The `full_id` that won, when a literal did. `None` means the stored
    /// value or a sentinel carried the window — nobody won it.
    pub winner: Option<String>,
}

/// Resolve one bucket against the last stored value.
///
/// Deterministic given the bucket contents and independent of arrival order,
/// which is the property that makes this bridge and every SPOG console agree:
/// literals beat sentinels, the highest seat wins among literals, and `full_id`
/// lexicographic is the convergent tie-break.
pub fn resolve_window(bucket: &[Proposal], stored: &Value) -> Resolution {
    let opinions: Vec<&Proposal> = bucket.iter().filter(|p| !is_no_opinion(&p.value)).collect();
    let literals: Vec<&Proposal> = opinions.iter().copied().filter(|p| is_literal(&p.value)).collect();

    let mut winner = None;
    let resolved = if !literals.is_empty() {
        // Highest seat, then LOWEST full_id -- the JS sorts `b.seat - a.seat ||
        // a.fullId < b.fullId ? -1 : 1` and takes [0].
        let top = literals
            .iter()
            .copied()
            .min_by(|a, b| b.seat.cmp(&a.seat).then_with(|| a.full_id.cmp(&b.full_id)))
            .expect("literals is non-empty");
        winner = Some(top.full_id.clone());
        top.value.clone()
    } else if opinions.iter().any(|p| p.value == Value::Bool(false)) {
        Value::Bool(false)
    } else if opinions.iter().any(|p| p.value == Value::Bool(true)) {
        if is_literal(stored) { stored.clone() } else { Value::Bool(true) }
    } else {
        stored.clone()
    };

    let distinct: std::collections::BTreeSet<String> =
        literals.iter().map(|p| p.value.to_string()).collect();
    Resolution {
        resolved,
        contested: literals.len() >= 2 && distinct.len() >= 2,
        concordant: literals.len() >= 2 && distinct.len() == 1,
        winner,
    }
}

// ---------------------------------------------------------------------------
// The windowed state -- the whole translator, with no bus in it
// ---------------------------------------------------------------------------

/// One publish this bridge decided to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Republish {
    pub topic: String,
    pub payload: String,
    /// The SPOG topic whose window produced this -- the key to hand back to
    /// [`Bridge::not_published`] when the send is refused.
    pub source: String,
    /// Why, in one line, for the log and for a test's assertion message.
    pub because: String,
}

struct Channel {
    bucket: HashMap<String, Proposal>,
    opened_at: Instant,
    stored: Value,
    published: Option<String>,
}

/// Every open window, keyed by SPOG topic.
///
/// Deliberately holds no client. `ingest` and `close_due` are the entire
/// translator and neither of them can reach a broker, so the test suite drives
/// real captured payloads through it with no app and no bench running.
#[derive(Default)]
pub struct Bridge {
    channels: HashMap<String, Channel>,
}

impl Bridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// One message off the bus. Returns false when the topic is not one this
    /// bridge answers for, or the payload is not a value write.
    pub fn ingest(&mut self, topic: &str, payload: &[u8], now: Instant) -> bool {
        if mapping().destination(topic).is_none() {
            return false;
        }
        let Some(envelope) = spog_envelope::decode_value(payload) else {
            return false;
        };
        let proposal = Proposal::from_envelope(envelope);
        let channel = self.channels.entry(topic.to_string()).or_insert_with(|| Channel {
            bucket: HashMap::new(),
            opened_at: now,
            stored: Value::Null,
            published: None,
        });
        if channel.bucket.is_empty() {
            channel.opened_at = now;
        }
        // One proposal per origin: a console dragging a fader sends dozens
        // inside one window and only its latest is its bid.
        channel.bucket.insert(proposal.origin.clone(), proposal);
        true
    }

    /// Close every window whose time is up and return what should go out.
    ///
    /// A value that LOST its arbitration produces nothing here — that is the
    /// whole point of the window — and a resolution equal to what was last
    /// published produces nothing either, because a retained topic rewritten
    /// with the value already on it is noise.
    pub fn close_due(&mut self, now: Instant, window: Duration) -> Vec<Republish> {
        let due: Vec<String> = self
            .channels
            .iter()
            .filter(|(_, c)| !c.bucket.is_empty() && now.duration_since(c.opened_at) >= window)
            .map(|(t, _)| t.clone())
            .collect();

        let mut out = Vec::new();
        for topic in due {
            let Some(channel) = self.channels.get_mut(&topic) else { continue };
            let bucket: Vec<Proposal> = channel.bucket.drain().map(|(_, p)| p).collect();
            let seats = bucket.len();
            let resolution = resolve_window(&bucket, &channel.stored);
            channel.stored = resolution.resolved.clone();

            let Some(destination) = mapping().destination(&topic) else { continue };
            let Some(payload) = destination.payload(&resolution.resolved) else { continue };
            if channel.published.as_deref() == Some(payload.as_str()) {
                continue;
            }
            channel.published = Some(payload.clone());
            let because = match (&resolution.winner, resolution.contested) {
                (Some(full_id), true) => format!("{seats} seats contested {topic}; {full_id} won"),
                (Some(full_id), false) => format!("{full_id} wrote {topic}"),
                (None, _) => format!("{topic} resolved with no literal writer"),
            };
            out.push(Republish { topic: destination.topic, payload, because, source: topic });
        }
        out
    }

    /// The send of a `close_due` result was refused: stop believing the
    /// payload is on the bus, so the next window resolving to the same value
    /// sends it rather than skipping it as a rewrite of itself. Only if nothing
    /// newer was recorded for that topic in the meantime.
    pub fn not_published(&mut self, source: &str, payload: &str) {
        if let Some(channel) = self.channels.get_mut(source) {
            if channel.published.as_deref() == Some(payload) {
                channel.published = None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The bus half
// ---------------------------------------------------------------------------

/// Start translating. Returns immediately; the bridge owns its own threads and
/// lives as long as the process does.
///
/// A client id of its own, for the reason `beat.rs` gives: a broker seeing one
/// id arrive twice kicks the first session off and the two take turns
/// reconnecting forever.
pub fn spawn(root: &Path, host: String, port: u16) {
    install(root);
    let map = mapping();
    let subscription = map.subscription();
    let window = map.window();

    let mut options = rumqttc::MqttOptions::new(format!("apkaudio-{AGENT}"), &host, port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }

    let (client, mut connection) = rumqttc::Client::new(options, 64);
    if let Err(e) = client.subscribe(&subscription, rumqttc::QoS::AtMostOnce) {
        eprintln!("🛑 [{AGENT}] cannot subscribe to {subscription}: {e}");
        return;
    }

    println!("🌉 [{AGENT}] translating {subscription} → APK.audio/Gui/… on {host}:{port} \
              (window {}ms)", window.as_millis());

    static BRIDGE: OnceLock<Mutex<Bridge>> = OnceLock::new();
    let bridge = BRIDGE.get_or_init(|| Mutex::new(Bridge::new()));

    // The eventloop thread. Never breaks out — the iterator yields
    // reconnection attempts too — and every failure is paced by
    // broker_backoff, which is not optional: an unpaced retry against a broker
    // that refuses these credentials is what put a bench 366 GiB into its disk.
    let publisher = client.clone();
    std::thread::spawn(move || {
        let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
        for event in connection.iter() {
            let Some(event) = apkaudio_contracts::broker_backoff::step(
                AGENT,
                &mut backoff,
                event,
                |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            ) else {
                continue;
            };
            if let rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish)) = event {
                if let Ok(mut guard) = bridge.lock() {
                    guard.ingest(&publish.topic, &publish.payload, Instant::now());
                }
            }
            drain_windows(bridge, &publisher, window);
        }
    });

    // The sweeper. A window whose last message was the last message on the bus
    // would otherwise never close, because `Connection::iter()` blocks until
    // something else arrives — the resolve would be held hostage by unrelated
    // traffic.
    std::thread::spawn(move || loop {
        std::thread::sleep(window / 2);
        drain_windows(bridge, &client, window);
    });
}

/// Close whatever windows are due and republish their resolutions.
///
/// THE LOCK IS RELEASED BEFORE ANYTHING IS SENT, AND NOTHING IS SENT BY
/// WAITING. Both threads above come through here. It used to call the blocking
/// `publish` inside the guard, and a full request queue (capacity 64, a broker
/// that has gone away) then parked the thread holding the `Bridge` -- so the
/// other thread parked on the lock, and when the parked one was the eventloop
/// thread, the only thing that could ever empty that queue was the thing
/// waiting on it. `try_publish` makes a full queue a line in the log instead.
/// `close_due` has already recorded the payload as published, so a refused
/// send is handed back through `not_published` (a second, brief lock, still
/// with nothing sent under it); without that, the operator writing the same
/// value again would be skipped as a rewrite of a value the bus never got.
/// PLAN-3317.01.
fn drain_windows(bridge: &Mutex<Bridge>, client: &rumqttc::Client, window: Duration) {
    let due = {
        let Ok(mut guard) = bridge.lock() else { return };
        guard.close_due(Instant::now(), window)
    };
    for out in due {
        // Retained: a position, not an event.
        if let Err(e) = client.try_publish(&out.topic, rumqttc::QoS::AtLeastOnce, true, out.payload.clone()) {
            eprintln!("🛑 [{AGENT}] {} — {e}", out.topic);
            if let Ok(mut guard) = bridge.lock() {
                guard.not_published(&out.source, &out.payload);
            }
        } else {
            println!("🌉 [{AGENT}] {} → {} {}", out.because, out.topic, out.payload);
        }
    }
}

#[cfg(test)]
#[path = "spog_bridge_tests.rs"]
mod spog_bridge_tests;
