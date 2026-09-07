// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One Cast V2 conversation, opened and closed around each piece of work.
//!
//! # Why the connection is short-lived
//!
//! Cast V2 keeps a session alive with a heartbeat: the device sends `PING` on
//! `urn:x-cast:com.google.cast.tp.heartbeat` roughly every five seconds and
//! drops the socket if a few go unanswered. `rust_cast` will happily answer —
//! `heartbeat.pong()` — but its `receive()` blocks when the buffer is empty and
//! it exposes no way to drain pending messages without blocking, so an idle
//! sender cannot both wait for a `PING` and stay responsive to its own caller
//! without a second thread per device holding the socket.
//!
//! A status poll takes well under one heartbeat interval end to end. So this
//! module opens a session, asks its question, and closes — the heartbeat never
//! becomes our problem, and there is no long-lived socket to reconnect after a
//! device reboots, a VLAN blips, or someone unplugs a speaker. The cost is a
//! TLS handshake per poll, which at a poll interval measured in seconds is
//! noise.
//!
//! # Known limitation, stated plainly
//!
//! `rust_cast` builds its own `TcpStream` internally and never exposes it, so
//! no read timeout can be set on the socket. A device that completes a TLS
//! handshake and then answers nothing will block the calling thread
//! indefinitely. Mitigated, not solved: [`Session::open`] pre-probes the port
//! with a real connect timeout, media status is only requested from an app that
//! advertises the media namespace, and the MQTT agent gives every device its
//! own thread so one wedged box cannot stall the rest.
//!
//! # A cast device fetches its own media
//!
//! [`Session::load`] hands the device a URL, not bytes. The device opens that
//! URL itself, from where it is standing, so a `file://` path or a
//! `127.0.0.1` address means nothing to it — the host must be reachable on the
//! device's own network. This module does not decide where that host is; it
//! takes a `content_id` and says so plainly when the device refuses one.
//!
//! # LOAD works. The URL has to be reachable FROM THE DEVICE — measured 2026-09-07
//!
//! A LOAD through `rust_cast` 0.21 plays. Against `Garage speaker` (cast build
//! 1.68) the wire sequence this module sends — LAUNCH `CC1AD845`, CONNECT to
//! the app transport, LOAD — reached `playerState: PLAYING` with the receiver
//! reporting the file's own duration, and the serving side logged
//! `GET /probe-tone.mp3 200` **from the speaker's own address**.
//!
//! The `rust_cast` CONNECT payload is NOT the problem, and this is written down
//! because the opposite was. `{"type":"CONNECT","userAgent":"RustCast"}` with no
//! `origin`, no `senderInfo` and no `connType` opens the virtual connection to
//! an application's transport perfectly well: the receiver answers
//! `senderConnected: true` and accepts the LOAD. The same LOAD sent behind a
//! CONNECT carrying all three failed and succeeded in exactly the same cases, so
//! the richer payload changes nothing here. Do not fork or bump the crate for it.
//!
//! What actually failed on this bench was the fetch, and it failed OUTSIDE this
//! crate: the host runs `ufw` with `DEFAULT_INPUT_POLICY="DROP"` and no rule for
//! the media port, so the speaker's SYN to the serving host was dropped by the
//! host it was aimed at — `SRC=44.44.44.154 DST=44.44.44.156 DPT=8767` in
//! `/var/log/ufw.log`, four times, once per retry. A `content_id` this crate
//! cannot make audible is nearly always an address the device cannot open, and
//! the two places to look are the firewall on the serving host and whether the
//! server is bound to a LAN address rather than to loopback. PLAN-658.01.

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_cast::CastDevice;
use rust_cast::channels::media::Media;
use rust_cast::channels::receiver::{CastDeviceApp, Volume};

// Re-exported because they appear in this module's public signatures. A
// `StreamType` argument on [`Session::load`] that a caller outside this crate
// cannot name is a method nobody outside this crate can call — which is how the
// first version of it shipped, and how the bench probe found out.
pub use rust_cast::channels::media::{PlayerState, StreamType};

use crate::discovery::CastEndpoint;
use crate::status::{DeviceStatus, NowPlaying, from_receiver};

/// The platform receiver every Cast device answers on.
const RECEIVER_ID: &str = "receiver-0";

/// An app that advertises this namespace has a media session worth asking about.
const MEDIA_NAMESPACE: &str = "urn:x-cast:com.google.cast.media";

/// Backdrop — the ambient photo screensaver. It is an app, so the receiver
/// reports it as one, but nothing is playing and it must not read as casting.
const BACKDROP_APP_ID: &str = "E8C28D3C";

/// How long to wait for the TCP port before giving up on a device.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// How loud a chime rings when the caller does not say.
///
/// Not the level the device was found at: a bench speaker left at full scale
/// overnight would ring the hour at full scale, and a chime that startles the
/// room is a chime somebody unplugs. The level found is restored afterwards —
/// see [`Session::chime`] — so this is borrowed, not imposed.
pub const DEFAULT_CHIME_LEVEL: f32 = 0.35;

/// Longest a chime is allowed to hold a device before its volume is put back.
///
/// A ceiling, not a duration: [`Session::chime`] returns as soon as the player
/// goes idle. It exists because the restore must happen even when the device
/// never reports finishing — a stream that stalls must not leave the speaker
/// parked at the chime's level forever.
pub const DEFAULT_CHIME_SETTLE: Duration = Duration::from_secs(20);

/// Added to a receiver-reported duration before the volume is put back, so the
/// last note is not clipped by the restore.
const CHIME_TAIL: Duration = Duration::from_millis(750);

/// How far a read-back level may sit from the one asked for and still count as
/// restored. Devices quantise: asking for 0.71 and reading 0.70 is the device
/// behaving correctly, and `set_volume` already says so.
const VOLUME_STEP_TOLERANCE: f32 = 0.03;

/// What can go wrong talking to a Cast device.
#[derive(Debug)]
pub enum CastError {
    /// The control port did not answer inside the connect timeout. Normal:
    /// devices sleep, and mDNS records outlive the box that published them.
    Unreachable {
        host: String,
        port: u16,
        source: io::Error,
    },
    /// Anything the library reports once the socket is up.
    Protocol(rust_cast::errors::Error),
    /// Asked to control playback on a device with nothing loaded.
    NoMediaSession,
}

impl std::fmt::Display for CastError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CastError::Unreachable { host, port, source } => {
                write!(f, "{host}:{port} unreachable: {source}")
            }
            CastError::Protocol(e) => write!(f, "cast protocol: {e}"),
            CastError::NoMediaSession => write!(f, "no media session on this device"),
        }
    }
}

impl std::error::Error for CastError {}

impl From<rust_cast::errors::Error> for CastError {
    fn from(e: rust_cast::errors::Error) -> Self {
        CastError::Protocol(e)
    }
}

/// An open Cast V2 session against one device.
///
/// `'static` rather than borrowed: every id handed to the library is an owned
/// `String` or a `&'static str` const, so the session never borrows from the
/// endpoint that produced it and can outlive it.
pub struct Session {
    device: CastDevice<'static>,
    label: String,
    host: String,
    port: u16,
}

impl Session {
    /// Open a session, or fail fast if the device is not answering.
    ///
    /// The pre-probe is not redundant with the library's own connect: a bare
    /// `TcpStream::connect` has no timeout, so a device that is powered down
    /// but still in the mDNS cache would hang the caller for the OS default —
    /// on Linux, over two minutes.
    pub fn open(endpoint: &CastEndpoint, connect_timeout: Duration) -> Result<Session, CastError> {
        probe(&endpoint.host, endpoint.port, connect_timeout).map_err(|source| {
            CastError::Unreachable {
                host: endpoint.host.clone(),
                port: endpoint.port,
                source,
            }
        })?;

        // Cast devices present a self-signed certificate chained to Google's
        // own Cast CA, which is in no system trust store. Verifying the host
        // therefore fails on every genuine device; the library's
        // `connect_without_host_verification` is the intended entry point, and
        // this is the standard way every Cast client on the network behaves.
        let device = CastDevice::connect_without_host_verification(
            endpoint.host.clone(),
            endpoint.port,
        )?;
        device.connection.connect(RECEIVER_ID.to_string())?;

        Ok(Session {
            device,
            label: endpoint.label().to_string(),
            host: endpoint.host.clone(),
            port: endpoint.port,
        })
    }

    /// Read receiver status, and media status when there is media to read.
    pub fn status(&self) -> Result<DeviceStatus, CastError> {
        let receiver = self.device.receiver.get_status()?;
        let (app_id, app_display_name, app_status_text, session_id, transport_id) =
            from_receiver(&receiver);

        let now_playing = self.now_playing(&receiver)?;

        Ok(DeviceStatus {
            friendly_name: self.label.clone(),
            host: self.host.clone(),
            port: self.port,
            volume_level: receiver.volume.level,
            muted: receiver.volume.muted,
            standby: receiver.is_stand_by,
            active_input: receiver.is_active_input,
            app_id,
            app_display_name,
            app_status_text,
            session_id,
            transport_id,
            now_playing,
            polled_at_unix: unix_now(),
        })
    }

    /// Media status for the foreground app, if it has any.
    ///
    /// Returns `Ok(None)` — not an error — for a device sitting on Backdrop or
    /// on an app with no media channel. "Nothing is playing" is an answer.
    fn now_playing(
        &self,
        receiver: &rust_cast::channels::receiver::Status,
    ) -> Result<Option<NowPlaying>, CastError> {
        let Some(app) = receiver.applications.first() else {
            return Ok(None);
        };
        if app.app_id == BACKDROP_APP_ID
            || !app.namespaces.iter().any(|ns| ns == MEDIA_NAMESPACE)
        {
            return Ok(None);
        }

        // The media channel lives behind the app's transport, not the platform
        // receiver, so it needs its own virtual connection first.
        self.device
            .connection
            .connect(app.transport_id.to_string())?;
        let media = self
            .device
            .media
            .get_status(app.transport_id.to_string(), None)?;

        Ok(media.entries.first().map(NowPlaying::from_entry))
    }

    /// Set the volume. `level` is 0.0 – 1.0 and is clamped, because the device
    /// treats an out-of-range value as a protocol error rather than saturating.
    ///
    /// Returns the level the device actually adopted — devices with a volume
    /// step quantise, so asking for 0.33 and reading back 0.35 is correct
    /// behaviour, not a bug to paper over.
    pub fn set_volume(&self, level: f32) -> Result<Volume, CastError> {
        Ok(self.device.receiver.set_volume(level.clamp(0.0, 1.0))?)
    }

    /// Mute or unmute. Independent of level: unmuting restores the level that
    /// was already set, it does not change it.
    ///
    /// `set_volume` is the whole volume surface upstream — it takes anything
    /// convertible into a `Volume`, and the library's `From<bool>` builds the
    /// mute-only form (`level: None`). Passing a bool therefore changes the
    /// mute state and leaves the level untouched; passing an f32 does the
    /// reverse. That is why both methods here call the same function.
    pub fn set_muted(&self, muted: bool) -> Result<Volume, CastError> {
        Ok(self.device.receiver.set_volume(muted)?)
    }

    /// Resume playback of whatever is loaded.
    pub fn play(&self) -> Result<PlayerState, CastError> {
        self.transport(Transport::Play)
    }

    /// Pause playback.
    pub fn pause(&self) -> Result<PlayerState, CastError> {
        self.transport(Transport::Pause)
    }

    /// Stop playback. Stops the media session, not the app: the receiver stays
    /// loaded, so the device does not drop back to Backdrop and lose the
    /// session a user may want to resume.
    pub fn stop(&self) -> Result<PlayerState, CastError> {
        self.transport(Transport::Stop)
    }

    /// Hand the device a sound.
    ///
    /// This is the Cast V2 `LOAD` on `urn:x-cast:com.google.cast.media`, and it
    /// is the one verb that puts new content on a device rather than nudging
    /// whatever was already there. `play`/`pause`/`stop` are transport over an
    /// existing session; without this there is none to transport.
    ///
    /// The Default Media Receiver is launched first, unconditionally. A `LOAD`
    /// is addressed to an application's transport, so there has to be one, and
    /// launching an app that is already running is how the Cast protocol says
    /// "give me its session" — the receiver answers with the running instance
    /// rather than restarting it.
    ///
    /// **This interrupts whatever the device was doing.** Launching the Default
    /// Media Receiver over a running Spotify or YouTube session ends it, and
    /// nothing here can put it back — a sender cannot resume another sender's
    /// session. Callers that care must check [`Session::status`] first.
    ///
    /// `content_id` is a URL the DEVICE will fetch, from its own network
    /// position. `content_type` is the MIME type the device is told to expect;
    /// [`guess_content_type`] covers the handful of extensions a chime or a
    /// test tone actually arrives as.
    pub fn load(
        &self,
        content_id: &str,
        content_type: &str,
        stream_type: StreamType,
    ) -> Result<Loaded, CastError> {
        let app = self
            .device
            .receiver
            .launch_app(&CastDeviceApp::DefaultMediaReceiver)?;

        // The media channel lives behind the app's transport, not the platform
        // receiver — same virtual connection `now_playing` opens to read.
        self.device
            .connection
            .connect(app.transport_id.to_string())?;

        let media = Media {
            content_id: content_id.to_string(),
            stream_type,
            content_type: content_type.to_string(),
            metadata: None,
            duration: None,
        };

        let status = self
            .device
            .media
            .load(app.transport_id.clone(), app.session_id.clone(), &media)?;

        let entry = status.entries.first();
        Ok(Loaded {
            player_state: entry
                .map(|e| {
                    accepted_state(
                        e.player_state,
                        e.idle_reason.is_some(),
                        e.extended_status.is_some(),
                    )
                })
                .unwrap_or(PlayerState::Idle),
            media_session_id: entry.map(|e| e.media_session_id),
            // The receiver fills this in once it has read enough of the stream
            // to know. Absent is normal on the LOAD response itself.
            duration_secs: entry.and_then(|e| e.media.as_ref()).and_then(|m| m.duration),
            // Carried because a LOAD that the receiver ACCEPTED and then could
            // not play answers `Ok` with `Idle` here, and this field is the
            // only thing that says why. Dropping it is how a chime that never
            // made a sound reads as a chime that worked.
            idle_reason: entry
                .and_then(|e| e.idle_reason.as_ref())
                .map(|r| format!("{r:?}")),
        })
    }

    /// Every transport command needs the same two ids, and the only way to
    /// learn them is to ask — so resolve them once, here, rather than making
    /// each caller carry a stale transport id around.
    fn transport(&self, action: Transport) -> Result<PlayerState, CastError> {
        let receiver = self.device.receiver.get_status()?;
        let app = receiver
            .applications
            .first()
            .filter(|a| a.namespaces.iter().any(|ns| ns == MEDIA_NAMESPACE))
            .ok_or(CastError::NoMediaSession)?;

        self.device
            .connection
            .connect(app.transport_id.to_string())?;
        let media = self
            .device
            .media
            .get_status(app.transport_id.to_string(), None)?;
        let entry = media.entries.first().ok_or(CastError::NoMediaSession)?;
        let session = entry.media_session_id;
        let destination = app.transport_id.to_string();

        let result = match action {
            Transport::Play => self.device.media.play(destination, session)?,
            Transport::Pause => self.device.media.pause(destination, session)?,
            Transport::Stop => self.device.media.stop(destination, session)?,
        };
        Ok(result.player_state)
    }
}

impl Drop for Session {
    /// Say goodbye rather than dropping the socket on the floor. A Cast device
    /// holds a slot for a sender that vanished, and a device that has been
    /// polled all day by a process that never disconnects accumulates them.
    fn drop(&mut self) {
        let _ = self.device.connection.disconnect(RECEIVER_ID.to_string());
    }
}

enum Transport {
    Play,
    Pause,
    Stop,
}

/// What a LOAD reply actually means, as a player state.
///
/// The top-level `playerState` of a LOAD reply is `IDLE` on every device on
/// this bench, whether the load goes on to play or not: the receiver has taken
/// the request and has not started yet, and it says so in
/// `extendedStatus.playerState: LOADING` rather than in the field a caller
/// reads. Reporting the top-level field alone turns *about to try* into *doing
/// nothing* — which is exactly how a LOAD that never made a sound read as a
/// LOAD that worked, and cost a bench session to find.
///
/// So an `IDLE` with no `idleReason` and an `extendedStatus` present is
/// reported as [`PlayerState::Buffering`]; upstream defines that as "in PLAY
/// mode but not actively playing content", which is what LOADING is. An `IDLE`
/// that carries a reason is left exactly as it came: the reason IS the outcome,
/// and promoting it would hide a failure behind a hopeful state.
fn accepted_state(state: PlayerState, has_idle_reason: bool, loading: bool) -> PlayerState {
    if state == PlayerState::Idle && !has_idle_reason && loading {
        PlayerState::Buffering
    } else {
        state
    }
}

/// What one `LOAD` produced.
///
/// **This is the receiver ACCEPTING the request, not the sound being made.**
/// The outcome — `LOAD_FAILED`, or a `FINISHED` when the content ends — arrives
/// in a later, *unsolicited* `MEDIA_STATUS` that `rust_cast`'s `media.load()`
/// filters out, because it matches only the reply carrying its own `requestId`.
/// Nothing here waits for it, and that is deliberate: a `Garage speaker` on
/// build 1.68 answered `LOAD_FAILED` about two seconds later, but a
/// `Family Room speaker` handed a URL it could not open answered **none** of
/// sixteen `GET_STATUS` requests over the following eight seconds — it was
/// still inside the fetch's own TCP timeout. A blocking poll here would hang
/// the caller for minutes on that device.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    /// What the LOAD reply means, as a player state — see [`accepted_state`].
    ///
    /// `Buffering` here is *accepted and loading*, which is as much as a LOAD
    /// reply can honestly say. It is not a promise of sound.
    pub player_state: PlayerState,
    /// The receiver's id for this playback, when it gave one.
    pub media_session_id: Option<i32>,
    /// How long the receiver thinks the content is, when it already knows.
    pub duration_secs: Option<f32>,
    /// Why the player is idle, when it is and the receiver said. `ERROR` here
    /// alongside an `Ok` return is a LOAD the device took and could not play.
    ///
    /// Usually absent in a LOAD reply, and its absence is not good news — see
    /// the type's own note above. It is the field to read on a *status* poll,
    /// where the receiver has had time to answer.
    pub idle_reason: Option<String>,
}

/// What one chime did, and whether it actually put the device back.
///
/// `found_level` and `found_muted` are `Option` because a device that has no
/// volume control — a television answering through its own amplifier — reports
/// neither, and "nothing to restore" is an answer rather than a zero.
///
/// `restored` is a measurement, not an intention. It was `bool`-shaped from the
/// first draft and it earned that: the first live run against a real speaker
/// left it at the chime's level because the restore was written onto a session
/// the device had already dropped, and a swallowed `let _ =` reported success.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chime {
    /// What the player said after the LOAD.
    pub player_state: PlayerState,
    /// The level the chime actually rang at.
    pub rang_at: f32,
    /// The level the device was found at.
    pub found_level: Option<f32>,
    /// The mute state the device was found in.
    pub found_muted: Option<bool>,
    /// Whether the level and mute state were confirmed back on the device.
    pub restored: bool,
}

/// The MIME type to tell a Cast device to expect, from a URL's extension.
///
/// A guess, and deliberately a small one: the receiver rejects a LOAD whose
/// `contentType` it cannot play, so the failure mode of a wrong answer here is
/// a clear protocol error rather than silence. `audio/mpeg` is the fallback
/// because every Cast device plays MP3 and a chime is an MP3 far more often
/// than it is anything else.
pub fn guess_content_type(content_id: &str) -> &'static str {
    // Query strings and fragments are not part of the filename.
    let path = content_id
        .split(['?', '#'])
        .next()
        .unwrap_or(content_id);
    let extension = path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" | "aac" => "audio/mp4",
        "webm" => "audio/webm",
        _ => "audio/mpeg",
    }
}

/// Is anything listening on the Cast port, within `timeout`?
pub fn probe(host: &str, port: u16, timeout: Duration) -> io::Result<()> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no address resolved");
    for addr in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => {
                // Nothing is sent on this socket; it exists only to prove the
                // port answers before the library opens one with no timeout.
                let _ = stream.shutdown(std::net::Shutdown::Both);
                return Ok(());
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Ring one sound on a device and put the device back the way it was found.
///
/// # Why this is a free function and not a method
///
/// It is **three** short sessions, not one long one, and that is forced by the
/// limitation this module opens with: `rust_cast` never answers the device's
/// `PING`, so a session held open across the length of a sound is dropped by
/// the device partway through. Measured, not feared — the first live run held
/// one session for the whole chime, and the volume restore written onto it at
/// the end reached a socket the speaker had already closed. The speaker stayed
/// at the chime's level.
///
/// So: open, read and set and load, close. Wait with no socket held. Open
/// again, restore, close. The restore is a fresh conversation and cannot be
/// lost to a session that expired while a sound was playing.
///
/// # What it cannot put back
///
/// The volume and the mute state, yes. **Not the app that was running** — see
/// [`Session::load`]: a chime interrupts a device that was already playing
/// something, and no sender can resume another sender's session.
pub fn chime(
    endpoint: &CastEndpoint,
    content_id: &str,
    level: Option<f32>,
    settle: Duration,
    connect_timeout: Duration,
) -> Result<Chime, CastError> {
    let ring_at = level.unwrap_or(DEFAULT_CHIME_LEVEL);

    // --- session one: find out where it was, set the chime level, load ---
    let (found_level, found_muted, outcome) = {
        let session = Session::open(endpoint, connect_timeout)?;
        let before = session.status()?;
        let (found_level, found_muted) = (before.volume_level, before.muted);

        // Unmute first, then set the level. Both are the same upstream call
        // distinguished by argument type (see `Session::set_muted`), so they
        // are two round trips and cannot be one.
        if found_muted == Some(true) {
            let _ = session.set_muted(false);
        }
        let _ = session.set_volume(ring_at);

        let outcome = session.load(
            content_id,
            guess_content_type(content_id),
            StreamType::Buffered,
        );
        (found_level, found_muted, outcome)
    };

    // --- no socket held while the sound plays ---
    if let Ok(loaded) = &outcome {
        // The receiver's own duration when it has one, capped by `settle`;
        // `settle` outright when it does not. Either way the wait is bounded:
        // a stream that never finishes must not park a speaker at the chime's
        // level for the rest of the day.
        let wait = loaded
            .duration_secs
            .filter(|d| d.is_finite() && *d > 0.0)
            .map(|d| Duration::from_secs_f32(d) + CHIME_TAIL)
            .unwrap_or(settle)
            .min(settle);
        std::thread::sleep(wait);
    }

    // --- session two: put it back, and prove it went back ---
    let restored = restore(endpoint, found_level, found_muted, connect_timeout);

    outcome.map(|loaded| Chime {
        player_state: loaded.player_state,
        rang_at: ring_at,
        found_level,
        found_muted,
        restored,
    })
}

/// Put a device's level and mute state back, and say whether it took.
///
/// Read back rather than assumed: devices quantise a level, so the check is
/// "within one step", not equality. A device that reported no level in the
/// first place has nothing to restore and is trivially restored.
fn restore(
    endpoint: &CastEndpoint,
    level: Option<f32>,
    muted: Option<bool>,
    connect_timeout: Duration,
) -> bool {
    let Ok(session) = Session::open(endpoint, connect_timeout) else {
        return false;
    };
    if let Some(level) = level
        && session.set_volume(level).is_err()
    {
        return false;
    }
    if muted == Some(true) && session.set_muted(true).is_err() {
        return false;
    }
    let Ok(after) = session.status() else {
        return false;
    };
    let level_ok = match (level, after.volume_level) {
        (None, _) => true,
        (Some(want), Some(got)) => (want - got).abs() <= VOLUME_STEP_TOLERANCE,
        (Some(_), None) => false,
    };
    level_ok && after.muted == muted
}

/// Open a session, read status, close. The whole poll in one call.
pub fn read_status(
    endpoint: &CastEndpoint,
    connect_timeout: Duration,
) -> Result<DeviceStatus, CastError> {
    Session::open(endpoint, connect_timeout)?.status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_type_is_read_off_the_extension_not_the_host() {
        assert_eq!(guess_content_type("http://h/chime.wav"), "audio/wav");
        assert_eq!(guess_content_type("http://h/a.b/chime.flac"), "audio/flac");
        assert_eq!(guess_content_type("http://h/chime.OGG"), "audio/ogg");
        // A dotted host with no extension must not be read as one.
        assert_eq!(guess_content_type("http://44.44.44.156/chime"), "audio/mpeg");
    }

    #[test]
    fn a_query_is_not_part_of_the_filename() {
        assert_eq!(guess_content_type("http://h/chime.wav?v=2"), "audio/wav");
        assert_eq!(guess_content_type("http://h/chime.wav#t=0"), "audio/wav");
        // and the query's own dots do not become the extension
        assert_eq!(guess_content_type("http://h/chime?f=x.mp3"), "audio/mpeg");
    }

    // The shape every LOAD reply on this bench came back in, on three devices:
    // IDLE, no idleReason, extendedStatus LOADING. Reported as Idle it reads as
    // "the device did nothing", which is the false negative this maps away.
    #[test]
    fn an_accepted_load_does_not_report_as_idle() {
        assert_eq!(
            accepted_state(PlayerState::Idle, false, true),
            PlayerState::Buffering
        );
    }

    // An idleReason IS the outcome. Promoting it would hide a failure behind a
    // hopeful state, which is the exact defect in the other direction.
    #[test]
    fn a_reason_for_being_idle_survives_the_mapping() {
        assert_eq!(
            accepted_state(PlayerState::Idle, true, true),
            PlayerState::Idle
        );
        assert_eq!(
            accepted_state(PlayerState::Idle, true, false),
            PlayerState::Idle
        );
    }

    // Idle with neither a reason nor an extendedStatus is a receiver that has
    // genuinely nothing loaded, and must not be dressed up as buffering.
    #[test]
    fn an_idle_receiver_with_nothing_loaded_stays_idle() {
        assert_eq!(
            accepted_state(PlayerState::Idle, false, false),
            PlayerState::Idle
        );
    }

    // Every state the receiver states outright is passed through untouched.
    #[test]
    fn a_state_the_receiver_stated_is_never_rewritten() {
        for state in [
            PlayerState::Playing,
            PlayerState::Buffering,
            PlayerState::Paused,
        ] {
            assert_eq!(accepted_state(state, false, true), state);
            assert_eq!(accepted_state(state, false, false), state);
        }
    }
}
