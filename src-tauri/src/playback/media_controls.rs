//! OS media session integration via `souvlaki`:
//! Windows System Media Transport Controls (SMTC) and Linux MPRIS.
//!
//! This is what makes keyboard media keys (play/pause/next/previous/stop),
//! headset buttons and OS media overlays control Pulsar. Hardware volume/mute
//! keys stay with the OS mixer by design; in-app volume shortcuts exist too.

use std::ffi::c_void;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
    PlatformConfig, SeekDirection,
};

use super::engine::{EngineCommand, PlaybackStatus};

/// Seek step for "seek forward/backward" media events.
const SEEK_STEP_MS: i64 = 10_000;

pub enum MediaUpdate {
    Metadata {
        title: Option<String>,
        artist: Option<String>,
        album: Option<String>,
        duration_ms: Option<u64>,
        /// `file://` URL of the artwork in the art cache.
        cover_url: Option<String>,
    },
    Playback {
        status: PlaybackStatus,
        position_ms: u64,
    },
}

/// Cheap, cloneable handle; a no-op when media controls are unavailable.
#[derive(Clone)]
pub struct MediaHandle {
    tx: Option<Sender<MediaUpdate>>,
}

impl MediaHandle {
    pub fn disabled() -> Self {
        Self { tx: None }
    }

    pub fn send(&self, update: MediaUpdate) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(update);
        }
    }
}

/// Create the media session. Must be called on the main thread (inside Tauri's
/// `setup`); `hwnd` is the main window handle on Windows (as an integer).
pub fn spawn(engine_tx: Sender<EngineCommand>, hwnd: Option<usize>) -> MediaHandle {
    if cfg!(target_os = "windows") && hwnd.is_none() {
        log::warn!("no window handle; OS media controls disabled");
        return MediaHandle::disabled();
    }

    let config = PlatformConfig {
        dbus_name: "pulsar",
        display_name: "Pulsar",
        hwnd: hwnd.map(|h| h as *mut c_void),
    };

    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("OS media controls unavailable: {e:?}");
            return MediaHandle::disabled();
        }
    };

    let attach = controls.attach(move |event: MediaControlEvent| {
        let cmd = match event {
            MediaControlEvent::Play => Some(EngineCommand::Play),
            MediaControlEvent::Pause => Some(EngineCommand::Pause),
            MediaControlEvent::Toggle => Some(EngineCommand::Toggle),
            MediaControlEvent::Next => Some(EngineCommand::Next),
            MediaControlEvent::Previous => Some(EngineCommand::Previous),
            MediaControlEvent::Stop => Some(EngineCommand::Stop),
            MediaControlEvent::Seek(SeekDirection::Forward) => {
                Some(EngineCommand::SeekRelative(SEEK_STEP_MS))
            }
            MediaControlEvent::Seek(SeekDirection::Backward) => {
                Some(EngineCommand::SeekRelative(-SEEK_STEP_MS))
            }
            MediaControlEvent::SeekBy(SeekDirection::Forward, d) => {
                Some(EngineCommand::SeekRelative(d.as_millis() as i64))
            }
            MediaControlEvent::SeekBy(SeekDirection::Backward, d) => {
                Some(EngineCommand::SeekRelative(-(d.as_millis() as i64)))
            }
            MediaControlEvent::SetPosition(MediaPosition(d)) => {
                Some(EngineCommand::Seek(d.as_millis() as u64))
            }
            _ => None,
        };
        if let Some(cmd) = cmd {
            let _ = engine_tx.send(cmd);
        }
    });
    if let Err(e) = attach {
        log::warn!("could not attach OS media control handler: {e:?}");
        return MediaHandle::disabled();
    }

    let (tx, rx) = mpsc::channel::<MediaUpdate>();
    let spawned = std::thread::Builder::new()
        .name("pulsar-media-controls".into())
        .spawn(move || {
            let mut controls = controls;
            while let Ok(update) = rx.recv() {
                let result = match update {
                    MediaUpdate::Metadata {
                        title,
                        artist,
                        album,
                        duration_ms,
                        cover_url,
                    } => controls.set_metadata(MediaMetadata {
                        title: title.as_deref(),
                        artist: artist.as_deref(),
                        album: album.as_deref(),
                        duration: duration_ms.map(Duration::from_millis),
                        cover_url: cover_url.as_deref(),
                    }),
                    MediaUpdate::Playback {
                        status,
                        position_ms,
                    } => {
                        let progress = Some(MediaPosition(Duration::from_millis(position_ms)));
                        controls.set_playback(match status {
                            PlaybackStatus::Playing => MediaPlayback::Playing { progress },
                            PlaybackStatus::Paused => MediaPlayback::Paused { progress },
                            PlaybackStatus::Stopped => MediaPlayback::Stopped,
                        })
                    }
                };
                if let Err(e) = result {
                    log::debug!("media controls update failed: {e:?}");
                }
            }
        });
    match spawned {
        Ok(_) => MediaHandle { tx: Some(tx) },
        Err(e) => {
            log::warn!("could not spawn media controls thread: {e}");
            MediaHandle::disabled()
        }
    }
}
