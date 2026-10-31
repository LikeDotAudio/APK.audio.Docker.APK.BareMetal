// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Discovered tab's panel builder, as a service of its own.
//!
//! Owns the one `discovered::Mirror` of the retained discovery tree: the boot
//! settle, the watcher that keeps every table's rows live, and each rebuild of
//! the panel FILES. Must not: scan anything, or know which agent asked.
//!
//! WHY IT LEFT `visa_scan` (PLAN-3316.01 step 6.6). The VISA scan held this
//! mirror and called `build_async` at each of its transitions, so the scan could
//! not leave the orchestrator without taking the panel builder with it — and
//! the builder serves every protocol, not VISA. The scan already announced
//! those transitions on `…/visa/Scan/State`; the builder now listens for the
//! announcement instead of being called (`discovered::announces_a_rebuild`).
//! The round trip also settles an ordering the direct call only approximated:
//! the rebuild is woken BY the state it renders, so a table cannot be drawn
//! as current while the announcement that invalidates it is still in flight.

use std::path::{Path, PathBuf};

use crate::discovered;

/// Whether `root` is a SOURCE CHECKOUT rather than the image's `/app`: it holds
/// the pods (`PODS/`, or the older `APK:PODS/`). The image stages only
/// `APK:DOCKERS/` beside `FrontEnd/`, so `crate::SPLITS` as a whole would not
/// tell the two apart.
pub(crate) fn is_checkout(root: &Path) -> bool {
    [crate::CHECKOUT_SPLIT, crate::LEGACY_CHECKOUT_SPLIT].iter().any(|split| root.join(split).is_dir())
}

/// Where the Discovered mirror WRITES — its tables, the device consoles and
/// their stamps, `.presented-panels.json` — or `None` for nowhere.
///
/// A CHECKOUT'S FRAME TREE IS THE THIN CLIENT'S SOURCE. `frontend_root` on a
/// checkout is `PODS/POD.THIN/WEB.Frontend-Assets/SRC/FrontEnd`, a committed
/// tree, and a 12-second local run rewrote 27 tracked `0_discovered` tables and
/// stamped 165 files under `1_Instruments/left_100` and `7_Device_Consoles`
/// there — which the next `npm run manifests` then baked into
/// `OS/system/trees/*.json`. Device panels reach a browser on the bus
/// (`APK.audio/System/Gui/Panels/<device>`), so a checkout run writes nowhere
/// unless the operator names a scratch directory. The node is untouched: its
/// root is `/app`, whose `FrontEnd/Gui_Frames` is its own scratch working copy
/// (no volume since PLAN-3427.01; browsers read the panels off the bus).
/// PLAN-3391.01.
pub(crate) fn panel_output(root: &Path, named: Option<&Path>) -> Option<PathBuf> {
    match named {
        Some(dir) => Some(dir.to_path_buf()),
        None if is_checkout(root) => None,
        None => Some(root.to_path_buf()),
    }
}

/// Start the mirror and its rebuild loop. Returns immediately.
///
/// The mirror is spawned synchronously, before the task, so its subscription
/// is already replaying the retained tree while the task starts.
///
/// `root` is read (templates, manifests, roster); `out` is where every panel
/// file goes — the same directory on the node, a scratch one when a checkout
/// run was pointed at one (`panel_output`, PLAN-3391.01).
pub(crate) fn spawn(root: PathBuf, out: PathBuf, mqtt_host: &str, mqtt_port: u16) {
    let mirror = discovered::Mirror::spawn(root, out, mqtt_host, mqtt_port);
    tokio::spawn(async move {
        // Let the retained tree land before anything is written: a build against
        // an empty mirror does not merely write empty tables, it PRUNES every
        // category folder for having no devices in it.
        mirror.settle().await;
        // Rows go live from here, whether or not a scan ever runs: the network
        // agents publish continuously and none of them needs VISA.
        mirror.spawn_watcher();
        // One build on the settled tree, so the files are current on a node
        // whose VISA scan is off, not running yet, or in another container.
        mirror.build_async().await;
        loop {
            mirror.rebuild_requested().await;
            // The announcement may be followed by the rows it is about (the
            // warm start's instruments, a sweep's last documents): wait for the
            // tree to go quiet before drawing it.
            mirror.settle().await;
            mirror.build_async().await;
        }
    });
}

#[cfg(test)]
#[path = "discovered_panels_tests.rs"]
mod tests;
