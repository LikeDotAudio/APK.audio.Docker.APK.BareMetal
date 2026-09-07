// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One authenticated session against one Netgear M4350, and nothing else.
//!
//! This module owns the three facts about the switch's REST API that no caller
//! should have to know: that a session begins with a POST to `/api/v1/login`,
//! that every later request carries the returned token in a `Session` header,
//! and that a 200 response is not a success -- the body wraps everything in a
//! `resp` envelope whose `respCode` is the real verdict. A caller that read the
//! HTTP status alone would treat "Invalid credentials" as a successful fetch.
//!
//! It does NOT own credentials, host discovery, retries or caching. A `Client`
//! is built for one command and dropped; the switch inventory lives in
//! `APK:Softapps/Networking/Switch/config/switches.json` and the password comes
//! in on argv from whoever launched the process.
//!
//! Transport is plain HTTP on port 80, because that is what the M4350 serves
//! its API on. The crate carries no TLS feature, so an `https://` host is not
//! reachable from here and fails loudly rather than downgrading.
//!
//! Two shapes come back from a write and both mean success: the usual envelope,
//! and an EMPTY BODY. `/api/v1/arp_table_flush` answers 200 with nothing at
//! all, and `post()` synthesizes a result for it rather than reporting a parse
//! failure on a request that worked.

use serde_json::Value;
use std::time::Duration;

/// How long one request may take once the socket is open. Fifteen seconds is
/// not politeness — a `config` command makes six of these back to back behind a
/// browser tab that is waiting, and server.py gives the whole process thirty.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// How long to wait for the switch to answer the SYN, and it is deliberately
/// far shorter than the read timeout above.
///
/// THESE ARE TWO DIFFERENT CLOCKS. `AgentBuilder::timeout` does not cover the
/// connect; ureq's own `timeout_connect` does, and it defaults to thirty
/// seconds — the entire budget server.py allows the process. So a switch that
/// is powered off spent that whole budget in `connect()` and came back as
/// "netgear-cli timed out after 30 seconds", which names the wrong thing
/// entirely: the CLI was fine, the switch was not there.
///
/// Five seconds, because a managed switch is on the same LAN as the bench. It
/// either answers the SYN in single-digit milliseconds or it is not reachable,
/// and there is no useful middle where waiting longer changes the answer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Client {
    http: ureq::Agent,
    base_url: String,
    token: String,
}

impl Client {
    pub fn login(host: &str, username: &str, password: &str) -> Result<Client, String> {
        let http = ureq::AgentBuilder::new()
            .timeout_connect(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build();

        let base_url = format!("http://{}", host);
        let login_url = format!("{}/api/v1/login", base_url);

        let body = serde_json::json!({
            "user": {
                "name": username,
                "password": password
            }
        });

        let data = read_body(
            http.post(&login_url)
                .set("Content-Type", "application/json")
                .set("Accept", "application/json")
                .send_json(&body),
            "/api/v1/login",
            host,
        )?;

        let data: Value = serde_json::from_str(&data)
            .map_err(|e| format!("Failed to parse login response: {}", e))?;

        check_envelope(&data, "/api/v1/login").map_err(|e| format!("Login failed: {}", e))?;

        let token = data["user"]["session"]
            .as_str()
            .ok_or("Login succeeded but no session token returned")?
            .to_string();

        Ok(Client {
            http,
            base_url,
            token,
        })
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        let url = format!("{}{}", self.base_url, path);

        let text = read_body(
            self.http
                .get(&url)
                .set("Session", &self.token)
                .set("Accept", "application/json")
                .call(),
            path,
            &self.base_url,
        )?;

        let data: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Failed to parse response from {}: {}", path, e))?;

        check_envelope(&data, path)?;
        Ok(data)
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let url = format!("{}{}", self.base_url, path);

        let text = read_body(
            self.http
                .post(&url)
                .set("Session", &self.token)
                .set("Content-Type", "application/json")
                .set("Accept", "application/json")
                .send_json(body),
            path,
            &self.base_url,
        )?;

        // An empty body is the ARP flush answering "done". Synthesized here so
        // the caller gets one shape back from every write.
        if text.trim().is_empty() {
            return Ok(serde_json::json!({
                "status": "ok",
                "httpStatus": 200,
                "endpoint": path
            }));
        }

        let data: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Failed to parse response from {}: {}", path, e))?;

        check_envelope(&data, path)?;
        Ok(data)
    }
}

/// The response body as text, whatever the HTTP status was.
///
/// A non-2xx is NOT turned into a bare status error: the switch puts its reason
/// in the body on a 4xx just as it does on a 200, and discarding that leaves the
/// caller holding "HTTP 401" when the switch actually said which of the username
/// and the password it did not like. Only a transport failure -- nothing
/// listening, DNS, timeout -- is reported as one.
fn read_body(
    result: Result<ureq::Response, ureq::Error>,
    path: &str,
    host: &str,
) -> Result<String, String> {
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(err) => return Err(format!("Failed to reach {} at {}: {}", path, host, err)),
    };

    response
        .into_string()
        .map_err(|e| format!("Failed to read response from {}: {}", path, e))
}

/// The `resp` envelope's verdict. `respCode` 0 is success; anything else — and
/// a missing envelope, which is what an HTML error page parses as — is not.
fn check_envelope(data: &Value, path: &str) -> Result<(), String> {
    let response_code = data["resp"]["respCode"].as_i64().unwrap_or(-1);
    if response_code != 0 {
        let message = data["resp"]["respMsg"].as_str().unwrap_or("Unknown error");
        return Err(format!("API error on {}: {}", path, message));
    }
    Ok(())
}
