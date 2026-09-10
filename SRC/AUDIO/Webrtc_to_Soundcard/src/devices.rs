// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Which sound cards this host will let us play into.
//!
//! A userspace process CANNOT create a kernel sound card, and this crate does
//! not pretend to. What it does is play into an output device of your
//! choosing; pointing it at a loopback or null sink is what makes the stream
//! appear as a card to every other application on the box:
//!
//!   ALSA      sudo modprobe snd-aloop   -> --device 'Loopback'
//!   PipeWire  pactl load-module module-null-sink sink_name=apk_webrtc
//!
//! Both give a device whose other half is a recordable source. Without one of
//! them this is simply playback to your speakers, which is often what is
//! wanted and is never what "a virtual card" means.
use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait};

pub struct OutputDevice {
    pub name: String,
    pub default_rate: u32,
    pub default_channels: u16,
}

/// Every output device the default host exposes, with its default config.
pub fn list() -> Result<Vec<OutputDevice>> {
    let host = cpal::default_host();
    let mut found = Vec::new();
    for device in host.output_devices().context("no output devices could be enumerated")? {
        let name = device.name().unwrap_or_else(|_| "<unnameable>".to_owned());
        match device.default_output_config() {
            Ok(cfg) => found.push(OutputDevice {
                name,
                default_rate: cfg.sample_rate().0,
                default_channels: cfg.channels(),
            }),
            Err(e) => tracing::warn!(device = %name, error = %e, "skipped: no readable output config"),
        }
    }
    Ok(found)
}

/// Resolve `wanted` to a device: exact name, else unambiguous substring, else
/// the host default. Two substring matches is an error naming both.
pub fn resolve(wanted: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    let Some(wanted) = wanted else {
        return host.default_output_device().ok_or_else(|| anyhow!("this host has no default output device"));
    };

    let mut exact = None;
    let mut partial = Vec::new();
    for device in host.output_devices()? {
        let Ok(name) = device.name() else { continue };
        if name == wanted {
            exact = Some(device);
            break;
        }
        if name.to_lowercase().contains(&wanted.to_lowercase()) {
            partial.push((name, device));
        }
    }
    if let Some(d) = exact {
        return Ok(d);
    }
    match partial.len() {
        1 => Ok(partial.pop().expect("length checked").1),
        0 => Err(anyhow!("no output device matches {wanted:?} -- run with --list-devices")),
        _ => {
            let names: Vec<_> = partial.iter().map(|(n, _)| n.as_str()).collect();
            Err(anyhow!("{wanted:?} matches {} devices: {}", names.len(), names.join(", ")))
        }
    }
}
