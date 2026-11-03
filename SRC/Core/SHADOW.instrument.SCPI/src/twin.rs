// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.

//! Digital Twin State Engine for Bench Instruments.
//!
//! Maintains a non-invasive, live memory model of instrument parameters, active
//! operational modes, and safety output states without intrusive polling.

use crate::scpi::ScpiMessage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumentTwin {
    pub endpoint: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub active_mode: String,
    pub rf_power_output_enabled: bool,
    pub parameters: HashMap<String, String>,
    pub last_command: String,
    pub last_query: Option<String>,
    pub last_updated_epoch_ms: u64,
    pub packet_count: u64,
}

impl InstrumentTwin {
    pub fn new(endpoint: &str) -> Self {
        Self {
            endpoint: endpoint.to_string(),
            manufacturer: None,
            model: None,
            serial: None,
            firmware: None,
            active_mode: "IDLE_STANDBY".to_string(),
            rf_power_output_enabled: false,
            parameters: HashMap::new(),
            last_command: String::new(),
            last_query: None,
            last_updated_epoch_ms: now_ms(),
            packet_count: 0,
        }
    }

    /// Ingests a SCPI message and returns a `ShadowDelta` if parameters changed.
    pub fn ingest_message(&mut self, msg: &ScpiMessage) -> Option<ShadowDelta> {
        self.packet_count += 1;
        self.last_updated_epoch_ms = now_ms();
        let mut delta_params = HashMap::new();
        let prev_mode = self.active_mode.clone();
        let prev_output = self.rf_power_output_enabled;

        match msg {
            ScpiMessage::IeeeCommon {
                command,
                is_query,
                argument,
            } => {
                let formatted = if *is_query {
                    format!("{}?", command)
                } else {
                    command.clone()
                };

                if *is_query {
                    self.last_query = Some(formatted.clone());
                } else {
                    self.last_command = formatted.clone();
                }

                if command == "*RST" {
                    self.parameters.clear();
                    self.active_mode = "RESET_DEFAULT".to_string();
                    self.rf_power_output_enabled = false;
                } else if command == "*CLS" {
                    self.parameters.insert("STATUS:ERROR_QUEUE".to_string(), "CLEARED".to_string());
                    delta_params.insert("STATUS:ERROR_QUEUE".to_string(), "CLEARED".to_string());
                } else if command == "*IDN" && !*is_query {
                    if let Some(arg) = argument {
                        self.parse_idn_reply(arg);
                    }
                }
            }
            ScpiMessage::Subsystem {
                normalized_path,
                is_query,
                argument,
                ..
            } => {
                let formatted = if *is_query {
                    format!(":{}?", normalized_path)
                } else {
                    format!(":{}", normalized_path)
                };

                if *is_query {
                    self.last_query = Some(formatted);
                } else {
                    self.last_command = formatted;
                }

                if let Some(arg) = argument {
                    let prev_val = self.parameters.insert(normalized_path.clone(), arg.clone());
                    if prev_val.as_ref() != Some(arg) {
                        delta_params.insert(normalized_path.clone(), arg.clone());
                    }

                    // Special state detections
                    if normalized_path.contains("OUTP") || normalized_path.ends_with("STATE") {
                        let is_on = arg.eq_ignore_ascii_case("ON") || arg == "1";
                        self.rf_power_output_enabled = is_on;
                    }

                    if normalized_path.contains("FREQ") {
                        self.active_mode = format!("FREQUENCY_CONTROL ({})", arg);
                    } else if normalized_path.contains("VOLT") {
                        self.active_mode = format!("VOLTAGE_SWEEP ({})", arg);
                    } else if normalized_path.contains("MEAS") {
                        self.active_mode = format!("ACTIVE_MEASUREMENT ({})", arg);
                    }
                }
            }
            ScpiMessage::Raw(raw) => {
                // If it looks like a comma-delimited IDN reply: "Manufacturer,Model,Serial,Firmware"
                if raw.contains(',') && raw.split(',').count() >= 3 {
                    self.parse_idn_reply(raw);
                }
            }
        }

        if !delta_params.is_empty()
            || prev_mode != self.active_mode
            || prev_output != self.rf_power_output_enabled
        {
            Some(ShadowDelta {
                endpoint: self.endpoint.clone(),
                changed_parameters: delta_params,
                active_mode: self.active_mode.clone(),
                rf_power_output_enabled: self.rf_power_output_enabled,
                timestamp_ms: self.last_updated_epoch_ms,
            })
        } else {
            None
        }
    }

    fn parse_idn_reply(&mut self, reply: &str) {
        let parts: Vec<&str> = reply.split(',').map(|s| s.trim()).collect();
        if parts.len() >= 2 {
            self.manufacturer = Some(parts[0].to_string());
            self.model = Some(parts[1].to_string());
        }
        if parts.len() >= 3 {
            self.serial = Some(parts[2].to_string());
        }
        if parts.len() >= 4 {
            self.firmware = Some(parts[3].to_string());
        }
        self.active_mode = format!(
            "IDENTIFIED ({})",
            self.model.as_deref().unwrap_or("UNKNOWN")
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShadowDelta {
    pub endpoint: String,
    pub changed_parameters: HashMap<String, String>,
    pub active_mode: String,
    pub rf_power_output_enabled: bool,
    pub timestamp_ms: u64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
