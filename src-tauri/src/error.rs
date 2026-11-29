//! Unified error type for the backend.
//!
//! Every Tauri command returns `AppResult<T>`. Errors are serialized to the
//! frontend as their display string, so the UI can surface them directly.

use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("config error: {0}")]
    Config(String),

    #[error("the library database is unavailable: {0}")]
    DbUnavailable(String),

    /// The database's schema is newer than this build: healthy, but not ours to use.
    #[error("{0}")]
    DbTooNew(String),

    #[error("{0}")]
    Other(String),
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        AppError::Other(e.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
