mod api;

use clap::{Parser, Subcommand};
use std::process;

#[derive(Parser)]
#[command(name = "netgear-cli")]
#[command(about = "Netgear M4350 switch REST API client - outputs JSON")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Login and verify credentials
    Login {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get device info (model, firmware, fans, sensors, cpu, memory)
    DeviceInfo {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get port configuration
    Ports {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get port descriptions and detailed status
    PortStatus {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get neighbor table (LLDP + ARP MAC addresses)
    Neighbors {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get PoE port status
    Poe {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get LAG (Link Aggregation) configuration
    Lag {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get full running configuration (device + ports + poe + neighbors + lag)
    Config {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get VLAN definitions and policies
    Vlans {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Get QoS profiles and port assignments
    Qos {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// POST data to any API endpoint
    Set {
        #[arg(short = 'H', long)]
        host: String,
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
        /// API endpoint path (e.g. /api/v1/swcfg_port)
        #[arg(short, long)]
        endpoint: String,
        /// JSON body to send
        #[arg(short, long)]
        data: String,
    },
}

fn main() {
    let cli = Cli::parse();

    let result = match cli.command {
        Commands::Login { host, username, password } => run_login(&host, &username, &password),
        Commands::DeviceInfo { host, username, password } => run_device_info(&host, &username, &password),
        Commands::Ports { host, username, password } => run_ports(&host, &username, &password),
        Commands::PortStatus { host, username, password } => run_port_status(&host, &username, &password),
        Commands::Neighbors { host, username, password } => run_neighbors(&host, &username, &password),
        Commands::Poe { host, username, password } => run_poe(&host, &username, &password),
        Commands::Lag { host, username, password } => run_lag(&host, &username, &password),
        Commands::Config { host, username, password } => run_config(&host, &username, &password),
        Commands::Vlans { host, username, password } => run_vlans(&host, &username, &password),
        Commands::Qos { host, username, password } => run_qos(&host, &username, &password),
        Commands::Set { host, username, password, endpoint, data } => run_set(&host, &username, &password, &endpoint, &data),
    };

    if let Err(e) = result {
        eprintln!("{}", serde_json::json!({"error": e}));
        process::exit(1);
    }
}

fn print_json(value: &serde_json::Value) {
    println!("{}", serde_json::to_string_pretty(value).unwrap());
}

fn run_login(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&serde_json::json!({
        "status": "ok",
        "host": host,
        "authenticated": true,
        "token_preview": &client.token()[..std::cmp::min(16, client.token().len())]
    }));
    Ok(())
}

fn run_device_info(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&client.get("/api/v1/device_info")?);
    Ok(())
}

fn run_ports(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&client.get("/api/v1/swcfg_port")?);
    Ok(())
}

fn run_port_status(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&client.get("/api/v1/swcfg_ports_status?indexPage=1&pageSize=200")?);
    Ok(())
}

fn run_neighbors(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&client.get("/api/v1/neighbor?indexPage=1&pageSize=9999")?);
    Ok(())
}

fn run_poe(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&client.get("/api/v1/swcfg_poe")?);
    Ok(())
}

fn run_lag(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    print_json(&client.get("/api/v1/sw_lag_cfg")?);
    Ok(())
}

fn run_vlans(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    let networks = client.get("/api/v1/profile/list")?;
    let port_status = client.get("/api/v1/swcfg_ports_status?indexPage=1&pageSize=200")?;

    print_json(&serde_json::json!({
        "host": host,
        "networks": networks,
        "port_status": port_status
    }));
    Ok(())
}

fn run_qos(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    let profiles = client.get("/api/v1/profile")?;
    let networks = client.get("/api/v1/profile/list")?;
    let port_status = client.get("/api/v1/swcfg_ports_status?indexPage=1&pageSize=200")?;

    print_json(&serde_json::json!({
        "host": host,
        "profile_templates": profiles,
        "networks": networks,
        "port_status": port_status
    }));
    Ok(())
}

fn run_set(host: &str, username: &str, password: &str, endpoint: &str, data: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    let body: serde_json::Value = serde_json::from_str(data)
        .map_err(|e| format!("Invalid JSON data: {}", e))?;
    print_json(&client.post(endpoint, &body)?);
    Ok(())
}

fn run_config(host: &str, username: &str, password: &str) -> Result<(), String> {
    let client = api::Client::login(host, username, password)?;
    let device = client.get("/api/v1/device_info")?;
    let ports = client.get("/api/v1/swcfg_port")?;
    let port_status = client.get("/api/v1/swcfg_ports_status?indexPage=1&pageSize=200")?;
    let neighbors = client.get("/api/v1/neighbor?indexPage=1&pageSize=9999")?;
    let poe = client.get("/api/v1/swcfg_poe")?;
    let lag = client.get("/api/v1/sw_lag_cfg")?;

    print_json(&serde_json::json!({
        "host": host,
        "type": "full_config",
        "device_info": device,
        "port_config": ports,
        "port_status": port_status,
        "neighbors": neighbors,
        "poe_config": poe,
        "lag_config": lag
    }));
    Ok(())
}
