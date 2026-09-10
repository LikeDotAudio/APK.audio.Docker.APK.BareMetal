// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The frame shape arriving from the network, and how it reaches the card.
//!
//! Opus in WebRTC is 48 kHz; the decoder always hands back 48 kHz stereo
//! regardless of what was encoded. The OUTPUT device is the variable one, so
//! conversion here runs the other way to the capture bridge: from a fixed
//! 48 kHz stereo into whatever the card actually opened at.
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
pub const FRAME_MS: usize = 20;

/// Samples per channel in one frame (960).
pub const FRAME_SAMPLES: usize = SAMPLE_RATE as usize / 1000 * FRAME_MS;

/// Interleaved i16 values in one decoded frame (1920).
pub const FRAME_INTERLEAVED: usize = FRAME_SAMPLES * CHANNELS;

/// Convert interleaved 48 kHz stereo to `out_rate`/`out_channels`.
///
/// Linear interpolation, for the same reason the capture side gives: adequate
/// for monitoring and talkback, not for mastering. A card that already runs at
/// 48 kHz stereo -- which is most of them -- takes the identity path and is
/// not resampled at all.
pub fn conform(input: &[i16], out_rate: u32, out_channels: usize) -> Vec<i16> {
    if out_channels == 0 || input.is_empty() {
        return Vec::new();
    }
    if out_rate == SAMPLE_RATE && out_channels == CHANNELS {
        return input.to_vec();
    }
    let in_frames = input.len() / CHANNELS;
    if in_frames == 0 {
        return Vec::new();
    }
    let out_frames = ((in_frames as u64 * out_rate as u64) / SAMPLE_RATE as u64) as usize;
    let mut out = Vec::with_capacity(out_frames * out_channels);

    for i in 0..out_frames {
        let position = i as f64 * SAMPLE_RATE as f64 / out_rate as f64;
        let a = (position.floor() as usize).min(in_frames - 1);
        let b = (a + 1).min(in_frames - 1);
        let t = position - a as f64;

        for ch in 0..out_channels {
            let sample = if out_channels == 1 {
                // Fold to mono rather than dropping the right leg, or a
                // hard-panned source would vanish on a mono card.
                let left = lerp(input[a * CHANNELS] as f64, input[b * CHANNELS] as f64, t);
                let right = lerp(input[a * CHANNELS + 1] as f64, input[b * CHANNELS + 1] as f64, t);
                (left + right) / 2.0
            } else {
                let source = ch.min(CHANNELS - 1);
                lerp(input[a * CHANNELS + source] as f64, input[b * CHANNELS + source] as f64, t)
            };
            out.push(sample.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16);
        }
    }
    out
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card already at 48 kHz stereo takes the identity path.
    #[test]
    fn identity_at_native_rate() {
        let input: Vec<i16> = (0..FRAME_INTERLEAVED as i16).collect();
        assert_eq!(conform(&input, SAMPLE_RATE, CHANNELS), input);
    }

    /// 48 kHz in, 44.1 kHz out: the decoded frame shrinks to the card's rate.
    #[test]
    fn downsamples_48000_to_44100() {
        let input: Vec<i16> = vec![0; FRAME_INTERLEAVED];
        let out = conform(&input, 44_100, 2);
        assert_eq!(out.len() / 2, 882, "960 frames at 48k is 882 at 44.1k");
    }

    /// A mono card must hear a hard-panned source, not lose it.
    ///
    /// This is the case that a naive "take channel 0" fold gets wrong: audio
    /// only in the right leg would play as silence.
    #[test]
    fn mono_folds_both_legs() {
        let mut input = vec![0i16; FRAME_INTERLEAVED];
        for pair in input.chunks_mut(2) {
            pair[1] = 10_000; // right only
        }
        let out = conform(&input, SAMPLE_RATE, 1);
        assert_eq!(out.len(), FRAME_SAMPLES);
        assert!(out.iter().all(|&s| s == 5_000), "a right-only source must survive the fold");
    }

    /// An empty or zero-channel buffer is not a panic.
    #[test]
    fn degenerate_input_is_empty_output() {
        assert!(conform(&[], 48_000, 2).is_empty());
        assert!(conform(&[1, 2, 3, 4], 48_000, 0).is_empty());
    }
}
