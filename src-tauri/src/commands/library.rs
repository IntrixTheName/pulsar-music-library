//! Library IPC commands.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::playlists::emit_content;
use crate::error::{AppError, AppResult};
use crate::library::db::{self, DbProblem, DbProblemKind, SalvageCounts, TagDefinition, TagName, TrackSummary};
use crate::library::favorites::FavoriteTag;
use crate::library::tag_writer::{self, field_name, TagWriteResult};
use crate::library::scanner::{ScanLogEntry, ScanProgress, ScanReport};
use crate::playback::engine::EngineCommand;
use crate::playback::queue;
use crate::playlists::TagRenameUpdate;
use crate::state::{notify_queue_changed, AppState};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStatus {
    /// Set when the database can't be used; the UI offers a way out that fits.
    pub db_problem: Option<DbProblem>,
    pub scanning: bool,
    pub progress: Option<ScanProgress>,
}

/// All tracks as display-ready summaries.
#[tauri::command]
pub async fn library_get_tracks(app: AppHandle, state: State<'_, AppState>) -> AppResult<Vec<TrackSummary>> {
    state.ensure_db()?;
    let database = state.db.clone();
    let (art_sources, favorite) = {
        let config = state.config.read();
        (config.library.art_sources.clone(), FavoriteTag::from_config(&config.library.favorites))
    };
    let result = blocking(move || {
        let conn = database.open()?;
        let mut tracks = db::get_track_summaries(&conn, &art_sources)?;
        db::mark_favorites(&conn, &mut tracks, favorite.as_ref())?;
        Ok(tracks)
    })
    .await;
    if let Err(e) = &result {
        state.note_db_error(&app, e);
    }
    result
}

/// One track's result of a single-track tag write: its summary, or the reason it failed.
fn single(app: &AppHandle, id: i64, result: TagWriteResult) -> AppResult<TrackSummary> {
    if let Some((_, reason)) = result.failed.into_iter().next() {
        return Err(AppError::Other(reason));
    }
    if let Some(summary) = result.updated.into_iter().next() {
        return Ok(summary);
    }
    // Nothing to change: the current summary.
    let state = app.state::<AppState>();
    let conn = state.db.open()?;
    let art_sources = state.config.read().library.art_sources.clone();
    db::get_track_summary(&conn, id, &art_sources)?
        .ok_or_else(|| AppError::Other("the track is no longer in the library".into()))
}

/// Set a custom field (a native key or field name, e.g. `LOVE RATING`) of one
/// track to a single value, in the file and the library, following the safe
/// write protocol (`library::tag_writer`). Standard fields are refused.
#[tauri::command]
pub async fn library_write_tag(app: AppHandle, track_id: i64, tag: String, value: String) -> AppResult<TrackSummary> {
    blocking(move || {
        let field = field_name(&tag).to_string();
        let result = tag_writer::edit_tracks(&app, &[track_id], &field, |_| vec![value.clone()])?;
        single(&app, track_id, result)
    })
    .await
}

/// Remove value `idx` (default 0, the first) of a custom field of one track;
/// removing the last value deletes the field from the file and the library.
#[tauri::command]
pub async fn library_remove_tag(
    app: AppHandle,
    track_id: i64,
    tag: String,
    idx: Option<usize>,
) -> AppResult<TrackSummary> {
    blocking(move || {
        let field = field_name(&tag).to_string();
        let idx = idx.unwrap_or(0);
        let result = tag_writer::edit_tracks(&app, &[track_id], &field, |current| {
            let mut values = current.to_vec();
            if idx < values.len() {
                values.remove(idx);
            }
            values
        })?;
        single(&app, track_id, result)
    })
    .await
}

/// Star or un-star tracks with the favorites tag (Settings → Library → Tags).
/// Starring replaces the field's value(s) with the favorite value; un-starring
/// removes the favorite value (and the field, when nothing else is left).
#[tauri::command]
pub async fn library_set_favorite(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
    favorite: bool,
) -> AppResult<TagWriteResult> {
    let tag = FavoriteTag::from_config(&state.config.read().library.favorites)
        .ok_or_else(|| AppError::Other("favorites are off (Settings → Library → Tags)".into()))?;
    blocking(move || set_favorite(&app, &tag, &track_ids, favorite)).await
}

/// Star (`favorite`) or un-star tracks with `tag` (shared with the module API).
pub(crate) fn set_favorite(app: &AppHandle, tag: &FavoriteTag, track_ids: &[i64], favorite: bool) -> AppResult<TagWriteResult> {
    tag_writer::edit_tracks(app, track_ids, &tag.field, |current| {
        let has = current.iter().any(|v| *v == tag.value);
        match (favorite, has) {
            (true, true) | (false, false) => current.to_vec(),
            (true, false) => vec![tag.value.clone()],
            (false, true) => current.iter().filter(|v| **v != tag.value).cloned().collect(),
        }
    })
}

/// Every colloquial tag name with its usage and picker flags ("Group by", "Sort by").
#[tauri::command]
pub async fn library_get_tag_names(state: State<'_, AppState>) -> AppResult<Vec<TagName>> {
    state.ensure_db()?;
    let database = state.db.clone();
    blocking(move || {
        let conn = database.open()?;
        db::get_tag_names(&conn)
    })
    .await
}

/// `[trackId, value]` pairs for one colloquial tag name.
#[tauri::command]
pub async fn library_get_tag_values(
    state: State<'_, AppState>,
    name: String,
) -> AppResult<Vec<(i64, String)>> {
    state.ensure_db()?;
    let database = state.db.clone();
    blocking(move || {
        let conn = database.open()?;
        db::get_tag_values(&conn, &name)
    })
    .await
}

/// `[trackId, value]` for one colloquial tag name: one entry per track, with
/// multi-value tags joined by `"; "` (used to sort by any tag).
#[tauri::command]
pub async fn library_get_tag_display_values(
    state: State<'_, AppState>,
    name: String,
) -> AppResult<Vec<(i64, String)>> {
    state.ensure_db()?;
    let database = state.db.clone();
    blocking(move || {
        let conn = database.open()?;
        db::get_tag_display_values(&conn, &name)
    })
    .await
}

/// Every tag key with its colloquial name and usage (Settings → Library → Tags).
#[tauri::command]
pub async fn library_get_tag_definitions(state: State<'_, AppState>) -> AppResult<Vec<TagDefinition>> {
    state.ensure_db()?;
    let database = state.db.clone();
    blocking(move || {
        let conn = database.open()?;
        db::get_tag_definitions(&conn)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagNameResult {
    /// The updated tag table.
    pub definitions: Vec<TagDefinition>,
    /// Auto-playlists that followed the rename (or couldn't).
    pub playlists: TagRenameUpdate,
}

/// Rename a tag key's colloquial name (blank = default). When no key uses the
/// old name any more, simple-mode auto-playlists that reference it follow the
/// rename (the UI updates its own settings). Returns the updated table.
#[tauri::command]
pub async fn library_set_tag_name(
    app: AppHandle,
    state: State<'_, AppState>,
    tag: String,
    name: String,
) -> AppResult<TagNameResult> {
    state.ensure_db()?;
    let (database, store) = (state.db.clone(), state.playlists.clone());
    let result = blocking(move || {
        let conn = database.open()?;
        let rename = db::set_tag_colloquial_name(&conn, &tag, &name)?;
        let playlists = if rename.old_name_gone {
            store
                .rename_tag(&database, &rename.old_name, &rename.new_name)
                .unwrap_or_else(|e| {
                    log::warn!("could not update auto-playlists after renaming \"{}\": {e}", rename.old_name);
                    TagRenameUpdate { updated: Vec::new(), failed: vec![(String::new(), e.to_string())] }
                })
        } else {
            TagRenameUpdate::default()
        };
        Ok(TagNameResult { definitions: db::get_tag_definitions(&conn)?, playlists })
    })
    .await?;
    emit_content(&app, result.playlists.updated.clone());
    Ok(result)
}

/// Set whether a tag (and every key sharing its name) is offered in the
/// "Group by" / "Sort by" pickers; returns the updated table.
#[tauri::command]
pub async fn library_set_tag_flags(
    state: State<'_, AppState>,
    tag: String,
    allow_group: bool,
    allow_sort: bool,
) -> AppResult<Vec<TagDefinition>> {
    state.ensure_db()?;
    let database = state.db.clone();
    blocking(move || {
        let conn = database.open()?;
        db::set_tag_flags(&conn, &tag, allow_group, allow_sort)?;
        db::get_tag_definitions(&conn)
    })
    .await
}

#[tauri::command]
pub async fn library_rescan(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    state.ensure_db()?;
    state.scanner.request_scan(app);
    Ok(())
}

#[tauri::command]
pub async fn library_get_status(state: State<'_, AppState>) -> AppResult<LibraryStatus> {
    Ok(LibraryStatus {
        db_problem: state.db_problem(),
        scanning: state.scanner.is_running(),
        progress: state.scanner.progress(),
    })
}

/// Files skipped or imported with problems by the most recent scan.
#[tauri::command]
pub async fn library_get_scan_report(state: State<'_, AppState>) -> AppResult<ScanReport> {
    Ok(state.scanner.report())
}

#[tauri::command]
pub async fn library_get_scan_log(state: State<'_, AppState>) -> AppResult<Vec<ScanLogEntry>> {
    Ok(state.scanner.log_entries())
}

/// Move a database that can't be used aside, create a fresh one with what could
/// be recovered from it, and rescan. A healthy database that is only out of
/// reach for now is never moved.
#[tauri::command]
pub async fn library_reset_database(app: AppHandle, state: State<'_, AppState>) -> AppResult<SalvageCounts> {
    let label = match state.db_problem().map(|p| p.kind) {
        Some(DbProblemKind::Damaged) => "corrupt",
        Some(DbProblemKind::Newer) => "newer",
        Some(DbProblemKind::Unavailable) | None => {
            return Err(AppError::Other("the library database isn't damaged, so it was left in place".into()));
        }
    };
    if state.scanner.is_running() {
        return Err(AppError::Other("a scan is in progress; try again when it finishes".into()));
    }
    let database = state.db.clone();
    let salvaged = blocking(move || database.reset(label)).await?;
    state.set_db_problem(None);

    // Old queue entries refer to ids that no longer exist.
    state.queue().clear();
    notify_queue_changed(&app);
    state.playback.send(EngineCommand::Stop);
    // Every track id is gone; modules holding ids must start over.
    let _ = app.emit("library:reset", ());

    let folders = state.config.read().library.watched_folders.clone();
    state.watcher.set_folders(&folders);
    state.scanner.request_scan(app);
    Ok(salvaged)
}

/// Try a database that was out of reach again, without moving anything. On
/// success the library starts as it does on launch.
#[tauri::command]
pub async fn library_retry_database(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let database = state.db.clone();
    let result = blocking(move || {
        database.initialize()?;
        database.quick_check()?;
        queue::load_persisted(&database)
    })
    .await;
    let (ids, index, resume_ms) = match result {
        Ok(loaded) => loaded,
        Err(e) => {
            state.set_db_problem(Some(DbProblem::from_error(&e)));
            return Err(e);
        }
    };
    state.set_db_problem(None);
    state.queue().replace(ids, index);
    notify_queue_changed(&app);
    let resume = state.queue().current_index().map(|_| resume_ms);
    crate::start_library(&app, resume);
    Ok(())
}

/// "Force rescan": delete all tracks and tag definitions (including custom tag
/// names and picker flags) and the artwork cache, restore the vanilla
/// definitions, and rescan as if for the first time. User settings (config.toml) and the internal `config`
/// table are kept; the queue is cleared because its tracks no longer exist.
#[tauri::command]
pub async fn library_force_rescan(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    state.ensure_db()?;
    if state.scanner.is_running() {
        return Err(AppError::Other(
            "a scan is in progress; try again when it finishes".into(),
        ));
    }
    let database = state.db.clone();
    let art = state.art.clone();
    let purged = blocking(move || {
        let mut conn = database.open()?;
        db::purge_library(&mut conn)?;
        art.clear();
        Ok(())
    })
    .await;
    if let Err(e) = &purged {
        state.note_db_error(&app, e);
    }
    purged?;

    state.queue().clear();
    notify_queue_changed(&app);
    state.playback.send(EngineCommand::Stop);
    // Every track id is gone; modules holding ids must start over.
    let _ = app.emit("library:reset", ());
    state.scanner.request_scan(app);
    Ok(())
}
