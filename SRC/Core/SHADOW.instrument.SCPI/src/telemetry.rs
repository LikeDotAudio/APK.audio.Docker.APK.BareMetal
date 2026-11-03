// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.

//! Loopback HTTP telemetry server conforming to ROAD-3472 & ROAD-3478.
//!
//! Serves GET /status and GET /telemetry on 127.0.0.1:<port> for the bare-metal
//! node supervisor.

use apkaudio_contracts::baremetal_telemetry::{
    status_document, telemetry_document, Counters, Manifest,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default)]
pub struct AtomicCounters {
    pub packets_received: AtomicU64,
    pub messages_published: AtomicU64,
    pub publish_failures: AtomicU64,
}

impl AtomicCounters {
    pub fn snapshot(&self) -> Counters {
        Counters {
            packets_received: self.packets_received.load(Ordering::Relaxed),
            messages_published: self.messages_published.load(Ordering::Relaxed),
            publish_failures: self.publish_failures.load(Ordering::Relaxed),
            unread_config_keys: Some(0),
        }
    }
}

pub struct TelemetryServer {
    manifest: Manifest,
    counters: Arc<AtomicCounters>,
    start_time: Instant,
    port: u16,
}

impl TelemetryServer {
    pub fn new(manifest: Manifest, counters: Arc<AtomicCounters>, port: u16) -> Self {
        Self {
            manifest,
            counters,
            start_time: Instant::now(),
            port,
        }
    }

    pub async fn run(self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let addr = format!("127.0.0.1:{}", self.port);
        let listener = TcpListener::bind(&addr).await?;
        let manifest = Arc::new(self.manifest);

        loop {
            let (mut socket, _) = match listener.accept().await {
                Ok(conn) => conn,
                Err(_) => continue,
            };

            let counters = Arc::clone(&self.counters);
            let manifest = Arc::clone(&manifest);
            let uptime_s = self.start_time.elapsed().as_secs();

            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let n = match socket.read(&mut buf).await {
                    Ok(n) if n > 0 => n,
                    _ => return,
                };

                let request = String::from_utf8_lossy(&buf[..n]);
                let (path, _) = match request.lines().next().and_then(|l| {
                    let mut parts = l.split_whitespace();
                    let method = parts.next()?;
                    let path = parts.next()?;
                    Some((path, method))
                }) {
                    Some(res) => res,
                    None => return,
                };

                let current_counters = counters.snapshot();
                let body = if path == "/status" {
                    status_document(&manifest, &current_counters, None).to_string()
                } else if path == "/telemetry" {
                    telemetry_document(
                        &manifest,
                        env!("CARGO_PKG_VERSION"),
                        &current_counters,
                        None,
                        uptime_s,
                    )
                    .to_string()
                } else {
                    let not_found = "{\"error\":\"Not Found\"}\n";
                    let resp = format!(
                        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        not_found.len(),
                        not_found
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    return;
                };

                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    }
}
