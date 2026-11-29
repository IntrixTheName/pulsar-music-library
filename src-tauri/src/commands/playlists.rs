//! Playlist IPC commands (the Playlists module).
//!
//! Events: `playlists:changed` (payload: the new tree) after anything that
//! changes the sidebar, `playlists:content` (payload: ids) when playlists'
//! tracks changed (auto-playlist refresh, tracks added).

use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use crate::error::AppResult;
use crate::playlists::auto::AutoPlaylist;
use crate::playlists::{AutoPreview, PlaylistDetail, PlaylistEntry, PlaylistTree};
use crate::state::AppState;

fn emit_tree(app: &AppHandle) {
    let state = app.state::<AppState>();
    match state.playlists.tree() {
        Ok(tree) => {
            let _ = app.emit("playlists:changed", &tree);
        }
        Err(e) => log::warn!("could not list playlists: {e}"),
    }
}

pub(crate) fn emit_content(app: &AppHandle, ids: Vec<String>) {
    if !ids.is_empty() {
        let _ = app.emit("playlists:content", &ids);
    }
}

/// Refresh every auto-playlist in the background (startup / after a scan).
pub fn refresh_all_in_background(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("pulsar-playlists".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            if state.ensure_db().is_err() {
                return;
            }
            match state.playlists.refresh(&state.db, None) {
                Ok(ids) => emit_content(&app, ids),
                Err(e) => log::warn!("could not refresh auto-playlists: {e}"),
            }
        });
    if let Err(e) = spawned {
        log::warn!("could not start the auto-playlist refresh: {e}");
    }
}

/// Called when a library scan finishes.
pub fn on_scan_finished(app: &AppHandle) {
    let refresh = app
        .state::<AppState>()
        .config
        .read()
        .playlists
        .refresh_after_scan;
    if refresh {
        refresh_all_in_background(app.clone());
    }
}

#[tauri::command]
pub async fn playlists_get_tree(state: State<'_, AppState>) -> AppResult<PlaylistTree> {
    let store = state.playlists.clone();
    blocking(move || store.tree()).await
}

#[tauri::command]
pub async fn playlists_get(state: State<'_, AppState>, id: String) -> AppResult<PlaylistDetail> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    blocking(move || store.get(&db, &id)).await
}

#[tauri::command]
pub async fn playlists_create_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> AppResult<String> {
    let store = state.playlists.clone();
    let id = blocking(move || store.create_folder(&parent, &name)).await?;
    emit_tree(&app);
    Ok(id)
}

#[tauri::command]
pub async fn playlists_create_manual(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: String,
    title: String,
    description: String,
    allow_duplicates: bool,
    track_ids: Vec<i64>,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let id = blocking(move || {
        store.create_manual(&db, &folder, &title, &description, allow_duplicates, &track_ids)
    })
    .await?;
    emit_tree(&app);
    Ok(id)
}

#[tauri::command]
pub async fn playlists_create_auto(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: String,
    def: AutoPlaylist,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let id = blocking(move || store.create_auto(&db, &folder, def)).await?;
    emit_tree(&app);
    Ok(id)
}

/// Rename a folder or retitle a playlist; returns the new id.
#[tauri::command]
pub async fn playlists_rename(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let new_id = blocking(move || store.rename(&db, &id, &name)).await?;
    emit_tree(&app);
    Ok(new_id)
}

/// Copy a playlist (manual or auto) under a new title next to it; returns the new id.
#[tauri::command]
pub async fn playlists_duplicate(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let new_id = blocking(move || store.duplicate(&db, &id, &title)).await?;
    emit_tree(&app);
    Ok(new_id)
}

/// Move a playlist or folder into another folder; returns the new id.
#[tauri::command]
pub async fn playlists_move(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    folder: String,
) -> AppResult<String> {
    let store = state.playlists.clone();
    let new_id = blocking(move || store.move_to(&id, &folder)).await?;
    emit_tree(&app);
    Ok(new_id)
}

/// Move a playlist or folder to the recycle bin / trash.
#[tauri::command]
pub async fn playlists_delete(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    let store = state.playlists.clone();
    blocking(move || store.delete(&id)).await?;
    emit_tree(&app);
    Ok(())
}

/// Title, description and "allow duplicates" of a manual playlist; returns the (new) id.
#[tauri::command]
pub async fn playlists_set_info(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    title: String,
    description: String,
    allow_duplicates: bool,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let new_id =
        blocking(move || store.set_manual_info(&db, &id, &title, &description, allow_duplicates)).await?;
    emit_tree(&app);
    Ok(new_id)
}

/// Replace a manual playlist's entries (order, removals).
#[tauri::command]
pub async fn playlists_save_entries(
    state: State<'_, AppState>,
    id: String,
    entries: Vec<PlaylistEntry>,
) -> AppResult<()> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    blocking(move || store.save_entries(&db, &id, &entries)).await
}

/// Append library tracks to a manual playlist; returns how many were added.
#[tauri::command]
pub async fn playlists_add_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    track_ids: Vec<i64>,
) -> AppResult<usize> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let changed = id.clone();
    let added = blocking(move || store.add_tracks(&db, &id, &track_ids)).await?;
    emit_content(&app, vec![changed]);
    Ok(added)
}

/// Save an auto-playlist definition (refused if its query fails); returns the (new) id.
#[tauri::command]
pub async fn playlists_save_auto(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    def: AutoPlaylist,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let new_id = blocking(move || store.save_auto(&db, &id, def)).await?;
    emit_tree(&app);
    emit_content(&app, vec![new_id.clone()]);
    Ok(new_id)
}

/// Generated SQL and result count of an auto-playlist being edited.
#[tauri::command]
pub async fn playlists_preview(state: State<'_, AppState>, def: AutoPlaylist) -> AppResult<AutoPreview> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    blocking(move || Ok(store.preview(&db, &def))).await
}

/// Re-run one auto-playlist, or all of them when `id` is omitted.
#[tauri::command]
pub async fn playlists_refresh(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
) -> AppResult<()> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let ids = blocking(move || store.refresh(&db, id.as_deref())).await?;
    emit_content(&app, ids);
    Ok(())
}

/// Snapshot an auto-playlist into a manual playlist (replacing it); returns the new id.
#[tauri::command]
pub async fn playlists_convert_to_manual(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<String> {
    state.ensure_db()?;
    let (store, db) = (state.playlists.clone(), state.db.clone());
    let new_id = blocking(move || store.convert_to_manual(&db, &id)).await?;
    emit_tree(&app);
    Ok(new_id)
}

/// Re-read the playlist folder (files added or changed outside Pulsar).
#[tauri::command]
pub async fn playlists_reload(app: AppHandle, state: State<'_, AppState>) -> AppResult<PlaylistTree> {
    let store = state.playlists.clone();
    let tree = blocking(move || store.tree()).await?;
    let _ = app.emit("playlists:changed", &tree);
    refresh_all_in_background(app);
    Ok(tree)
}
