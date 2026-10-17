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
    /// Run protocol census across all crates in the pod's module stacks and node root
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
    // The node is the directory holding `Core/Cargo.toml` and the roster. It was
    // "a `Cargo.toml` beside a `PLUGINS/`", and `PLUGINS/` dissolved when every
    // plugin became its own repository in the pod — so no ancestor matched and
    // this answered the working directory. Searched from this binary, then from
    // the crate it was compiled out of (a cargo target dir is rarely under the
    // node), then the working directory.
    let is_node = |dir: &Path| dir.join("Core").join("Cargo.toml").is_file() && dir.join("agents.json").is_file();
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let compiled = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for start in [exe.as_path(), compiled.as_path()] {
        let mut current = Some(start);
        while let Some(candidate) = current {
            if is_node(candidate) {
                return candidate.to_path_buf();
            }
            current = candidate.parent();
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// The pod the node sits in on a checkout — `<pod>/APK:BareMetal/SRC` — when it
/// holds a module stack; `None` in the image, where two above the node is `/`.
fn resolve_pod_root(root: &Path) -> Option<PathBuf> {
    let pod = root.parent()?.parent()?;
    let entries = fs::read_dir(pod).ok()?;
    entries
        .flatten()
        .any(|entry| entry.file_name().to_str().is_some_and(is_module_stack))
        .then(|| pod.to_path_buf())
}

/// `APK:plugin:DANTE` / `APK:lib:MQTT`: a stack whose `SRC/` may hold a module.
fn is_module_stack(name: &str) -> bool {
    let mut parts = name.splitn(3, ':');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some("APK"), Some(plane), Some(token))
            if (plane.eq_ignore_ascii_case("plugin") || plane.eq_ignore_ascii_case("lib")) && !token.is_empty()
    )
}

fn first_existing_dir(root: &Path, names: &[&str]) -> PathBuf {
    let pod = resolve_pod_root(root);
    for name in names {
        let candidate = root.join(name);
        if candidate.is_dir() {
            return candidate;
        }
        let candidate_plugin = root.join("PLUGINS").join(name);
        if candidate_plugin.is_dir() {
            return candidate_plugin;
        }
        // Each stack is its own repository in the pod beside the node.
        if let Some(candidate_pod) = pod.as_ref().map(|pod| pod.join(name)) {
            if candidate_pod.is_dir() {
                return candidate_pod;
            }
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
        // The plugin workspace is the builder's repository in the pod since the
        // plugins became stacks; the node itself is the fallback.
        let protocol_workspace = resolve_pod_root(&root)
            .map(|pod| pod.join("APK:plugins:Build").join("SRC"))
            .filter(|build| build.join("Cargo.toml").is_file())
            .unwrap_or_else(|| root.clone());
        let komand_workspace = first_existing_dir(&root, &["PLUGINS/APK:audio:komand", "APK:audio:komand"]);
        let contracts_directory = root.join("contracts");
        let instruments_directory = first_existing_dir(&root, &["PLUGINS/Instruments:VISA", "Instruments:VISA", "APK:data:INSTRUMENTS/SRC", "Vendors/Visa Instruments"]);
        // The checkout keeps the agent in the databus pod; the image stages it as
        // `/app/BareMetal/Storage:MQTT`.
        let mut mqtt_directory = first_existing_dir(&root, &["PLUGINS/Storage:MQTT", "Storage:MQTT", "MQTT Data base"]);
        if let Some(databus) = resolve_pod_root(&root)
            .and_then(|pod| pod.parent().map(|pods| pods.join("POD.databus").join("DATABUS.agent.MQTT")))
            .filter(|agent| agent.is_dir() && !mqtt_directory.is_dir())
        {
            mqtt_directory = databus;
        }
        let probes_directory = first_existing_dir(&root, &["PLUGINS/Monitor Probes", "Monitor Probes", "APK:plugin:DESKTOP_MONITOR/SRC", "Monitor"]);
        let roster_path = env::var("APK_ROSTER")
            .map(PathBuf::from)
            .unwrap_or_else(|_| root.join("agents.json"));
        let interfaces_directory = repo_root
            .join("APK:PODS")
            .join("POD:APK")
            .join("APK:web:Frontend-Assets")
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
    let mut search_roots = vec![paths.node_root.clone(), paths.node_root.join("PLUGINS")];
    // Every module stack's `SRC/` in the pod, by name — not the whole pod, which
    // also holds the static site's Softapp repositories and every build output.
    if let Some(pod) = resolve_pod_root(&paths.node_root) {
        if let Ok(entries) = fs::read_dir(&pod) {
            let mut stacks: Vec<PathBuf> = entries
                .flatten()
                .filter(|entry| entry.file_name().to_str().is_some_and(is_module_stack))
                .map(|entry| entry.path().join("SRC"))
                .collect();
            stacks.sort();
            search_roots.extend(stacks);
        }
    }

    for root in search_roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(root)
            .into_iter()
            .filter_entry(|e| e.file_name().to_str().is_some_and(|n| n != "target" && !n.starts_with('.')))
            .filter_map(|e| e.ok())
        {
            if entry.file_name() == "config.ini" {
                let parent = entry.path().parent().unwrap();
                if parent.join("Cargo.toml").exists() {
                    // A stack's crate folder is `SRC/`; it is known by the stack's name.
                    let own = parent.file_name().unwrap().to_string_lossy().to_string();
                    let folder_name = if own == "SRC" {
                        parent.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or(own)
                    } else {
                        own
                    };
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
