//! Settings IPC commands. All user-facing settings live in the TOML config.

use std::path::Path;

use tauri::{AppHandle, Emitter, State};

use crate::config::{
    normalize_accent, sanitize_art, sanitize_display, sanitize_favorites, AlbumsViewConfig, ArtSource,
    Config, FavoritesConfig, FavoritesMode, PlaylistsConfig, ReplayGainConfig, Theme, TracksViewConfig,
};
use crate::library::favorites::FavoriteTag;
use crate::library::tag_writer;
use crate::error::{AppError, AppResult};
use crate::playback::engine::EngineCommand;
use crate::state::AppState;

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> AppResult<Config> {
    Ok(state.config.snapshot())
}

/// Trim whitespace and trailing separators (but keep roots like `C:\` or `/`).
fn normalize_folder(path: &str) -> String {
    let trimmed = path.trim();
    let stripped = trimmed.trim_end_matches(['/', '\\']);
    if stripped.is_empty() || stripped.ends_with(':') {
        trimmed.to_string()
    } else {
        stripped.to_string()
    }
}

/// Add a watched folder and rescan.
#[tauri::command]
pub async fn settings_add_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> AppResult<Config> {
    let folder = normalize_folder(&path);
    if !Path::new(&folder).is_dir() {
        return Err(AppError::Other(format!("{folder} is not a folder")));
    }
    state.config.update(|c| {
        if !c.library.watched_folders.iter().any(|f| f == &folder) {
            c.library.watched_folders.push(folder.clone());
        }
    });
    let config = state.config.snapshot();
    state.watcher.set_folders(&config.library.watched_folders);
    if state.ensure_db().is_ok() {
        state.scanner.request_scan(app);
    }
    Ok(config)
}

/// Remove a watched folder; the follow-up rescan removes its tracks.
#[tauri::command]
pub async fn settings_remove_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> AppResult<Config> {
    state
        .config
        .update(|c| c.library.watched_folders.retain(|f| f != &path));
    let config = state.config.snapshot();
    state.watcher.set_folders(&config.library.watched_folders);
    if state.ensure_db().is_ok() {
        state.scanner.request_scan(app);
    }
    Ok(config)
}

#[tauri::command]
pub async fn settings_set_theme(state: State<'_, AppState>, theme: Theme) -> AppResult<()> {
    state.config.update(|c| c.ui.theme = theme);
    Ok(())
}

#[tauri::command]
pub async fn settings_set_panels(
    state: State<'_, AppState>,
    left: u32,
    right: u32,
    bottom: u32,
) -> AppResult<()> {
    state.config.update(|c| {
        c.ui.panel_left_width = left;
        c.ui.panel_right_width = right;
        c.ui.panel_bottom_height = bottom;
    });
    Ok(())
}

#[tauri::command]
pub async fn settings_set_group_by(state: State<'_, AppState>, tag: String) -> AppResult<()> {
    state.config.update(|c| c.ui.library_group_by = tag);
    Ok(())
}

#[tauri::command]
pub async fn settings_set_sort_by(state: State<'_, AppState>, tag: String) -> AppResult<()> {
    state.config.update(|c| c.ui.library_sort_by = tag);
    Ok(())
}

/// Main panel layout of the Library ("albums" or "tracks").
#[tauri::command]
pub async fn settings_set_library_view(state: State<'_, AppState>, view: String) -> AppResult<()> {
    state.config.update(|c| {
        c.ui.library_view = view;
        sanitize_display(&mut c.ui);
    });
    Ok(())
}

/// What each Albums view track entry shows. Returns the stored (sanitized) value.
#[tauri::command]
pub async fn settings_set_albums_view(
    state: State<'_, AppState>,
    albums_view: AlbumsViewConfig,
) -> AppResult<AlbumsViewConfig> {
    Ok(state.config.update(|c| {
        c.ui.albums_view = albums_view;
        sanitize_display(&mut c.ui);
        c.ui.albums_view.clone()
    }))
}

/// Tracks view columns and sort order. Returns the stored (sanitized) value.
#[tauri::command]
pub async fn settings_set_tracks_view(
    state: State<'_, AppState>,
    tracks_view: TracksViewConfig,
) -> AppResult<TracksViewConfig> {
    Ok(state.config.update(|c| {
        c.ui.tracks_view = tracks_view;
        sanitize_display(&mut c.ui);
        c.ui.tracks_view.clone()
    }))
}

/// Accent color (`#rrggbb`). Returns the stored value.
#[tauri::command]
pub async fn settings_set_accent(state: State<'_, AppState>, accent: String) -> AppResult<String> {
    let accent = normalize_accent(&accent)
        .ok_or_else(|| AppError::Other(format!("\"{accent}\" is not a color like #8b5cf6")))?;
    state.config.update(|c| c.ui.accent = accent.clone());
    Ok(accent)
}

/// ReplayGain settings; the playing track picks them up at once. Returns the stored value.
#[tauri::command]
pub async fn settings_set_replaygain(
    state: State<'_, AppState>,
    replaygain: ReplayGainConfig,
) -> AppResult<ReplayGainConfig> {
    let replaygain = replaygain.sanitized();
    state.config.update(|c| c.playback.replaygain = replaygain);
    state.playback.send(EngineCommand::SetReplayGain(replaygain));
    Ok(replaygain)
}

/// Artwork sources (in order) and folder-art file names. New file names need a
/// rescan to find the images; the source order applies on the next library load.
#[tauri::command]
pub async fn settings_set_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    art_sources: Vec<ArtSource>,
    art_file_names: Vec<String>,
) -> AppResult<Config> {
    let names_changed = state.config.update(|c| {
        let before = c.library.art_file_names.clone();
        c.library.art_sources = art_sources;
        c.library.art_file_names = art_file_names;
        sanitize_art(&mut c.library);
        before != c.library.art_file_names
    });
    if names_changed && state.ensure_db().is_ok() {
        state.scanner.request_scan(app);
    }
    Ok(state.config.snapshot())
}

/// Playlist folder and refresh behavior. Returns the stored value.
#[tauri::command]
pub async fn settings_set_playlists(
    app: AppHandle,
    state: State<'_, AppState>,
    playlists: PlaylistsConfig,
) -> AppResult<PlaylistsConfig> {
    let folder = playlists.folder.trim().to_string();
    if !folder.is_empty() && !Path::new(&folder).is_absolute() {
        return Err(AppError::Other(format!("{folder} is not an absolute folder path")));
    }
    let (stored, moved) = state.config.update(|c| {
        let moved = c.playlists.folder != folder;
        c.playlists = PlaylistsConfig { folder, ..playlists };
        (c.playlists.clone(), moved)
    });
    if moved {
        state.playlists.set_root(state.playlist_root());
        if let Ok(tree) = state.playlists.tree() {
            let _ = app.emit("playlists:changed", &tree);
        }
        crate::commands::playlists::refresh_all_in_background(app);
    }
    Ok(stored)
}

/// Which tag marks favorites. A custom field must be one Pulsar may write
/// and needs a value. Returns the stored value; the UI reloads the library,
/// and auto-playlists with a Favorite rule or sort are resolved again.
#[tauri::command]
pub async fn settings_set_favorites(
    app: AppHandle,
    state: State<'_, AppState>,
    favorites: FavoritesConfig,
) -> AppResult<FavoritesConfig> {
    let mut favorites = favorites;
    if favorites.mode == FavoritesMode::Custom {
        tag_writer::validate_field_name(favorites.tag.trim()).map_err(AppError::Other)?;
        if favorites.value.trim().is_empty() {
            return Err(AppError::Other("enter the value that marks a favorite".into()));
        }
    }
    sanitize_favorites(&mut favorites);
    state.config.update(|c| c.library.favorites = favorites.clone());
    state.playlists.set_favorite_tag(FavoriteTag::from_config(&favorites));
    crate::commands::playlists::refresh_all_in_background(app);
    Ok(favorites)
}

/// The first-run welcome was finished or skipped; it isn't shown again.
#[tauri::command]
pub async fn settings_complete_setup(state: State<'_, AppState>) -> AppResult<Config> {
    state.config.update(|c| c.ui.setup_complete = true);
    log::info!("first-run setup complete");
    Ok(state.config.snapshot())
}

/// The system's Music folder, suggested by the first-run welcome (`None` when
/// there isn't one).
#[tauri::command]
pub async fn settings_default_music_folder(app: AppHandle) -> AppResult<Option<String>> {
    use tauri::Manager;
    Ok(app
        .path()
        .audio_dir()
        .ok()
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned()))
}
