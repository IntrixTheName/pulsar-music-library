//! Pulsar — application setup and IPC command registration.

mod commands;
mod config;
mod error;
mod export;
mod library;
mod modules;
mod playback;
mod playlists;
mod state;
mod updates;

use std::sync::{Arc, Mutex, RwLock};

use tauri::http::{header, Response, StatusCode};
use tauri::{Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewWindow, WindowEvent};

use crate::config::{ConfigStore, UiConfig};
use crate::library::art::{self, ArtCache};
use crate::library::db::{self, Db, DbProblem};
use crate::library::scanner::Scanner;
use crate::library::watcher::LibraryWatcher;
use crate::modules::ModuleRegistry;
use crate::playback::engine::{self, EngineCommand, EngineDeps, PlaybackHandle, PlaybackSnapshot, PlaybackStatus};
use crate::playback::media_controls;
use crate::playback::queue::{self, Queue, QueuePersister};
use crate::playlists::PlaylistStore;
use crate::state::{AppState, SharedDbProblem};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        // Artwork from the cache: art://localhost/<file> (http://art.localhost/<file> on Windows).
        .register_asynchronous_uri_scheme_protocol("art", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let name = request.uri().path().trim_start_matches('/').to_string();
            std::thread::spawn(move || responder.respond(serve_art(&app, &name)));
        })
        // Module files: module://localhost/<id>/<path> (http://module.localhost/<id>/<path> on Windows).
        .register_asynchronous_uri_scheme_protocol("module", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            std::thread::spawn(move || responder.respond(serve_module_file(&app, &path)));
        })
        .setup(|app| {
            setup(app)?;
            Ok(())
        })
        .on_window_event(on_window_event)
        .invoke_handler(tauri::generate_handler![
            // library
            commands::library::library_get_tracks,
            commands::library::library_get_tag_names,
            commands::library::library_get_tag_values,
            commands::library::library_get_tag_display_values,
            commands::library::library_get_tag_definitions,
            commands::library::library_set_tag_name,
            commands::library::library_set_tag_flags,
            commands::library::library_write_tag,
            commands::library::library_remove_tag,
            commands::library::library_set_favorite,
            commands::library::library_rescan,
            commands::library::library_force_rescan,
            commands::library::library_get_status,
            commands::library::library_get_scan_report,
            commands::library::library_get_scan_log,
            commands::library::library_reset_database,
            commands::library::library_retry_database,
            // playback
            commands::playback::playback_get_state,
            commands::playback::playback_play,
            commands::playback::playback_pause,
            commands::playback::playback_toggle,
            commands::playback::playback_stop,
            commands::playback::playback_next,
            commands::playback::playback_previous,
            commands::playback::playback_seek,
            commands::playback::playback_set_volume,
            commands::playback::playback_set_muted,
            commands::playback::playback_set_mode,
            commands::playback::playback_list_devices,
            commands::playback::playback_set_device,
            // queue
            commands::playback::queue_get,
            commands::playback::queue_replace,
            commands::playback::queue_append,
            commands::playback::queue_insert_next,
            commands::playback::queue_insert_at,
            commands::playback::queue_remove,
            commands::playback::queue_move,
            commands::playback::queue_clear,
            commands::playback::queue_play_index,
            // settings
            commands::settings::settings_get,
            commands::settings::settings_add_folder,
            commands::settings::settings_remove_folder,
            commands::settings::settings_set_theme,
            commands::settings::settings_set_panels,
            commands::settings::settings_set_sort_by,
            commands::settings::settings_set_group_by,
            commands::settings::settings_set_library_view,
            commands::settings::settings_set_albums_view,
            commands::settings::settings_set_tracks_view,
            commands::settings::settings_set_accent,
            commands::settings::settings_set_replaygain,
            commands::settings::settings_set_artwork,
            commands::settings::settings_set_playlists,
            commands::settings::settings_set_favorites,
            // playlists
            commands::playlists::playlists_get_tree,
            commands::playlists::playlists_get,
            commands::playlists::playlists_create_folder,
            commands::playlists::playlists_create_manual,
            commands::playlists::playlists_create_auto,
            commands::playlists::playlists_rename,
            commands::playlists::playlists_duplicate,
            commands::playlists::playlists_move,
            commands::playlists::playlists_delete,
            commands::playlists::playlists_set_info,
            commands::playlists::playlists_save_entries,
            commands::playlists::playlists_add_tracks,
            commands::playlists::playlists_save_auto,
            commands::playlists::playlists_preview,
            commands::playlists::playlists_refresh,
            commands::playlists::playlists_convert_to_manual,
            commands::playlists::playlists_reload,
            // modules
            commands::modules::modules_list,
            commands::modules::modules_reload,
            commands::modules::modules_set_config,
            commands::modules::modules_acknowledge_trust,
            commands::modules::modules_open_folder,
            commands::modules::modules_stage_zip,
            commands::modules::modules_install_zip,
            commands::modules::modules_cancel_zip,
            commands::modules::modules_revert_to_official,
            commands::settings::settings_complete_setup,
            commands::settings::settings_default_music_folder,
            commands::updates::updates_check,
            commands::updates::updates_set_check_on_startup,
            commands::updates::updates_skip_version,
            commands::updates::updates_open_release,
            commands::modules::module_call,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Pulsar");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            on_exit(app);
        }
    });
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();

    // Platform-standard locations: %APPDATA%\Pulsar on Windows,
    // ~/.config/Pulsar (config) and ~/.local/share/Pulsar (library) on Linux.
    let config_dir = app.path().config_dir()?.join("Pulsar");
    let data_dir = app.path().data_dir()?.join("Pulsar");
    std::fs::create_dir_all(&config_dir)?;
    std::fs::create_dir_all(&data_dir)?;

    let config = ConfigStore::load(config_dir.join("config.toml"));
    // An existing library never sees the first-run welcome.
    if !config.read().ui.setup_complete && !config.read().library.watched_folders.is_empty() {
        config.update(|c| c.ui.setup_complete = true);
    }
    let cfg = config.snapshot();

    // Library database. Failure is not fatal: the UI offers a way out.
    let db = Db::new(data_dir.join("library.db"));
    let db_problem = match db.initialize() {
        Ok(()) => None,
        Err(e) => {
            log::error!("library database at {} is unavailable: {e}", db.path().display());
            Some(DbProblem::from_error(&e))
        }
    };
    let db_usable = db_problem.is_none();
    let db_problem: SharedDbProblem = Arc::new(RwLock::new(db_problem));

    // Queue (restored from the previous session).
    let (queue_ids, queue_index, resume_ms) = if db_usable {
        queue::load_persisted(&db).unwrap_or_else(|e| {
            log::warn!("could not restore queue: {e}");
            (Vec::new(), None, 0)
        })
    } else {
        (Vec::new(), None, 0)
    };
    let queue = Arc::new(Mutex::new(Queue::restore(queue_ids, queue_index)));
    let has_current = queue
        .lock()
        .map(|q| q.current_index().is_some())
        .unwrap_or(false);
    let persister = QueuePersister::new(db.clone(), db_problem.clone());

    // Playback engine + OS media session.
    let (playback, engine_rx) = PlaybackHandle::new(PlaybackSnapshot {
        status: PlaybackStatus::Stopped,
        track_id: None,
        queue_index: None,
        position_ms: 0,
        duration_ms: None,
        volume: cfg.playback.volume,
        muted: cfg.playback.muted,
        mode: cfg.playback.mode,
        device_name: None,
        sampled_at: 0,
    });
    let window = app.get_webview_window("main");
    let media = media_controls::spawn(playback.sender(), window_hwnd(window.as_ref()));
    engine::spawn(
        &playback,
        engine_rx,
        EngineDeps {
            app: handle.clone(),
            db: db.clone(),
            queue: queue.clone(),
            persister: persister.clone(),
            media,
            device: Some(cfg.playback.output_device.clone()).filter(|d| !d.is_empty()),
            replaygain: cfg.playback.replaygain,
        },
    );

    let playlists = PlaylistStore::new(state::playlist_root(&data_dir, &cfg.playlists.folder));
    playlists.set_favorite_tag(library::favorites::FavoriteTag::from_config(&cfg.library.favorites));
    let modules = ModuleRegistry::new(
        config_dir.join("modules"),
        bundled_modules_dir(app),
        data_dir.join("module-data"),
    );
    app.manage(AppState {
        art: ArtCache::new(data_dir.join("art")),
        data_dir,
        config,
        db,
        db_problem,
        scanner: Scanner::new(),
        watcher: LibraryWatcher::new(handle.clone()),
        queue,
        queue_persist: persister,
        playback: playback.clone(),
        playlists,
        modules,
        jobs: Default::default(),
    });

    if let Some(window) = &window {
        restore_window(window, &cfg.ui);
        let _ = window.show();
    }

    if db_usable {
        // The window is up; check the whole database before anything writes to it.
        let resume = has_current.then_some(resume_ms);
        let checked = std::thread::Builder::new().name("pulsar-db-check".into()).spawn(move || {
            let state = handle.state::<AppState>();
            match state.db.quick_check() {
                Err(e) if db::is_corruption(&e) => state.note_db_error(&handle, &e),
                result => {
                    if let Err(e) = result {
                        log::warn!("could not check the library database: {e}");
                    }
                    start_library(&handle, resume);
                }
            }
        });
        if let Err(e) = checked {
            log::error!("failed to spawn the database check: {e}");
        }
    }
    Ok(())
}

/// Start what needs a working database: the folder watcher, the rescan on
/// launch (cheap for unchanged files), resuming playback, auto-playlists.
pub(crate) fn start_library(app: &tauri::AppHandle, resume_ms: Option<u64>) {
    let state = app.state::<AppState>();
    let cfg = state.config.snapshot();
    state.watcher.set_folders(&cfg.library.watched_folders);
    if !cfg.library.watched_folders.is_empty() {
        state.scanner.request_scan(app.clone());
    }
    if let Some(start_ms) = resume_ms {
        state.playback.send(EngineCommand::Restore { start_ms });
    }
    if cfg.playlists.refresh_on_startup {
        commands::playlists::refresh_all_in_background(app.clone());
    }
}

/// The official modules shipped with Pulsar: `<resources>/modules` in an
/// installed build. Debug builds read the build output in the repository
/// (`build/modules`, from `npm run build:modules`) so module changes don't
/// need a Rust rebuild.
fn bundled_modules_dir(app: &tauri::App) -> Option<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    {
        let dev = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../build/modules");
        if let Ok(dev) = dev.canonicalize() {
            // Without the `\\?\` prefix Windows adds, for display.
            let text = dev.to_string_lossy().into_owned();
            return Some(text.strip_prefix(r"\\?\").map(Into::into).unwrap_or(dev));
        }
    }
    let dir = app.path().resource_dir().ok()?.join("modules");
    dir.is_dir().then_some(dir)
}

/// Response for an `art://` request: a file from the artwork cache, never
/// anything else (names are validated by [`ArtCache::path_of`]).
fn serve_art(app: &tauri::AppHandle, name: &str) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap_or_default()
    };
    let Some(state) = app.try_state::<AppState>() else {
        return not_found();
    };
    let Some(path) = state.art.path_of(name) else {
        return not_found();
    };
    match std::fs::read(&path) {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, art::mime_type(name))
            // Names are content hashes: the same name always means the same image.
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .unwrap_or_else(|_| not_found()),
        Err(_) => not_found(),
    }
}

/// Response for a `module://<id>/<path>` request: a file inside an installed,
/// loadable module's folder, never anything else
/// ([`ModuleRegistry::resolve_file`]).
fn serve_module_file(app: &tauri::AppHandle, uri_path: &str) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Vec::new())
            .unwrap_or_default()
    };
    let Some(state) = app.try_state::<AppState>() else {
        return not_found();
    };
    let decoded = percent_decode(uri_path.trim_start_matches('/'));
    let Some((id, path)) = decoded.split_once('/') else {
        return not_found();
    };
    let Some(file) = state.modules.resolve_file(id, path) else {
        log::debug!("module file not served: {decoded}");
        return not_found();
    };
    match std::fs::read(&file) {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, crate::modules::mime_type(&file))
            // Modules change on disk during development; "Reload modules"
            // also adds a version query to the entry point's URL.
            .header(header::CACHE_CONTROL, "no-cache")
            // The UI is served from another origin (tauri.localhost or the
            // dev server); ES module imports need CORS.
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .unwrap_or_else(|_| not_found()),
        Err(_) => not_found(),
    }
}

/// Decode `%XX` escapes in a URI path (invalid sequences are kept as-is).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(target_os = "windows")]
fn window_hwnd(window: Option<&WebviewWindow>) -> Option<usize> {
    window.and_then(|w| w.hwnd().ok()).map(|h| h.0 as usize)
}

#[cfg(not(target_os = "windows"))]
fn window_hwnd(_window: Option<&WebviewWindow>) -> Option<usize> {
    None
}

/// Apply saved window geometry, ignoring positions that are off every monitor.
fn restore_window(window: &WebviewWindow, ui: &UiConfig) {
    let _ = window.set_size(PhysicalSize::new(
        ui.window_width.max(640),
        ui.window_height.max(400),
    ));

    let on_screen = match (ui.window_x, ui.window_y) {
        (Some(x), Some(y)) => window
            .available_monitors()
            .map(|monitors| {
                monitors.iter().any(|m| {
                    let p = m.position();
                    let s = m.size();
                    x + 50 >= p.x
                        && x < p.x + s.width as i32 - 50
                        && y >= p.y
                        && y < p.y + s.height as i32 - 50
                })
            })
            .unwrap_or(false)
            .then_some((x, y)),
        _ => None,
    };
    match on_screen {
        Some((x, y)) => {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
        None => {
            let _ = window.center();
        }
    }
    if ui.window_maximized {
        let _ = window.maximize();
    }
}

/// Track window geometry in memory; it's written to disk on close/exit.
fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let Some(state) = window.try_state::<AppState>() else {
        return;
    };
    match event {
        WindowEvent::Moved(pos) => {
            let minimized = window.is_minimized().unwrap_or(false);
            let maximized = window.is_maximized().unwrap_or(false);
            if !minimized && !maximized {
                state.config.update_silent(|c| {
                    c.ui.window_x = Some(pos.x);
                    c.ui.window_y = Some(pos.y);
                });
            }
        }
        WindowEvent::Resized(size) => {
            let minimized = window.is_minimized().unwrap_or(false);
            if minimized || size.width == 0 || size.height == 0 {
                return;
            }
            let maximized = window.is_maximized().unwrap_or(false);
            state.config.update_silent(|c| {
                c.ui.window_maximized = maximized;
                if !maximized {
                    c.ui.window_width = size.width;
                    c.ui.window_height = size.height;
                }
            });
        }
        WindowEvent::CloseRequested { .. } => state.config.save_now(),
        _ => {}
    }
}

/// Persist everything synchronously before the process exits.
fn on_exit(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let snapshot = state.playback.snapshot();
    if state.ensure_db().is_ok() {
        let queue = state.queue().snapshot();
        let result = state.db.open().and_then(|mut conn| {
            db::save_queue(&mut conn, &queue.track_ids)?;
            let index = queue.current_index.map(|i| i.to_string()).unwrap_or_default();
            db::set_meta(&conn, db::META_QUEUE_INDEX, &index)?;
            let position = match snapshot.status {
                PlaybackStatus::Stopped => 0,
                _ => snapshot.position_ms,
            };
            db::set_meta(&conn, db::META_QUEUE_POSITION_MS, &position.to_string())?;
            Ok(())
        });
        if let Err(e) = result {
            log::error!("failed to persist queue on exit: {e}");
        }
    }
    state.config.save_now();
    state.playback.send(EngineCommand::Shutdown);
}
