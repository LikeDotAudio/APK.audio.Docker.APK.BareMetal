// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-google-cast` — Google Cast V2 status and control for APK.audio.
//!
//! There are a lot of Cast boxes on this network — Chromecasts, Nest speakers,
//! Nest Hubs, and the JBL/Sony/Lenovo hardware that also speaks Cast — and
//! APK.audio could already see them and nothing more. The sibling crate
//! `backend/ComProtocols/apkaudio-ChromeCast` browses `_googlecast._tcp` and
//! publishes what each device *is*. This crate answers what each device is
//! *doing*: volume, mute, standby, which app is loaded, and what is playing.
//!
//! # It does not implement the protocol
//!
//! Cast V2 is a TLS socket to port 8009 carrying protobuf-framed messages
//! multiplexed over virtual channels, with a heartbeat. That is a real protocol
//! implementation, and the sibling crate's own docs already point at the answer:
//! [`rust_cast`] (azasypkin/rust-cast) is the established open-source Rust
//! implementation, and it is what this crate is built on. Nothing here reframes
//! or hides it — [`session`] is a thin, opinionated shell around it, and the
//! library's own types (`Volume`, `PlayerState`) come straight back out.
//!
//! Using the public library rather than a private reimplementation is the whole
//! point of the request behind this crate: one well-travelled implementation of
//! the wire format, upgraded by upgrading a dependency.
//!
//! # Two front doors, one library
//!
//! * `cast-menu` — an interactive terminal menu. Discover, pick a device, read
//!   its status, change volume, mute, play/pause/stop. Nothing to configure.
//! * `cast-agent` — the bare-metal MQTT agent. Polls every discovered device on
//!   a cycle, publishes retained state, and accepts commands on `cmd/` topics.
//!
//! Both get their devices from [`discovery`] — either browsing mDNS themselves
//! or reading the retained tree the existing Rust discovery agent has already
//! published. Neither ever asks anyone to type an IP address.
//!
//! # What Cast does not give you
//!
//! There is no audio metering in Cast V2. No peak, no RMS, no loudness, no
//! spectrum — the protocol simply has no such message. The only "level" a Cast
//! device reports is its volume setting, 0.0 – 1.0, which is what
//! [`status::DeviceStatus::volume_level`] carries. Anything in APK.audio that
//! wants a real meter off a Cast endpoint has to get the audio itself; it
//! cannot get it from the device.
//!
//! # Example
//!
//! ```no_run
//! use std::time::Duration;
//! use apkaudio_google_cast::{discovery, session};
//!
//! let devices = discovery::browse_mdns(Duration::from_secs(3))?;
//! for endpoint in &devices {
//!     match session::read_status(endpoint, session::DEFAULT_CONNECT_TIMEOUT) {
//!         Ok(status) => println!("{:<24} {}", endpoint.label(), status.summary()),
//!         Err(e) => eprintln!("{:<24} {e}", endpoint.label()),
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # THERE IS A SECOND CHROMECAST IMPLEMENTATION, AND IT IS THE SHIPPING ONE
//!
//! `backend/ComProtocols/apkaudio-ChromeCast` does this crate's job as a
//! workspace member inside the `comprotocols` lane. It publishes under
//! `APK.audio/System/Protocols/chromecast/Device/…`; this crate publishes under
//! `APK.audio/System/Vendors/Google/Chromecast/…`. Two contracts, one device
//! class, and no collision on the wire -- which is why nothing has failed and
//! why nothing has noticed.
//!
//! This crate is larger and better tested; that one is the one anything can
//! reach. Which root survives is a topic-table decision PLAN-133.01 owns and is
//! blocked on. Until then neither is canonical: do not give this crate a caller,
//! and do not resolve the split by moving a folder. PLAN-142.02.

pub mod discovery;
pub mod mqtt;
pub mod session;
pub mod status;

pub use discovery::{CastEndpoint, browse_mdns, from_mqtt_retained};
pub use session::{CastError, Chime, Loaded, Session, StreamType, chime, read_status};
pub use status::{DeviceStatus, NowPlaying};

/// Topic-safe name for a device, for both the retained tree and the menu.
///
/// Cast friendly names are free text — "Anthony's Office (rear)" — and carry
/// spaces, apostrophes and occasionally the MQTT separator itself. The one
/// sanitiser for the whole namespace lives in the contracts crate; this is
/// simply where this crate reaches for it, so it cannot drift into a tenth
/// private opinion about what a topic level may contain.
pub fn device_segment(endpoint: &CastEndpoint) -> String {
    apkaudio_contracts::topics::sanitize_segment(endpoint.label())
}
