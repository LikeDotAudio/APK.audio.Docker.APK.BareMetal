// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use midir::{MidiInput, MidiOutput};

// Inline comment: Logic for scan_inputs
pub fn scan_inputs() -> Vec<String> {
    if let Ok(midi_in) = MidiInput::new("APK.audio Scanner Input") {
        midi_in.ports().iter().filter_map(|p| midi_in.port_name(p).ok()).collect()
    } else {
        vec![]
    }
}

// Inline comment: Logic for scan_outputs
pub fn scan_outputs() -> Vec<String> {
    if let Ok(midi_out) = MidiOutput::new("APK.audio Scanner Output") {
        midi_out.ports().iter().filter_map(|p| midi_out.port_name(p).ok()).collect()
    } else {
        vec![]
    }
}
