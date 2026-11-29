//! Playback engine: a dedicated thread that owns the decoder and the cpal
//! output stream, driven by commands over a channel.
//!
//! ```text
//! Tauri commands / media keys ──[EngineCommand]──▶ engine thread
//!                                                   │ decode (symphonia) → resample → ring buffer
//!                                                   ▼
//!                                             cpal callback (output.rs)
//! engine thread ──"playback:state" / "playback:position" events──▶ frontend
//! ```
//!
//! Gapless transitions: when the decoder reaches the end of a track, the next
//! queue item is opened immediately and its samples follow in the same ring
//! buffer. Each track's first frame is recorded as a [`Segment`]; the engine
//! switches "now playing" when the callback's played-frame counter crosses it.

use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::decoder::TrackDecoder;
use super::media_controls::{MediaHandle, MediaUpdate};
use super::output::Output;
use super::queue::{Queue, QueuePersister};
use super::replaygain::{self, GainTags, TrackGain};
use crate::config::{PlaybackMode, ReplayGainConfig, ReplayGainMode};
use crate::library::db::{self, Db};
use crate::state::AppState;

/// Position event cadence while playing.
const POSITION_INTERVAL: Duration = Duration::from_millis(250);
/// "Previous" restarts the current track when past this point.
const PREVIOUS_RESTART_MS: u64 = 3_000;
/// Give up after this many consecutive unplayable queue items.
const MAX_SKIPS: usize = 25;
/// Only top up the ring buffer when at least this many frames are free.
const MIN_WRITE_FRAMES: usize = 256;
/// How long to wait for the audio callback to acknowledge a flush.
const FLUSH_TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Debug)]
pub enum EngineCommand {
    /// Start playing queue item `index`.
    PlayIndex(usize),
    /// Load the queue's current item paused at `start_ms` (session restore).
    Restore { start_ms: u64 },
    Play,
    Pause,
    Toggle,
    Stop,
    /// These tracks left the library (a scan removed them): stop if one of
    /// them is loaded, so a paused track whose file is gone can't resume.
    TracksRemoved(HashSet<i64>),
    Next,
    Previous,
    Seek(u64),
    SeekRelative(i64),
    SetVolume(f32),
    SetMuted(bool),
    SetMode(PlaybackMode),
    /// `None` = system default device.
    SetDevice(Option<String>),
    /// New ReplayGain settings; applied to the track being decoded at once.
    SetReplayGain(ReplayGainConfig),
    Shutdown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSnapshot {
    pub status: PlaybackStatus,
    pub track_id: Option<i64>,
    pub queue_index: Option<usize>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f32,
    pub muted: bool,
    pub mode: PlaybackMode,
    pub device_name: Option<String>,
    /// Unix ms when `position_ms` was measured (module API).
    pub sampled_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PositionEvent {
    track_id: Option<i64>,
    position_ms: u64,
    duration_ms: Option<u64>,
    /// Unix ms when the position was measured.
    sampled_at: u64,
}

/// Why a track stopped being the playing track (`playback:track_finished`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum FinishReason {
    /// Played to its end (the next track followed, or the queue ended).
    Ended,
    /// Next, Previous or another track was started.
    Skipped,
    /// Stop, or the track left the library.
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TrackFinishedEvent {
    track_id: i64,
    /// Audible time actually played (seeking skips time, pauses don't count).
    played_ms: u64,
    duration_ms: Option<u64>,
    reason: FinishReason,
}

/// Listening time of the playing track, for [`TrackFinishedEvent`].
#[derive(Debug, Clone, Copy)]
struct Listen {
    track_id: i64,
    duration_ms: Option<u64>,
    played_ms: f64,
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackErrorEvent {
    track_id: Option<i64>,
    message: String,
}

/// Handle used by commands to talk to the engine.
#[derive(Clone)]
pub struct PlaybackHandle {
    tx: Sender<EngineCommand>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,
}

impl PlaybackHandle {
    /// Create the command channel. The receiver goes to [`spawn`].
    pub fn new(initial: PlaybackSnapshot) -> (Self, Receiver<EngineCommand>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                tx,
                snapshot: Arc::new(Mutex::new(initial)),
            },
            rx,
        )
    }

    pub fn send(&self, cmd: EngineCommand) {
        if self.tx.send(cmd).is_err() {
            log::error!("playback engine is not running");
        }
    }

    pub fn sender(&self) -> Sender<EngineCommand> {
        self.tx.clone()
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

pub struct EngineDeps {
    pub app: AppHandle,
    pub db: Db,
    pub queue: Arc<Mutex<Queue>>,
    pub persister: QueuePersister,
    pub media: MediaHandle,
    pub device: Option<String>,
    pub replaygain: ReplayGainConfig,
}

/// Start the engine thread. The cpal stream is created on that thread (it is
/// not `Send` on every platform), lazily on first playback.
pub fn spawn(handle: &PlaybackHandle, rx: Receiver<EngineCommand>, deps: EngineDeps) {
    let snapshot = handle.snapshot.clone();
    let initial = handle.snapshot();
    std::thread::Builder::new()
        .name("pulsar-playback".into())
        .spawn(move || {
            let engine = Engine {
                app: deps.app,
                db: deps.db,
                queue: deps.queue,
                persister: deps.persister,
                media: deps.media,
                rx,
                snapshot,
                output: None,
                device_pref: deps.device,
                decoder: None,
                pending: Vec::new(),
                pending_pos: 0,
                pushed_frames: 0,
                segments: VecDeque::new(),
                status: PlaybackStatus::Stopped,
                draining: false,
                volume: initial.volume,
                muted: initial.muted,
                mode: initial.mode,
                replaygain: deps.replaygain,
                last_position_emit: Instant::now(),
                listen: None,
                listen_frame: 0,
            };
            engine.run();
        })
        .expect("failed to spawn playback thread");
}

/// A track's span in the output stream.
#[derive(Debug, Clone, Copy)]
struct Segment {
    /// Absolute output frame where this track's audio starts.
    start_frame: u64,
    track_id: i64,
    queue_index: Option<usize>,
    /// Track position at `start_frame` (non-zero after a seek).
    base_ms: u64,
    duration_ms: Option<u64>,
}

struct ActiveDecoder {
    decoder: TrackDecoder,
    track_id: i64,
    queue_index: Option<usize>,
    exhausted: bool,
    /// ReplayGain for this track, applied to its decoded samples.
    gain: TrackGain,
}

struct Engine {
    app: AppHandle,
    db: Db,
    queue: Arc<Mutex<Queue>>,
    persister: QueuePersister,
    media: MediaHandle,
    rx: Receiver<EngineCommand>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,

    output: Option<Output>,
    device_pref: Option<String>,
    decoder: Option<ActiveDecoder>,
    /// Decoded samples not yet written to the ring buffer.
    pending: Vec<f32>,
    pending_pos: usize,
    /// Absolute count of frames written to the ring buffer (current output).
    pushed_frames: u64,
    /// Front = audible track; back = track being decoded.
    segments: VecDeque<Segment>,

    status: PlaybackStatus,
    /// Queue ended: let the buffer play out, then stop.
    draining: bool,
    volume: f32,
    muted: bool,
    mode: PlaybackMode,
    replaygain: ReplayGainConfig,
    last_position_emit: Instant,
    /// The playing track's listening time so far.
    listen: Option<Listen>,
    /// Output frame counter at the last [`Engine::accumulate_listen`].
    listen_frame: u64,
}

impl Engine {
    fn run(mut self) {
        loop {
            let timeout = if self.wants_to_decode() {
                Duration::ZERO
            } else {
                Duration::from_millis(10)
            };
            match self.rx.recv_timeout(timeout) {
                Ok(cmd) => {
                    if !self.handle(cmd) {
                        return;
                    }
                    while let Ok(cmd) = self.rx.try_recv() {
                        if !self.handle(cmd) {
                            return;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.fill();
            self.tick();
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            // Perceptual-ish curve: slider position squared.
            let v = self.volume.clamp(0.0, 1.0);
            v * v
        }
    }

    fn has_pending(&self) -> bool {
        self.pending_pos < self.pending.len()
    }

    fn wants_to_decode(&self) -> bool {
        self.status == PlaybackStatus::Playing
            && (self.decoder.is_some() || self.has_pending())
            && self
                .output
                .as_ref()
                .map_or(false, |o| o.producer.slots() >= o.channels * MIN_WRITE_FRAMES)
    }

    // ---- Command handling ---------------------------------------------------

    /// Returns false to stop the engine.
    fn handle(&mut self, cmd: EngineCommand) -> bool {
        match cmd {
            EngineCommand::PlayIndex(index) => self.start_from(index, true),
            EngineCommand::Restore { start_ms } => {
                let current = self.queue().current_track();
                if let Some((index, track_id)) = current {
                    if self.load(track_id, Some(index), start_ms, false) {
                        self.start_listen();
                    } else {
                        self.stop();
                    }
                }
            }
            EngineCommand::Play => self.play(),
            EngineCommand::Pause => self.pause(),
            EngineCommand::Toggle => match self.status {
                PlaybackStatus::Playing => self.pause(),
                _ => self.play(),
            },
            EngineCommand::Stop => self.stop(),
            EngineCommand::TracksRemoved(removed) => {
                // The audible track, or the next one already being decoded.
                let loaded = self
                    .segments
                    .iter()
                    .map(|s| s.track_id)
                    .chain(self.decoder.as_ref().map(|d| d.track_id))
                    .any(|id| removed.contains(&id));
                if loaded {
                    self.stop();
                }
            }
            EngineCommand::Next => {
                let next = {
                    let mode = self.mode;
                    self.queue().next_index(mode, true)
                };
                match next {
                    Some(i) => self.start_from(i, true),
                    None => {
                        self.finish_listen(FinishReason::Skipped);
                        self.stop();
                    }
                }
            }
            EngineCommand::Previous => {
                if self.segments.front().is_some() && self.position_ms() > PREVIOUS_RESTART_MS {
                    self.seek(0);
                } else {
                    let prev = {
                        let mode = self.mode;
                        self.queue().previous_index(mode)
                    };
                    if let Some(i) = prev {
                        self.start_from(i, true);
                    }
                }
            }
            EngineCommand::Seek(ms) => self.seek(ms),
            EngineCommand::SeekRelative(delta) => {
                if self.segments.front().is_some() {
                    let target = (self.position_ms() as i64 + delta).max(0) as u64;
                    self.seek(target);
                }
            }
            EngineCommand::SetVolume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.apply_gain();
                self.publish_state();
            }
            EngineCommand::SetMuted(m) => {
                self.muted = m;
                self.apply_gain();
                self.publish_state();
            }
            EngineCommand::SetMode(mode) => {
                self.mode = mode;
                self.publish_state();
            }
            EngineCommand::SetDevice(name) => {
                self.device_pref = name.filter(|n| !n.is_empty());
                self.reopen_output();
            }
            EngineCommand::SetReplayGain(config) => {
                self.replaygain = config;
                // Audio already in the ring buffer (≤ 0.5 s) keeps the old gain.
                if let Some((track_id, index)) =
                    self.decoder.as_ref().map(|d| (d.track_id, d.queue_index))
                {
                    let gain = self.track_gain(track_id, index);
                    if let Some(active) = self.decoder.as_mut() {
                        active.gain = gain;
                    }
                }
            }
            EngineCommand::Shutdown => {
                self.persister.save_position(self.position_ms());
                return false;
            }
        }
        true
    }

    fn play(&mut self) {
        match self.status {
            PlaybackStatus::Playing => {}
            PlaybackStatus::Paused if self.segments.front().is_some() => {
                if self.ensure_output() {
                    self.status = PlaybackStatus::Playing;
                    if let Some(o) = &self.output {
                        o.set_paused(false);
                    }
                    self.publish_state();
                }
            }
            _ => {
                let (current, empty) = {
                    let q = self.queue();
                    (q.current_index(), q.is_empty())
                };
                if !empty {
                    self.start_from(current.unwrap_or(0), true);
                }
            }
        }
    }

    fn pause(&mut self) {
        if self.status == PlaybackStatus::Playing {
            self.status = PlaybackStatus::Paused;
            if let Some(o) = &self.output {
                o.set_paused(true);
            }
            self.persister.save_position(self.position_ms());
            self.publish_state();
        }
    }

    fn stop(&mut self) {
        self.finish_listen(FinishReason::Stopped);
        self.reset_buffer();
        self.decoder = None;
        self.status = PlaybackStatus::Stopped;
        if let Some(o) = &self.output {
            o.set_paused(true);
        }
        self.persister.save_position(0);
        self.publish_state();
    }

    fn seek(&mut self, ms: u64) {
        let Some(seg) = self.segments.front().copied() else {
            return;
        };
        let ms = match seg.duration_ms {
            Some(d) => ms.min(d.saturating_sub(250)),
            None => ms,
        };
        let was_playing = self.status == PlaybackStatus::Playing;

        // Seek in place when the decoder is still on the audible track.
        let in_place = self.segments.len() == 1
            && self
                .decoder
                .as_ref()
                .map_or(false, |d| d.track_id == seg.track_id);

        if in_place {
            self.reset_buffer();
            if self.output.is_some() {
                if let Some(active) = self.decoder.as_mut() {
                    match active.decoder.seek(ms) {
                        Ok(()) => {
                            active.exhausted = false;
                            self.segments.push_back(Segment {
                                start_frame: self.pushed_frames,
                                base_ms: ms,
                                ..seg
                            });
                            self.emit_position();
                            self.publish_state();
                            return;
                        }
                        Err(e) => log::warn!("in-place seek failed ({e}); reopening track"),
                    }
                }
            }
        }
        if !self.load(seg.track_id, seg.queue_index, ms, was_playing) {
            self.stop();
        }
    }

    // ---- Loading ------------------------------------------------------------

    /// Start playback at queue `index`, skipping unplayable items when autoplaying.
    fn start_from(&mut self, mut index: usize, autoplay: bool) {
        self.finish_listen(FinishReason::Skipped);
        let mut attempts = 0;
        loop {
            let track = self.queue().track_at(index);
            let Some(track_id) = track else {
                self.stop();
                return;
            };
            if self.load(track_id, Some(index), 0, autoplay) {
                self.start_listen();
                return;
            }
            attempts += 1;
            if !autoplay || attempts >= MAX_SKIPS || self.output.is_none() {
                self.stop();
                return;
            }
            let next = {
                let mode = self.mode;
                self.queue().next_index_from(Some(index), mode, true)
            };
            match next {
                Some(n) if n != index => index = n,
                _ => {
                    self.stop();
                    return;
                }
            }
        }
    }

    /// Flush the output and open `track_id` at `start_ms`. Returns false if the
    /// track could not be opened (an error event has been emitted).
    fn load(&mut self, track_id: i64, queue_index: Option<usize>, start_ms: u64, autoplay: bool) -> bool {
        self.reset_buffer();
        self.decoder = None;
        if !self.ensure_output() {
            return false;
        }

        let (mut decoder, duration_ms) = match self.open_decoder(track_id) {
            Ok(d) => d,
            Err(message) => {
                self.report_error(Some(track_id), message);
                return false;
            }
        };
        let mut start_ms = start_ms;
        if start_ms > 0 {
            if let Err(e) = decoder.seek(start_ms) {
                log::warn!("could not resume at {start_ms} ms: {e}; starting from the beginning");
                start_ms = 0;
                // A failed seek can leave the decoder at the end of the stream,
                // which would end the track at once: open it again.
                match self.open_decoder(track_id) {
                    Ok((fresh, _)) => decoder = fresh,
                    Err(message) => {
                        self.report_error(Some(track_id), message);
                        return false;
                    }
                }
            }
        }

        self.segments.push_back(Segment {
            start_frame: self.pushed_frames,
            track_id,
            queue_index,
            base_ms: start_ms,
            duration_ms,
        });
        let gain = self.track_gain(track_id, queue_index);
        self.decoder = Some(ActiveDecoder {
            decoder,
            track_id,
            queue_index,
            exhausted: false,
            gain,
        });

        self.status = if autoplay {
            PlaybackStatus::Playing
        } else {
            PlaybackStatus::Paused
        };
        if let Some(o) = &self.output {
            o.set_paused(!autoplay);
        }
        self.on_track_changed();
        true
    }

    fn open_decoder(&self, track_id: i64) -> Result<(TrackDecoder, Option<u64>), String> {
        let (out_rate, out_channels) = match &self.output {
            Some(o) => (o.sample_rate, o.channels),
            None => return Err("no audio output device available".into()),
        };
        let lookup = self
            .db
            .open()
            .and_then(|conn| db::get_track_path(&conn, track_id))
            .map_err(|e| e.to_string())?;
        let (path, db_duration) =
            lookup.ok_or_else(|| "track is no longer in the library".to_string())?;
        let decoder = TrackDecoder::open(Path::new(&path), out_rate, out_channels)
            .map_err(|e| format!("{path}: {e}"))?;
        let duration = decoder
            .duration_ms
            .or_else(|| db_duration.map(|d| d.max(0) as u64));
        Ok((decoder, duration))
    }

    /// ReplayGain for a track at queue position `index` under the current settings.
    fn track_gain(&self, track_id: i64, index: Option<usize>) -> TrackGain {
        let config = self.replaygain;
        if config.mode == ReplayGainMode::Off {
            return TrackGain::UNITY;
        }
        let result = self.db.open().and_then(|conn| {
            let tags = GainTags::from_tags(&db::get_replaygain_tags(&conn, track_id)?);
            let single_album = config.mode == ReplayGainMode::Auto
                && index.is_some()
                && {
                    let ids = self.queue().snapshot().track_ids;
                    replaygain::is_single_album(&ids, |id| db::get_album_identity(&conn, id))?
                };
            let album = replaygain::wants_album_gain(config.mode, single_album);
            Ok(replaygain::compute(&config, &tags, album))
        });
        result.unwrap_or_else(|e| {
            log::warn!("could not read ReplayGain tags of track {track_id}: {e}");
            replaygain::compute(&config, &GainTags::default(), false)
        })
    }

    /// The decoder hit the end of its track: queue up the next one gaplessly.
    fn advance(&mut self) {
        let from = self.decoder.take().and_then(|d| d.queue_index);
        let mode = self.mode;
        let mut next = {
            let mut q = self.queue();
            match from {
                Some(i) => q.next_index_from(Some(i), mode, false),
                None => q.next_index(mode, false),
            }
        };
        let mut attempts = 0;
        while let Some(index) = next {
            let track = self.queue().track_at(index);
            let Some(track_id) = track else { break };
            match self.open_decoder(track_id) {
                Ok((decoder, duration_ms)) => {
                    self.segments.push_back(Segment {
                        start_frame: self.pushed_frames,
                        track_id,
                        queue_index: Some(index),
                        base_ms: 0,
                        duration_ms,
                    });
                    let gain = self.track_gain(track_id, Some(index));
                    self.decoder = Some(ActiveDecoder {
                        decoder,
                        track_id,
                        queue_index: Some(index),
                        exhausted: false,
                        gain,
                    });
                    return;
                }
                Err(message) => {
                    self.report_error(Some(track_id), message);
                    attempts += 1;
                    if attempts >= MAX_SKIPS {
                        break;
                    }
                    next = self.queue().next_index_from(Some(index), mode, true);
                }
            }
        }
        // Nothing left: play out what's buffered, then stop.
        self.draining = true;
    }

    // ---- Output management --------------------------------------------------

    fn ensure_output(&mut self) -> bool {
        if self.output.as_ref().map_or(false, |o| !o.has_failed()) {
            return true;
        }
        self.output = None;
        match Output::open(self.device_pref.as_deref(), self.gain()) {
            Ok(o) => {
                self.pushed_frames = 0;
                self.segments.clear();
                self.pending.clear();
                self.pending_pos = 0;
                self.output = Some(o);
                true
            }
            Err(e) => {
                self.report_error(None, e);
                false
            }
        }
    }

    /// Rebuild the output (device change or device lost) and resume where we were.
    fn reopen_output(&mut self) {
        let seg = self.segments.front().copied();
        let position = self.position_ms();
        let status = self.status;

        self.decoder = None;
        self.segments.clear();
        self.pending.clear();
        self.pending_pos = 0;
        self.output = None;

        match (seg, status) {
            (Some(seg), PlaybackStatus::Playing | PlaybackStatus::Paused) => {
                let autoplay = status == PlaybackStatus::Playing;
                if !self.load(seg.track_id, seg.queue_index, position, autoplay) {
                    self.stop();
                }
            }
            _ => {
                self.ensure_output();
                self.publish_state();
            }
        }
    }

    /// Discard everything buffered and reset track segments.
    fn reset_buffer(&mut self) {
        if let Some(o) = &self.output {
            if !o.flush(FLUSH_TIMEOUT) {
                log::warn!("audio output did not acknowledge flush; reopening device");
                self.output = None;
            }
        }
        self.pending.clear();
        self.pending_pos = 0;
        self.segments.clear();
        self.draining = false;
        self.pushed_frames = self.output.as_ref().map_or(0, |o| o.played_frames());
    }

    fn apply_gain(&self) {
        if let Some(o) = &self.output {
            o.set_gain(self.gain());
        }
    }

    // ---- Decode loop --------------------------------------------------------

    /// Write pending samples to the ring buffer. Returns the frames written.
    fn push_pending(&mut self) -> usize {
        let Some(output) = self.output.as_mut() else {
            return 0;
        };
        let ch = output.channels;
        let free_frames = output.producer.slots() / ch;
        let pending_frames = (self.pending.len() - self.pending_pos) / ch;
        let frames = free_frames.min(pending_frames);
        if frames == 0 {
            return 0;
        }
        let n = frames * ch;
        if let Ok(chunk) = output.producer.write_chunk_uninit(n) {
            chunk.fill_from_iter(self.pending[self.pending_pos..self.pending_pos + n].iter().copied());
        } else {
            return 0;
        }
        self.pending_pos += n;
        self.pushed_frames += frames as u64;
        frames
    }

    fn fill(&mut self) {
        if self.status != PlaybackStatus::Playing || self.output.is_none() {
            return;
        }
        // Bounded work per loop iteration so commands stay responsive.
        for _ in 0..64 {
            if self.has_pending() {
                if self.push_pending() == 0 {
                    return; // ring buffer full
                }
                continue;
            }
            self.pending.clear();
            self.pending_pos = 0;

            let Some(active) = self.decoder.as_mut() else {
                return;
            };
            if active.exhausted {
                self.advance();
                if self.decoder.is_none() {
                    return;
                }
                continue;
            }
            let decoded = active.decoder.decode_next(&mut self.pending);
            active.gain.apply(&mut self.pending);
            match decoded {
                Ok(true) => {}
                Ok(false) => active.exhausted = true,
                Err(e) => {
                    let track_id = active.track_id;
                    active.exhausted = true;
                    self.report_error(Some(track_id), e);
                }
            }
        }
    }

    // ---- Housekeeping -------------------------------------------------------

    // ---- Listening time ----------------------------------------------------

    /// Add the frames played since the last call to the playing track.
    fn accumulate_listen(&mut self) {
        let Some(output) = &self.output else {
            return;
        };
        let played = output.played_frames();
        // A new output starts counting at 0: nothing to add for this step.
        let delta = played.saturating_sub(self.listen_frame);
        self.listen_frame = played;
        if let Some(listen) = self.listen.as_mut() {
            listen.played_ms += delta as f64 * 1000.0 / output.sample_rate.max(1) as f64;
        }
    }

    /// Start counting for the audible track.
    fn start_listen(&mut self) {
        self.accumulate_listen();
        self.listen = self.segments.front().map(|seg| Listen {
            track_id: seg.track_id,
            duration_ms: seg.duration_ms,
            played_ms: 0.0,
        });
    }

    /// The playing track is done: report how much of it was heard.
    fn finish_listen(&mut self, reason: FinishReason) {
        self.accumulate_listen();
        if let Some(listen) = self.listen.take() {
            let event = TrackFinishedEvent {
                track_id: listen.track_id,
                played_ms: listen.played_ms.round() as u64,
                duration_ms: listen.duration_ms,
                reason,
            };
            let _ = self.app.emit("playback:track_finished", &event);
        }
    }

    fn tick(&mut self) {
        self.accumulate_listen();
        let Some(output) = &self.output else {
            return;
        };
        if output.has_failed() {
            log::warn!("audio device lost; reopening output");
            self.reopen_output();
            return;
        }
        let played = output.played_frames();

        // Advance "now playing" when the audible frame crosses a track boundary.
        let mut changed = false;
        while self.segments.len() > 1 && played >= self.segments[1].start_frame {
            self.segments.pop_front();
            changed = true;
        }
        if changed {
            self.finish_listen(FinishReason::Ended);
            self.start_listen();
            self.on_track_changed();
        }

        if self.draining
            && self.decoder.is_none()
            && !self.has_pending()
            && played >= self.pushed_frames
        {
            // End of queue reached.
            self.draining = false;
            self.finish_listen(FinishReason::Ended);
            self.stop();
            return;
        }

        if self.status == PlaybackStatus::Playing
            && self.last_position_emit.elapsed() >= POSITION_INTERVAL
        {
            self.emit_position();
        }
    }

    fn position_ms(&self) -> u64 {
        let Some(seg) = self.segments.front() else {
            return 0;
        };
        let Some(output) = &self.output else {
            return seg.base_ms;
        };
        let played = output.played_frames().saturating_sub(seg.start_frame);
        let pos = seg.base_ms + played * 1000 / output.sample_rate.max(1) as u64;
        match seg.duration_ms {
            Some(d) => pos.min(d),
            None => pos,
        }
    }

    fn emit_position(&mut self) {
        self.last_position_emit = Instant::now();
        let seg = self.segments.front().copied();
        let event = PositionEvent {
            track_id: seg.map(|s| s.track_id),
            position_ms: self.position_ms(),
            duration_ms: seg.and_then(|s| s.duration_ms),
            sampled_at: unix_ms(),
        };
        {
            let mut snap = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snap.position_ms = event.position_ms;
            snap.sampled_at = event.sampled_at;
        }
        let _ = self.app.emit("playback:position", &event);
    }

    /// The audible track changed: sync the queue cursor, OS media session and UI.
    fn on_track_changed(&mut self) {
        let Some(seg) = self.segments.front().copied() else {
            return;
        };
        let index = {
            let mut q = self.queue();
            let idx = q.locate(seg.track_id, seg.queue_index);
            q.set_current(idx);
            idx
        };
        self.persister.save_current(index);

        let art_sources = self
            .app
            .try_state::<AppState>()
            .map(|s| s.config.read().library.art_sources.clone())
            .unwrap_or_default();
        let summary = self
            .db
            .open()
            .and_then(|conn| db::get_track_summary(&conn, seg.track_id, &art_sources))
            .ok()
            .flatten();
        let cover_url = summary
            .as_ref()
            .and_then(|s| s.art.as_deref())
            .and_then(|name| self.app.try_state::<AppState>()?.art.path_of(name))
            .map(|path| format!("file://{}", path.display()));
        let file_name = summary.as_ref().and_then(|s| {
            Path::new(&s.path)
                .file_stem()
                .map(|f| f.to_string_lossy().into_owned())
        });
        self.media.send(MediaUpdate::Metadata {
            title: summary.as_ref().and_then(|s| s.title.clone()).or(file_name),
            artist: summary.as_ref().and_then(|s| s.artist.clone()),
            album: summary.as_ref().and_then(|s| s.album.clone()),
            duration_ms: seg.duration_ms,
            cover_url,
        });

        self.publish_state();
        self.emit_position();
    }

    fn publish_state(&mut self) {
        let seg = self.segments.front().copied();
        let queue_index = self.queue().current_index();
        let track_id = seg.map(|s| s.track_id).or_else(|| {
            let q = self.queue();
            q.current_track().map(|(_, id)| id)
        });
        let snap = PlaybackSnapshot {
            status: self.status,
            track_id,
            queue_index,
            position_ms: self.position_ms(),
            duration_ms: seg.and_then(|s| s.duration_ms),
            volume: self.volume,
            muted: self.muted,
            mode: self.mode,
            device_name: self.output.as_ref().map(|o| o.device_name.clone()),
            sampled_at: unix_ms(),
        };
        self.media.send(MediaUpdate::Playback {
            status: snap.status,
            position_ms: snap.position_ms,
        });
        *self.snapshot.lock().unwrap_or_else(|p| p.into_inner()) = snap.clone();
        let _ = self.app.emit("playback:state", &snap);
    }

    fn report_error(&self, track_id: Option<i64>, message: impl Into<String>) {
        let message = message.into();
        log::error!("playback error (track {track_id:?}): {message}");
        let _ = self.app.emit(
            "playback:error",
            &PlaybackErrorEvent { track_id, message },
        );
    }
}
