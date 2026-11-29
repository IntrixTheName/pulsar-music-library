//! The opt-in update check (Settings → General → Updates); see `crate::updates`.

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::config::UpdatesConfig;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::updates::{self, UpdateCheck};

/// Ask GitHub for the latest release ("Check now", or at startup when the
/// user turned that on).
#[tauri::command]
pub async fn updates_check(app: AppHandle) -> AppResult<UpdateCheck> {
    let current = app.package_info().version.to_string();
    blocking(move || updates::check(&current)).await
}

/// Turn the check at startup on or off. Returns the stored section.
#[tauri::command]
pub async fn updates_set_check_on_startup(state: State<'_, AppState>, enabled: bool) -> AppResult<UpdatesConfig> {
    Ok(state.config.update(|c| {
        c.updates.check_on_startup = enabled;
        c.updates.clone()
    }))
}

/// "Skip this version": its notice isn't shown again ("" clears it).
#[tauri::command]
pub async fn updates_skip_version(state: State<'_, AppState>, version: String) -> AppResult<UpdatesConfig> {
    let version = updates::tag_version(&version).chars().take(64).collect::<String>();
    Ok(state.config.update(|c| {
        c.updates.skipped_version = version;
        c.updates.clone()
    }))
}

/// Open the Releases page, or a release on it, in the browser. Other URLs are
/// refused.
#[tauri::command]
pub async fn updates_open_release(app: AppHandle, url: Option<String>) -> AppResult<()> {
    let url = url.unwrap_or_else(|| updates::RELEASES_PAGE.to_string());
    if !updates::is_release_url(&url) {
        return Err(AppError::Other("only Pulsar's release pages can be opened".into()));
    }
    app.opener()
        .open_url(&url, None::<&str>)
        .map_err(|e| AppError::Other(format!("could not open {url}: {e}")))
}
