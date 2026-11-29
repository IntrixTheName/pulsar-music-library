//! Module management (Settings → General → Modules) and the module API entry
//! point. Modules themselves only use [`module_call`]; the other commands are
//! for Pulsar's own UI.

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::config::{ModulesConfig, BUILTIN_MODULES};
use crate::error::{AppError, AppResult};
use crate::modules::install::{self, ZipPreview};
use crate::modules::{self, ModuleInfo, API_VERSION};
use crate::state::AppState;

/// The installed modules plus the `[modules]` config section.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleList {
    pub modules: Vec<ModuleInfo>,
    pub config: ModulesConfig,
    /// The module API version this build implements.
    pub api_version: u32,
    /// Absolute path of the modules folder.
    pub folder: String,
}

fn module_list(state: &AppState, modules: Vec<ModuleInfo>) -> ModuleList {
    ModuleList {
        modules,
        config: state.config.read().modules.clone(),
        api_version: API_VERSION,
        folder: state.modules.dir().to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub async fn modules_list(state: State<'_, AppState>) -> AppResult<ModuleList> {
    Ok(module_list(&state, state.modules.list()))
}

/// Re-read the modules folder ("Reload modules").
#[tauri::command]
pub async fn modules_reload(state: State<'_, AppState>) -> AppResult<ModuleList> {
    let registry = state.modules.clone();
    let found = blocking(move || Ok(registry.reload())).await?;
    Ok(module_list(&state, found))
}

/// Save the nav-bar order and which modules are on. A module that can't be
/// loaded can't be switched on. Returns the stored (sanitized) section.
#[tauri::command]
pub async fn modules_set_config(
    state: State<'_, AppState>,
    order: Vec<String>,
    enabled: Vec<String>,
) -> AppResult<ModulesConfig> {
    let current = state.config.read().modules.enabled.clone();
    for id in &enabled {
        // Already-enabled modules stay on even if they broke since (the UI
        // shows their error); newly enabled ones must load.
        if !current.contains(id) && !BUILTIN_MODULES.contains(&id.as_str()) {
            state.modules.loadable(id)?;
        }
    }
    let stored = state.config.update(|c| {
        c.modules.order = order;
        c.modules.enabled = enabled;
        crate::config::sanitize_modules(&mut c.modules);
        c.modules.clone()
    });
    // A module that was turned off stops its background jobs.
    for id in current.iter().filter(|id| !stored.enabled.contains(id)) {
        state.jobs.cancel_module(id);
    }
    log::info!("modules enabled: {:?}", stored.enabled);
    Ok(stored)
}

/// The "only enable modules from authors you trust" warning was confirmed.
#[tauri::command]
pub async fn modules_acknowledge_trust(state: State<'_, AppState>) -> AppResult<()> {
    state.config.update(|c| c.modules.trust_acknowledged = true);
    Ok(())
}

/// "Install from zip…", step 1: check and unpack the zip the user picked into
/// a staging folder, and say what it holds and what it would replace.
#[tauri::command]
pub async fn modules_stage_zip(state: State<'_, AppState>, path: String) -> AppResult<ZipPreview> {
    let registry = state.modules.clone();
    blocking(move || {
        // Look the module up after reading its id; `stage` checks they match.
        let preview = install::stage(registry.dir(), std::path::Path::new(&path), None)?;
        let installed = registry.get(&preview.module.id);
        Ok(ZipPreview { installed, ..preview })
    })
    .await
}

/// "Install from zip…", step 2: the user confirmed. `replace` must be true when
/// the module is already in the user's modules folder. The installed module
/// starts off unless it was on before (then it reloads with the new files).
#[tauri::command]
pub async fn modules_install_zip(state: State<'_, AppState>, token: String, replace: bool) -> AppResult<ModuleList> {
    let registry = state.modules.clone();
    let found = blocking(move || {
        install::commit(registry.dir(), &token, replace)?;
        Ok(registry.reload())
    })
    .await?;
    Ok(module_list(&state, found))
}

/// "Revert to bundled": remove the user's copy of an official module (to the
/// recycle bin) and use Pulsar's own copy again. A module that was on stays on
/// and loads the official files.
#[tauri::command]
pub async fn modules_revert_to_official(state: State<'_, AppState>, id: String) -> AppResult<ModuleList> {
    let registry = state.modules.clone();
    let found = blocking(move || registry.revert_to_official(&id)).await?;
    Ok(module_list(&state, found))
}

/// "Install from zip…" cancelled: remove the staged files.
#[tauri::command]
pub async fn modules_cancel_zip(state: State<'_, AppState>, token: String) -> AppResult<()> {
    let registry = state.modules.clone();
    blocking(move || install::cancel(registry.dir(), &token)).await
}

/// Open the modules folder in the system file manager.
#[tauri::command]
pub async fn modules_open_folder(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let dir = state.modules.dir().to_path_buf();
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| AppError::Other(format!("could not open {}: {e}", dir.display())))
}

/// One module API call (see `modules::api`).
#[tauri::command]
pub async fn module_call(app: AppHandle, module_id: String, method: String, args: Value) -> AppResult<Value> {
    blocking(move || modules::api::call(&app, &module_id, &method, args)).await
}
