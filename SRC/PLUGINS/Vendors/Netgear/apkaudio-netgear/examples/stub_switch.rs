// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! A Netgear M4350 that is not a Netgear M4350 — five endpoints and the `resp`
//! envelope, so the agent above can be graded with no switch on the bench.
//!
//! WHAT THIS OWNS. The five paths `netgear-agent` asks for in one tick —
//! `/api/v1/login`, `device_info`, `swcfg_ports_status`, `swcfg_poe` and
//! `neighbor` — each answered in the envelope `api.rs` verifies: a `resp`
//! object whose `respCode` is the verdict, and a `Session` token minted at
//! login and demanded by every read after it.
//!
//! WHY IT LIVES IN THE CRATE. It is the executable half of `api.rs`'s header.
//! That header states three facts about the M4350 that no caller should have
//! to know, and until this file existed all three were held only by prose and
//! by a switch on `10.201.100.0/24` that most checkouts cannot reach. A
//! fixture in a scratchpad proved them once, on 2026-09-06, and then was gone
//! — which is the whole of PLAN-392.01.
//!
//! WHY AN EXAMPLE AND NOT A `[[bin]]`. `netgear-cli`'s subcommand surface is a
//! contract with `APK:OS/netgear_switches.py` and `netgear-agent` is what a
//! bench starts; a fake switch standing beside them in the shipping binary set
//! is a thing somebody eventually runs by accident. `cargo run --example` is
//! the door a test harness comes through and a bench never does.
//!
//! A 200 IS NOT A SUCCESS, AND THAT IS WHAT THIS EXISTS TO SAY. A wrong
//! password is answered **HTTP 200** carrying `respCode: 1`. A caller that read
//! the status line alone would call that a successful login, which is the exact
//! defect `api.rs`'s `check_envelope` was written against — so the fixture has
//! to be able to commit it.
//!
//! IT SERVES, IT NEVER DECIDES. No state changes, no `post` path, no writes: the
//! agent under test holds no `post` and must not grow one, so a stub that
//! accepted one would be modelling a contract this tree does not have.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

/// The password the fixture accepts. Anything else is answered with the
/// envelope failure above, on a 200.
const DEFAULT_PASSWORD: &str = "stub-password";

/// Minted once per process rather than per login: the agent logs in once per
/// tick and every read after it must carry this exact string back.
const SESSION_TOKEN: &str = "stub-session-token-0123456789";

fn main() {
    let mut port: u16 = 0;
    let mut password = DEFAULT_PASSWORD.to_string();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => port = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--password" => password = args.next().unwrap_or_default(),
            "--help" | "-h" => {
                println!("stub_switch --port <n|0 for ephemeral> --password <secret>");
                return;
            }
            other => {
                eprintln!("stub_switch: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("stub_switch: cannot bind 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        }
    };

    // The bound port on stdout, flushed, because `--port 0` is how a harness
    // avoids racing a sibling session for a fixed number and it can only do
    // that if it is told what it got.
    let bound = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    println!("listening 127.0.0.1:{bound}");
    let _ = std::io::stdout().flush();

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let password = password.clone();
                // One thread per connection and every response closes it. ureq
                // pools connections, so a server that answered one request and
                // then sat on the socket would hang the second read of a tick.
                std::thread::spawn(move || serve(stream, &password));
            }
            Err(e) => eprintln!("stub_switch: accept failed: {e}"),
        }
    }
}

/// One request, one response, then the socket closes.
fn serve(mut stream: TcpStream, password: &str) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(clone) => clone,
        Err(_) => return,
    });

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.trim().is_empty() {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();

    let mut content_length = 0usize;
    let mut session = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim_end().to_string();
        if line.is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        } else if lower.starts_with("session:") {
            session = line[line.find(':').map(|i| i + 1).unwrap_or(0)..].trim().to_string();
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }
    let body = String::from_utf8_lossy(&body).to_string();

    // The query string is not part of the route. `swcfg_ports_status` and
    // `neighbor` are both asked for with paging arguments the agent chooses,
    // and a fixture that matched on the whole target would go 404 the day
    // somebody re-pages them.
    let path = target.split('?').next().unwrap_or("").to_string();

    let (status, payload) = route(&method, &path, &session, &body, password);
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// `(status line, body)`. Every failure that a real M4350 reports in the
/// envelope is reported in the envelope here, on a 200.
fn route(method: &str, path: &str, session: &str, body: &str, password: &str) -> (String, String) {
    if method == "POST" && path == "/api/v1/login" {
        // Substring rather than a JSON parse: this fixture carries no serde
        // dependency of its own, and the only question it has to answer about
        // the login body is whether the secret in it is the right one.
        let quoted = format!("\"{password}\"");
        return if body.contains(&quoted) {
            (
                "200 OK".to_string(),
                format!(
                    "{{\"resp\":{{\"status\":\"success\",\"respCode\":0,\"respMsg\":\"\"}},\
                      \"user\":{{\"session\":\"{SESSION_TOKEN}\"}}}}"
                ),
            )
        } else {
            (
                "200 OK".to_string(),
                "{\"resp\":{\"status\":\"failure\",\"respCode\":1,\"respMsg\":\"Invalid credentials\"}}"
                    .to_string(),
            )
        };
    }

    if method != "GET" {
        return (
            "200 OK".to_string(),
            "{\"resp\":{\"status\":\"failure\",\"respCode\":9,\"respMsg\":\"This fixture never writes\"}}"
                .to_string(),
        );
    }

    if session != SESSION_TOKEN {
        // 200 again. The token check is the second half of the same lesson as
        // the password check: the switch says no inside the envelope.
        return (
            "200 OK".to_string(),
            "{\"resp\":{\"status\":\"failure\",\"respCode\":2,\"respMsg\":\"Session expired\"}}"
                .to_string(),
        );
    }

    let ok = "\"resp\":{\"status\":\"success\",\"respCode\":0,\"respMsg\":\"\"}";
    match path {
        "/api/v1/device_info" => (
            "200 OK".to_string(),
            format!(
                "{{{ok},\"deviceInfo\":{{\"model\":\"M4350-44M4X4V\",\"serialNumber\":\"STUB0000001\",\
                  \"swVer\":\"14.0.6.19\",\"macAddr\":\"28:94:01:7C:04:94\",\"sysName\":\"stub-switch\",\
                  \"upTime\":\"1 days 02:03:04\"}}}}"
            ),
        ),
        "/api/v1/swcfg_ports_status" => (
            "200 OK".to_string(),
            format!(
                "{{{ok},\"swcfgPortStatus\":[\
                  {{\"portId\":\"1/0/1\",\"linkStatus\":\"Up\",\"speed\":\"10G Full\",\"portDesc\":\"stub uplink\"}},\
                  {{\"portId\":\"1/0/2\",\"linkStatus\":\"Down\",\"speed\":\"Auto\",\"portDesc\":\"\"}}\
                ]}}"
            ),
        ),
        "/api/v1/swcfg_poe" => (
            "200 OK".to_string(),
            format!(
                "{{{ok},\"swcfgPoe\":[\
                  {{\"portId\":\"1/0/1\",\"adminMode\":true,\"powerLimit\":30,\"outputPower\":6300}}\
                ]}}"
            ),
        ),
        "/api/v1/neighbor" => (
            "200 OK".to_string(),
            format!(
                "{{{ok},\"neighbor\":[\
                  {{\"localPort\":\"1/0/1\",\"chassisId\":\"28:94:01:7D:EA:01\",\"sysName\":\"stub-neighbour\"}}\
                ]}}"
            ),
        ),
        _ => (
            "404 Not Found".to_string(),
            "{\"resp\":{\"status\":\"failure\",\"respCode\":404,\"respMsg\":\"No such endpoint on this fixture\"}}"
                .to_string(),
        ),
    }
}
