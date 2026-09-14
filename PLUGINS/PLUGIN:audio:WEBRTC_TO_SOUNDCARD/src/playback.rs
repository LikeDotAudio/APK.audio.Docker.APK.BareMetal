// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The cpal output stream, fed from a lock-free ring the network side writes.
//!
//! THE AUDIO CALLBACK NEVER LOCKS AND NEVER ALLOCATES. It is called from a
//! realtime thread, so a mutex held by the network task would invert priority
//! and produce an xrun -- which sounds exactly like packet loss and is not.
//! A single-producer/single-consumer ring is the whole synchronisation here.
//!
//! An empty ring is filled with silence rather than left alone: cpal hands the
//! callback an uninitialised buffer, so "do nothing" plays whatever was last
//! in that memory, at full scale.
//!
//! THE STREAM AND THE SINK ARE SEPARATE BECAUSE `cpal::Stream` IS NOT `Send`.
//! It has to stay on the thread that opened it, while the decoder runs on its
//! own; only the ring's producer half crosses. Holding them in one struct
//! compiles until something tries to move it, and then fails in the caller.
use crate::format;
use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, StreamTrait};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

/// How much audio the ring may hold. Depth is latency; too little underruns on
/// any jitter, too much delays talkback past the point of being usable.
const RING_MS: usize = 200;

/// The live output stream. Not `Send`: keep it on the thread that opened it,
/// and keep it alive -- dropping it stops the card with no error.
pub struct Stream {
    _stream: cpal::Stream,
    pub rate: u32,
    pub channels: u16,
}

/// The writing half, which is `Send` and belongs to the decoder thread.
pub struct Sink {
    prod: HeapProd<i16>,
    rate: u32,
    channels: u16,
}

/// Open `device`; the stream stays here, the sink goes to the decoder.
pub fn start(device: &cpal::Device) -> Result<(Stream, Sink)> {
    let default = device.default_output_config().context("device has no readable output config")?;
    let rate = default.sample_rate().0;
    let channels = default.channels();
    let config: cpal::StreamConfig = default.clone().into();

    let capacity = rate as usize * channels as usize * RING_MS / 1000;
    let (prod, mut source) = HeapRb::<i16>::new(capacity.max(format::FRAME_INTERLEAVED * 4)).split();
    let on_error = |e| tracing::error!(error = %e, "playback stream error");

    let stream = match default.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for slot in data.iter_mut() {
                    *slot = match source.try_pop() {
                        Some(s) => s as f32 / i16::MAX as f32,
                        None => 0.0,
                    };
                }
            },
            on_error,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                for slot in data.iter_mut() {
                    *slot = source.try_pop().unwrap_or(0);
                }
            },
            on_error,
            None,
        )?,
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |data: &mut [u16], _: &cpal::OutputCallbackInfo| {
                for slot in data.iter_mut() {
                    *slot = (source.try_pop().unwrap_or(0) as i32 + 32768) as u16;
                }
            },
            on_error,
            None,
        )?,
        other => anyhow::bail!("unsupported sample format {other:?}"),
    };

    stream.play().context("could not start the playback stream")?;
    Ok((Stream { _stream: stream, rate, channels }, Sink { prod, rate, channels }))
}

impl Sink {
    /// Push one decoded frame, conformed to what the card actually opened at.
    ///
    /// Overflow is dropped and counted rather than blocked on: the producer
    /// here is the network task, and blocking it would stall the peer
    /// connection's receive loop and turn a full ring into lost packets.
    pub fn push(&mut self, decoded: &[i16]) -> usize {
        let conformed = format::conform(decoded, self.rate, self.channels as usize);
        let mut written = 0;
        for sample in conformed {
            if self.prod.try_push(sample).is_err() {
                break;
            }
            written += 1;
        }
        written
    }
}

/// The consumer half lives inside the stream callback; this names it so the
/// type is not repeated at the two call sites that mention it.
pub type Source = HeapCons<i16>;
