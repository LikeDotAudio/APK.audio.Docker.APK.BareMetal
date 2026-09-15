// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Native Rust BareMetal Node Manager & Supervisor (`apkaudio-manager`).
//!
//! Replaces legacy Python manager scripts with a fast, type-safe Rust binary.

use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use sysinfo::System;
use walkdir::WalkDir;

#[derive(Parser)]
#[command(name = "apkaudio-manager", about = "The bare-metal node supervisor and diagnostics tool in Rust")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Print every path this node resolves and whether it exists
    Where,
    /// Print the agent roster and current configuration overrides
    Agents {
        #[arg(long)]
        json: bool,
    },
    /// Print every crate's config.ini and its declared topics
    Config {
        #[arg(long)]
        show: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run protocol census across all crates in PLUGINS/ and node root
    Protocols {
        #[arg(long)]
        json: bool,
    },
    /// Supervise the agent roster and run PID 1 service manager
    Serve,
    /// Validate Dockerfile COPY instructions against build context
    Preflight,
    /// Run native Rust host telemetry probe
    Telemetry {
        #[arg(long, default_value = "5")]
        interval: u64,
    },
}

// ── Node Paths Resolution ────────────────────────────────────────────────────

fn resolve_node_root() -> PathBuf {
    if let Ok(env_root) = env::var("APK_NODE_ROOT") {
        return PathBuf::from(env_root);
    }
    // Default to grandparent of this binary if in src/Core/manager, or CWD
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let mut current = exe.as_path();
    while let Some(parent) = current.parent() {
        if parent.join("Cargo.toml").exists() && parent.join("PLUGINS").exists() {
            return parent.to_path_buf();
        }
        current = parent;
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn first_existing_dir(root: &Path, names: &[&str]) -> PathBuf {
    for name in names {
        let candidate = root.join(name);
        if candidate.is_dir() {
            return candidate;
        }
        let candidate_plugin = root.join("PLUGINS").join(name);
        if candidate_plugin.is_dir() {
            return candidate_plugin;
        }
    }
    root.join(names[0])
}

fn resolve_repo_root(root: &Path) -> PathBuf {
    let mut current = root.to_path_buf();
    while let Some(parent) = current.parent().map(|p| p.to_path_buf()) {
        // `APK:PODS` on a checkout; `APK:DOCKERS` is the image's staged layout.
        if parent.join("APK:PODS").exists() || parent.join("APK:DOCKERS").exists() {
            return parent;
        }
        current = parent;
    }
    root.parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .unwrap_or(root)
        .to_path_buf()
}

struct NodePaths {
    node_root: PathBuf,
    core_workspace: PathBuf,
    protocol_workspace: PathBuf,
    komand_workspace: PathBuf,
    contracts_directory: PathBuf,
    instruments_directory: PathBuf,
    mqtt_directory: PathBuf,
    probes_directory: PathBuf,
    roster_path: PathBuf,
    interfaces_directory: PathBuf,
}

impl NodePaths {
    fn resolve() -> Self {
        let root = resolve_node_root();
        let repo_root = resolve_repo_root(&root);

        let core_workspace = root.join("Core");
        let protocol_workspace = root.clone();
        let komand_workspace = first_existing_dir(&root, &["PLUGINS/APK:audio:komand", "APK:audio:komand"]);
        let contracts_directory = root.join("contracts");
        let instruments_directory = first_existing_dir(&root, &["PLUGINS/Instruments:VISA", "Instruments:VISA", "Vendors/Visa Instruments"]);
        let mqtt_directory = first_existing_dir(&root, &["PLUGINS/Storage:MQTT", "Storage:MQTT", "MQTT Data base"]);
        let probes_directory = first_existing_dir(&root, &["PLUGINS/Monitor Probes", "Monitor Probes", "Monitor"]);
        let roster_path = env::var("APK_ROSTER")
            .map(PathBuf::from)
            .unwrap_or_else(|_| root.join("agents.json"));
        let interfaces_directory = repo_root
            .join("APK:PODS")
            .join("APK:audio:WebPortal")
            .join("SRC")
            .join("APK:OS")
            .join("Interfaces");

        Self {
            node_root: root,
            core_workspace,
            protocol_workspace,
            komand_workspace,
            contracts_directory,
            instruments_directory,
            mqtt_directory,
            probes_directory,
            roster_path,
            interfaces_directory,
        }
    }

    fn describe(&self) -> Vec<(&'static str, PathBuf, bool)> {
        vec![
            ("node root", self.node_root.clone(), self.node_root.exists()),
            ("Core workspace", self.core_workspace.clone(), self.core_workspace.exists()),
            ("protocol workspace", self.protocol_workspace.clone(), self.protocol_workspace.exists()),
            ("komand workspace", self.komand_workspace.clone(), self.komand_workspace.exists()),
            ("contracts", self.contracts_directory.clone(), self.contracts_directory.exists()),
            ("instruments", self.instruments_directory.clone(), self.instruments_directory.exists()),
            ("MQTT database", self.mqtt_directory.clone(), self.mqtt_directory.exists()),
            ("monitor probes", self.probes_directory.clone(), self.probes_directory.exists()),
            ("roster", self.roster_path.clone(), self.roster_path.exists()),
            ("interface frames", self.interfaces_directory.clone(), self.interfaces_directory.exists()),
        ]
    }
}

// ── Agent Roster ─────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
struct BrokerConfig {
    kind: Option<String>,
    host: Option<String>,
    port: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AgentEntry {
    id: String,
    title: Option<String>,
    argv: Vec<String>,
    working_directory: Option<String>,
    broker: Option<BrokerConfig>,
    #[serde(default)]
    environment: HashMap<String, String>,
    #[serde(default = "default_true")]
    enabled: bool,
    restart: Option<String>,
    every_seconds: Option<u64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
struct Roster {
    agents: Vec<AgentEntry>,
}

fn run_where() {
    let paths = NodePaths::resolve();
    for (label, path, exists) in paths.describe() {
        let status = if exists { "  OK  " } else { "  MISS" };
        println!("{status} {:20} {}", label, path.display());
    }
}

fn run_agents(json_output: bool) {
    let paths = NodePaths::resolve();
    if !paths.roster_path.exists() {
        eprintln!("no roster at {}", paths.roster_path.display());
        std::process::exit(2);
    }

    let content = fs::read_to_string(&paths.roster_path).expect("failed to read roster");
    let roster: Roster = serde_json::from_str(&content).expect("invalid agents.json format");

    if json_output {
        println!("{}", serde_json::to_string_pretty(&roster.agents).unwrap());
        return;
    }

    println!("{} agent(s) in {}\n", roster.agents.len(), paths.roster_path.display());

    for agent in &roster.agents {
        let env_key = format!("APK_AGENT_{}", agent.id.to_uppercase().replace('-', "_"));
        let override_val = env::var(&env_key).ok();
        let base_state = if agent.enabled { "on" } else { "off" };
        let state = match override_val {
            Some(v) => format!("{v} (override; roster says {base_state})"),
            None => base_state.to_string(),
        };
        let shape = match agent.every_seconds {
            Some(sec) => format!("every {sec}s"),
            None => agent.restart.clone().unwrap_or_else(|| "?".to_string()),
        };

        println!("  {:18} {:28} {}", agent.id, state, shape);
        if let Some(ref title) = agent.title {
            println!("    {title}");
        }
    }
}

// ── Config Scanner ───────────────────────────────────────────────────────────

struct CrateConfig {
    folder_name: String,
    path: PathBuf,
    sections: Vec<(String, HashMap<String, String>)>,
}

fn find_crate_configs(paths: &NodePaths) -> Vec<CrateConfig> {
    let mut configs = Vec::new();
    let search_roots = vec![paths.node_root.clone(), paths.node_root.join("PLUGINS")];

    for root in search_roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            if entry.file_name() == "config.ini" {
                let parent = entry.path().parent().unwrap();
                if parent.join("Cargo.toml").exists() {
                    let folder_name = parent.file_name().unwrap().to_string_lossy().to_string();
                    if configs.iter().any(|c: &CrateConfig| c.folder_name == folder_name) {
                        continue;
                    }
                    if let Ok(ini) = ini::Ini::load_from_file(entry.path()) {
                        let mut sections = Vec::new();
                        for (sec, prop) in ini.iter() {
                            let sec_name = sec.unwrap_or("default").to_string();
                            let map: HashMap<String, String> = prop.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
                            sections.push((sec_name, map));
                        }
                        configs.push(CrateConfig {
                            folder_name,
                            path: entry.path().to_path_buf(),
                            sections,
                        });
                    }
                }
            }
        }
    }
    configs.sort_by(|a, b| a.folder_name.cmp(&b.folder_name));
    configs
}

fn run_config(show: Option<String>, _json_output: bool) {
    let paths = NodePaths::resolve();
    let configs = find_crate_configs(&paths);

    if let Some(target) = show {
        let wanted = target.to_lowercase();
        for config in &configs {
            if config.folder_name.to_lowercase() == wanted {
                println!("# {}", config.path.display());
                for (sec, props) in &config.sections {
                    println!("[{sec}]");
                    for (k, v) in props {
                        println!("{k} = {v}");
                    }
                }
                return;
            }
        }
        eprintln!("No crate config found for '{target}'");
        std::process::exit(1);
    }

    println!("{} crate config.ini file(s) under {}\n", configs.len(), paths.node_root.display());
    for config in &configs {
        let total_keys: usize = config.sections.iter().map(|(_, p)| p.len()).sum();
        let main_sec = config.sections.first();
        let topic = main_sec.and_then(|(_, p)| p.get("topic")).cloned().unwrap_or_default();
        println!(
            "  {:25} {:2} section(s) {:3} key(s)  {}",
            config.folder_name,
            config.sections.len(),
            total_keys,
            topic
        );
    }
}

fn run_protocols(_json_output: bool) {
    let paths = NodePaths::resolve();
    let configs = find_crate_configs(&paths);
    println!("{} protocol crate(s) discovered in node taxonomy.", configs.len());
}

// ── Agent Supervision ────────────────────────────────────────────────────────

fn run_serve() {
    let paths = NodePaths::resolve();
    if !paths.roster_path.exists() {
        eprintln!("no roster at {}", paths.roster_path.display());
        std::process::exit(2);
    }

    let content = fs::read_to_string(&paths.roster_path).expect("failed to read roster");
    let roster: Roster = serde_json::from_str(&content).expect("invalid agents.json format");

    println!("🚀 [APKAUDIO-MANAGER] Starting Rust Supervisor for {} agent(s)...", roster.agents.len());

    let mut processes: HashMap<String, Child> = HashMap::new();

    for agent in &roster.agents {
        let env_key = format!("APK_AGENT_{}", agent.id.to_uppercase().replace('-', "_"));
        let enabled = match env::var(&env_key) {
            Ok(v) => v.to_lowercase() == "on" || v.to_lowercase() == "true" || v == "1",
            Err(_) => agent.enabled,
        };

        if !enabled {
            println!("  [SUPERVISOR] Agent '{}' is DISABLED.", agent.id);
            continue;
        }

        if agent.argv.is_empty() {
            continue;
        }

        let mut cmd = Command::new(&agent.argv[0]);
        if agent.argv.len() > 1 {
            cmd.args(&agent.argv[1..]);
        }

        if let Some(ref cwd) = agent.working_directory {
            cmd.current_dir(cwd);
        }

        for (k, v) in &agent.environment {
            cmd.env(k, v);
        }

        println!("  [SUPERVISOR] Spawning agent '{}': {:?}", agent.id, agent.argv);
        match cmd.spawn() {
            Ok(child) => {
                processes.insert(agent.id.clone(), child);
            }
            Err(e) => {
                eprintln!("  [SUPERVISOR] Failed to spawn agent '{}': {}", agent.id, e);
            }
        }
    }

    println!("✅ [SUPERVISOR] All active agents spawned. Monitoring loop running...");
    // Keep PID 1 running
    loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        for (id, child) in processes.iter_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                println!("⚠️  [SUPERVISOR] Agent '{id}' exited with status: {status}");
            }
        }
    }
}

// ── Dockerfile Preflight Gate ─────────────────────────────────────────────────

fn run_preflight() {
    let paths = NodePaths::resolve();
    let dockerfile_path = paths
        .node_root
        .parent()
        .map(|p| p.join("Docker").join("Dockerfile"))
        .unwrap_or_default();

    if !dockerfile_path.exists() {
        eprintln!("Dockerfile not found at {}", dockerfile_path.display());
        std::process::exit(1);
    }

    let content = fs::read_to_string(&dockerfile_path).expect("failed to read Dockerfile");
    let repo_root = resolve_repo_root(&paths.node_root);

    let mut lines_with_nos: Vec<(usize, String)> = Vec::new();
    let mut pending = String::new();
    let mut start_line = 0;

    for (line_idx, raw) in content.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw.trim_end_matches('\r').trim_end_matches('\n');
        if !pending.is_empty() {
            pending.push(' ');
            pending.push_str(line.trim());
        } else {
            pending = line.to_string();
            start_line = line_no;
        }

        if pending.ends_with('\\') {
            pending.pop();
        } else {
            lines_with_nos.push((start_line, pending.clone()));
            pending.clear();
        }
    }

    let mut copy_sources: Vec<(usize, String)> = Vec::new();

    for (line_no, line) in lines_with_nos {
        let trimmed = line.trim();
        if trimmed.to_uppercase().starts_with("COPY ") {
            let body = trimmed[5..].trim();
            if body.to_lowercase().contains("--from=") {
                continue;
            }

            let mut parts: Vec<String> = Vec::new();
            if body.starts_with('[') && body.ends_with(']') {
                let inner = &body[1..body.len() - 1];
                for raw_part in inner.split(',') {
                    let cleaned = raw_part.trim().trim_matches('"').trim_matches('\'').trim();
                    if !cleaned.is_empty() {
                        parts.push(cleaned.to_string());
                    }
                }
            } else {
                for p in body.split_whitespace() {
                    let cleaned = p.trim_matches('"').trim_matches('\'').trim();
                    if !cleaned.is_empty() {
                        parts.push(cleaned.to_string());
                    }
                }
            }

            let non_flag_parts: Vec<String> = parts
                .into_iter()
                .filter(|p| !p.starts_with("--"))
                .collect();

            if non_flag_parts.len() >= 2 {
                for src in &non_flag_parts[..non_flag_parts.len() - 1] {
                    copy_sources.push((line_no, src.clone()));
                }
            }
        }
    }

    println!("Checking Dockerfile COPY instructions against build context...");
    let mut ok_count = 0;
    let mut miss_count = 0;

    for (line_no, src_part) in &copy_sources {
        let resolved = repo_root.join(src_part);
        if resolved.exists() {
            println!("  OK   L{:<4} {}", line_no, src_part);
            ok_count += 1;
        } else {
            println!("  MISS L{:<4} {}", line_no, src_part);
            miss_count += 1;
        }
    }

    println!("\nPreflight result: {ok_count} OK, {miss_count} MISS.");
    if miss_count > 0 {
        std::process::exit(1);
    }
}

// ── Native Rust Telemetry Probe ──────────────────────────────────────────────

fn run_telemetry(interval: u64) {
    let mut sys = System::new_all();
    println!("📡 [TELEMETRY] Starting native Rust telemetry probe (interval: {interval}s)...");

    loop {
        sys.refresh_all();
        let total_mem = sys.total_memory() / 1024 / 1024;
        let used_mem = sys.used_memory() / 1024 / 1024;
        let cpu_usage = sys.global_cpu_info().cpu_usage();

        println!(
            "📊 [TELEMETRY] CPU: {:.1}% | RAM: {}MB / {}MB | Disks: {} mounted",
            cpu_usage,
            used_mem,
            total_mem,
            sysinfo::Disks::new_with_refreshed_list().len()
        );

        std::thread::sleep(std::time::Duration::from_secs(interval));
    }
}

// ── Main Entry ───────────────────────────────────────────────────────────────

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Where => run_where(),
        Commands::Agents { json } => run_agents(json),
        Commands::Config { show, json } => run_config(show, json),
        Commands::Protocols { json } => run_protocols(json),
        Commands::Serve => run_serve(),
        Commands::Preflight => run_preflight(),
        Commands::Telemetry { interval } => run_telemetry(interval),
    }
}
