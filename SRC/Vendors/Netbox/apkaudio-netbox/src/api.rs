// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One read-only session against one NetBox, and nothing else.
//!
//! This module owns the four facts about NetBox's REST API that no caller
//! should have to know: that every route except `/login/` needs a credential,
//! that the credential rides in an `Authorization` header whose prefix depends
//! on the token's VERSION, that a refusal arrives as **403 and not 401**, and
//! that every list route answers a `{count, next, previous, results}` page
//! rather than a bare array.
//!
//! WHY THE 403 MATTERS ENOUGH TO BE IN THE HEADER. A caller that maps 401 to
//! "credential problem" and everything else to "server problem" reports a
//! missing token as an outage, and the next person restarts a healthy stack.
//! [`Error`] separates the two at the only place that can still tell them
//! apart, and every caller in this crate exits on that distinction.
//!
//! THE TWO TOKEN FORMATS ARE ONE LINE AND WERE MEASURED, NOT READ. NetBox 4.4
//! introduced v2 tokens — `nbt_<key>.<secret>`, hashed at rest with a pepper —
//! and its own UI shows them with a `Bearer ` prefix. The legacy v1 form is a
//! flat 40-character key with a `Token ` prefix. **This server accepts either
//! prefix for either format**, checked against NetBox 4.7.0 on 2026-09-07, so
//! `Token ` is sent unconditionally and matches what
//! `Server:Netbox/netbox_probe.py` has always sent. If a later NetBox tightens
//! that, this is the one line to change — not every call site.
//!
//! IT DOES NOT OWN credentials, retries, caching or paging policy. A [`Client`]
//! is built for one command and dropped; the token comes from the environment
//! of whoever launched the process, and how many pages are worth fetching is
//! `dcim.rs`'s decision.
//!
//! THERE IS EXACTLY ONE WRITE DOOR AND [`Client::send`] IS IT. NetBox is the
//! inventory of record for a bench full of real equipment: a wrong `PATCH` is
//! not a bad reading, it is a rack that no longer matches the room. So writing
//! is deliberately awkward — [`Client::get`] cannot write, `send` is the only
//! method that can, and `sync.rs`'s `Writer` is its only caller in this crate.
//!
//! THE REAL GUARD IS THE TOKEN, NOT THIS MODULE. A client built with the READ
//! key answers 403 to a POST — measured on this bench, not assumed — so the
//! `netbox-agent` daemon, which is handed only that key, cannot write however
//! its code changes. That is the constraint being true from NetBox's side
//! rather than only from ours, and it is why the bench keys are a pair.

use serde_json::Value;
use std::time::Duration;

/// How long one request may take once the socket is open.
///
/// Ten seconds because NetBox is a Django application behind Granian and a
/// cold list route on a large inventory is measured in seconds, not
/// milliseconds — but a bench-local instance that has not answered in ten has
/// something wrong with it that waiting will not fix.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to wait for the SYN, and it is deliberately far shorter than the
/// read timeout above.
///
/// THESE ARE TWO DIFFERENT CLOCKS, the same trap `apkaudio-netgear`'s `api.rs`
/// records: `AgentBuilder::timeout` does not cover the connect, and ureq's own
/// `timeout_connect` defaults to thirty seconds. A stack that is simply down —
/// the common case, because this one is started by the container manager and a
/// panic restores it — would otherwise spend that whole budget in `connect()`
/// and come back blaming the wrong thing.
///
/// Three seconds, because the default address is loopback. It answers the SYN
/// immediately or there is no container listening.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// The address `Server:Netbox/docker-compose.yml` publishes.
///
/// THIS COMMENT USED TO SAY "three copies of one fact", AND IT WAS COUNTING
/// ITSELF SHORT — which is how the fourth one stayed. Measured 2026-09-07 by
/// `.apk.scripts/audit_netbox_alignment.py --section B`, these are every place
/// a RUNNING program takes the address from, as opposed to prose about it:
///
/// | where | what reads it |
/// |---|---|
/// | `Server:Netbox/docker-compose.yml` | docker, publishing the port — the origin of the fact |
/// | `docker scripts/endpoints.sh` | three `emit_endpoint Netbox-App` rows; the dashboard, `apps.sh`, `api.sh` and `netbox_probe.py` all resolve through it |
/// | `config.ini` beside this crate | the orchestrator's module config, not this crate's code |
/// | here | this crate, which must build with no shell in reach |
///
/// `Server:Netbox/netbox_probe.py` was the fifth until PLAN-687.01 and is not
/// one any more: it reads the `endpoints.sh` declaration instead of carrying a
/// `DEFAULT_NETBOX` of its own.
///
/// This one is not lifted into a shared constant because the two trees do not
/// share a language, and this crate must compile on a box with no checkout of
/// the shell scripts beside it. `docker scripts/endpoints.sh` is what settles
/// a disagreement.
pub const DEFAULT_BASE: &str = "http://127.0.0.1:8081";

/// The environment variables holding a READ token, in the order they are tried.
///
/// `NETBOX_API_TOKEN` is first because it is the spelling `netbox_probe.py` and
/// `docker scripts/apps.sh` already read, so a bench that exported it once
/// exported it for all three. `NETBOX_API_TOKEN_READ` is the second because
/// this NetBox is keyed as a PAIR — one read key and one write key, both held
/// by the `apkaudio` superuser and both mirrored into the repository's GitHub
/// secrets under those names.
///
/// Mint tokens in the UI — user menu, API Tokens — and do not invent one here.
pub const TOKEN_ENV: [&str; 2] = ["NETBOX_API_TOKEN", "NETBOX_API_TOKEN_READ"];

/// The write key's variable, named here and **read by nothing in this crate**.
///
/// That is the point of writing it down. The pair exists, and a later path that
/// pushes this bench's own inventory INTO NetBox will want it — but a daemon
/// polling on a timer is not that path, so no code below reaches for this name.
/// A grep for it finds this comment and the reason, rather than finding nothing
/// and concluding the key was forgotten. See the module header for why.
pub const WRITE_TOKEN_ENV: &str = "NETBOX_API_TOKEN_WRITE";

/// The read token from the environment, or an empty string.
///
/// EMPTY IS NOT AN ERROR HERE — see [`Client::new`]. The one question that
/// needs no credential is still worth asking, and a caller that wants to insist
/// on a token can ask [`Client::has_token`].
pub fn token_from_environment() -> String {
    TOKEN_ENV
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Why a request did not produce a document.
///
/// THREE VARIANTS AND NOT ONE STRING, because the three have different next
/// steps and a caller that cannot tell them apart gives the wrong advice.
/// `Unreachable` means bring the stack up; `Refused` means mint a token;
/// `Failed` means something answered and it was not what NetBox answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Nothing listening, DNS, or a timeout. The stack is down or is not here.
    Unreachable(String),
    /// It answered and would not serve this — 401 or, far more often on
    /// NetBox, **403**. A credential problem, which is not an outage.
    Refused(String),
    /// It answered with something else: a 5xx, an HTML error page, a body that
    /// is not JSON.
    Failed(String),
}

impl Error {
    /// The one-line reason, for a log line or a `state` payload.
    pub fn why(&self) -> &str {
        match self {
            Error::Unreachable(why) | Error::Refused(why) | Error::Failed(why) => why,
        }
    }

    /// Is this a credential problem rather than an outage? The distinction the
    /// whole enum exists for — see the header.
    pub fn is_credential(&self) -> bool {
        matches!(self, Error::Refused(_))
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.why())
    }
}

/// One base URL and one token, held for as long as a command runs.
pub struct Client {
    http: ureq::Agent,
    base: String,
    token: String,
}

impl Client {
    /// Build a session. **Nothing is sent** — there is no login round trip to
    /// make, because a NetBox token is a bearer credential and not a session.
    ///
    /// A CLIENT WITH NO TOKEN IS STILL USEFUL, which is why an empty string is
    /// accepted rather than refused here. [`Client::alive`] asks the one
    /// question that needs no credential, and that is the healthcheck's
    /// question; every other route will come back [`Error::Refused`], which is
    /// the honest answer rather than a panic at construction time.
    pub fn new(base: &str, token: &str) -> Client {
        let http = ureq::AgentBuilder::new()
            .timeout_connect(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build();
        Client {
            http,
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
        }
    }

    /// The address this client was pointed at, without its trailing slash.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Is there a token at all? Not whether it is a *good* one — only a request
    /// can settle that, and it settles it as [`Error::Refused`].
    pub fn has_token(&self) -> bool {
        !self.token.is_empty()
    }

    /// Is a NetBox answering here, asked WITHOUT a credential.
    ///
    /// `/login/` is the only page an unauthenticated client may see, so this
    /// proves the web application is up and nothing whatever about what is in
    /// it. That is a real question and it is the container healthcheck's — kept
    /// separate from [`Client::status`] so an agent with no token can still
    /// publish `reachable` instead of going dark.
    ///
    /// It answers HTML, so the body is discarded: only the status matters.
    pub fn alive(&self) -> Result<(), Error> {
        let url = format!("{}/login/", self.base);
        let (code, _) = self.raw(self.http.get(&url), &url)?;
        if code == 200 {
            Ok(())
        } else {
            // Something is listening and it is not NetBox's login page —
            // reported as reachable-and-wrong rather than as down, because the
            // next step is `free-ports.sh --list` and not `compose up`.
            Err(Error::Failed(format!(
                "{code} from /login/ — something else may hold this port"
            )))
        }
    }

    /// One GET against an API path, as a JSON document.
    ///
    /// `path` is written from the API root — `dcim/devices/` — and the trailing
    /// slash matters: NetBox 301s a path without one, and a redirect that drops
    /// the `Authorization` header is a 403 with no explanation. It is added
    /// here rather than trusted to every call site.
    pub fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Error> {
        let url = self.url_for(path);
        let mut request = self.http.get(&url).set("Accept", "application/json");
        // See the header: one place decides the prefix, and this is it.
        if !self.token.is_empty() {
            request = request.set("Authorization", &format!("Token {}", self.token));
        }
        for (key, value) in query {
            request = request.query(key, value);
        }

        let (code, body) = self.raw(request, &url)?;
        if code == 401 || code == 403 {
            return Err(Error::Refused(format!(
                "{code} on {path} — {}",
                if self.token.is_empty() {
                    format!("no token. Mint one at {}/user/api-tokens/ and export {}", self.base, TOKEN_ENV[0])
                } else {
                    "the token was refused. A token minted before API_TOKEN_PEPPER_1 changed \
                     cannot be read back — mint another"
                        .to_string()
                }
            )));
        }
        if code != 200 {
            return Err(Error::Failed(format!("{code} on {path}: {}", clip(&body))));
        }
        serde_json::from_str(&body)
            .map_err(|e| Error::Failed(format!("{path} did not answer JSON: {e}")))
    }

    /// `/api/status/` — version, plugins, and how many rq workers are running.
    ///
    /// The interesting one, and it needs the credential. **Zero workers is the
    /// failure worth asking about**: `Netbox-Worker` can be a running,
    /// healthy container with a dead `rqworker` inside it, and every symptom of
    /// that shows up hours later as a job that never finished.
    pub fn status(&self) -> Result<Value, Error> {
        self.get("status/", &[])
    }

    /// One page of a list route, as `(count, results)`.
    ///
    /// `count` is the size of the WHOLE collection and `results` is only what
    /// this page holds — the difference is the caller's to report, and
    /// `dcim.rs` does report it. Collapsing the two is how a display shows
    /// fifty devices on a bench that has four hundred.
    pub fn list(&self, path: &str, limit: usize) -> Result<(u64, Vec<Value>), Error> {
        let limit = limit.to_string();
        let document = self.get(path, &[("limit", limit.as_str())])?;
        let count = document["count"].as_u64().ok_or_else(|| {
            Error::Failed(format!("{path} answered no `count` — is it a list route?"))
        })?;
        let results = document["results"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        Ok((count, results))
    }

    /// How many objects a list route holds, without fetching any of them.
    ///
    /// NOT `?limit=0`: NetBox reads a zero limit as "no limit" and would
    /// serialize the entire collection to answer a question about its size.
    /// `limit=1` is the smallest honest page, and `count` beside it is the
    /// whole answer.
    pub fn count(&self, path: &str) -> Result<u64, Error> {
        self.list(path, 1).map(|(count, _)| count)
    }

    /// The ONE write door: `POST` or `PATCH` with a JSON body.
    ///
    /// Named `send` rather than `post`/`patch` so that every write in the crate
    /// reads as one act at one place — the module header explains why writing
    /// is deliberately the awkward path here.
    ///
    /// A 201 and a 200 are both success: NetBox answers 201 to a create and 200
    /// to a patch. A **400 is not a transport problem and not a credential
    /// one** — it is NetBox naming a field it would not accept, and its body
    /// says which. That body is carried out verbatim, because "HTTP 400" alone
    /// sends the reader to the wrong layer entirely.
    pub fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value, Error> {
        let url = self.url_for(path);
        let mut request = self
            .http
            .request(method, &url)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json");
        if !self.token.is_empty() {
            request = request.set("Authorization", &format!("Token {}", self.token));
        }

        let response = match request.send_json(body.clone()) {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(err) => return Err(Error::Unreachable(format!("cannot reach {url}: {err}"))),
        };
        let code = response.status();
        let text = response
            .into_string()
            .map_err(|e| Error::Failed(format!("cannot read the answer from {url}: {e}")))?;

        if code == 401 || code == 403 {
            // The common case by far, and the one worth naming: a read-only
            // token was handed to a write. NetBox says 403, not 401.
            return Err(Error::Refused(format!(
                "{code} on {method} {path} — {}",
                if self.token.is_empty() {
                    format!("no token. Export {WRITE_TOKEN_ENV}")
                } else {
                    format!(
                        "the token was refused. A write needs a WRITE-enabled token; the read key \
                         answers {code} here by design — export {WRITE_TOKEN_ENV}"
                    )
                }
            )));
        }
        if !(200..300).contains(&code) {
            return Err(Error::Failed(format!(
                "{code} on {method} {path}: {}",
                clip(&text)
            )));
        }
        // A 204 answers no body — a delete, or a patch NetBox chose not to
        // echo. Null is the honest reading; the caller asks for an id and gets
        // a clear failure rather than a parse error about an empty string.
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text)
            .map_err(|e| Error::Failed(format!("{method} {path} did not answer JSON: {e}")))
    }

    /// `{base}/api/{path}`, with the trailing slash NetBox insists on.
    fn url_for(&self, path: &str) -> String {
        let path = path.trim_start_matches('/');
        if path.ends_with('/') || path.contains('?') {
            format!("{}/api/{}", self.base, path)
        } else {
            format!("{}/api/{}/", self.base, path)
        }
    }

    /// `(status, body)` for one request, whatever the status was.
    ///
    /// A non-2xx is NOT turned into a bare status error: NetBox puts its reason
    /// in a JSON `detail` on a 4xx exactly as it puts data in a 200, and
    /// discarding that leaves the caller holding "HTTP 400" when the server
    /// actually named the field it did not like. Only a transport failure is
    /// reported as one, and it is reported as [`Error::Unreachable`] — the
    /// variant whose next step is bringing the stack up.
    fn raw(
        &self,
        request: ureq::Request,
        url: &str,
    ) -> Result<(u16, String), Error> {
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(err) => {
                return Err(Error::Unreachable(format!("cannot reach {url}: {err}")));
            }
        };
        let code = response.status();
        let body = response
            .into_string()
            .map_err(|e| Error::Failed(format!("cannot read the answer from {url}: {e}")))?;
        Ok((code, body))
    }
}

/// A body cut to something a log line can carry.
fn clip(body: &str) -> String {
    let body = body.trim();
    if body.chars().count() <= 400 {
        return body.to_string();
    }
    body.chars().take(400).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The trailing slash is added, because NetBox redirects without it and a
    /// redirect drops the `Authorization` header — a 403 that looks like a bad
    /// token and is not.
    #[test]
    fn a_path_gets_the_slash_netbox_insists_on() {
        let client = Client::new("http://127.0.0.1:8081", "");
        assert_eq!(client.url_for("dcim/devices"), "http://127.0.0.1:8081/api/dcim/devices/");
        assert_eq!(client.url_for("/dcim/devices/"), "http://127.0.0.1:8081/api/dcim/devices/");
        assert_eq!(client.url_for("status/"), "http://127.0.0.1:8081/api/status/");
    }

    /// A base with a trailing slash must not produce a doubled one — an empty
    /// path level is not the same URL and NetBox does not serve it.
    #[test]
    fn a_trailing_slash_on_the_base_is_absorbed() {
        let client = Client::new("http://127.0.0.1:8081/", "");
        assert_eq!(client.base(), "http://127.0.0.1:8081");
        assert_eq!(client.url_for("status/"), "http://127.0.0.1:8081/api/status/");
    }

    /// Construction sends nothing, so a client for an address with no NetBox
    /// behind it is still constructible. Every failure belongs to a request.
    #[test]
    fn a_client_with_no_token_is_built_rather_than_refused() {
        let client = Client::new(DEFAULT_BASE, "");
        assert!(!client.has_token());
        assert_eq!(client.base(), DEFAULT_BASE);
    }

    /// The distinction the enum exists for: a refusal is not an outage. If
    /// this collapses, a missing token starts reading as a dead stack and the
    /// advice printed with it sends somebody to restart a healthy container.
    #[test]
    fn a_refusal_is_not_an_outage() {
        let refused = Error::Refused("403".into());
        let down = Error::Unreachable("connection refused".into());
        let broken = Error::Failed("500".into());
        assert!(refused.is_credential());
        assert!(!down.is_credential());
        assert!(!broken.is_credential());
        assert_eq!(refused.why(), "403");
    }

    /// A long body does not become a log line nobody can read past.
    #[test]
    fn a_long_body_is_clipped() {
        let long = "x".repeat(5_000);
        assert!(clip(&long).chars().count() <= 401);
        assert_eq!(clip("  short  "), "short");
    }
}
