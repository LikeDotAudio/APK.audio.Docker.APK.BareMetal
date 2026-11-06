// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `Mirror`: a live view of the retained discovery tree and a client to
//! publish with — its snapshot, its build, its watcher and its settle. The
//! connection itself is `connect.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::panels::{write_panels_into, write_scan_panel};
use super::publishing::{self, device_states, publish_live_tables, watch_fingerprint};
use super::state::{Agents, Collected, State};
use super::topics::LIVE_TABLE_PREFIX;
use super::presence_status;

mod connect;

/// How long the retained replay must be silent before it counts as finished.
const QUIET_MS: u64 = 750;

/// Upper bound on waiting for the replay, so a chatty bus cannot stall a scan.
const MAX_SETTLE_SECONDS: u64 = 30;

/// A live view of the retained discovery tree, plus a client to publish with.
#[derive(Clone)]
pub struct Mirror {
    state: Arc<Mutex<State>>,
    client: rumqttc::Client,
    /// READ: templates, manifests, the roster.
    root: PathBuf,
    /// WRITTEN: every panel file, the stamps, the presented ledger, and the
    /// warm-start snapshots read back from them. `root` on the node; never a
    /// checkout's thin-client tree (PLAN-3391.01 — see `crate::panel_output`).
    out: PathBuf,
    /// Raised by the eventloop thread on every live scan-state announcement;
    /// awaited by [`Mirror::rebuild_requested`]. A `Notify` coalesces: three
    /// announcements during one build are one more build, not three.
    rebuild: Arc<tokio::sync::Notify>,
    /// `{panel key: payload}` as last retained under
    /// `instruments::present::PANELS_TOPIC_ROOT`. `None` until the first
    /// build, which loads the keys a previous run left on the broker.
    presented: Arc<Mutex<Option<BTreeMap<String, String>>>>,
    /// When this run started: the orphan census waits out the trust window.
    started: std::time::Instant,
    /// Set once the retained panels have been reconciled this run.
    reconciled: Arc<AtomicBool>,
}

/// Only one watcher task may run, however many scans have finished.
///
/// The orchestrator asked for a watcher after EVERY scan, so the subprocess
/// version needed an flock to stop N copies republishing identical rows and
/// narrating every change N times. In-process this is the whole of that logic.
static WATCHER_RUNNING: AtomicBool = AtomicBool::new(false);

impl Mirror {
    /// Wait for the next live scan-state announcement (see
    /// [`announces_a_rebuild`]). One that arrived while nobody was waiting is
    /// kept, so a build in progress does not lose the next request.
    pub async fn rebuild_requested(&self) {
        self.rebuild.notified().await;
    }

    /// A snapshot of the collected tree and the current scan state.
    fn snapshot(&self) -> (Collected, Agents, bool) {
        match self.state.lock() {
            Ok(g) => {
                let mut collected = g.collected.clone();
                presence_status::fold(&mut collected, &g);
                (collected, g.agents.clone(), g.scanning)
            }
            Err(_) => (Collected::new(), Agents::new(), false),
        }
    }

    /// `build()` off the async runtime.
    ///
    /// The build writes a tree of files and waits out an interpreter, which is
    /// long enough to matter: called directly from the scan task it would hold a
    /// tokio worker thread for the whole of it. Awaited rather than detached, so
    /// the two builds a scan performs cannot overlap and race on `Gui_Frames`.
    pub async fn build_async(&self) {
        let mirror = self.clone();
        let _ = tokio::task::spawn_blocking(move || mirror.build()).await;
    }

    /// Rebuild every panel file, then seed the live topics.
    ///
    /// Fire-and-forget by contract: a failed regeneration must never abort a
    /// scan, so every error is reported and swallowed.
    pub fn build(&self) {
        let (collected, agents, scanning) = self.snapshot();
        let devices: usize = collected.values().map(|b| b.len()).sum();

        // What the socket actually delivered, per protocol. Worth a line on every
        // build: a protocol missing from here has a subscription problem, one
        // present here but absent from the panels below has a parsing problem,
        // and without it those two look identical — a tab that is simply not
        // there. Diagnosing exactly that took considerably longer than printing
        // it would have.
        if let Ok(guard) = self.state.lock() {
            let arrived: Vec<String> =
                guard.arrived.iter().map(|(p, n)| format!("{p}={n}")).collect();
            println!("[discovered-gui] received by protocol: {}", arrived.join(" "));
        }

        let written = match write_panels_into(&self.root, &self.out, &collected, &agents, scanning) {
            Ok(n) => n,
            Err(e) => {
                println!("⚠️  [DISCOVERED-GUI] panel write failed: {e}");
                return;
            }
        };
        if let Err(e) = write_scan_panel(&self.out, &collected, devices, scanning) {
            println!("⚠️  [DISCOVERED-GUI] scan panel write failed: {e}");
        }

        // One control surface per discovered instrument, stamped from the
        // backend template library. Runs from the map just collected rather than
        // re-reading the bus, and in-process rather than as a second writer, so
        // it cannot race the panel tree this just wrote.
        let instruments = crate::instruments::devices_from_collected(&self.root, &collected);
        let (panels, built) = crate::instruments::build_into(&self.root, &self.out, &instruments);
        println!("[discovered-gui] instrument panels: {built} device(s), {panels} file(s)");

        // And each device presents it: the stamped folders are this node's
        // working copy, and the bus is how the panel reaches a browser. Only
        // what changed goes out; a device whose folder was pruned has its
        // retained panel emptied, so its tab leaves every shell at once.
        if let Ok(mut presented) = self.presented.lock() {
            let (sent, cleared) =
                crate::instruments::present::present(&self.client, &self.out, &mut presented);
            println!("[discovered-gui] presented {sent} panel(s), cleared {cleared} \
                      -> {}/<device>", crate::instruments::present::PANELS_TOPIC_ROOT);
        }

        // Once per run, after the trust window: empty the retained panels a lost
        // ledger left for dead boxes (instruments::orphans, ROAD-3542). Off this
        // thread — the retained read waits out the replay.
        let window = std::time::Duration::from_secs(apkaudio_bench::device_doc::VERIFIED_TTL_SECS);
        if self.started.elapsed() >= window && !self.reconciled.swap(true, Ordering::SeqCst) {
            let live: std::collections::BTreeSet<String> = instruments.iter().map(|d| d.write_topic.clone()).collect();
            let (client, out, state) = (self.client.clone(), self.out.clone(), self.state.clone());
            std::thread::spawn(move || reconcile_panels(&client, &out, &state, &live));
        }

        // The static /api fallbacks are deliberately NOT refreshed here. They are
        // committed files — tree.json alone is 2.5 MB — so writing them on every
        // scan would leave the working tree permanently dirty and bury real edits
        // under a regenerated snapshot. `--write-api-snapshot` does it on demand.

        // Seed the live topics too, so a panel written now has rows the instant
        // it loads rather than waiting for the watcher's first change.
        publish_live_tables(&self.client, &self.root, &collected, &agents, scanning, &self.state);

        // Drop the retained `<category>/config` leftovers. MQTT deletes retained
        // state by publishing an empty payload to the exact topic.
        let stale: Vec<String> = self
            .state
            .lock()
            .map(|mut g| std::mem::take(&mut g.stale_gui_config).into_iter().collect())
            .unwrap_or_default();
        for topic in &stale {
            publishing::client_publish_empty(&self.client, topic);
        }
        if !stale.is_empty() {
            println!("[discovered-gui] cleared {} stale /config topic(s)", stale.len());
        }

        if written == 0 {
            println!("[discovered-gui] no retained discovery topics found — only the scan panel written");
        }
    }

    /// Republish rows whenever the retained tree changes.
    ///
    /// Publish-only on purpose. `build()` owns the panel FILES; two writers would
    /// race, and only a new category or column actually requires a file rewrite.
    /// Rows change constantly and are exactly what this keeps live.
    ///
    /// Republishing only on change keeps an idle bench quiet: PTP alone would
    /// otherwise put a full table on the bus every couple of seconds forever.
    pub fn spawn_watcher(&self) {
        if WATCHER_RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let mirror = self.clone();
        tokio::spawn(async move {
            println!("[discovered-gui] watching — live rows -> {}/<category>", *LIVE_TABLE_PREFIX);
            let mut last: Option<String> = None;
            loop {
                // Ten seconds, not two. The tables are retained state, not a
                // stream: the cost of noticing a change late is one tick of
                // staleness, and the cost of looking constantly was five passes
                // a second-and-a-half over a bench where 1,047 of 1,066 topics
                // had nothing to say for a full minute.
                tokio::time::sleep(Duration::from_secs(10)).await;
                let (collected, agents, scanning) = mirror.snapshot();
                // Row STATE is time-dependent, not just content-dependent: a
                // device goes stale because the clock moved, with no new message
                // to change the fingerprint. Folding the states in is what makes
                // the table turn amber on its own.
                let current = device_states(&collected, scanning);
                let fingerprint = watch_fingerprint(&collected, &agents, &current);
                if fingerprint.is_some() && fingerprint == last {
                    continue;
                }
                last = fingerprint;
                let n = publish_live_tables(&mirror.client, &mirror.root, &collected, &agents, scanning, &mirror.state);
                println!("[discovered-gui] live update: {n} table(s)");
            }
        });
    }

    /// Wait for the broker's retained replay to finish.
    ///
    /// Not a fixed sleep. Retained state arrives as one burst on subscribe, and
    /// on a populated bench that burst is thousands of messages — the five
    /// seconds this replaces covered maybe half of it. Building against half a
    /// mirror does not merely write partial tables: `prune` deletes every
    /// category that has not arrived yet, so a short wait silently destroys
    /// tabs for hardware that is sitting right there.
    ///
    /// Quiescence is measured on RETAINED publishes only. Live traffic never
    /// stops — this bench pushes thousands of Cast and DNS-SD updates a minute —
    /// so waiting for the socket as a whole to go quiet would always run to the
    /// cap. The replay, by contrast, ends.
    pub async fn settle(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(MAX_SETTLE_SECONDS);
        let mut last = usize::MAX;
        loop {
            tokio::time::sleep(Duration::from_millis(QUIET_MS)).await;
            let seen = self.state.lock().map(|g| g.retained_seen).unwrap_or(0);
            if seen == last {
                return;
            }
            if std::time::Instant::now() >= deadline {
                println!(
                    "⚠️  [DISCOVERED-GUI] retained replay still arriving after {MAX_SETTLE_SECONDS}s ({seen} messages) — building anyway"
                );
                return;
            }
            last = seen;
        }
    }
}

/// One census of the retained panels on the mirror's own connection, then
/// empty this node's orphans (instruments::orphans, ROAD-3542).
fn reconcile_panels(
    client: &rumqttc::Client,
    out: &std::path::Path,
    state: &Arc<Mutex<State>>,
    live: &std::collections::BTreeSet<String>,
) {
    use crate::instruments::orphans::{self, Census, MOST, QUIET};
    if let Ok(mut g) = state.lock() {
        g.census = Some(Census::default());
    }
    let filter = orphans::subscription();
    if let Err(e) = client.subscribe(filter.as_str(), rumqttc::QoS::AtMostOnce) {
        println!("⚠️  [discovered-gui] retained panels not reconciled: {e}");
        return;
    }
    let started = std::time::Instant::now();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let last = state.lock().ok().and_then(|g| g.census.as_ref().and_then(|c| c.last));
        let quiet = last.unwrap_or(started).elapsed() >= QUIET;
        if quiet || started.elapsed() >= MOST {
            break;
        }
    }
    let _ = client.unsubscribe(filter.as_str());
    let Some(census) = state.lock().ok().and_then(|mut g| g.census.take()) else { return };
    let keep = crate::instruments::present::all_documents(out).into_keys().collect();
    let gone = orphans::empty(client, out, &census.panels, &keep, live);
    println!("[discovered-gui] retained panels reconciled: {} seen, {} orphan(s) emptied", census.panels.len(), gone.len());
}
