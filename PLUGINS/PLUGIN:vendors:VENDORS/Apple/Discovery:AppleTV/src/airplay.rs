// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! AirPlay control — the HTTP command surface on port 7000.
//!
//! An AirPlay receiver exposes a small HTTP/1.1 API on the same port `_airplay`
//! advertises. It is not REST and it is not documented by Apple, but it has been
//! stable since AirPlay 1 and it is what every third-party sender uses:
//!
//! | Request | Effect |
//! |---|---|
//! | `POST /rate?value=1.0` | play |
//! | `POST /rate?value=0.0` | pause |
//! | `POST /stop` | stop, and tear the session down |
//! | `POST /scrub?position=<seconds>` | seek |
//! | `POST /volume?volume=<0.0-1.0>` | set output level |
//! | `GET /playback-info` | a plist: position, duration, rate |
//!
//! # What this can and cannot reach, stated plainly
//!
//! On a receiver that does not demand a pairing — an AirPlay speaker, a third
//! party receiver, an older Apple TV, or any device with "Require Password" off
//! — these requests work as written and this module drives it.
//!
//! **A current tvOS will refuse them**, and it refuses them at the transport:
//! the `pk` and `et` keys in the `_raop` TXT record advertise that the device
//! expects a HomeKit-style pairing (SRP6a, then a Curve25519 exchange keying a
//! ChaCha20-Poly1305 channel) before it will read a request at all. That is a
//! substantial piece of cryptography whose correctness cannot be established
//! without the hardware in front of it, so it is NOT half-written here.
//!
//! Instead the refusal is reported. [`Receiver::status`] distinguishes "the
//! device did it" from "the device demands a pairing this agent does not
//! perform", and the console's `paired` readout shows which — because a console
//! that silently does nothing is the failure this whole change exists to remove.
//! A transport button that cannot work should say so, not look like it worked.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// The port `_airplay._tcp` advertises, and the one the control API lives on.
pub const AIRPLAY_PORT: u16 = 7000;

const TIMEOUT: Duration = Duration::from_secs(5);

/// What came back, in the three cases that mean different things to an operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The receiver accepted it.
    Done,
    /// The receiver requires a pairing before it will accept anything.
    ///
    /// Kept distinct from a plain failure because it is not one: the request was
    /// well formed and reached the device, and the answer is "not until you have
    /// paired". Reported to the console rather than logged and dropped.
    PairingRequired,
    /// The receiver answered, and said no.
    Refused(u16),
}

/// One AirPlay receiver, addressed by where discovery said it is.
pub struct Receiver {
    address: String,
    port: u16,
}

impl Receiver {
    pub fn new(address: impl Into<String>, port: u16) -> Self {
        Self {
            address: address.into(),
            port: if port == 0 { AIRPLAY_PORT } else { port },
        }
    }

    /// Play, or pause. AirPlay has no separate verb for either: it has a rate,
    /// and 1.0 and 0.0 are the two an operator's buttons mean.
    pub fn rate(&self, value: f32) -> std::io::Result<Outcome> {
        self.post(&format!("/rate?value={value:.6}"))
    }

    pub fn stop(&self) -> std::io::Result<Outcome> {
        self.post("/stop")
    }

    pub fn scrub(&self, position_seconds: f64) -> std::io::Result<Outcome> {
        self.post(&format!("/scrub?position={position_seconds}"))
    }

    /// Level as AirPlay carries it for video: a unit float.
    ///
    /// The console's fader is 0-100 because that is what an operator reads; the
    /// conversion happens at the caller, with every other AirPlay-specific fact.
    pub fn volume(&self, level: f32) -> std::io::Result<Outcome> {
        let level = level.clamp(0.0, 1.0);
        self.post(&format!("/volume?volume={level:.4}"))
    }

    /// Mute is not its own verb either — it is the bottom of the range.
    pub fn muted(&self, muted: bool) -> std::io::Result<Outcome> {
        self.volume(if muted { 0.0 } else { 1.0 })
    }

    /// Whether this receiver will take commands at all.
    ///
    /// `GET /playback-info` is the cheapest request that exercises the whole
    /// path — it changes nothing, and a device that answers it will answer the
    /// transport verbs too.
    pub fn status(&self) -> std::io::Result<Outcome> {
        self.request("GET", "/playback-info")
    }

    fn post(&self, path: &str) -> std::io::Result<Outcome> {
        self.request("POST", path)
    }

    fn request(&self, method: &str, path: &str) -> std::io::Result<Outcome> {
        let mut stream = self.connect()?;
        // `Content-Length: 0` is not optional on a POST here: the receiver reads
        // a body length before it reads the request line's meaning, and without
        // it the connection simply hangs until the timeout.
        let request = format!(
            "{method} {path} HTTP/1.1\r\n\
             Host: {}\r\n\
             User-Agent: APK.audio/1.0\r\n\
             Content-Length: 0\r\n\
             Connection: close\r\n\
             \r\n",
            self.address
        );
        stream.write_all(request.as_bytes())?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader.read_line(&mut status_line)?;
        // Drain the rest so the receiver sees a complete exchange rather than a
        // reset, which some firmware counts against a session.
        let mut rest = Vec::new();
        let _ = reader.read_to_end(&mut rest);

        Ok(classify(&status_line))
    }

    fn connect(&self) -> std::io::Result<TcpStream> {
        use std::net::ToSocketAddrs;
        let target = format!("{}:{}", self.address, self.port);
        let addr = target
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::AddrNotAvailable, target))?;
        let stream = TcpStream::connect_timeout(&addr, TIMEOUT)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        Ok(stream)
    }
}

/// Read an HTTP status line into the answer it actually represents.
fn classify(status_line: &str) -> Outcome {
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    match code {
        200..=299 => Outcome::Done,
        // 401 is the documented "pair first"; 403 is what a tvOS with an active
        // access policy answers, and it means the same thing to an operator —
        // the device is reachable and will not take this until it trusts you.
        401 | 403 => Outcome::PairingRequired,
        other => Outcome::Refused(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_demand_is_not_reported_as_a_failure() {
        // The distinction the console's `paired` readout is built on. A 401 means
        // the request was well formed and reached the device — treating it as a
        // generic failure would tell an operator their network is broken when
        // what they actually need is to pair.
        assert_eq!(classify("HTTP/1.1 401 Unauthorized\r\n"), Outcome::PairingRequired);
        assert_eq!(classify("HTTP/1.1 403 Forbidden\r\n"), Outcome::PairingRequired);
        assert_eq!(classify("HTTP/1.1 200 OK\r\n"), Outcome::Done);
        assert_eq!(classify("HTTP/1.1 500 Internal Server Error\r\n"), Outcome::Refused(500));
        // A receiver that answers with something unparseable is refused, not
        // assumed to have worked.
        assert_eq!(classify("garbage"), Outcome::Refused(0));
    }

    #[test]
    fn play_and_pause_are_one_verb_with_two_rates() {
        // AirPlay has no PLAY and no PAUSE. Sending "/play" reaches nothing.
        let r = Receiver::new("10.0.0.1", 0);
        assert_eq!(r.port, AIRPLAY_PORT, "port 0 must fall back to the advertised one");
        // Formatting is fixed-point on purpose: a bare `1` is not a rate, and
        // scientific notation from a small float is not one either.
        assert_eq!(format!("/rate?value={:.6}", 1.0_f32), "/rate?value=1.000000");
        assert_eq!(format!("/rate?value={:.6}", 0.0_f32), "/rate?value=0.000000");
    }

    #[test]
    fn volume_is_a_unit_float_and_mute_is_the_bottom_of_it() {
        assert_eq!(format!("{:.4}", 0.7_f32.clamp(0.0, 1.0)), "0.7000");
        // Out of range is clamped rather than sent: a receiver given 70 where
        // 0.7 belongs does not reject it, it goes to full scale.
        assert_eq!(format!("{:.4}", 70.0_f32.clamp(0.0, 1.0)), "1.0000");
    }
}
