//! Filesystem watcher: triggers a (cheap, mtime-based) rescan when files
//! under a watched folder change while the app is running.
//!
//! Events are debounced so that copying an album in triggers one rescan,
//! not hundreds.

use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// Quiet period after the last filesystem event before rescanning.
const DEBOUNCE: Duration = Duration::from_secs(3);

pub struct LibraryWatcher {
    tx: Sender<()>,
    watcher: Mutex<Option<RecommendedWatcher>>,
}

impl LibraryWatcher {
    /// Spawn the debounce thread. Call [`LibraryWatcher::set_folders`] to start watching.
    pub fn new(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("pulsar-watcher".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    loop {
                        match rx.recv_timeout(DEBOUNCE) {
                            Ok(()) => continue,
                            Err(RecvTimeoutError::Timeout) => break,
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    log::info!("filesystem changes detected; rescanning library");
                    let state = app.state::<AppState>();
                    state.scanner.request_scan(app.clone());
                }
            })
            .expect("failed to spawn watcher thread");
        Self {
            tx,
            watcher: Mutex::new(None),
        }
    }

    /// (Re)start watching the given folders. Folders that can't be watched
    /// are logged and skipped; startup/explicit rescans still cover them.
    pub fn set_folders(&self, folders: &[String]) {
        let mut slot = self.watcher.lock().unwrap_or_else(|p| p.into_inner());
        *slot = None; // drop the old watcher first

        if folders.is_empty() {
            return;
        }

        let tx = self.tx.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            match res {
                Ok(event) => {
                    let relevant = matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                    );
                    if relevant {
                        let _ = tx.send(());
                    }
                }
                Err(e) => log::warn!("filesystem watcher error: {e}"),
            }
        });

        let mut watcher = match watcher {
            Ok(w) => w,
            Err(e) => {
                log::error!("could not create filesystem watcher: {e}");
                return;
            }
        };
        for folder in folders {
            if let Err(e) = watcher.watch(Path::new(folder), RecursiveMode::Recursive) {
                log::warn!("could not watch {folder}: {e}");
            }
        }
        *slot = Some(watcher);
    }
}
