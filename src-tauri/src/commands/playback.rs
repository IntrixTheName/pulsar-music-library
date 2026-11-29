//! Playback and queue IPC commands.

use tauri::{AppHandle, State};

use super::blocking;
use crate::config::PlaybackMode;
use crate::error::AppResult;
use crate::playback::engine::{EngineCommand, PlaybackSnapshot};
use crate::playback::output;
use crate::playback::queue::QueueSnapshot;
use crate::state::{notify_queue_changed, AppState};

// ---- Transport ----------------------------------------------------------------

#[tauri::command]
pub async fn playback_get_state(state: State<'_, AppState>) -> AppResult<PlaybackSnapshot> {
    Ok(state.playback.snapshot())
}

#[tauri::command]
pub async fn playback_play(state: State<'_, AppState>) -> AppResult<()> {
    state.playback.send(EngineCommand::Play);
    Ok(())
}

#[tauri::command]
pub async fn playback_pause(state: State<'_, AppState>) -> AppResult<()> {
    state.playback.send(EngineCommand::Pause);
    Ok(())
}

#[tauri::command]
pub async fn playback_toggle(state: State<'_, AppState>) -> AppResult<()> {
    state.playback.send(EngineCommand::Toggle);
    Ok(())
}

#[tauri::command]
pub async fn playback_stop(state: State<'_, AppState>) -> AppResult<()> {
    state.playback.send(EngineCommand::Stop);
    Ok(())
}

#[tauri::command]
pub async fn playback_next(state: State<'_, AppState>) -> AppResult<()> {
    state.playback.send(EngineCommand::Next);
    Ok(())
}

#[tauri::command]
pub async fn playback_previous(state: State<'_, AppState>) -> AppResult<()> {
    state.playback.send(EngineCommand::Previous);
    Ok(())
}

#[tauri::command]
pub async fn playback_seek(state: State<'_, AppState>, position_ms: u64) -> AppResult<()> {
    state.playback.send(EngineCommand::Seek(position_ms));
    Ok(())
}

#[tauri::command]
pub async fn playback_set_volume(state: State<'_, AppState>, volume: f32) -> AppResult<()> {
    let volume = volume.clamp(0.0, 1.0);
    state.config.update(|c| c.playback.volume = volume);
    state.playback.send(EngineCommand::SetVolume(volume));
    Ok(())
}

#[tauri::command]
pub async fn playback_set_muted(state: State<'_, AppState>, muted: bool) -> AppResult<()> {
    state.config.update(|c| c.playback.muted = muted);
    state.playback.send(EngineCommand::SetMuted(muted));
    Ok(())
}

#[tauri::command]
pub async fn playback_set_mode(state: State<'_, AppState>, mode: PlaybackMode) -> AppResult<()> {
    state.config.update(|c| c.playback.mode = mode);
    state.playback.send(EngineCommand::SetMode(mode));
    Ok(())
}

// ---- Output devices -------------------------------------------------------------

#[tauri::command]
pub async fn playback_list_devices() -> AppResult<Vec<String>> {
    blocking(|| Ok(output::list_devices())).await
}

/// `None` or empty = system default.
#[tauri::command]
pub async fn playback_set_device(state: State<'_, AppState>, name: Option<String>) -> AppResult<()> {
    let name = name.filter(|n| !n.is_empty());
    state
        .config
        .update(|c| c.playback.output_device = name.clone().unwrap_or_default());
    state.playback.send(EngineCommand::SetDevice(name));
    Ok(())
}

// ---- Queue ----------------------------------------------------------------------

#[tauri::command]
pub async fn queue_get(state: State<'_, AppState>) -> AppResult<QueueSnapshot> {
    Ok(state.queue().snapshot())
}

/// Replace the queue (e.g. with the current library view) and optionally
/// start playing at `start_index`.
#[tauri::command]
pub async fn queue_replace(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
    start_index: Option<usize>,
    play: bool,
) -> AppResult<()> {
    state.queue().replace(track_ids, start_index);
    notify_queue_changed(&app);
    if play {
        if let Some(i) = start_index {
            state.playback.send(EngineCommand::PlayIndex(i));
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn queue_append(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
) -> AppResult<()> {
    state.queue().append(&track_ids);
    notify_queue_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn queue_insert_next(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
) -> AppResult<()> {
    state.queue().insert_next(&track_ids);
    notify_queue_changed(&app);
    Ok(())
}

/// Insert tracks before queue index `index` (e.g. a drop target).
#[tauri::command]
pub async fn queue_insert_at(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<i64>,
    index: usize,
) -> AppResult<()> {
    state.queue().insert_at(index, &track_ids);
    notify_queue_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn queue_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    indices: Vec<usize>,
) -> AppResult<()> {
    state.queue().remove(&indices);
    notify_queue_changed(&app);
    Ok(())
}

/// Move the items at `indices` to sit before original index `to`.
#[tauri::command]
pub async fn queue_move(
    app: AppHandle,
    state: State<'_, AppState>,
    indices: Vec<usize>,
    to: usize,
) -> AppResult<()> {
    state.queue().move_items(&indices, to);
    notify_queue_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn queue_clear(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    state.queue().clear();
    notify_queue_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn queue_play_index(state: State<'_, AppState>, index: usize) -> AppResult<()> {
    state.playback.send(EngineCommand::PlayIndex(index));
    Ok(())
}
