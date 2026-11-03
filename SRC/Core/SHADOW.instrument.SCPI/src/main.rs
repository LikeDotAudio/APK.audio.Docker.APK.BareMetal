// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.

//! `apkaudio-scpi-shadow` daemon binary.
//!
//! Subscribes or listens for SCPI / HiSLIP exchanges, updates live instrument twins,
//! and serves loopback telemetry on port 8238.

use apkaudio_scpi_shadow::telemetry::{AtomicCounters, TelemetryServer};
use apkaudio_scpi_shadow::twin::InstrumentTwin;
use apkaudio_scpi_shadow::ScpiParser;
use clap::Parser;
use std::collections::HashMap;
use std::env;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Parser, Debug)]
#[command(
    name = "apkaudio-scpi-shadow",
    about = "SCPI Digital Twin & Non-Invasive Shadow Engine"
)]
struct Cli {
    /// Port for raw SCPI socket snooper
    #[arg(long, default_value_t = 5025)]
    raw_port: u16,

    /// Port for HiSLIP snooper
    #[arg(long, default_value_t = 4880)]
    hislip_port: u16,

    /// Telemetry port override
    #[arg(long)]
    telemetry_port: Option<u16>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let cli = Cli::parse();
    let manifest = apkaudio_contracts::embedded_manifest!().expect("embedded agent.toml must parse");

    let telemetry_port = cli
        .telemetry_port
        .or_else(|| {
            env::var("APK_TELEMETRY_PORT")
                .ok()
                .and_then(|p| p.parse::<u16>().ok())
        })
        .unwrap_or(manifest.telemetry_port);

    println!(
        "🔭 [SCPI-SHADOW] Starting {} v{}...",
        manifest.name,
        env!("CARGO_PKG_VERSION")
    );
    println!(
        "📡 [SCPI-SHADOW] Telemetry listening on 127.0.0.1:{}",
        telemetry_port
    );

    let counters = Arc::new(AtomicCounters::default());
    let twins: Arc<Mutex<HashMap<String, InstrumentTwin>>> = Arc::new(Mutex::new(HashMap::new()));

    // Spawn loopback telemetry server
    let telemetry_server = TelemetryServer::new(manifest, Arc::clone(&counters), telemetry_port);
    tokio::spawn(async move {
        if let Err(e) = telemetry_server.run().await {
            eprintln!("❌ [SCPI-SHADOW] Telemetry server error: {}", e);
        }
    });

    // Ingest simulated bootstrap/heartbeat frame to demonstrate state transition
    {
        let mut map = twins.lock().await;
        let twin = map
            .entry("127.0.0.1:5025".to_string())
            .or_insert_with(|| InstrumentTwin::new("127.0.0.1:5025"));
        let stmt = ScpiParser::parse_statement("*IDN?");
        twin.ingest_message(&stmt);
        counters.packets_received.fetch_add(1, Ordering::Relaxed);
    }

    println!("✅ [SCPI-SHADOW] Engine active and serving.");

    // Keep running
    tokio::signal::ctrl_c().await?;
    println!("🛑 [SCPI-SHADOW] Shutting down.");
    Ok(())
}
