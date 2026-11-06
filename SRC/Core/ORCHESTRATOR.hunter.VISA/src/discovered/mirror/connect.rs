// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `Mirror::spawn`: the rumqttc client, subscribe-on-ConnAck, and the
//! eventloop thread that feeds every publish to `ingest`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::discovered::snapshots::load_snapshots_from_disk;
use crate::discovered::topics::{announces_a_rebuild, SUBSCRIPTIONS};
use crate::discovered::{ingest, presence_status, State};

use super::Mirror;

impl Mirror {
    /// Subscribe to every agent's discovery tree and keep mirroring it.
    ///
    /// The connection lives on its own OS thread because rumqttc's sync
    /// `Connection::iter()` blocks, and this is called from inside the tokio
    /// runtime.
    pub fn spawn(root: PathBuf, out: PathBuf, host: &str, port: u16) -> Self {
        let mut opts = crate::bus_client::options("apkaudio-discovered-gui", host, port);
        // rumqttc defaults to a 10 KB incoming limit, and an oversized packet is
        // not skipped — it kills the connection. A single Discovered table on a
        // busy bench passes 10 KB easily (this bench's dnssd rows are 28 KB), so
        // the default turned one large retained payload into a mirror that
        // silently stopped receiving. Sized for the whole retained tree instead.
        opts.set_max_packet_size(4 * 1024 * 1024, 4 * 1024 * 1024);
        // Every retained device topic on a busy bench arrives in one burst on
        // subscribe; a small queue here drops them on the floor.
        let (client, mut connection) = rumqttc::Client::new(opts, 256);

        let state = Arc::new(Mutex::new(State::default()));
        if let Ok(mut g) = state.lock() {
            load_snapshots_from_disk(&out, &mut g);
        }
        let thread_state = state.clone();
        let sub_client = client.clone();
        let rebuild = Arc::new(tokio::sync::Notify::new());
        let thread_rebuild = rebuild.clone();
        std::thread::spawn(move || {
            for notification in connection.iter() {
                match notification {
                    // Subscribing on ConnAck rather than once at startup, because
                    // rumqttc restores the SESSION on reconnect but not the
                    // SUBSCRIPTIONS. Any blip — broker restart, oversized packet,
                    // a second process stealing the client id — otherwise leaves
                    // this connected and subscribed to nothing, still holding the
                    // devices it saw before the drop. That failure is invisible:
                    // the tables keep rendering, frozen, with no error anywhere.
                    Ok(rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_))) => {
                        // Forget what the live topics are believed to hold.
                        //
                        // The publish gate suppresses a table whose digest
                        // matches what that topic already carries — which is
                        // only true while the broker still HAS it. A broker
                        // restart drops the whole retained set, and a cache that
                        // survived it would suppress exactly the republish that
                        // would refill the tables, leaving every panel empty
                        // until some device happened to change. Cheap to clear,
                        // and the worst case is one redundant round of tables.
                        if let Ok(mut g) = thread_state.lock() {
                            g.live_table_digests.clear();
                        }
                        // ONE SubscribeFilter list, not a loop of subscribe()
                        // calls. This runs on the eventloop's own thread — the
                        // thread that drains the request queue — so a burst of
                        // individual requests queues against a drainer that
                        // cannot run until the burst finishes. Fifteen of them
                        // left the last five silently unsubscribed, which shows
                        // up as two permanently missing tabs (avb and ptp) with
                        // no error anywhere. One packet cannot half-arrive.
                        // QoS 0, and that is load-bearing rather than lazy. The
                        // broker QUEUES QoS>0 messages per subscriber and drops
                        // whatever exceeds `max_queued_messages` (mosquitto
                        // defaults to 1000); the retained replay on this bench is
                        // ~1400. Subscribing at QoS 1 therefore lost several
                        // hundred retained messages with no error on either side
                        // — and what it lost was, by definition, the protocols
                        // that only ever publish retained state and never
                        // republish it. MIDI's tab was empty for exactly this
                        // reason while chatty agents like Cast looked fine.
                        //
                        // QoS 0 costs nothing here: retained state is re-sent in
                        // full on every subscribe, so the recovery for a dropped
                        // message is the reconnect that was going to happen anyway.
                        let filters = SUBSCRIPTIONS.iter().map(|f| {
                            rumqttc::SubscribeFilter::new(f.to_string(), rumqttc::QoS::AtMostOnce)
                        });
                        if let Err(e) = sub_client.subscribe_many(filters) {
                            // Never swallowed: an unsubscribed mirror still
                            // renders, just frozen and empty, so a dropped
                            // subscribe is invisible unless it is said out loud.
                            println!("⚠️  [DISCOVERED-GUI] subscribe failed: {e}");
                        }
                    }
                    Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(publish))) => {
                        // Traffic, for the loopback telemetry (ROAD-3478).
                        apk_plugin_runner::loopback::packet_received();
                        let payload = String::from_utf8_lossy(&publish.payload).to_string();
                        // Counted here, at the socket, before any parsing can
                        // drop it — this is what separates "the message never
                        // arrived" from "it arrived and ingest made nothing of
                        // it", which look identical from a missing tab.
                        // Presence documents count as one family: their third
                        // level is a device id, which would make a line per device.
                        let arrived = if publish.topic.starts_with(presence_status::PRESENCE_ROOT.as_str()) {
                            "presence".to_string()
                        } else {
                            publish.topic.split('/').nth(3).unwrap_or("?").to_string()
                        };
                        if let Ok(mut guard) = thread_state.lock() {
                            // A retained-panel census (ROAD-3542) takes Gui/Panels/+
                            // while it runs; those are not discovery documents.
                            if publish.topic.starts_with(crate::instruments::present::PANELS_TOPIC_ROOT) {
                                if let Some(census) = guard.census.as_mut() {
                                    census.take(&publish.topic, &publish.payload, publish.retain);
                                }
                                continue;
                            }
                            *guard.arrived.entry(arrived).or_insert(0) += 1;
                            if publish.retain {
                                guard.retained_seen += 1;
                            }
                            ingest(&mut guard, &publish.topic, &payload, publish.retain);
                        }
                        // After the ingest, so the build this wakes already
                        // reads the state the announcement set.
                        if announces_a_rebuild(&publish.topic, publish.retain) {
                            thread_rebuild.notify_one();
                        }
                        // A board coming online or going offline changes the
                        // panel set; the rebuild is what presents or clears it.
                        if crate::instruments::esp32::observe(&publish.topic, &payload) {
                            thread_rebuild.notify_one();
                        }
                    }
                    Err(e) => {
                        // The eventloop reconnects on its own; log once per blip
                        // rather than spinning silently.
                        println!("⚠️  [DISCOVERED-GUI] mirror connection: {e}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                    _ => {}
                }
            }
        });

        Self {
            state, client, root, out, rebuild, presented: Arc::new(Mutex::new(None)),
            started: std::time::Instant::now(),
            reconciled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}
