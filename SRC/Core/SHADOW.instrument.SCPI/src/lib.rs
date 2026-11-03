// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.

//! `apkaudio-scpi-shadow` — SCPI Digital Twin & Non-Invasive Shadow Engine.
//!
//! Passively intercepts raw SCPI socket traffic (port 5025) and HiSLIP (port 4880),
//! parses IEEE 488.2 commands and subsystem hierarchies, maintains an in-memory
//! live digital twin for every bench instrument, and emits state deltas onto MQTT.

pub mod hislip;
pub mod scpi;
pub mod telemetry;
pub mod twin;

pub use hislip::{HiSlipHeader, HiSlipMessageType};
pub use scpi::{ScpiMessage, ScpiParser};
pub use twin::{InstrumentTwin, ShadowDelta};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_manifest_parses() {
        let manifest = apkaudio_contracts::embedded_manifest!().expect("manifest must parse");
        assert_eq!(manifest.name, "scpi-shadow");
        assert_eq!(manifest.kind, "service");
        assert_eq!(manifest.telemetry_port, 8238);
    }

    #[test]
    fn test_hislip_header_roundtrip() {
        let header = HiSlipHeader {
            message_type: HiSlipMessageType::Data,
            control_code: 0x01,
            parameter: 42,
            payload_length: 128,
        };

        let bytes = header.to_bytes();
        let parsed = HiSlipHeader::parse(&bytes).expect("HiSLIP header must parse");
        assert_eq!(parsed, header);
    }

    #[test]
    fn test_scpi_ieee_common_and_subsystem() {
        let msg = ScpiParser::parse_statement("*IDN?");
        match msg {
            ScpiMessage::IeeeCommon {
                command, is_query, ..
            } => {
                assert_eq!(command, "*IDN");
                assert!(is_query);
            }
            _ => panic!("Expected IeeeCommon"),
        }

        let msg2 = ScpiParser::parse_statement(":SENS:FREQ:CENT 1.5GHz");
        match msg2 {
            ScpiMessage::Subsystem {
                normalized_path,
                argument,
                ..
            } => {
                assert_eq!(normalized_path, "SENS:FREQ:CENT");
                assert_eq!(argument.as_deref(), Some("1.5GHz"));
            }
            _ => panic!("Expected Subsystem"),
        }
    }

    #[test]
    fn test_scpi_si_unit_conversion() {
        assert_eq!(ScpiParser::parse_si_unit("1.5 GHz"), Some(1.5e9));
        assert_eq!(ScpiParser::parse_si_unit("100 MHz"), Some(100e6));
        assert_eq!(ScpiParser::parse_si_unit("50 mV"), Some(0.05));
        assert_eq!(ScpiParser::parse_si_unit("20 ms"), Some(0.02));
        assert_eq!(ScpiParser::parse_si_unit("10"), Some(10.0));
    }

    #[test]
    fn test_digital_twin_state_and_delta() {
        let mut twin = InstrumentTwin::new("192.168.1.100:5025");
        assert_eq!(twin.active_mode, "IDLE_STANDBY");
        assert!(!twin.rf_power_output_enabled);

        // Ingest *IDN reply
        let idn_raw = ScpiMessage::Raw("Keysight Technologies,N9020B,MY54010203,A.14.02".into());
        let delta1 = twin.ingest_message(&idn_raw);
        assert!(delta1.is_some());
        assert_eq!(twin.manufacturer.as_deref(), Some("Keysight Technologies"));
        assert_eq!(twin.model.as_deref(), Some("N9020B"));
        assert_eq!(twin.active_mode, "IDENTIFIED (N9020B)");

        // Ingest RF output enable
        let outp_cmd = ScpiParser::parse_statement(":OUTPut:STATe ON");
        let delta2 = twin.ingest_message(&outp_cmd);
        assert!(delta2.is_some());
        assert!(twin.rf_power_output_enabled);

        // Ingest Frequency command
        let freq_cmd = ScpiParser::parse_statement(":SENSe:FREQuency:CENTer 1.5GHz");
        let delta3 = twin.ingest_message(&freq_cmd);
        assert!(delta3.is_some());
        assert_eq!(
            twin.parameters.get("SENSE:FREQUENCY:CENTER").map(String::as_str),
            Some("1.5GHz")
        );
        assert_eq!(twin.active_mode, "FREQUENCY_CONTROL (1.5GHz)");
    }
}
