// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// oaStand_Alone_Utilities/Methods/oaLogAligner_rs/main.rs
// Author: Anthony Peter Kuzub (via Gemini)
// Version: 20260413.0010.1
//
// Description: High-performance log realignment utility. Ingests fragmented 
// log files from multiple subsystems, extracts UTP timestamps via regex, 
// and performs a stable sort to reconstruct a chronologically accurate 
// system-wide forensic trace.
//
// ⚠️ THIS FILE IS NOT BUILT BY ANYTHING, measured 2026-09-11 with
// `cargo metadata --no-deps` against Core/Cargo.toml: oaRustCore declares
// exactly two targets, the `cdylib`/`rlib` lib and the build script. There is no
// `[[bin]]` section, `clap` is not in [dependencies], and cargo's binary
// auto-discovery looks at `src/bin/`, not here — so this main() cannot compile
// as part of the crate and does not ship.
// THE LIVE CODE IS `mod.rs` BESIDE IT: a pyo3 class registered at lib.rs:89 and
// :182 as `oaLogAligner_rs`, whose `realign(input_dir, output_file)` takes its
// destination from the Python caller and so has no default to get wrong.
// This file is kept and corrected rather than deleted because it is the only
// CLI surface the utility has ever had. Wiring it up means adding `clap` and a
// `[[bin]]` target; until then, treat edits here as edits to a draft.

use clap::Parser;
use regex::Regex;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use walkdir::WalkDir;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Directory containing .log files
    #[arg(short, long)]
    dir: PathBuf,

    /// Output file name. Defaults into the LOGS lane — see default_output().
    #[arg(short, long)]
    output: Option<PathBuf>,
}

// ============================================================================
// WHERE AN UNFLAGGED RUN WRITES.
// It used to be `default_value = "realigned_logs.log"` — a bare name, therefore
// the CURRENT DIRECTORY, therefore wherever the caller happened to be standing.
// That is the same shape that put two stray Ember logs in the checkout root
// (found 2026-09-10, moved 2026-09-11), and APK.audio now keeps application log
// FILES in one lane: `APK:Documentation/LOGS/<writer>/`. See that lane's
// INDEX.md for the rule.
// $APKAUDIO_REPO is how the ecosystem spells the checkout root and is what
// Server:Ember's logger resolves against too. Unset — a copy of this binary run
// from outside the ecosystem environment — falls back to the old relative name,
// because inventing an absolute path on somebody else's machine is worse than
// writing where they stood.
// AN EXPLICIT `--output` ALWAYS WINS. This is a default, not a policy.
// ============================================================================
fn default_output() -> PathBuf {
    match std::env::var_os("APKAUDIO_REPO") {
        Some(repo) if !repo.is_empty() => {
            let mut path = PathBuf::from(repo);
            path.push("APK:Documentation/LOGS/log-aligner");
            path.push("realigned_logs.log");
            path
        }
        _ => PathBuf::from("realigned_logs.log"),
    }
}

struct LogLine {
    timestamp: f64,
    content: String,
}

// Inline comment: Logic for main
fn main() -> io::Result<()> {
    let args = Args::parse();
    
    // The standardized APK.audio log pattern uses a leading float timestamp (UTP).
    // We only capture the timestamp here as it is the primary sort key.
    let log_pattern = Regex::new(r"^(?P<timestamp>\d+\.\d+)\s+\|\s+").unwrap();

    let mut all_log_lines: Vec<LogLine> = Vec::new();

    println!("📡📥📥 [INBOUND] Scanning directory: {:?}", args.dir);

    for entry in WalkDir::new(&args.dir).max_depth(1) {
        let entry = entry?;
        // Only process .log files to avoid ingesting binary artifacts or reports.
        if entry.path().extension().and_then(|s| s.to_str()) == Some("log") {
            let file = File::open(entry.path())?;
            let reader = BufReader::new(file);

            for line in reader.lines() {
                let line = line?;
                if line.is_empty() {
                    continue;
                }

                if let Some(caps) = log_pattern.captures(&line) {
                    if let Ok(timestamp) = caps["timestamp"].parse::<f64>() {
                        all_log_lines.push(LogLine {
                            timestamp: timestamp,
                            content: line,
                        });
                    }
                }
            }
        }
    }

    println!("📡 [PROCESS] Sorting {} log lines...", all_log_lines.len());
    // Stable sort by timestamp reconstructs the system-wide event timeline.
    all_log_lines.sort_by(|a, b| a.timestamp.partial_cmp(&b.timestamp).unwrap_or(std::cmp::Ordering::Equal));

    // The lane directory may not exist yet on a fresh checkout — LOGS carries
    // only its INDEX.md, everything else in it being `*.log` and untracked.
    let output = args.output.clone().unwrap_or_else(default_output);
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    println!("📡📤📤 [OUTBOUND] Writing to: {:?}", output);
    let out_file = File::create(&output)?;
    let mut writer = BufWriter::new(out_file);

    for log_line in all_log_lines {
        writer.write_all(log_line.content.as_bytes())?;
        writer.write_all(b"\n")?;
    }
    
    writer.flush()?;
    println!("📡 Successfully realigned logs.");

    Ok(())
}
