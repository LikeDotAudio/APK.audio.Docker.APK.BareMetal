// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-nmos-control` — the NMOS **controller** half: IS-04 Query and IS-05
//! Connection, over HTTP.
//!
//! # Why this is a separate crate from `apkaudio-nmos`
//!
//! That one is discovery-only and says so in its own header, which is a contract
//! rather than a note. It finds registries and nodes over mDNS and calls nothing.
//! This one calls things. Keeping them apart is the whole of PLAN-319.01 step 1:
//! four documents described APK.audio as a working NMOS controller while the only
//! NMOS crate in the repository had no HTTP client in its `Cargo.toml` at all.
//!
//! # The one rule that matters more than the rest
//!
//! **A Query API response is a PAGE, and a clean 200 is not the whole answer.**
//! Measured against this bench's registry on 2026-09-05: `GET /senders` returned
//! 200 with **10** entries; there were **55**. Same for receivers and flows, and
//! sources returned 10 of 56. Nothing in the body says so — the page size is
//! announced only in `X-Paging-Limit`, and the rest is reachable only by
//! following `Link: …; rel="next"`. A controller that reads the body and stops
//! reports a confidently wrong number, and every count it publishes is wrong by
//! the same silent factor. `list()` follows the links; there is deliberately no
//! single-page entry point on this type for callers to reach for by mistake.
//!
//! # Scope, stated the way the sibling crate states its own
//!
//! IS-04 Query (read), IS-05 Connection (stage, activate, read back) and the
//! IS-04 Query **WebSocket subscription** are here — the last of them landed as
//! PLAN-319.01 step 4, which is where a controller stops being a script.
//!
//! What is still absent is the AMWA testing FACADE: `IS-04-04` does not read an
//! API and grade the answers the way `IS-04-01` grades a node — it stands up
//! mock nodes and DRIVES a controller under test, reaching it through a facade
//! on `:5001` that asks questions and expects the controller to perform them.
//! Until that exists nothing can grade this crate. So `subscriber`, not
//! `complete`: the reading and the routing are real and the crate has never been
//! measured against the suite that would say so.

pub mod connection;
pub mod query;
pub mod registry_agent;
pub mod subscription;

pub use registry_agent::run_registry_agent;

/// Implementation state. Read paths, connection management and the Query
/// WebSocket subscription are real; the AMWA testing facade is not, so nothing
/// has graded any of it. Deliberately not the word "complete" — the same
/// discipline `apkaudio-nmos::STATUS` keeps.
pub const STATUS: &str = "subscriber";

/// Everything that can go wrong reaching an NMOS API, as one type.
///
/// `Status` carries the code AND the body: an IS-05 activation refused with 423
/// Locked and one refused with 400 Bad Request need different handling, and the
/// body is where a registry says which parameter it disliked.
#[derive(Debug)]
pub enum NmosError {
    /// The request never completed — connection refused, DNS, timeout.
    Transport(String),
    /// The API answered, and not with a 2xx.
    Status { code: u16, body: String },
    /// The API answered 2xx with something that is not the JSON we expected.
    Malformed(String),
}

impl std::fmt::Display for NmosError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NmosError::Transport(why) => write!(f, "transport: {why}"),
            NmosError::Status { code, body } => write!(f, "HTTP {code}: {body}"),
            NmosError::Malformed(why) => write!(f, "malformed response: {why}"),
        }
    }
}

impl std::error::Error for NmosError {}

/// One HTTP GET returning `(body, headers we care about)`.
///
/// Split out because both API clients need the same error mapping, and because
/// `ureq` reports a non-2xx as an `Err` rather than an `Ok` with a code — which
/// is easy to get wrong once and then wrong everywhere.
pub(crate) fn get(agent: &ureq::Agent, url: &str) -> Result<ureq::Response, NmosError> {
    match agent.get(url).call() {
        Ok(response) => Ok(response),
        Err(ureq::Error::Status(code, response)) => Err(NmosError::Status {
            code,
            body: response.into_string().unwrap_or_default(),
        }),
        Err(other) => Err(NmosError::Transport(other.to_string())),
    }
}

/// This crate's own self test — what it can prove about itself with nothing
/// plugged in. Reached from the bus through `outgoing/selftest_run`; see
/// `apkaudio_contracts::self_test` for the two inputs and the withdrawal the
/// first of them performs. PLAN-459.01.
pub mod self_test;
