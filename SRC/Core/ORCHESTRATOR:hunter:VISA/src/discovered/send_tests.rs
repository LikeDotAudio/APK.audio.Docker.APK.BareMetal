// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `send`: THE OUTAGE, in the watcher's shape. PLAN-3369.01, the
//! Discovered mirror's half of PLAN-3317.01.

use super::off_the_worker;
use crate::discovered::fixtures::fields;
use crate::discovered::publishing::publish_live_tables;
use crate::discovered::state::{Agents, Collected, State};
use crate::discovered::Blocks;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A client whose connection is held and never iterated. That is what the
/// mirror's eventloop thread amounts to while the broker is away: a live
/// request channel with nobody taking from it. Dropping the connection
/// instead would close the channel, and a closed channel fails fast under
/// either call — so the test would pass against the defect.
///
/// The `Connection` owns a runtime of its own, which may not be dropped inside
/// an async context, so it lives on a plain thread until the returned sender
/// is used or dropped — and then its channel closes. Capacity 1 rather than
/// production's 256: the same wall, eight tables in rather than 257.
fn stalled_client() -> (rumqttc::Client, std::sync::mpsc::Sender<()>) {
    let options = rumqttc::MqttOptions::new("apk-discovered-outage-test", "127.0.0.1", 9);
    let (client, connection) = rumqttc::Client::new(options, 1);
    let (close, closed) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _ = closed.recv();
        drop(connection);
    });
    (client, close)
}

/// Five categories of one device each: with the ConnectionMap, hunters and
/// controllable tables that is eight live tables, seven past a queue of one.
fn five_categories() -> Collected {
    let mut collected = Collected::new();
    for n in 0..5 {
        let mut blocks = Blocks::new();
        blocks.insert(format!("device {n}"), fields(&[("model", "34401A")]));
        collected.insert(format!("Category{n}"), blocks);
    }
    collected
}

/// A broker that has gone away must not park the runtime the web API shares.
///
/// ONE worker, so the defect has nowhere to hide: a parked worker is the whole
/// runtime, and the probe below never runs. The watcher is a `tokio::spawn`
/// task calling `publish_live_tables`; against the blocking `publish` it
/// parked on the second table and took every other task on the runtime with
/// it. Same shape as `a_dead_broker_never_parks_the_pump` in the runner and
/// `a_full_queue_never_parks_the_runtime_worker` in PLUGIN:VISA.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_dead_broker_never_parks_the_watcher() {
    let (client, close) = stalled_client();
    let state = Arc::new(Mutex::new(State::default()));
    let root = std::env::temp_dir().join("apk-discovered-outage-test-no-such-root");

    let watcher_state = state.clone();
    let watcher = tokio::spawn(async move {
        publish_live_tables(&client, &root, &five_categories(), &Agents::new(), false, &watcher_state)
    });

    // Any other task on the same runtime — the HTTP server's shape. With the
    // blocking `publish` it waited behind the watcher's parked worker; with
    // `block_in_place` it is handed on.
    for _ in 0..5 {
        let asked = Instant::now();
        let probe = tokio::spawn(async { tokio::task::yield_now().await });
        // Polled from this (non-worker) thread, so the deadline holds even
        // when the one worker is parked.
        while !probe.is_finished() {
            assert!(asked.elapsed() < Duration::from_millis(100),
                    "another task on the runtime waited {:?} behind a full MQTT queue", asked.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!watcher.is_finished(), "the retained tables are meant to WAIT for room, not be dropped");

    // The broker "comes back" as a closed channel: the parked send returns and
    // the rest fail fast rather than hang.
    drop(close);
    let sent = tokio::time::timeout(Duration::from_secs(5), watcher)
        .await
        .expect("the watcher never came back after its queue went away")
        .unwrap();
    assert_eq!(sent, 1, "one table fit the queue; nothing after the close is claimed as sent");

    // And only that one is believed to be on the bus: a table that was never
    // queued keeps no digest, so the next pass sends it rather than skipping it.
    let digests = state.lock().unwrap().live_table_digests.len();
    assert_eq!(digests, 1, "{digests} digests recorded for 1 table queued");
}

/// `block_in_place` panics on a current-thread runtime; the helper must not
/// take any caller's runtime down for being the wrong flavour.
#[tokio::test(flavor = "current_thread")]
async fn off_the_worker_runs_on_a_current_thread_runtime() {
    assert_eq!(off_the_worker(|| 7), 7);
}

#[test]
fn off_the_worker_runs_off_any_runtime() {
    assert_eq!(off_the_worker(|| 7), 7);
}

/// `build()` publishes too, and it runs on the blocking pool through
/// `build_async` — inside the runtime's context but on no worker.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn off_the_worker_runs_on_the_blocking_pool() {
    let got = tokio::task::spawn_blocking(|| off_the_worker(|| 7)).await.unwrap();
    assert_eq!(got, 7);
}
