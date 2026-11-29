//! Track decoding: symphonia demux/decode (plus Opus, see [`super::opus`]) →
//! channel remix → rubato resample.
//!
//! Produces interleaved f32 samples already matching the output device's
//! sample rate and channel count, so the cpal callback only has to copy.

use std::fs::File;
use std::path::Path;

use rubato::{FftFixedIn, Resampler};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use super::opus;

/// Input frames per resampler chunk.
const RESAMPLE_CHUNK: usize = 1024;

pub struct TrackDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    out_rate: u32,
    out_channels: usize,
    /// Duration according to the container, if known.
    pub duration_ms: Option<u64>,
    /// Opus seeks start [`opus::PRE_ROLL_MS`] early.
    opus: bool,
    /// After an accurate seek, packets ending before this timestamp are decoded
    /// (to prime the decoder) but discarded.
    skip_until_ts: Option<u64>,
    sample_buf: Option<SampleBuffer<f32>>,
    /// (rate, channels, capacity in frames) of `sample_buf`.
    sample_buf_spec: Option<(u32, usize, u64)>,
    scratch: Vec<f32>,
    /// (input rate, resampler) — created lazily when the source rate differs
    /// from the device rate.
    resampler: Option<(u32, FftFixedIn<f32>)>,
    /// Planar input waiting for a full resampler chunk (one Vec per out channel).
    resample_in: Vec<Vec<f32>>,
    /// Leading resampler output frames still to discard (filter delay).
    trim_frames: usize,
    finished: bool,
}

impl TrackDecoder {
    pub fn open(path: &Path, out_rate: u32, out_channels: usize) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("could not open file: {e}"))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let format_opts = FormatOptions {
            enable_gapless: true,
            ..Default::default()
        };
        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &format_opts, &MetadataOptions::default())
            .map_err(|e| format!("unsupported or corrupt file: {e}"))?;
        let format = probed.format;

        let track = format
            .default_track()
            .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .or_else(|| {
                format
                    .tracks()
                    .iter()
                    .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            })
            .ok_or_else(|| "no audio track found".to_string())?;
        let track_id = track.id;
        let params = track.codec_params.clone();

        let decoder = opus::codecs().make(&params, &DecoderOptions::default()).map_err(|e| match e {
            SymphoniaError::Unsupported(why) if params.codec == CODEC_TYPE_OPUS => why.to_string(),
            e => format!("unsupported codec: {e}"),
        })?;

        // Opus streams count the encoder's priming samples (pre-skip) too.
        let priming = if params.codec == CODEC_TYPE_OPUS { u64::from(params.delay.unwrap_or(0)) } else { 0 };
        let duration_ms = match (params.time_base, params.n_frames.map(|n| n.saturating_sub(priming))) {
            (Some(tb), Some(n)) => {
                let t = tb.calc_time(n);
                Some(t.seconds * 1000 + (t.frac * 1000.0) as u64)
            }
            _ => None,
        };

        Ok(Self {
            format,
            decoder,
            track_id,
            out_rate,
            out_channels,
            duration_ms,
            opus: params.codec == CODEC_TYPE_OPUS,
            skip_until_ts: None,
            sample_buf: None,
            sample_buf_spec: None,
            scratch: Vec::new(),
            resampler: None,
            resample_in: vec![Vec::new(); out_channels],
            trim_frames: 0,
            finished: false,
        })
    }

    /// Seek to `ms` from the start of the track.
    pub fn seek(&mut self, ms: u64) -> Result<(), String> {
        // Opus decoders need some audio before the target to converge.
        let pre_roll = if self.opus { opus::PRE_ROLL_MS.min(ms) } else { 0 };
        let from = ms - pre_roll;
        let time = Time::new(from / 1000, (from % 1000) as f64 / 1000.0);
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| format!("seek failed: {e}"))?;
        self.decoder.reset();
        // Opus timestamps are 48 kHz samples.
        self.skip_until_ts = Some(seeked.required_ts + pre_roll * 48);
        // Recreate the resampler lazily so no pre-seek audio leaks through.
        self.resampler = None;
        for ch in &mut self.resample_in {
            ch.clear();
        }
        self.finished = false;
        Ok(())
    }

    /// Decode the next packet, appending output samples to `out`.
    /// Returns `Ok(false)` once the stream has ended (any tail samples have
    /// been appended to `out` by then).
    pub fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
        if self.finished {
            return Ok(false);
        }
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.finish(out)?;
                    return Ok(false);
                }
                // Chained/changed streams aren't supported: treat as end of track.
                Err(SymphoniaError::ResetRequired) => {
                    self.finish(out)?;
                    return Ok(false);
                }
                Err(e) => return Err(format!("read error: {e}")),
            };
            if packet.track_id() != self.track_id {
                continue;
            }

            let skip = self
                .skip_until_ts
                .map_or(false, |t| packet.ts().saturating_add(packet.dur()) <= t);

            // Only plain data leaves this match, so the decoder borrow ends
            // before `self.finish`/`self.process` need `&mut self`.
            let mut hit_eof = false;
            let decoded_info = match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    if skip {
                        None
                    } else {
                        let spec = *decoded.spec();
                        let channels = spec.channels.count();
                        let capacity = decoded.capacity() as u64;
                        let reuse = matches!(
                            self.sample_buf_spec,
                            Some((r, c, cap)) if r == spec.rate && c == channels && cap >= capacity
                        );
                        if !reuse {
                            self.sample_buf = Some(SampleBuffer::<f32>::new(capacity, spec));
                            self.sample_buf_spec = Some((spec.rate, channels, capacity));
                        }
                        match self.sample_buf.as_mut() {
                            Some(buf) => {
                                buf.copy_interleaved_ref(decoded);
                                self.scratch.clear();
                                self.scratch.extend_from_slice(buf.samples());
                                Some((spec.rate, channels))
                            }
                            None => None,
                        }
                    }
                }
                Err(SymphoniaError::DecodeError(e)) => {
                    // Corrupt packet: skip it and keep going.
                    log::warn!("decode error (packet skipped): {e}");
                    None
                }
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    hit_eof = true;
                    None
                }
                Err(e) => return Err(format!("decode error: {e}")),
            };

            if hit_eof {
                self.finish(out)?;
                return Ok(false);
            }

            if !skip {
                self.skip_until_ts = None;
            }

            if let Some((rate, channels)) = decoded_info {
                if self.scratch.is_empty() || channels == 0 {
                    continue;
                }
                let scratch = std::mem::take(&mut self.scratch);
                let result = self.process(&scratch, rate, channels, out);
                self.scratch = scratch;
                result?;
                return Ok(true);
            }
        }
    }

    fn process(
        &mut self,
        samples: &[f32],
        in_rate: u32,
        in_channels: usize,
        out: &mut Vec<f32>,
    ) -> Result<(), String> {
        let out_ch = self.out_channels;
        let frames = samples.len() / in_channels;

        if in_rate == self.out_rate {
            out.reserve(frames * out_ch);
            for frame in samples.chunks_exact(in_channels) {
                for c in 0..out_ch {
                    out.push(remix(frame, c, out_ch));
                }
            }
            return Ok(());
        }

        if self.resampler.as_ref().map(|(r, _)| *r) != Some(in_rate) {
            let rs = FftFixedIn::<f32>::new(
                in_rate as usize,
                self.out_rate as usize,
                RESAMPLE_CHUNK,
                2,
                out_ch,
            )
            .map_err(|e| format!("could not create resampler: {e}"))?;
            self.trim_frames = rs.output_delay();
            self.resampler = Some((in_rate, rs));
            self.resample_in = vec![Vec::new(); out_ch];
        }

        for frame in samples.chunks_exact(in_channels) {
            for c in 0..out_ch {
                self.resample_in[c].push(remix(frame, c, out_ch));
            }
        }
        self.run_resampler(out, false)
    }

    fn run_resampler(&mut self, out: &mut Vec<f32>, flush: bool) -> Result<(), String> {
        let Some((_, rs)) = self.resampler.as_mut() else {
            return Ok(());
        };
        loop {
            let need = rs.input_frames_next();
            if self.resample_in.first().map_or(0, |c| c.len()) < need {
                break;
            }
            let chunk: Vec<Vec<f32>> = self
                .resample_in
                .iter_mut()
                .map(|ch| ch.drain(..need).collect())
                .collect();
            let processed = rs
                .process(chunk.as_slice(), None)
                .map_err(|e| format!("resample error: {e}"))?;
            interleave_into(&processed, &mut self.trim_frames, out);
        }
        if flush {
            if self.resample_in.first().map_or(false, |c| !c.is_empty()) {
                let rest: Vec<Vec<f32>> = self.resample_in.iter_mut().map(std::mem::take).collect();
                let processed = rs
                    .process_partial(Some(rest.as_slice()), None)
                    .map_err(|e| format!("resample error: {e}"))?;
                interleave_into(&processed, &mut self.trim_frames, out);
            }
            // Drain the filter delay so the very end of the track isn't cut off.
            let tail = rs
                .process_partial::<Vec<f32>>(None, None)
                .map_err(|e| format!("resample error: {e}"))?;
            interleave_into(&tail, &mut self.trim_frames, out);
        }
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), String> {
        self.finished = true;
        self.run_resampler(out, true)
    }
}

/// Append planar resampler output to `out` as interleaved samples, discarding
/// the first `trim` frames (resampler delay).
fn interleave_into(planar: &[Vec<f32>], trim: &mut usize, out: &mut Vec<f32>) {
    let frames = planar.first().map_or(0, |c| c.len());
    let start = (*trim).min(frames);
    *trim -= start;
    out.reserve((frames - start) * planar.len());
    for f in start..frames {
        for ch in planar {
            out.push(ch[f]);
        }
    }
}

/// Produce output channel `c` (of `out_ch`) from one input frame.
///
/// Basic v0.1 channel mapping: identity when counts match, mono is copied to
/// every channel, anything → mono averages, multichannel → stereo uses a
/// simple ITU-style downmix (FL/FR + 0.707·C + 0.707·surrounds), and extra
/// output channels beyond the source's are silent.
fn remix(frame: &[f32], c: usize, out_ch: usize) -> f32 {
    let in_ch = frame.len();
    if in_ch == out_ch {
        frame[c]
    } else if in_ch == 1 {
        frame[0]
    } else if out_ch == 1 {
        frame.iter().sum::<f32>() / in_ch as f32
    } else if out_ch == 2 && in_ch >= 3 && c < 2 {
        // symphonia channel order: FL, FR, FC, LFE, RL/SL, RR/SR, ...
        const K: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let front = frame[c];
        let centre = frame[2];
        let surround = frame.get(4 + c).copied().unwrap_or(0.0);
        (front + K * centre + K * surround) / (1.0 + 2.0 * K)
    } else if c < in_ch {
        frame[c]
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures").join(name)
    }

    fn decode_all(d: &mut TrackDecoder) -> Vec<f32> {
        let mut out = Vec::new();
        while d.decode_next(&mut out).unwrap() {}
        out
    }

    #[test]
    fn opus_plays() {
        // 3 s of a 440 Hz tone (amplitude 1/8), mono, encoded by libopus: exactly 144000
        // samples once the pre-skip and the end padding are trimmed.
        let tone = fixture("playback/tone-3s.opus");
        let mut d = TrackDecoder::open(&tone, 48_000, 1).unwrap();
        let pcm = decode_all(&mut d);
        assert_eq!(pcm.len(), 144_000);
        assert!(pcm.iter().all(|v| v.is_finite()));
        let rms = (pcm.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
        assert!((rms - 0.125 / 2f64.sqrt()).abs() < 0.01, "rms {rms}");

        // Against libopus (ffmpeg -c:a libopus -i tone-3s.opus -f f32le), when given.
        if let Ok(path) = std::env::var("PULSAR_OPUS_REF") {
            let reference: Vec<f32> = std::fs::read(path).unwrap().chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            let (mut sig, mut err) = (0f64, 0f64);
            for (r, x) in reference.iter().zip(&pcm) {
                sig += (*r as f64).powi(2);
                err += ((*r - *x) as f64).powi(2);
            }
            let snr = 10.0 * (sig / err.max(1e-30)).log10();
            assert_eq!(reference.len(), pcm.len());
            assert!(snr > 60.0, "SNR {snr:.1} dB");
            eprintln!("Opus vs libopus: {snr:.1} dB");
        }

        // Stereo output at 44.1 kHz goes through the remix and the resampler.
        let mut d = TrackDecoder::open(&tone, 44_100, 2).unwrap();
        let pcm = decode_all(&mut d);
        // (The resampler's last chunk is flushed with silence: up to one chunk more.)
        let frames = pcm.len() as i64 / 2;
        assert!((132_300..132_300 + RESAMPLE_CHUNK as i64).contains(&frames), "{frames}");
        assert!(pcm.chunks(2).all(|f| f[0] == f[1]), "mono on both channels");

        // Seeking to 2 s leaves 1 s (packets are 20 ms).
        let mut d = TrackDecoder::open(&tone, 48_000, 1).unwrap();
        d.seek(2_000).unwrap();
        let rest = decode_all(&mut d);
        assert!((48_000..=49_000).contains(&rest.len()), "{}", rest.len());
        assert!(rest[..960].iter().any(|v| v.abs() > 0.11), "the pre-roll converged: no fade-in");

        // A stream shorter than one Ogg page (the tag-writer fixture, 0.5 s):
        // symphonia gives no usable timestamps there, so up to 648 priming
        // and padding samples remain.
        let mut d = TrackDecoder::open(&fixture("tag-writer/opus.opus"), 48_000, 1).unwrap();
        let pcm = decode_all(&mut d);
        assert!((24_000..=24_648).contains(&pcm.len()), "{}", pcm.len());
    }
}
