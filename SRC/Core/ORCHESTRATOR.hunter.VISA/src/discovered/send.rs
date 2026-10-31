// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The one place this module hands a retained message to rumqttc, and the
//! one place it may wait for room to do it. PLAN-3369.01.
//!
//! `publishing` decides WHAT goes on the bus and when; this decides how a
//! message gets onto the client's request queue without parking the thread
//! that asked. Kept apart so that rule lives in one short file, and a bare
//! blocking `publish` anywhere else in `discovered` is a grep away.

/// Hand one retained QoS-1 message to `client` WITHOUT PARKING A RUNTIME WORKER.
///
/// `rumqttc::Client::publish` is a blocking flume send into the mirror's queue
/// of 256 (`mirror/connect.rs`). The watcher is a `tokio::spawn` task on the
/// runtime `axum::serve` uses: with the broker gone long enough for the
/// eventloop thread to stop draining, the first publish past a full queue
/// parked a worker, and enough parked workers are the web API gone with them —
/// the shape PLAN-3317.01 fixed in the pumps and in `spog_bridge.rs`.
///
/// NOT `try_publish` AND DROP. These are retained live tables, and the digest
/// recorded after a send suppresses the next identical one, so a dropped table
/// stays wrong on the bus until some device happens to change. The fast path is
/// `try_publish`; only a full queue waits, and it waits inside
/// [`off_the_worker`], which hands the worker's other tasks to another worker
/// first. It must never be called on the thread that drives the mirror's
/// `Connection`: that thread is the only thing that empties the queue.
///
/// Returns whether the message was queued.
pub(super) fn send_retained(client: &rumqttc::Client, topic: &str, payload: Vec<u8>) -> bool {
    match client.try_publish(topic, rumqttc::QoS::AtLeastOnce, true, payload.clone()) {
        Ok(()) => true,
        Err(_full_or_gone) => {
            match off_the_worker(|| client.publish(topic, rumqttc::QoS::AtLeastOnce, true, payload)) {
                Ok(()) => true,
                Err(e) => {
                    println!("⚠️  [DISCOVERED-GUI] {topic} not published — {e}");
                    false
                }
            }
        }
    }
}

/// Run a call that may block without holding a runtime worker hostage.
///
/// `block_in_place` on a multi-thread runtime (the orchestrator's), a plain
/// call anywhere else: a current-thread runtime cannot hand its tasks away and
/// `block_in_place` panics there, and a plain thread — `build()` runs on the
/// blocking pool — has no worker to protect. Same rule as `off_the_worker` in
/// PLUGIN.VISA and PLUGIN.MIDI (PLAN-3317.01).
pub(super) fn off_the_worker<T>(call: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(call)
        }
        _ => call(),
    }
}

#[cfg(test)]
#[path = "send_tests.rs"]
mod tests;
