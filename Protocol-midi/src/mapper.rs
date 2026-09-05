// oaComMidi/Methods/oaMidiMapper_rs/mod.rs
// Author: Gemini Architect
// Version: 20260413.1400.1
//
// Description: MIDI parameter mapping engine. Translates raw 
// MIDI control changes and notes into APK.audio state topic updates.

use pyo3::prelude::*;
use regex::Regex;
use once_cell::sync::Lazy;

static RE_SANITIZE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-zA-Z0-9]").unwrap());
static RE_UNDERSCORES: Lazy<Regex> = Lazy::new(|| Regex::new(r"_{2,}").unwrap());
static RE_DIGITS: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d+").unwrap());

/// The bus identifier for a MIDI port, from whatever the platform called it.
///
/// Plain Rust rather than a `#[pyfunction]` body on purpose: the workspace lane
/// builds with `--all-features`, which unifies pyo3 to `extension-module` and
/// links no libpython, so a test that touches a `PyResult` cannot link. The
/// translations live here and the pyo3 wrappers below are three lines each.
pub fn sanitized_identifier(port_name: Option<&str>) -> String {
    let name = match port_name {
        Some(given) => given,
        None => return "unknown_device".to_string(),
    };

    // ALSA writes `nanoKONTROL2:  MIDI 1`; everything past the colon is the
    // port ordinal, not the device.
    let name_part = name.split(':').next().unwrap_or(name);
    let sanitized = RE_SANITIZE.replace_all(name_part, "_").to_lowercase();
    let collapsed = RE_UNDERSCORES.replace_all(&sanitized, "_");
    let result = collapsed.trim_matches('_').to_string();

    if result.is_empty() { "unknown".to_string() } else { result }
}

#[pyfunction]
fn sanitize_id(port_name: Option<String>) -> PyResult<String> {
    Ok(sanitized_identifier(port_name.as_deref()))
}

/// The retained topic one MIDI event lands on, and the value it carries there.
///
/// A note-off publishes 0 whatever velocity arrived with it: the topic is the
/// note's state, and a release is not a quieter press.
pub fn topic_and_value(
    device_identifier: &str, message_type: &str, channel: u8, note_or_control: u8, value: u8,
) -> (String, u8) {
    let base = format!("APK.audio/MIDI/{}/ch{}", device_identifier, channel);
    match message_type {
        "control_change" => (format!("{}/cc{}", base, note_or_control), value),
        "note_on" => (format!("{}/note{}", base, note_or_control), value),
        "note_off" => (format!("{}/note{}", base, note_or_control), 0),
        _ => (format!("{}/{}", base, message_type), 0),
    }
}

#[pyfunction]
fn midi_to_topic(dev_id: String, message_type: String, channel: u8, note_or_cc: u8, value: u8) -> PyResult<(String, u8)> {
    Ok(topic_and_value(&dev_id, &message_type, channel, note_or_cc, value))
}

/// The first run of digits in a topic segment, or 0 when it carries none.
pub fn first_number(topic_part: &str) -> u8 {
    RE_DIGITS
        .find(topic_part)
        .and_then(|digits| digits.as_str().parse::<u8>().ok())
        .unwrap_or(0)
}

#[pyfunction]
fn parse_channel_and_val(topic_part: String) -> PyResult<u8> {
    Ok(first_number(&topic_part))
}

#[pymodule]
// Inline comment: Logic for oamidimapper_rs
pub fn oamidimapper_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(sanitize_id, m)?)?;
    m.add_function(wrap_pyfunction!(midi_to_topic, m)?)?;
    m.add_function(wrap_pyfunction!(parse_channel_and_val, m)?)?;
    Ok(())
}


// These exercise the two pure translations this crate owns. They must not
// `unwrap()` a `PyResult`: the workspace lane builds with `--all-features`, which
// unifies pyo3 to `extension-module` — no libpython is linked, so anything that
// reaches `PyErr`'s Debug impl leaves `PyExc_TypeError` undefined at link time.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_change_becomes_its_topic_and_carries_its_value() {
        assert_eq!(
            topic_and_value("nanokontrol2", "control_change", 0, 7, 100),
            ("APK.audio/MIDI/nanokontrol2/ch0/cc7".to_string(), 100)
        );
    }

    #[test]
    fn note_off_publishes_zero_whatever_velocity_arrived_with_it() {
        assert_eq!(
            topic_and_value("keystep", "note_off", 3, 60, 127),
            ("APK.audio/MIDI/keystep/ch3/note60".to_string(), 0)
        );
    }

    #[test]
    fn an_unknown_message_type_still_lands_somewhere_named() {
        assert_eq!(
            topic_and_value("keystep", "Aftertouch", 1, 0, 9),
            ("APK.audio/MIDI/keystep/ch1/Aftertouch".to_string(), 0)
        );
    }

    #[test]
    fn a_port_name_reduces_to_one_identifier_and_a_missing_one_says_so() {
        assert_eq!(sanitized_identifier(Some("nanoKONTROL2:  MIDI 1")), "nanokontrol2");
        assert_eq!(sanitized_identifier(Some("---")), "unknown");
        assert_eq!(sanitized_identifier(None), "unknown_device");
    }

    #[test]
    fn a_channel_is_read_out_of_the_digits_and_a_wordless_part_is_zero() {
        assert_eq!(first_number("ch12"), 12);
        assert_eq!(first_number("cc"), 0);
    }
}
