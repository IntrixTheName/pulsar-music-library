//! Tauri IPC command handlers. Every command is `async` so it runs off the
//! main (UI event loop) thread; heavy work additionally goes through
//! [`blocking`] so it doesn't stall the async runtime.

pub mod library;
pub mod modules;
pub mod playlists;
pub mod playback;
pub mod settings;
pub mod updates;

use crate::error::AppResult;

/// Run blocking work (SQLite, device enumeration) on the blocking thread pool.
pub(crate) async fn blocking<T, F>(f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AppResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f).await?
}
