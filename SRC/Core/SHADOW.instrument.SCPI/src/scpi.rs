// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.

//! Standard Commands for Programmable Instruments (SCPI) grammar and decomposition.
//!
//! Complies with IEEE 488.2 and SCPI-1999 standard specifications.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScpiMessage {
    /// IEEE 488.2 Common Command (e.g., `*IDN?`, `*RST`, `*OPC?`)
    IeeeCommon {
        command: String,
        is_query: bool,
        argument: Option<String>,
    },
    /// Hierarchical Subsystem Command or Query (e.g., `:SENS:FREQ:CENT 1.5GHz`)
    Subsystem {
        path: Vec<String>,
        normalized_path: String,
        is_query: bool,
        argument: Option<String>,
    },
    /// Raw unparsed or empty statement
    Raw(String),
}

pub struct ScpiParser;

impl ScpiParser {
    /// Splits an incoming ASCII stream into individual SCPI statements separated by `;`.
    pub fn split_statements(input: &str) -> Vec<&str> {
        input
            .split(';')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Parses a single SCPI statement into a structured `ScpiMessage`.
    pub fn parse_statement(statement: &str) -> ScpiMessage {
        let trimmed = statement.trim();
        if trimmed.is_empty() {
            return ScpiMessage::Raw(String::new());
        }

        // IEEE 488.2 Common Commands start with '*'
        if trimmed.starts_with('*') {
            return Self::parse_ieee_common(trimmed);
        }

        Self::parse_subsystem(trimmed)
    }

    fn parse_ieee_common(cmd: &str) -> ScpiMessage {
        let mut parts = cmd.split_whitespace();
        let head = parts.next().unwrap_or(cmd);
        let arg = parts.collect::<Vec<&str>>().join(" ");
        let is_query = head.ends_with('?');
        let command_name = head.trim_end_matches('?').to_uppercase();

        ScpiMessage::IeeeCommon {
            command: command_name,
            is_query,
            argument: if arg.is_empty() { None } else { Some(arg) },
        }
    }

    fn parse_subsystem(cmd: &str) -> ScpiMessage {
        let mut parts = cmd.split_whitespace();
        let head = parts.next().unwrap_or(cmd);
        let arg = parts.collect::<Vec<&str>>().join(" ");
        let is_query = head.ends_with('?');
        let path_str = head.trim_end_matches('?').trim_start_matches(':');

        let path_segments: Vec<String> = path_str
            .split(':')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_uppercase())
            .collect();

        let normalized = path_segments.join(":");

        ScpiMessage::Subsystem {
            path: path_segments,
            normalized_path: normalized,
            is_query,
            argument: if arg.is_empty() { None } else { Some(arg) },
        }
    }

    /// Parses common engineering units into standard SI floats (Hz, V, A, s).
    pub fn parse_si_unit(val: &str) -> Option<f64> {
        let cleaned = val.trim();
        if cleaned.is_empty() {
            return None;
        }

        // Separate numeric value from unit suffix
        let num_end = cleaned
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E'))
            .unwrap_or(cleaned.len());

        let (num_part, unit_part) = cleaned.split_at(num_end);
        let base_num: f64 = num_part.trim().parse().ok()?;
        let unit = unit_part.trim().to_uppercase();

        let multiplier = if unit.starts_with("GHZ") {
            1e9
        } else if unit.starts_with("MHZ") {
            1e6
        } else if unit.starts_with("KHZ") {
            1e3
        } else if unit.starts_with("MV") || unit.starts_with("MA") || unit.starts_with("MS") {
            1e-3
        } else if unit.starts_with("UV") || unit.starts_with("UA") || unit.starts_with("US") {
            1e-6
        } else if unit.starts_with("NV") || unit.starts_with("NA") || unit.starts_with("NS") {
            1e-9
        } else {
            1.0
        };

        Some(base_num * multiplier)
    }
}
