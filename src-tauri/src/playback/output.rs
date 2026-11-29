//! Audio output: cpal device enumeration and the output stream.
//!
//! Decoded PCM (interleaved f32, already at the device's rate and channel
//! count) flows from the engine thread to the cpal callback through a
//! lock-free SPSC ring buffer (`rtrb`). The callback never locks or allocates.
//!
//! The callback/engine handshake uses a few atomics:
//! - `played_frames`: monotonically increasing count of frames consumed
//!   (including frames discarded by a flush), used for position tracking;
//! - `paused`: callback outputs silence without consuming;
//! - `flush`: callback discards everything buffered, then clears the flag;
//! - `gain_bits`: f32 gain (volume curve × mute) applied per sample;
//! - `failed`: set by the error callback (device lost) so the engine can rebuild.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};

/// Ring buffer length in seconds. Larger = more robust against hiccups,
/// smaller = less read-ahead past track boundaries.
const BUFFER_SECONDS: f32 = 0.5;

pub struct OutputShared {
    pub played_frames: AtomicU64,
    pub paused: AtomicBool,
    pub flush: AtomicBool,
    pub gain_bits: AtomicU32,
    pub failed: AtomicBool,
}

pub struct Output {
    // Field order matters: the stream must drop before the producer.
    _stream: Stream,
    pub producer: Producer<f32>,
    pub shared: Arc<OutputShared>,
    pub sample_rate: u32,
    pub channels: usize,
    pub device_name: String,
}

impl Output {
    /// Open `preferred` (by name) or the system default device. Falls back to
    /// the default device when the preferred one is missing.
    pub fn open(preferred: Option<&str>, gain: f32) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = match preferred.filter(|n| !n.is_empty()) {
            Some(name) => match find_device(&host, name) {
                Some(d) => d,
                None => {
                    log::warn!("output device {name:?} not found; using system default");
                    host.default_output_device()
                        .ok_or_else(|| "no audio output device available".to_string())?
                }
            },
            None => host
                .default_output_device()
                .ok_or_else(|| "no audio output device available".to_string())?,
        };
        let device_name = device.name().unwrap_or_else(|_| "Unknown device".into());

        let supported = device
            .default_output_config()
            .map_err(|e| format!("could not query output config: {e}"))?;
        let sample_format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let sample_rate = config.sample_rate.0;
        let channels = config.channels as usize;

        let capacity = ((sample_rate as f32 * BUFFER_SECONDS) as usize).max(1024) * channels;
        let (producer, consumer) = RingBuffer::<f32>::new(capacity);

        let shared = Arc::new(OutputShared {
            played_frames: AtomicU64::new(0),
            paused: AtomicBool::new(true),
            flush: AtomicBool::new(false),
            gain_bits: AtomicU32::new(gain.to_bits()),
            failed: AtomicBool::new(false),
        });

        let stream = match sample_format {
            SampleFormat::F32 => build::<f32>(&device, &config, consumer, shared.clone()),
            SampleFormat::F64 => build::<f64>(&device, &config, consumer, shared.clone()),
            SampleFormat::I16 => build::<i16>(&device, &config, consumer, shared.clone()),
            SampleFormat::I32 => build::<i32>(&device, &config, consumer, shared.clone()),
            SampleFormat::U16 => build::<u16>(&device, &config, consumer, shared.clone()),
            SampleFormat::U8 => build::<u8>(&device, &config, consumer, shared.clone()),
            other => Err(format!("unsupported output sample format: {other:?}")),
        }?;
        stream
            .play()
            .map_err(|e| format!("could not start output stream: {e}"))?;

        log::info!("audio output: {device_name} ({sample_rate} Hz, {channels} ch, {sample_format:?})");
        Ok(Self {
            _stream: stream,
            producer,
            shared,
            sample_rate,
            channels,
            device_name,
        })
    }

    /// Ask the callback to discard all buffered audio and wait until it has.
    /// Returns false if the callback did not respond (stream stalled/dead).
    pub fn flush(&self, timeout: Duration) -> bool {
        self.shared.flush.store(true, Ordering::Release);
        let start = Instant::now();
        while self.shared.flush.load(Ordering::Acquire) {
            if start.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    pub fn played_frames(&self) -> u64 {
        self.shared.played_frames.load(Ordering::Acquire)
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    pub fn set_gain(&self, gain: f32) {
        self.shared.gain_bits.store(gain.to_bits(), Ordering::Relaxed);
    }

    pub fn has_failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut consumer: Consumer<f32>,
    shared: Arc<OutputShared>,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let err_shared = shared.clone();

    device
        .build_output_stream(
            config,
            move |data: &mut [T], _info: &cpal::OutputCallbackInfo| {
                if shared.flush.load(Ordering::Acquire) {
                    let mut dropped: u64 = 0;
                    while consumer.pop().is_ok() {
                        dropped += 1;
                    }
                    shared
                        .played_frames
                        .fetch_add(dropped / channels as u64, Ordering::AcqRel);
                    shared.flush.store(false, Ordering::Release);
                }

                if shared.paused.load(Ordering::Acquire) {
                    data.fill(T::EQUILIBRIUM);
                    return;
                }

                let gain = f32::from_bits(shared.gain_bits.load(Ordering::Relaxed));
                let mut frames: u64 = 0;
                for frame in data.chunks_mut(channels) {
                    // The engine only ever writes whole frames, so checking for a
                    // full frame keeps channels aligned on underrun.
                    if consumer.slots() >= frame.len() {
                        for s in frame.iter_mut() {
                            let v = consumer.pop().unwrap_or(0.0);
                            *s = T::from_sample(v * gain);
                        }
                        frames += 1;
                    } else {
                        frame.fill(T::EQUILIBRIUM);
                    }
                }
                shared.played_frames.fetch_add(frames, Ordering::AcqRel);
            },
            move |err| {
                log::error!("audio output stream error: {err}");
                err_shared.failed.store(true, Ordering::Release);
            },
            None,
        )
        .map_err(|e| format!("could not open output stream: {e}"))
}

fn find_device(host: &cpal::Host, name: &str) -> Option<cpal::Device> {
    host.output_devices()
        .ok()?
        .find(|d| d.name().map(|n| n == name).unwrap_or(false))
}

/// Names of all available output devices on the default host.
pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut names: Vec<String> = match host.output_devices() {
        Ok(devices) => devices.filter_map(|d| d.name().ok()).collect(),
        Err(e) => {
            log::warn!("could not enumerate output devices: {e}");
            Vec::new()
        }
    };
    names.dedup();
    names
}
