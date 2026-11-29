//! Measuring loudness (v0.4, the ReplayGain module). Read only: nothing here
//! writes to a file or the database; the module writes the tags it works out
//! through `library.writeTagsBatch`.
//!
//! Each file is decoded with Pulsar's own decoders, the same ones playback uses
//! (so it measures what Pulsar plays, and needs no ffmpeg), at its own sample
//! rate and channel count. Loudness is EBU R128 integrated loudness, and the
//! peak is the true peak (`ebur128`, pure Rust). A group's loudness is measured
//! across all of its tracks, as if played in one go, which is what album gain
//! needs; it isn't an average of the tracks' values.
//!
//! - **Mono** counts as dual mono: a mono file plays on both speakers, so it
//!   measures the same as a stereo file with two identical channels.
//! - **Surround** uses the standard weighting. The LFE channel is left out.
//! - **Silence**: a track with nothing above the gate (or shorter than the
//!   400 ms the standard needs) has no loudness and no error. It adds nothing
//!   to its group's loudness, so it doesn't block album gain.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use ebur128::{Channel, EbuR128, Mode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult};
use crate::export;
use crate::library::db;
use crate::modules::jobs::JobContext;
use crate::playback::opus;
use crate::state::AppState;

/// How often the job looks at Cancel while a long file decodes.
const CANCEL_POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureArgs {
    /// Track ids measured together. A track's own values never depend on its
    /// group; a group's values span its tracks.
    pub groups: Vec<Vec<i64>>,
    /// Files decoded at once; 0 is one less than the number of CPU cores.
    #[serde(default)]
    pub threads: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackLoudness {
    pub track_id: i64,
    /// Integrated loudness in LUFS. Null: silent, too short, or an error.
    pub loudness: Option<f64>,
    /// True peak, linear (1.0 is full scale; can exceed it).
    pub peak: Option<f64>,
    /// Opus audio, whichever the file's extension: it takes `R128_*` tags.
    pub opus: bool,
    /// Why it couldn't be measured.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GroupLoudness {
    /// Its position in the request: a cancelled job leaves out unfinished groups.
    pub index: usize,
    /// In the order asked.
    pub tracks: Vec<TrackLoudness>,
    /// Across the group's tracks. Null when nothing could be measured.
    pub loudness: Option<f64>,
    /// The highest of its tracks.
    pub peak: Option<f64>,
    /// False when a track failed, so the group's values leave it out.
    pub complete: bool,
}

/// A file's measurement, before its group is finished.
struct Meter {
    meter: EbuR128,
    opus: bool,
}

/// The loudest channel's true peak.
fn true_peak(meter: &EbuR128) -> Option<f64> {
    (0..meter.channels())
        .filter_map(|c| meter.true_peak(c).ok())
        .filter(|p| p.is_finite())
        .fold(None, |max: Option<f64>, p| Some(max.map_or(p, |m| m.max(p))))
}

/// A real value: gating leaves −inf when nothing is above the gate.
fn real(lufs: Result<f64, ebur128::Error>) -> Option<f64> {
    lufs.ok().filter(|l| l.is_finite())
}

fn new_meter(channels: usize, rate: u32) -> Result<EbuR128, String> {
    let mut meter = EbuR128::new(channels as u32, rate, Mode::I | Mode::TRUE_PEAK).map_err(|e| format!("can't measure this audio: {e}"))?;
    if channels == 1 {
        meter.set_channel(0, Channel::DualMono).map_err(|e| e.to_string())?;
    }
    Ok(meter)
}

/// Decode a whole file into a meter. `Ok(None)`: cancelled.
fn measure_file(path: &Path, stop: &AtomicBool) -> Result<Option<Meter>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("could not open the file: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let format_options = FormatOptions { enable_gapless: true, ..Default::default() };
    let mut format = symphonia::default::get_probe()
        .format(&hint, mss, &format_options, &MetadataOptions::default())
        .map_err(|e| format!("unsupported or corrupt file: {e}"))?
        .format;
    let track = format
        .default_track()
        .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .or_else(|| format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL))
        .ok_or("no audio track found")?;
    let track_id = track.id;
    let params = track.codec_params.clone();
    let mut decoder = opus::codecs().make(&params, &DecoderOptions::default()).map_err(|e| match e {
        SymphoniaError::Unsupported(why) if params.codec == CODEC_TYPE_OPUS => why.to_string(),
        e => format!("unsupported codec: {e}"),
    })?;

    let mut meter: Option<EbuR128> = None;
    let mut samples: Option<(SampleBuffer<f32>, u64)> = None;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(format!("read error: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            // Corrupt packet: skip it and keep going, as playback does.
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("decode error: {e}")),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 || decoded.frames() == 0 {
            continue;
        }
        let capacity = decoded.capacity() as u64;
        let fits = samples.as_ref().is_some_and(|(buf, cap)| *cap >= capacity && buf.capacity() >= capacity as usize * channels);
        if !fits {
            samples = Some((SampleBuffer::new(capacity, spec), capacity));
        }
        let (buf, _) = samples.as_mut().expect("just made");
        buf.copy_interleaved_ref(decoded);
        let m = match &mut meter {
            Some(m) => {
                // An MP3 can change its rate midway; the history is kept.
                if m.rate() != spec.rate || m.channels() as usize != channels {
                    m.change_parameters(channels as u32, spec.rate).map_err(|e| format!("can't measure this audio: {e}"))?;
                    if channels == 1 {
                        m.set_channel(0, Channel::DualMono).map_err(|e| e.to_string())?;
                    }
                }
                m
            }
            None => meter.insert(new_meter(channels, spec.rate)?),
        };
        m.add_frames_f32(buf.samples()).map_err(|e| format!("can't measure this audio: {e}"))?;
    }
    let meter = meter.ok_or("no audio could be decoded")?;
    Ok(Some(Meter { meter, opus: params.codec == CODEC_TYPE_OPUS }))
}

/// A track's values, or why there are none.
fn track_values(track_id: i64, measured: &Result<Meter, String>) -> TrackLoudness {
    match measured {
        Ok(m) => {
            let loudness = real(m.meter.loudness_global());
            // No audible audio has no meaningful peak either.
            TrackLoudness { track_id, loudness, peak: loudness.and(true_peak(&m.meter)), opus: m.opus, error: None }
        }
        Err(e) => TrackLoudness { track_id, loudness: None, peak: None, opus: false, error: Some(e.clone()) },
    }
}

/// A finished group's values.
fn group_values(index: usize, ids: &[i64], measured: &[Result<Meter, String>]) -> GroupLoudness {
    let tracks: Vec<TrackLoudness> = ids.iter().zip(measured).map(|(id, m)| track_values(*id, m)).collect();
    let loudness = real(EbuR128::loudness_global_multiple(measured.iter().filter_map(|m| m.as_ref().ok()).map(|m| &m.meter)));
    let peak = tracks.iter().filter_map(|t| t.peak).fold(None, |max: Option<f64>, p| Some(max.map_or(p, |m| m.max(p))));
    GroupLoudness { index, complete: tracks.iter().all(|t| t.error.is_none()), tracks, loudness, peak }
}

/// One group while its files are measured. Meters are dropped when it's done,
/// so a whole library doesn't hold them all.
struct Pending {
    ids: Vec<i64>,
    measured: Vec<Option<Result<Meter, String>>>,
    left: usize,
    done: Option<GroupLoudness>,
}

/// `library.measureLoudness`: every group's values. A cancelled job reports
/// the groups that finished.
pub fn measure(job: &mut JobContext, app: &AppHandle, args: MeasureArgs) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let all: Vec<i64> = args.groups.iter().flatten().copied().collect();
    let paths = {
        let conn = state.db.open()?;
        db::get_track_paths(&conn, &all)?
    };
    let work: Vec<(usize, usize, i64)> =
        args.groups.iter().enumerate().flat_map(|(g, ids)| ids.iter().enumerate().map(move |(i, id)| (g, i, *id))).collect();
    let mut pending: Vec<Pending> = args
        .groups
        .into_iter()
        .map(|ids| Pending { measured: (0..ids.len()).map(|_| None).collect(), left: ids.len(), ids, done: None })
        .collect();
    // An empty group has nothing to wait for.
    for (g, p) in pending.iter_mut().enumerate().filter(|(_, p)| p.left == 0) {
        p.done = Some(group_values(g, &[], &[]));
    }

    let total = work.len() as u64;
    let threads = export::thread_count(args.threads).min(work.len().max(1));
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let (tx, rx) = mpsc::channel::<(usize, usize, Result<Meter, String>)>();
    let mut done = 0u64;
    job.progress(0, Some(total), None);
    std::thread::scope(|scope| -> AppResult<()> {
        for _ in 0..threads {
            let tx = tx.clone();
            let (work, paths, next, stop) = (&work, &paths, &next, &stop);
            scope.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(&(g, t, id)) = work.get(i) else { break };
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let measured = match paths.get(&id) {
                    None => Err("the track is no longer in the library".to_string()),
                    Some(path) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| measure_file(Path::new(path), stop)))
                        .unwrap_or_else(|_| Err("internal error while measuring this file".into())),
                };
                let result = match measured {
                    Ok(Some(meter)) => Ok(meter),
                    Ok(None) => break,
                    Err(e) => Err(e),
                };
                if tx.send((g, t, result)).is_err() {
                    break;
                }
            });
        }
        drop(tx);
        loop {
            if job.cancelled() {
                stop.store(true, Ordering::Relaxed);
            }
            let (g, t, result) = match rx.recv_timeout(CANCEL_POLL) {
                Ok(r) => r,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            done += 1;
            let p = &mut pending[g];
            if let Err(e) = &result {
                log::warn!("measuring track {}: {e}", p.ids[t]);
            }
            let name = paths.get(&p.ids[t]).and_then(|f| Path::new(f).file_name()).map(|n| n.to_string_lossy().into_owned());
            p.measured[t] = Some(result);
            p.left -= 1;
            if p.left == 0 {
                let measured: Vec<Result<Meter, String>> = p.measured.drain(..).flatten().collect();
                p.done = Some(group_values(g, &p.ids, &measured));
            }
            job.progress(done, Some(total), name);
        }
        Ok(())
    })?;
    let groups: Vec<GroupLoudness> = pending.into_iter().filter_map(|p| p.done).collect();
    serde_json::to_value(serde_json::json!({ "groups": groups })).map_err(|e| AppError::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A temporary 16-bit WAV, deleted on drop.
    struct Wav(PathBuf);

    impl Wav {
        /// A 997 Hz sine of `seconds`, peaking at `dbfs`, on every channel.
        fn sine(name: &str, channels: u16, rate: u32, seconds: f64, dbfs: f64) -> Self {
            let amplitude = 10f64.powf(dbfs / 20.0);
            let frames = (seconds * rate as f64) as usize;
            let mut samples = Vec::with_capacity(frames * channels as usize * 2);
            for n in 0..frames {
                let v = amplitude * (2.0 * std::f64::consts::PI * 997.0 * n as f64 / rate as f64).sin();
                for _ in 0..channels {
                    samples.extend(((v * 32767.0).round() as i16).to_le_bytes());
                }
            }
            let mut data = Vec::with_capacity(samples.len() + 44);
            data.extend(b"RIFF");
            data.extend((36 + samples.len() as u32).to_le_bytes());
            data.extend(b"WAVEfmt ");
            data.extend(16u32.to_le_bytes());
            data.extend(1u16.to_le_bytes());
            data.extend(channels.to_le_bytes());
            data.extend(rate.to_le_bytes());
            data.extend((rate * channels as u32 * 2).to_le_bytes());
            data.extend((channels * 2).to_le_bytes());
            data.extend(16u16.to_le_bytes());
            data.extend(b"data");
            data.extend((samples.len() as u32).to_le_bytes());
            data.extend(samples);
            let path = std::env::temp_dir().join(format!("pulsar-loudness-{}-{name}.wav", std::process::id()));
            std::fs::write(&path, data).unwrap();
            Self(path)
        }

        fn measure(&self) -> Result<Meter, String> {
            measure_file(&self.0, &AtomicBool::new(false)).map(|m| m.expect("not cancelled"))
        }
    }

    impl Drop for Wav {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn a_reference_tone_measures_at_its_level() {
        // EBU's test: a 997 Hz stereo sine at -23 dBFS measures -23 LUFS.
        let m = Wav::sine("ref", 2, 48000, 5.0, -23.0).measure().unwrap();
        let t = track_values(1, &Ok(m));
        assert!(close(t.loudness.unwrap(), -23.0, 0.1), "{t:?}");
        assert!(close(t.peak.unwrap(), 10f64.powf(-23.0 / 20.0), 0.002), "{t:?}");
        assert!(!t.opus);
    }

    #[test]
    fn mono_measures_like_identical_stereo() {
        let stereo = track_values(1, &Ok(Wav::sine("stereo", 2, 44100, 5.0, -20.0).measure().unwrap()));
        let mono = track_values(1, &Ok(Wav::sine("mono", 1, 44100, 5.0, -20.0).measure().unwrap()));
        assert!(close(stereo.loudness.unwrap(), mono.loudness.unwrap(), 0.05), "{stereo:?} {mono:?}");
    }

    #[test]
    fn a_group_is_measured_across_its_tracks() {
        let measured = vec![
            Wav::sine("loud", 2, 48000, 5.0, -20.0).measure(),
            Wav::sine("quiet", 2, 48000, 5.0, -26.0).measure(),
        ];
        let group = group_values(7, &[1, 2], &measured);
        assert_eq!(group.index, 7);
        assert!(group.complete);
        assert!(close(group.tracks[0].loudness.unwrap(), -20.0, 0.1));
        assert!(close(group.tracks[1].loudness.unwrap(), -26.0, 0.1));
        // Energies average; loudness values don't: -22.04, not -23.
        assert!(close(group.loudness.unwrap(), -22.04, 0.1), "{group:?}");
        assert_eq!(group.peak, group.tracks[0].peak, "the highest of its tracks");
    }

    #[test]
    fn silence_doesnt_block_a_group_but_a_failure_is_reported() {
        let silent = group_values(0, &[1, 2], &[Wav::sine("tone", 2, 48000, 5.0, -20.0).measure(), Wav::sine("silent", 2, 48000, 5.0, -200.0).measure()]);
        assert!(silent.complete);
        assert_eq!(silent.tracks[1].loudness, None);
        assert_eq!(silent.tracks[1].error, None);
        assert!(close(silent.loudness.unwrap(), -20.0, 0.1), "silence is gated out: {silent:?}");

        let failed = group_values(0, &[1, 2], &[Wav::sine("tone2", 2, 48000, 5.0, -20.0).measure(), Err("broken".into())]);
        assert!(!failed.complete);
        assert_eq!(failed.tracks[1].error.as_deref(), Some("broken"));
        assert!(failed.loudness.is_some(), "the module decides what to do with it");
    }

    #[test]
    fn a_short_file_has_no_loudness() {
        let m = Wav::sine("short", 2, 48000, 0.2, -20.0).measure();
        assert_eq!(track_values(1, &m).loudness, None);
        assert_eq!(track_values(1, &m).error, None);
    }

    #[test]
    fn cancelling_stops_a_file() {
        let stop = AtomicBool::new(true);
        assert!(matches!(measure_file(&Wav::sine("cancel", 2, 48000, 1.0, -20.0).0, &stop), Ok(None)));
    }

    #[test]
    fn every_format_pulsar_plays_can_be_measured() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures/tag-writer");
        for name in ["mp3v23.mp3", "flac.flac", "vorbis.ogg", "opus.opus", "m4a.m4a", "wav.wav", "aiff.aiff"] {
            let stop = AtomicBool::new(false);
            let m = measure_file(&fixtures.join(name), &stop).unwrap_or_else(|e| panic!("{name}: {e}"));
            let m = m.expect("not cancelled");
            assert_eq!(m.opus, name == "opus.opus", "{name}");
        }
    }

    #[test]
    fn a_file_that_isnt_audio_is_an_error() {
        let path = std::env::temp_dir().join(format!("pulsar-loudness-{}-bad.mp3", std::process::id()));
        std::fs::write(&path, b"not audio at all").unwrap();
        let r = measure_file(&path, &AtomicBool::new(false));
        let _ = std::fs::remove_file(&path);
        assert!(r.is_err());
    }
}
