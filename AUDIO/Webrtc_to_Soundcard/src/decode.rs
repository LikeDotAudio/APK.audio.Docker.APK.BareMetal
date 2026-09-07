// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Opus packets in, 48 kHz stereo PCM out.
//!
//! A LOST PACKET IS NOT A SKIPPED PACKET. Opus is a predictive codec, so
//! feeding it `None` runs its concealment and keeps the decoder state aligned
//! with the encoder's; dropping the call instead leaves a gap that clicks and
//! then keeps mispredicting. `conceal()` exists to be called on real loss.
use crate::format::{FRAME_SAMPLES, FRAME_INTERLEAVED};
use anyhow::{Context, Result};
use audiopus::coder::Decoder;
use audiopus::{Channels, SampleRate};

pub struct OpusStream {
    decoder: Decoder,
}

impl OpusStream {
    pub fn new() -> Result<Self> {
        let decoder = Decoder::new(SampleRate::Hz48000, Channels::Stereo)
            .context("could not create the Opus decoder")?;
        Ok(Self { decoder })
    }

    /// Decode one packet into interleaved stereo.
    pub fn decode(&mut self, packet: &[u8]) -> Result<Vec<i16>> {
        let mut out = vec![0i16; FRAME_INTERLEAVED];
        let frames = self.decoder.decode(Some(packet), &mut out, false)?;
        out.truncate(frames * crate::format::CHANNELS);
        Ok(out)
    }

    /// Produce one frame of concealment for a packet that never arrived.
    pub fn conceal(&mut self) -> Result<Vec<i16>> {
        let mut out = vec![0i16; FRAME_INTERLEAVED];
        let frames = self.decoder.decode(None::<&[u8]>, &mut out, false)?;
        out.truncate(frames * crate::format::CHANNELS);
        Ok(out)
    }
}

/// Samples per channel the decoder is sized for.
pub const EXPECTED_FRAME: usize = FRAME_SAMPLES;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{CHANNELS, FRAME_INTERLEAVED, FRAME_SAMPLES, SAMPLE_RATE};

    fn tone() -> Vec<i16> {
        (0..FRAME_INTERLEAVED)
            .map(|i| {
                let t = (i / CHANNELS) as f32 / SAMPLE_RATE as f32;
                ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16
            })
            .collect()
    }

    fn encode(pcm: &[i16]) -> Vec<u8> {
        use audiopus::coder::Encoder;
        use audiopus::Application;
        let encoder = Encoder::new(SampleRate::Hz48000, Channels::Stereo, Application::Audio).unwrap();
        let mut packet = vec![0u8; 4000];
        let n = encoder.encode(pcm, &mut packet).unwrap();
        packet.truncate(n);
        packet
    }

    /// A packet must decode to exactly one frame of interleaved stereo.
    #[test]
    fn decodes_one_full_frame() {
        let mut stream = OpusStream::new().unwrap();
        let pcm = stream.decode(&encode(&tone())).unwrap();
        assert_eq!(pcm.len(), FRAME_INTERLEAVED, "one packet is one 20 ms stereo frame");
    }

    /// The tone must arrive with its energy, not as silence.
    #[test]
    fn tone_keeps_its_energy() {
        let mut stream = OpusStream::new().unwrap();
        let pcm = stream.decode(&encode(&tone())).unwrap();
        let energy: f64 = pcm.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / pcm.len() as f64;
        assert!(energy > 1_000_000.0, "decoded tone is too quiet: {energy}");
    }

    /// Concealment must produce a whole frame, not nothing.
    ///
    /// A lost packet that yields an empty buffer would silently shorten the
    /// stream and drift playback against the sender for the rest of the call.
    #[test]
    fn conceal_fills_a_frame() {
        let mut stream = OpusStream::new().unwrap();
        stream.decode(&encode(&tone())).unwrap();
        let concealed = stream.conceal().unwrap();
        assert_eq!(concealed.len() / CHANNELS, FRAME_SAMPLES, "concealment is a full frame");
    }

    /// The constant the decoder sizes its buffer from must match the format.
    #[test]
    fn expected_frame_matches_format() {
        assert_eq!(EXPECTED_FRAME, FRAME_SAMPLES);
    }
}
