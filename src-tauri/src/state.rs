//! Shared application state, managed by Tauri and available to every command.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use tauri::{AppHandle, Emitter, Manager};

use crate::config::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::library::art::ArtCache;
use crate::library::db::{self, Db, DbProblem, DbProblemKind};
use crate::library::scanner::Scanner;
use crate::library::watcher::LibraryWatcher;
use crate::modules::jobs::JobRegistry;
use crate::modules::ModuleRegistry;
use crate::playback::engine::PlaybackHandle;
use crate::playback::queue::{Queue, QueuePersister};
use crate::playlists::PlaylistStore;

/// `Some` while the library database can't be used. Shared with the queue
/// saver, which has no access to [`AppState`].
pub type SharedDbProblem = Arc<RwLock<Option<DbProblem>>>;

pub struct AppState {
    /// `<platform data dir>/Pulsar`: library.db, the artwork cache, playlists.
    pub data_dir: PathBuf,
    pub config: ConfigStore,
    pub db: Db,
    pub art: ArtCache,
    /// What is wrong with the library database, if anything; the UI offers a
    /// way out that fits it instead of the app crashing.
    pub db_problem: SharedDbProblem,
    pub scanner: Scanner,
    pub watcher: LibraryWatcher,
    pub queue: Arc<Mutex<Queue>>,
    pub queue_persist: QueuePersister,
    pub playback: PlaybackHandle,
    pub playlists: PlaylistStore,
    /// Installed modules (`<config dir>/Pulsar/modules`, plus the bundled
    /// official modules).
    pub modules: ModuleRegistry,
    /// Long-running jobs started by modules.
    pub jobs: JobRegistry,
}

impl AppState {
    /// The playlist folder: Settings → Playlists, else `<data dir>/playlists`.
    pub fn playlist_root(&self) -> PathBuf {
        playlist_root(&self.data_dir, &self.config.read().playlists.folder)
    }

    pub fn ensure_db(&self) -> AppResult<()> {
        match &*self.db_problem.read().unwrap_or_else(|p| p.into_inner()) {
            Some(problem) => Err(AppError::DbUnavailable(problem.message.clone())),
            None => Ok(()),
        }
    }

    pub fn set_db_problem(&self, problem: Option<DbProblem>) {
        *self.db_problem.write().unwrap_or_else(|p| p.into_inner()) = problem;
    }

    pub fn db_problem(&self) -> Option<DbProblem> {
        self.db_problem
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// A query failed. If SQLite reported damage, the database stops being used
    /// from now on and the UI offers Rebuild library; any other error is left
    /// to the caller.
    pub fn note_db_error(&self, app: &AppHandle, error: &AppError) {
        if !db::is_corruption(error) {
            return;
        }
        let problem = DbProblem { kind: DbProblemKind::Damaged, message: error.to_string() };
        {
            let mut slot = self.db_problem.write().unwrap_or_else(|p| p.into_inner());
            if slot.is_some() {
                return;
            }
            *slot = Some(problem.clone());
        }
        log::error!("library database at {} is damaged: {error}", self.db.path().display());
        self.watcher.set_folders(&[]);
        let _ = app.emit("library:db_problem", &problem);
    }

    pub fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|p| p.into_inner())
    }
}

pub fn playlist_root(data_dir: &std::path::Path, folder: &str) -> PathBuf {
    match folder.trim() {
        "" => data_dir.join("playlists"),
        f => PathBuf::from(f),
    }
}

/// Emit the full queue to the UI and persist it. Call after any queue edit.
pub fn notify_queue_changed(app: &AppHandle) {
    let state = app.state::<AppState>();
    let snapshot = state.queue().snapshot();
    state.queue_persist.save_full(&snapshot);
    let _ = app.emit("queue:changed", &snapshot);
}
