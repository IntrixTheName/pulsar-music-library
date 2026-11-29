//! The backend half of the module API (version [`API_VERSION`](super::API_VERSION)).
//!
//! Every call a module makes through its `pulsar` object that needs the
//! backend arrives here as `module_call(moduleId, method, args)`. This
//! dispatcher is the stable surface: it maps API methods onto Pulsar's
//! internal functions and returns API-shaped data (never internal structs
//! such as `TrackSummary`), so internals can change without breaking modules.
//! Every call is logged with the module id (debug level); every write at info
//! level, and writes to music files are also added to the session log
//! (Settings → Library).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult};
use crate::library::db::{self, TrackSummary};
use crate::library::favorites::FavoriteTag;
use crate::library::file_moves::{self, MoveItem};
use crate::library::inbox::{self, ImportOptions, ImportRequest};
use crate::library::loudness;
use crate::library::lyrics::{self, LyricLine};
use crate::export::{self, SyncOptions, SyncRequest};
use crate::library::pictures::{self, PictureAction};
use crate::library::tag_writer::{self, field_name, LyricsText, TagWriteResult};
use crate::library::tags;
use crate::playback::engine::{EngineCommand, PlaybackSnapshot};
use crate::playlists::sql;
use crate::state::{notify_queue_changed, AppState};

/// `getTracks` without ids above this many ids loads every summary at once
/// instead of one query per track.
const BULK_THRESHOLD: usize = 200;

/// Run one API call for `module_id`. Blocking; the command runs it on the
/// blocking pool.
pub fn call(app: &AppHandle, module_id: &str, method: &str, args: Value) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let module = state.modules.loadable(module_id)?;
    if !state.config.read().modules.enabled.iter().any(|id| id == module_id) {
        return Err(AppError::Other(format!("module \"{module_id}\" is disabled")));
    }
    log::debug!("module \"{module_id}\": {method}");
    let ctx = Ctx { app, state: &state, id: module_id, name: &module.name };
    let result = dispatch(&ctx, method, args);
    if let Err(e) = &result {
        log::debug!("module \"{module_id}\": {method} failed: {e}");
    }
    result
}

struct Ctx<'a> {
    app: &'a AppHandle,
    state: &'a AppState,
    id: &'a str,
    name: &'a str,
}

fn parse<T: for<'de> Deserialize<'de>>(method: &str, args: Value) -> AppResult<T> {
    // `undefined` arguments arrive as null; treat them like `{}`.
    let args = if args.is_null() { json!({}) } else { args };
    serde_json::from_value(args).map_err(|e| AppError::Other(format!("{method}: invalid arguments: {e}")))
}

fn to_value<T: Serialize>(v: T) -> AppResult<Value> {
    serde_json::to_value(v).map_err(|e| AppError::Other(e.to_string()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackIds {
    #[serde(default)]
    track_ids: Option<Vec<i64>>,
}

#[derive(Deserialize)]
struct MoveFilesArgs {
    items: Vec<MoveItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportFilesArgs {
    #[serde(flatten)]
    request: ImportRequest,
    #[serde(default)]
    options: ImportOptions,
}

#[derive(Deserialize)]
struct KeysArgs {
    keys: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackIdArg {
    track_id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetTagArgs {
    track_id: i64,
    key: String,
    values: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoveTagArgs {
    track_id: i64,
    key: String,
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FavoriteArgs {
    track_ids: Vec<i64>,
    favorite: bool,
}

#[derive(Deserialize)]
struct SearchArgs {
    query: String,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeekArgs {
    position_ms: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InsertArgs {
    track_ids: Vec<i64>,
    /// "end", "next" or a queue index.
    at: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueItem {
    index: usize,
    track_id: i64,
}

#[derive(Deserialize)]
struct RemoveArgs {
    items: Vec<QueueItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveArgs {
    index: usize,
    track_id: i64,
    to: usize,
}

#[derive(Deserialize)]
struct KeyArgs {
    key: String,
}

#[derive(Deserialize)]
struct QueryArgs {
    sql: String,
    #[serde(default)]
    params: Vec<Value>,
}

#[derive(Deserialize)]
struct CountArgs {
    #[serde(default)]
    count: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JobArgs {
    job_id: u64,
}

/// Most items `queue.upcoming` returns.
const MAX_UPCOMING: usize = 1000;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct WriteTagsArgs {
    track_id: i64,
    changes: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct WriteTagsBatchArgs {
    entries: Vec<WriteTagsArgs>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistArgs {
    playlist_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetLyricsArgs {
    track_id: i64,
    lyrics: Vec<LyricsText>,
}

#[derive(Deserialize, Default)]
struct FileFilter {
    name: String,
    extensions: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct OpenTextArgs {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    filters: Vec<FileFilter>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveTextArgs {
    text: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    default_name: Option<String>,
    #[serde(default)]
    filters: Vec<FileFilter>,
}

/// Largest text file `files.openText` reads / `files.saveText` writes.
const MAX_TEXT_FILE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WritePicturesArgs {
    track_ids: Vec<i64>,
    action: PictureAction,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveFolderImageArgs {
    track_ids: Vec<i64>,
    image: String,
    #[serde(default)]
    replace: bool,
}

#[derive(Deserialize)]
struct ImportImageArgs {
    /// Base64 (a `data:` URL prefix is accepted).
    data: String,
}

#[derive(Deserialize)]
struct ImageArgs {
    image: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResizeImageArgs {
    image: String,
    max_size: u32,
    #[serde(default = "default_quality")]
    quality: u8,
}

fn default_quality() -> u8 {
    90
}

#[derive(Deserialize, Default)]
struct TitleArgs {
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RootArgs {
    root_id: String,
}

#[derive(Deserialize)]
struct ExportSyncArgs {
    #[serde(flatten)]
    request: SyncRequest,
    #[serde(default)]
    options: SyncOptions,
    /// The profile's name, for the job label.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, Default)]
struct OpenImageArgs {
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
struct SetSettingArgs {
    key: String,
    value: Value,
}

#[derive(Deserialize)]
struct PathArgs {
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct WriteArgs {
    path: String,
    text: String,
}

fn dispatch(ctx: &Ctx, method: &str, args: Value) -> AppResult<Value> {
    let state = ctx.state;
    match method {
        // ---- library ----------------------------------------------------------
        "library.getTracks" => {
            let a: TrackIds = parse(method, args)?;
            to_value(get_tracks(state, a.track_ids.as_deref())?)
        }
        "library.getTags" => {
            let a: TrackIds = parse(method, args)?;
            to_value(get_tags(state, &a.track_ids.unwrap_or_default())?)
        }
        "library.getFields" => to_value(get_fields(state)?),
        "library.getArtwork" => {
            let a: TrackIds = parse(method, args)?;
            let tracks = get_tracks(state, Some(&a.track_ids.unwrap_or_default()))?;
            to_value(tracks.into_iter().map(|t| json!({ "trackId": t.id, "art": t.art })).collect::<Vec<_>>())
        }
        "library.search" => {
            let a: SearchArgs = parse(method, args)?;
            to_value(search(state, &a.query, a.limit)?)
        }
        "library.getLyrics" => {
            let a: TrackIds = parse(method, args)?;
            to_value(get_lyrics(state, &a.track_ids.unwrap_or_default())?)
        }
        "library.writeTags" => {
            let a: WriteTagsArgs = parse(method, args)?;
            let what = describe_changes(&a.changes);
            let result = tag_writer::write_tags(ctx.app, a.track_id, a.changes)?;
            log_writes(ctx, &result, &what);
            to_value(write_result(result))
        }
        "library.writeTagsBatch" => {
            let a: WriteTagsBatchArgs = parse(method, args)?;
            state.ensure_db()?;
            if a.entries.is_empty() {
                return Err(AppError::Other("no tracks to write".into()));
            }
            let (app, module_id, module_name) = (ctx.app.clone(), ctx.id.to_string(), ctx.name.to_string());
            let n = a.entries.len();
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                format!("Saving tags of {n} track{}", if n == 1 { "" } else { "s" }),
                move |job| write_tags_batch(job, &app, &module_id, &module_name, a.entries),
            )?)
        }
        "library.measureLoudness" => {
            let a: loudness::MeasureArgs = parse(method, args)?;
            state.ensure_db()?;
            let n: usize = a.groups.iter().map(Vec::len).sum();
            if n == 0 {
                return Err(AppError::Other("no tracks to measure".into()));
            }
            let app = ctx.app.clone();
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                format!("Measuring {n} track{}", plural(n)),
                move |job| loudness::measure(job, &app, a),
            )?)
        }
        "library.getEditableFields" => to_value(editable_fields(state)?),
        "library.getFileTags" => {
            let a: TrackIdArg = parse(method, args)?;
            to_value(crate::library::tag_detail::get_file_tags(state, a.track_id)?)
        }

        // ---- moving and importing files (the Library Manager) -----------------------
        "library.getFolders" => to_value(file_moves::library_folders(state)),
        "library.planMoves" => {
            let a: MoveFilesArgs = parse(method, args)?;
            to_value(file_moves::preview(state, &a.items)?)
        }
        "library.moveFiles" => {
            let a: MoveFilesArgs = parse(method, args)?;
            let plan = file_moves::preview(state, &a.items)?;
            let n = plan.moves.len();
            if n == 0 {
                return Err(AppError::Other("no files to move".into()));
            }
            let text = format!(
                "\"{}\" wants to move {n} music file{} inside {}.\n\nNothing is overwritten. Manual playlists follow the files.",
                ctx.name,
                plural(n),
                list_folders(&plan.folders),
            );
            if !confirm(ctx, "Move files?", &text, "Move") {
                return Ok(Value::Null);
            }
            let (app, module_id, module_name) = (ctx.app.clone(), ctx.id.to_string(), ctx.name.to_string());
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                format!("Moving {n} file{}", plural(n)),
                move |job| file_moves::run(job, &app, &module_id, &module_name, plan),
            )?)
        }
        "library.checkRemovable" => {
            let a: KeysArgs = parse(method, args)?;
            to_value(
                a.keys
                    .iter()
                    .map(|key| json!({ "key": key, "reason": tag_writer::check_removable(key.trim()).err() }))
                    .collect::<Vec<_>>(),
            )
        }
        "library.listInbox" => {
            let a: RootArgs = parse(method, args)?;
            state.ensure_db()?;
            let (app, module_id) = (ctx.app.clone(), ctx.id.to_string());
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                "Reading the Inbox".into(),
                move |job| inbox::list(job, &app, &module_id, &a.root_id),
            )?)
        }
        "library.planImport" => {
            let a: ImportRequest = parse(method, args)?;
            to_value(inbox::preview(state, ctx.id, &a)?)
        }
        "library.importFiles" => {
            let a: ImportFilesArgs = parse(method, args)?;
            let plan = inbox::preview(state, ctx.id, &a.request)?;
            let n = plan.imports.len();
            if n == 0 {
                return Err(AppError::Other("no files to import".into()));
            }
            let text = format!(
                "\"{}\" wants to import {n} music file{} from {} into {}.\n\nNothing is overwritten. A file that is converted or edited is written new, and its original goes to the recycle bin.",
                ctx.name,
                plural(n),
                plan.root,
                list_folders(&plan.folders),
            );
            if !confirm(ctx, "Import files?", &text, "Import") {
                return Ok(Value::Null);
            }
            let (app, module_id, module_name) = (ctx.app.clone(), ctx.id.to_string(), ctx.name.to_string());
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                format!("Importing {n} file{}", plural(n)),
                move |job| inbox::import(job, &app, &module_id, &module_name, a.request, a.options),
            )?)
        }

        // ---- pictures (the Artwork Manager) -----------------------------------------
        "library.getPictures" => {
            let a: TrackIds = parse(method, args)?;
            to_value(pictures::get_pictures(state, &a.track_ids.unwrap_or_default())?)
        }
        "library.getArtSources" => {
            let a: TrackIds = parse(method, args)?;
            to_value(pictures::art_overview(state, a.track_ids.as_deref())?)
        }
        "library.writePictures" => {
            let a: WritePicturesArgs = parse(method, args)?;
            state.ensure_db()?;
            if a.track_ids.is_empty() {
                return Err(AppError::Other("no tracks to write".into()));
            }
            a.action.check(&state.art).map_err(AppError::Other)?;
            let image = match &a.action {
                PictureAction::Set { image, .. } => Some(std::sync::Arc::new(
                    state.art.read(image).map_err(|e| AppError::Other(format!("could not read the image: {e}")))?,
                )),
                _ => None,
            };
            let (app, module_id, module_name) = (ctx.app.clone(), ctx.id.to_string(), ctx.name.to_string());
            let n = a.track_ids.len();
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                format!("Writing pictures to {n} track{}", if n == 1 { "" } else { "s" }),
                move |job| write_pictures_batch(job, &app, &module_id, &module_name, a.track_ids, a.action, image),
            )?)
        }
        "library.saveFolderImage" => {
            let a: SaveFolderImageArgs = parse(method, args)?;
            let result = pictures::save_folder_image(ctx.app, &a.track_ids, &a.image, a.replace)?;
            for path in &result.recycled {
                log::info!("module \"{}\" moved {path} to the recycle bin (replaced by a folder image)", ctx.id);
                state.scanner.log_event(path.clone(), format!("Module \"{}\" moved this image to the recycle bin (replaced)", ctx.name));
            }
            for path in &result.written {
                log::info!("module \"{}\" saved the folder image {path}", ctx.id);
                state.scanner.log_event(path.clone(), format!("Module \"{}\" saved this folder image", ctx.name));
            }
            to_value(json!({
                "written": result.written,
                "recycled": result.recycled,
                "existing": result.existing,
                "failed": result.failed.iter().map(|(folder, reason)| json!({ "folder": folder, "reason": reason })).collect::<Vec<_>>(),
                "updated": result.updated,
            }))
        }
        // ---- destinations outside the library (Sync) ---------------------------
        "export.pickRoot" => {
            let a: TitleArgs = parse(method, args)?;
            to_value(export::pick_root(ctx.app, ctx.id, a.title.as_deref())?)
        }
        "export.roots" => to_value(export::roots(state, ctx.id)),
        "export.forgetRoot" => {
            let a: RootArgs = parse(method, args)?;
            to_value(export::forget_root(state, ctx.id, &a.root_id))
        }
        "export.presets" => to_value(
            export::PRESETS
                .iter()
                .map(|p| json!({ "id": p.id, "label": p.label, "extension": p.ext, "encoder": p.encoder }))
                .collect::<Vec<_>>(),
        ),
        "export.encoders" => to_value(export::ENCODERS),
        "export.formatInfo" => {
            let a: export::CustomFormat = parse(method, args)?;
            export::format_info(&a).map_err(AppError::Other)
        }
        "export.checkFfmpeg" => {
            let a: PathArgs = parse(method, args)?;
            export::check_ffmpeg(&a.path).map_err(AppError::Other)
        }
        "export.plan" => {
            let a: SyncRequest = parse(method, args)?;
            to_value(export::preview(state, ctx.id, &a)?)
        }
        "export.sync" => {
            let a: ExportSyncArgs = parse(method, args)?;
            // Fail early on a bad root or request, before the job starts.
            export::preview(state, ctx.id, &a.request)?;
            let (app, module_id) = (ctx.app.clone(), ctx.id.to_string());
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                format!("Syncing \"{}\"", a.name.as_deref().unwrap_or(&a.request.profile_id)),
                move |job| export::sync(job, &app, &module_id, a.request, a.options),
            )?)
        }
        "images.import" => {
            let a: ImportImageArgs = parse(method, args)?;
            use base64::Engine;
            let text = a.data.split_once(";base64,").map_or(a.data.as_str(), |(_, rest)| rest);
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(text.trim())
                .map_err(|e| AppError::Other(format!("images.import: the data isn't base64: {e}")))?;
            to_value(pictures::import(&state.art, &bytes).map_err(AppError::Other)?)
        }
        "images.get" => {
            let a: ImageArgs = parse(method, args)?;
            to_value(state.art.info(&a.image))
        }
        "images.resize" => {
            let a: ResizeImageArgs = parse(method, args)?;
            to_value(pictures::resize_image(&state.art, &a.image, a.max_size, a.quality).map_err(AppError::Other)?)
        }
        "playlists.list" => {
            state.ensure_db()?;
            let tree = state.playlists.tree()?;
            let mut out = Vec::new();
            fn walk(nodes: &[crate::playlists::PlaylistNode], folder: &str, out: &mut Vec<Value>) {
                for n in nodes {
                    match n.kind {
                        crate::playlists::NodeKind::Folder => {
                            let path = if folder.is_empty() { n.name.clone() } else { format!("{folder}/{}", n.name) };
                            walk(&n.children, &path, out);
                        }
                        kind => out.push(json!({
                            "id": n.id,
                            "name": n.name,
                            "kind": if kind == crate::playlists::NodeKind::Auto { "auto" } else { "manual" },
                            "folder": folder,
                        })),
                    }
                }
            }
            walk(&tree.nodes, "", &mut out);
            Ok(Value::Array(out))
        }
        "playlists.getTrackIds" => {
            let a: PlaylistArgs = parse(method, args)?;
            state.ensure_db()?;
            let detail = state.playlists.get(&state.db, &a.playlist_id)?;
            to_value(detail.entries.iter().filter_map(|e| e.track_id).collect::<Vec<i64>>())
        }
        "library.setLyrics" => {
            let a: SetLyricsArgs = parse(method, args)?;
            let n = a.lyrics.len();
            let result = tag_writer::set_lyrics(ctx.app, a.track_id, a.lyrics)?;
            log_writes(ctx, &result, &if n == 0 { "removed the lyrics".to_string() } else { format!("set the lyrics ({n} version{})", if n == 1 { "" } else { "s" }) });
            to_value(write_result(result))
        }
        "library.getAlbums" => {
            let a: TrackIds = parse(method, args)?;
            to_value(get_albums(state, a.track_ids.as_deref())?)
        }
        "library.query" => {
            let a: QueryArgs = parse(method, args)?;
            state.ensure_db()?;
            let conn = sql::open_readonly(state.db.path()).map_err(AppError::Other)?;
            to_value(sql::run_table(&conn, &a.sql, &a.params, sql::TIME_LIMIT).map_err(AppError::Other)?)
        }
        "library.getScanIssues" => to_value(scan_issues(state)?),
        "library.findLeftoverFiles" => {
            state.ensure_db()?;
            let folders = state.config.read().library.watched_folders.clone();
            to_value(state.jobs.start(
                ctx.app,
                ctx.id,
                method,
                "Looking for leftover temporary files".into(),
                move |job| find_leftover_files(job, &folders),
            )?)
        }
        "library.rescan" => {
            state.ensure_db()?;
            if state.scanner.is_running() {
                return Err(AppError::Other("a scan is already running".into()));
            }
            log::info!("module \"{}\" started a library scan", ctx.id);
            state.scanner.request_scan(ctx.app.clone());
            Ok(Value::Null)
        }
        "library.setFavorite" => {
            let a: FavoriteArgs = parse(method, args)?;
            let tag = FavoriteTag::from_config(&state.config.read().library.favorites)
                .ok_or_else(|| AppError::Other("favorites are off (Settings › Library › Tags)".into()))?;
            let result = crate::commands::library::set_favorite(ctx.app, &tag, &a.track_ids, a.favorite)?;
            log_writes(ctx, &result, &format!("{} favorite", if a.favorite { "added" } else { "removed" }));
            to_value(write_result(result))
        }
        "library.setTag" => {
            let a: SetTagArgs = parse(method, args)?;
            let field = writable_field(&a.key)?;
            let values = a.values.clone();
            let result = tag_writer::edit_tracks(ctx.app, &[a.track_id], &field, |_| values.clone())?;
            log_writes(ctx, &result, &format!("set {field}"));
            to_value(write_result(result))
        }
        "library.removeTag" => {
            let a: RemoveTagArgs = parse(method, args)?;
            let field = writable_field(&a.key)?;
            let result = tag_writer::edit_tracks(ctx.app, &[a.track_id], &field, |current| match a.index {
                Some(i) => {
                    let mut values = current.to_vec();
                    if i < values.len() {
                        values.remove(i);
                    }
                    values
                }
                None => Vec::new(),
            })?;
            log_writes(ctx, &result, &format!("removed {field}"));
            to_value(write_result(result))
        }

        // ---- playback ---------------------------------------------------------
        "playback.getState" => to_value(api_state(&state.playback.snapshot())),
        "playback.getPosition" => {
            let s = state.playback.snapshot();
            Ok(json!({
                "trackId": s.track_id,
                "positionMs": s.position_ms,
                "durationMs": s.duration_ms,
                "sampledAt": s.sampled_at,
            }))
        }
        "playback.play" => send(state, EngineCommand::Play),
        "playback.pause" => send(state, EngineCommand::Pause),
        "playback.toggle" => send(state, EngineCommand::Toggle),
        "playback.stop" => send(state, EngineCommand::Stop),
        "playback.next" => send(state, EngineCommand::Next),
        "playback.previous" => send(state, EngineCommand::Previous),
        "playback.seek" => {
            let a: SeekArgs = parse(method, args)?;
            send(state, EngineCommand::Seek(a.position_ms.max(0.0).round() as u64))
        }

        // ---- queue ------------------------------------------------------------
        "queue.get" => {
            let q = state.queue().snapshot();
            Ok(json!({ "trackIds": q.track_ids, "currentIndex": q.current_index }))
        }
        "queue.insert" => {
            let a: InsertArgs = parse(method, args)?;
            {
                let mut q = state.queue();
                match &a.at {
                    Value::String(s) if s == "end" => q.append(&a.track_ids),
                    Value::String(s) if s == "next" => q.insert_next(&a.track_ids),
                    Value::Number(n) => match n.as_u64() {
                        Some(i) => q.insert_at(i as usize, &a.track_ids),
                        None => return Err(AppError::Other("queue.insert: `at` must be \"end\", \"next\" or an index".into())),
                    },
                    _ => return Err(AppError::Other("queue.insert: `at` must be \"end\", \"next\" or an index".into())),
                }
            }
            notify_queue_changed(ctx.app);
            Ok(Value::Null)
        }
        "queue.remove" => {
            let a: RemoveArgs = parse(method, args)?;
            {
                let mut q = state.queue();
                for item in &a.items {
                    expect_track(&q.snapshot().track_ids, item.index, item.track_id)?;
                }
                q.remove(&a.items.iter().map(|i| i.index).collect::<Vec<_>>());
            }
            notify_queue_changed(ctx.app);
            Ok(Value::Null)
        }
        "queue.move" => {
            let a: MoveArgs = parse(method, args)?;
            {
                let mut q = state.queue();
                let len = q.len();
                expect_track(&q.snapshot().track_ids, a.index, a.track_id)?;
                // `to` is where the item ends up; `move_items` takes the
                // position (in the original list) to insert before.
                let to = a.to.min(len.saturating_sub(1));
                let before = if to > a.index { to + 1 } else { to };
                q.move_items(&[a.index], before);
            }
            notify_queue_changed(ctx.app);
            Ok(Value::Null)
        }
        "queue.playAt" => {
            let a: QueueItem = parse(method, args)?;
            expect_track(&state.queue().snapshot().track_ids, a.index, a.track_id)?;
            send(state, EngineCommand::PlayIndex(a.index))
        }
        "queue.clear" => {
            state.queue().clear();
            notify_queue_changed(ctx.app);
            Ok(Value::Null)
        }
        "queue.upcoming" => {
            let a: CountArgs = parse(method, args)?;
            let mode = state.playback.snapshot().mode;
            to_value(state.queue().upcoming(mode, a.count.unwrap_or(50).min(MAX_UPCOMING)))
        }

        // ---- files the user picks --------------------------------------------------
        "files.openText" => {
            let a: OpenTextArgs = parse(method, args)?;
            open_text(ctx, a)
        }
        "files.saveText" => {
            let a: SaveTextArgs = parse(method, args)?;
            save_text(ctx, a)
        }
        "files.openImage" => {
            let a: OpenImageArgs = parse(method, args)?;
            open_image(ctx, a)
        }

        // ---- jobs ---------------------------------------------------------------
        "jobs.list" => to_value(state.jobs.list(ctx.id)),
        "jobs.get" => {
            let a: JobArgs = parse(method, args)?;
            to_value(state.jobs.get(ctx.id, a.job_id)?)
        }
        "jobs.cancel" => {
            let a: JobArgs = parse(method, args)?;
            to_value(state.jobs.cancel(ctx.id, a.job_id)?)
        }

        // ---- settings and data --------------------------------------------------
        "settings.getAll" => to_value(state.modules.settings(ctx.id)?),
        "settings.get" => {
            let a: KeyArgs = parse(method, args)?;
            Ok(state.modules.settings(ctx.id)?.remove(&a.key).unwrap_or(Value::Null))
        }
        "settings.set" => {
            let a: SetSettingArgs = parse(method, args)?;
            state.modules.set_setting(ctx.id, &a.key, a.value)
        }
        "data.folder" => Ok(Value::String(state.modules.data_folder(ctx.id)?.to_string_lossy().into_owned())),
        "data.readText" => {
            let a: PathArgs = parse(method, args)?;
            to_value(state.modules.read_text(ctx.id, &a.path)?)
        }
        "data.writeText" => {
            let a: WriteArgs = parse(method, args)?;
            state.modules.write_text(ctx.id, &a.path, &a.text)?;
            Ok(Value::Null)
        }
        "data.appendText" => {
            let a: WriteArgs = parse(method, args)?;
            state.modules.append_text(ctx.id, &a.path, &a.text)?;
            Ok(Value::Null)
        }
        "data.list" => {
            let a: PathArgs = parse(method, args)?;
            to_value(state.modules.list_data(ctx.id, &a.path)?)
        }
        "data.remove" => {
            let a: PathArgs = parse(method, args)?;
            to_value(state.modules.remove_data(ctx.id, &a.path)?)
        }

        _ => Err(AppError::Other(format!("\"{method}\" is not part of the module API"))),
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn list_folders(folders: &[String]) -> String {
    folders.join(", ")
}

/// Pulsar's own confirmation of a run that moves files. A module can't skip it.
/// This stops a buggy module rather than a hostile one (see the modules README).
fn confirm(ctx: &Ctx, title: &str, text: &str, action: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let mut dialog = ctx
        .app
        .dialog()
        .message(text)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(action.to_string(), "Cancel".to_string()));
    if let Some(window) = ctx.app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    dialog.blocking_show()
}

fn send(state: &AppState, cmd: EngineCommand) -> AppResult<Value> {
    state.playback.send(cmd);
    Ok(Value::Null)
}

fn expect_track(queue: &[i64], index: usize, track_id: i64) -> AppResult<()> {
    match queue.get(index) {
        Some(&id) if id == track_id => Ok(()),
        Some(&id) => Err(AppError::Other(format!(
            "queue item {index} is track {id}, not {track_id} (the queue changed)"
        ))),
        None => Err(AppError::Other(format!("the queue has no item {index}"))),
    }
}

// ---- Tracks -------------------------------------------------------------------

/// A track as modules see it. Stable: fields may be added, never renamed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTrack {
    pub id: i64,
    pub path: String,
    /// The title tag, else the file name without extension.
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<String>,
    /// A number, or the text as written when it isn't one ("A1").
    pub track_number: Option<Value>,
    pub disc_number: Option<Value>,
    pub duration_ms: Option<i64>,
    pub format: Option<String>,
    /// kbit/s.
    pub bitrate: Option<i64>,
    /// Unix ms.
    pub date_added: Option<i64>,
    pub favorite: bool,
    /// Artwork cache name; the frontend turns it into a URL.
    pub art: Option<String>,
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

impl From<TrackSummary> for ApiTrack {
    fn from(s: TrackSummary) -> Self {
        let number = |n: Option<i64>, text: Option<String>| n.map(Value::from).or(text.map(Value::from));
        Self {
            title: s.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| file_stem(&s.path)),
            track_number: number(s.track_no, s.track_text),
            disc_number: number(s.disc_no, s.disc_text),
            date_added: s.date_added.map(|d| d * 1000),
            id: s.id,
            path: s.path,
            artist: s.artist,
            album: s.album,
            album_artist: s.album_artist,
            genre: s.genre,
            year: s.year,
            duration_ms: s.duration_ms,
            format: s.format,
            bitrate: s.bitrate,
            favorite: s.favorite,
            art: s.art,
        }
    }
}

/// The given tracks (in the order asked, unknown ids left out), or all.
fn get_tracks(state: &AppState, ids: Option<&[i64]>) -> AppResult<Vec<ApiTrack>> {
    state.ensure_db()?;
    let (art_sources, favorite) = {
        let config = state.config.read();
        (config.library.art_sources.clone(), FavoriteTag::from_config(&config.library.favorites))
    };
    let conn = state.db.open()?;
    let mut summaries = match ids {
        Some(ids) if ids.len() <= BULK_THRESHOLD => {
            let mut out = Vec::with_capacity(ids.len());
            for &id in ids {
                if let Some(s) = db::get_track_summary(&conn, id, &art_sources)? {
                    out.push(s);
                }
            }
            out
        }
        Some(ids) => {
            let mut by_id: HashMap<i64, TrackSummary> = db::get_track_summaries(&conn, &art_sources)?
                .into_iter()
                .map(|s| (s.id, s))
                .collect();
            ids.iter().filter_map(|id| by_id.remove(id)).collect()
        }
        None => db::get_track_summaries(&conn, &art_sources)?,
    };
    db::mark_favorites(&conn, &mut summaries, favorite.as_ref())?;
    Ok(summaries.into_iter().map(ApiTrack::from).collect())
}

/// Same matching as the Library's search box: every word must appear in the
/// title (or file name), artist, album or album artist, ignoring case.
fn search(state: &AppState, query: &str, limit: Option<usize>) -> AppResult<Vec<i64>> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let tracks = get_tracks(state, None)?;
    let matches = tracks.into_iter().filter(|t| {
        let haystack = [Some(&t.title), t.artist.as_ref(), t.album.as_ref(), t.album_artist.as_ref()]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        terms.iter().all(|term| haystack.contains(term.as_str()))
    });
    Ok(matches.map(|t| t.id).take(limit.unwrap_or(usize::MAX)).collect())
}

// ---- Tags ---------------------------------------------------------------------

/// The format-neutral id of a native key: the vanilla row's id, or (custom
/// fields) the field name itself, without any MP4 freeform prefix.
pub fn neutral_id(key: &str) -> String {
    match tags::lookup(key) {
        Some(def) => def.id.to_string(),
        None => field_name(key).to_string(),
    }
}

/// One field of a track: the values of the first key, in the row's order,
/// that the file has.
#[derive(Debug, Clone, Serialize)]
pub struct ApiField {
    pub id: String,
    /// Current display name (follows renames in Settings › Library › Tags).
    pub name: String,
    /// The native key the values come from.
    pub key: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiRawTag {
    pub key: String,
    pub index: i64,
    pub value: String,
    /// How this value is stored: a `TXXX` frame, an MP4 `----` field, or a
    /// Vorbis or APE key outside the standard table. See [`ApiFieldInfo::custom`].
    pub custom: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTrackTags {
    pub track_id: i64,
    pub fields: Vec<ApiField>,
    /// Every stored (native key, index, value) row.
    pub raw: Vec<ApiRawTag>,
}

/// Order of a key within its field: the vanilla row's key order, so TDRC
/// beats TYER when a file has both.
fn key_rank(key: &str) -> usize {
    tags::lookup(key)
        .and_then(|def| def.keys.iter().position(|k| *k == key))
        .unwrap_or(usize::MAX)
}

/// (native key, index, value, name) rows → one field per id, using the first
/// key in the row's order that is present.
pub(crate) fn fields_of(rows: &[(String, i64, String, String)]) -> Vec<ApiField> {
    let mut fields: Vec<ApiField> = Vec::new();
    // Field id → (rank of the key in use, index in `fields`).
    let mut best: HashMap<String, (usize, usize)> = HashMap::new();
    for (key, _, value, name) in rows {
        let fid = neutral_id(key);
        let rank = key_rank(key);
        match best.get(&fid).copied() {
            Some((_, i)) if fields[i].key == *key => fields[i].values.push(value.clone()),
            Some((r, i)) if rank < r => {
                fields[i] = ApiField { id: fid.clone(), name: name.clone(), key: key.clone(), values: vec![value.clone()] };
                best.insert(fid, (rank, i));
            }
            Some(_) => {}
            None => {
                best.insert(fid.clone(), (rank, fields.len()));
                fields.push(ApiField { id: fid, name: name.clone(), key: key.clone(), values: vec![value.clone()] });
            }
        }
    }
    fields
}

fn get_tags(state: &AppState, ids: &[i64]) -> AppResult<Vec<ApiTrackTags>> {
    state.ensure_db()?;
    let conn = state.db.open()?;
    // (key, index, value, name) with the custom flag beside them.
    let mut rows_by_track: HashMap<i64, Vec<((String, i64, String, String), bool)>> = HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT tt.track_id, tt.tag, tt.idx, COALESCE(tt.val, ''), COALESCE(v.colloquial_name, v.tag), tt.custom
             FROM track_tags tt JOIN track_tags_val v ON v.tag = tt.tag
             WHERE tt.track_id IN ({placeholders})
             ORDER BY tt.track_id, tt.tag, tt.idx"
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(chunk.iter()))?;
        while let Some(r) = rows.next()? {
            rows_by_track
                .entry(r.get(0)?)
                .or_default()
                .push(((r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?), r.get(5)?));
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for &id in ids {
        if !seen.insert(id) {
            continue;
        }
        // Tracks that aren't in the library are left out.
        let exists: bool = conn
            .query_row("SELECT EXISTS (SELECT 1 FROM tracks WHERE id = ?1)", [id], |r| r.get(0))?;
        if !exists {
            continue;
        }
        let (rows, custom): (Vec<_>, Vec<_>) = rows_by_track.remove(&id).unwrap_or_default().into_iter().unzip();
        let fields = fields_of(&rows);
        out.push(ApiTrackTags {
            track_id: id,
            fields,
            raw: rows
                .into_iter()
                .zip(custom)
                .map(|((key, index, value, _), custom)| ApiRawTag { key, index, value, custom })
                .collect(),
        });
    }
    Ok(out)
}

/// A field the library knows, with every native key stored under it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiFieldInfo {
    pub id: String,
    pub name: String,
    pub keys: Vec<String>,
    /// Tracks with a value (summed over keys; a track with two keys counts twice).
    pub track_count: i64,
    /// A custom field: its name isn't one of Pulsar's standard tags. This says
    /// what a field means, not how it is stored: `replaygain_track_gain` isn't
    /// custom, though its `TXXX` values are ([`ApiRawTag::custom`]).
    pub custom: bool,
    /// `setTag` (custom fields) or `writeTags` (standard fields) can write it.
    pub writable: bool,
}

fn get_fields(state: &AppState) -> AppResult<Vec<ApiFieldInfo>> {
    state.ensure_db()?;
    let conn = state.db.open()?;
    let mut out: Vec<ApiFieldInfo> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for def in db::get_tag_definitions(&conn)? {
        if def.track_count == 0 {
            continue;
        }
        let id = neutral_id(&def.tag);
        let custom = tags::lookup(&def.tag).is_none() || id == "favorite";
        match index.get(&id) {
            Some(&i) => {
                out[i].keys.push(def.tag.clone());
                out[i].track_count += def.track_count;
                out[i].writable |= def.writable || crate::library::tag_fields::writable(&id).is_some();
            }
            None => {
                index.insert(id.clone(), out.len());
                out.push(ApiFieldInfo {
                    name: def.colloquial_name.clone(),
                    keys: vec![def.tag.clone()],
                    track_count: def.track_count,
                    writable: def.writable || crate::library::tag_fields::writable(&id).is_some(),
                    custom,
                    id,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

/// The custom field `key` names (a field name, an MP4 freeform key, or the
/// neutral id `favorite`). Standard fields are refused until a tag editor is
/// planned (writing them needs per-format key mapping).
fn writable_field(key: &str) -> AppResult<String> {
    if let Some(def) = tags::by_id(key) {
        if def.id == "favorite" {
            return Ok(crate::library::favorites::PULSAR_FIELD.to_string());
        }
        return Err(AppError::Other(format!(
            "\"{key}\" is a standard field; write it with library.writeTags"
        )));
    }
    let field = field_name(key);
    tag_writer::validate_field_name(field).map_err(|e| {
        if tags::lookup(key).is_some() || e.contains("standard field") {
            AppError::Other(format!("\"{key}\" is a standard field; write it with library.writeTags"))
        } else {
            AppError::Other(e)
        }
    })?;
    Ok(field.to_string())
}

/// What a write call returns to the module.
fn write_result(result: TagWriteResult) -> Value {
    json!({
        "updated": result.updated.iter().map(|s| s.id).collect::<Vec<_>>(),
        "failed": result.failed.iter().map(|(id, reason)| json!({ "trackId": id, "reason": reason })).collect::<Vec<_>>(),
    })
}

/// Log a module's writes to music files (log file and session log).
fn log_writes(ctx: &Ctx, result: &TagWriteResult, what: &str) {
    for s in &result.updated {
        log::info!("module \"{}\" {what}: {}", ctx.id, s.path);
        ctx.state
            .scanner
            .log_event(s.path.clone(), format!("Module \"{}\" {what}", ctx.name));
    }
}

// ---- Standard-field writes (the Tag Editor) -------------------------------------

/// "set Artist, Year" for logs.
fn describe_changes(changes: &std::collections::BTreeMap<String, Vec<String>>) -> String {
    let names: Vec<String> = changes
        .keys()
        .map(|k| tags::by_id(k).or_else(|| tags::lookup(k)).map_or(field_name(k).to_string(), |d| d.name.to_string()))
        .collect();
    format!("set {}", names.join(", "))
}

/// Job: write tags to many tracks, one file at a time (each with the full
/// safe-write protocol), reporting progress; stops between files when cancelled.
fn write_tags_batch(
    job: &mut super::jobs::JobContext,
    app: &AppHandle,
    module_id: &str,
    module_name: &str,
    entries: Vec<WriteTagsArgs>,
) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let total = entries.len() as u64;
    let mut updated = Vec::new();
    let mut failed = Vec::new();
    for (i, entry) in entries.into_iter().enumerate() {
        if job.cancelled() {
            break;
        }
        job.progress(i as u64, Some(total), Some(format!("Track {} of {total}", i + 1)));
        let what = describe_changes(&entry.changes);
        let changes = entry.changes;
        match while_not_scanning(job, &state, || tag_writer::write_tags(app, entry.track_id, changes.clone())) {
            Ok(result) => {
                for s in &result.updated {
                    log::info!("module \"{module_id}\" {what}: {}", s.path);
                    state.scanner.log_event(s.path.clone(), format!("Module \"{module_name}\" {what}"));
                    updated.push(s.id);
                }
                for (id, reason) in result.failed {
                    failed.push(json!({ "trackId": id, "reason": reason }));
                }
            }
            Err(e) => failed.push(json!({ "trackId": entry.track_id, "reason": e.to_string() })),
        }
    }
    job.progress(total, Some(total), None);
    Ok(json!({ "updated": updated, "failed": failed }))
}

/// Run one write of a batch job. Tag writes are refused while the library is
/// scanning, and a batch's own writes wake the folder watcher, which starts a
/// scan: so wait for a running scan to finish (the job can still be
/// cancelled) and try again, rather than failing the rest of the batch.
pub(crate) fn while_not_scanning<T>(
    job: &mut super::jobs::JobContext,
    state: &AppState,
    mut write: impl FnMut() -> AppResult<T>,
) -> AppResult<T> {
    const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(600);
    let started = std::time::Instant::now();
    loop {
        while state.scanner.is_running() && !job.cancelled() && started.elapsed() < LONGEST_WAIT {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let result = write();
        // A scan that started between the check and the write: wait again.
        let refused = matches!(&result, Err(AppError::Other(m)) if m.contains("is scanning the library"));
        if !refused || job.cancelled() || started.elapsed() >= LONGEST_WAIT {
            return result;
        }
    }
}

/// Job: apply a picture action to many tracks, one file at a time.
fn write_pictures_batch(
    job: &mut super::jobs::JobContext,
    app: &AppHandle,
    module_id: &str,
    module_name: &str,
    track_ids: Vec<i64>,
    action: PictureAction,
    image: Option<std::sync::Arc<Vec<u8>>>,
) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let total = track_ids.len() as u64;
    let what = action.describe();
    let (mut updated, mut failed, mut unchanged) = (Vec::new(), Vec::new(), Vec::new());
    for (i, id) in track_ids.into_iter().enumerate() {
        if job.cancelled() {
            break;
        }
        job.progress(i as u64, Some(total), Some(format!("Track {} of {total}", i + 1)));
        match while_not_scanning(job, &state, || tag_writer::write_pictures(app, id, &action, image.clone())) {
            Ok(result) => {
                for s in &result.updated {
                    log::info!("module \"{module_id}\" {what}: {}", s.path);
                    state.scanner.log_event(s.path.clone(), format!("Module \"{module_name}\" {what}"));
                    updated.push(s.id);
                }
                for (id, reason) in &result.failed {
                    failed.push(json!({ "trackId": id, "reason": reason }));
                }
                if result.updated.is_empty() && result.failed.is_empty() {
                    unchanged.push(id);
                }
            }
            Err(e) => failed.push(json!({ "trackId": id, "reason": e.to_string() })),
        }
    }
    job.progress(total, Some(total), None);
    Ok(json!({ "updated": updated, "failed": failed, "unchanged": unchanged }))
}

/// A standard field the Tag Editor can write, and in which tag types.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiEditableField {
    pub id: String,
    /// Current display name.
    pub name: String,
    /// Usually several values (artists, genres): editors split input on ";".
    pub multi_value: bool,
    /// Tag types it can be written to: "id3v24", "id3v23", "vorbis", "mp4", "ape".
    pub formats: Vec<&'static str>,
}

fn editable_fields(state: &AppState) -> AppResult<Vec<ApiEditableField>> {
    use crate::library::tag_fields::{Id3, Mp4, WRITABLE};
    state.ensure_db()?;
    let conn = state.db.open()?;
    let names: HashMap<String, String> = db::get_tag_definitions(&conn)?
        .into_iter()
        .map(|d| (neutral_id(&d.tag), d.colloquial_name))
        .collect();
    Ok(WRITABLE
        .iter()
        .map(|w| {
            let mut formats = Vec::new();
            if w.id3 != Id3::None {
                formats.push("id3v24");
                if !matches!(w.id3, Id3::TextV24(_)) {
                    formats.push("id3v23");
                }
            }
            if !w.vorbis.is_empty() {
                formats.push("vorbis");
            }
            if w.mp4 != Mp4::None {
                formats.push("mp4");
            }
            if !w.ape.is_empty() {
                formats.push("ape");
            }
            ApiEditableField {
                id: w.id.to_string(),
                name: names
                    .get(w.id)
                    .cloned()
                    .unwrap_or_else(|| tags::by_id(w.id).map_or(w.id, |d| d.name).to_string()),
                multi_value: w.multi,
                formats,
            }
        })
        .collect())
}

// ---- Lyrics -------------------------------------------------------------------

/// One lyrics text of a track.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiLyrics {
    /// The native key it was read from ("SYLT", "USLT", "LYRICS"…).
    pub key: String,
    /// Has timestamps (`lines` is set): a SYLT frame, or LRC text in a lyrics field.
    pub synced: bool,
    /// ID3v2 language ("eng"; "" when unset) and content description of the
    /// frame; null for formats and fields without them.
    pub language: Option<String>,
    pub description: Option<String>,
    /// The text as stored (SYLT frames as LRC text).
    pub text: String,
    pub lines: Option<Vec<LyricLine>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTrackLyrics {
    pub track_id: i64,
    /// Synchronized versions first, then the others in file order.
    pub lyrics: Vec<ApiLyrics>,
    /// The file's tag can hold several versions told apart by language and
    /// description (ID3v2: MP3, AAC, WAV, AIFF); other formats hold one.
    pub multiple_versions: bool,
}

/// Formats whose lyrics live in ID3v2 frames (several versions allowed).
fn id3_lyrics_format(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["mp3", "aac", "wav", "aif", "aiff"].contains(&e.to_ascii_lowercase().as_str()))
}

fn get_lyrics(state: &AppState, ids: &[i64]) -> AppResult<Vec<ApiTrackLyrics>> {
    state.ensure_db()?;
    let synced_keys: Vec<&str> = tags::by_id("synced_lyrics").map(|d| d.keys.to_vec()).unwrap_or_default();
    let keys: Vec<&str> = synced_keys
        .iter()
        .copied()
        .chain(tags::by_id("lyrics").map(|d| d.keys.to_vec()).unwrap_or_default())
        .collect();
    let conn = state.db.open()?;
    let mut by_track: HashMap<i64, Vec<(String, i64, String)>> = HashMap::new();
    let key_list = keys.iter().map(|k| format!("'{}'", k.replace('\'', "''"))).collect::<Vec<_>>().join(",");
    for chunk in ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT track_id, tag, idx, COALESCE(val, '') FROM track_tags
             WHERE track_id IN ({placeholders}) AND tag IN ({key_list}) ORDER BY track_id, idx"
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(chunk.iter()))?;
        while let Some(r) = rows.next()? {
            by_track.entry(r.get(0)?).or_default().push((r.get(1)?, r.get(2)?, r.get(3)?));
        }
    }
    let meta = db::get_lyrics_meta(&conn, ids)?;
    let paths = db::get_track_paths(&conn, ids)?;
    let rank = |key: &str| keys.iter().position(|k| *k == key).unwrap_or(usize::MAX);
    let mut seen = HashSet::new();
    Ok(ids
        .iter()
        .filter(|id| seen.insert(**id))
        .map(|&id| {
            let mut rows = by_track.remove(&id).unwrap_or_default();
            rows.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then(a.1.cmp(&b.1)));
            let lyrics = rows
                .into_iter()
                .filter(|(_, _, text)| !text.trim().is_empty())
                .map(|(key, idx, text)| {
                    let lines = lyrics::parse_lrc(&text);
                    let (language, description) = match meta.get(&(id, key.clone(), idx)) {
                        Some((l, d)) => (Some(l.clone()), Some(d.clone())),
                        None => (None, None),
                    };
                    ApiLyrics { synced: lines.is_some(), key, language, description, text, lines }
                })
                .collect::<Vec<_>>();
            let (mut synced, plain): (Vec<_>, Vec<_>) = lyrics.into_iter().partition(|l| l.synced);
            synced.extend(plain);
            let multiple_versions = paths.get(&id).is_some_and(|p| id3_lyrics_format(p));
            ApiTrackLyrics { track_id: id, lyrics: synced, multiple_versions }
        })
        .collect())
}

// ---- Albums -------------------------------------------------------------------

/// An album as Pulsar groups them (the Albums view): album artist + album, or
/// for tracks without an album artist, folder + album.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiAlbum {
    /// Stable for the same album while the tags don't change.
    pub key: String,
    pub album: Option<String>,
    /// The album artist, else the one artist the tracks share, else "Various Artists".
    pub artist: String,
    /// The album artist tag (null when the tracks have none).
    pub album_artist: Option<String>,
    /// The folder of the first track.
    pub folder: String,
    /// The first year among the tracks.
    pub year: Option<String>,
    /// In album order: disc, track number, title.
    pub track_ids: Vec<i64>,
}

fn album_key(t: &ApiTrack) -> String {
    match &t.album_artist {
        Some(aa) => format!("a:{aa}\u{0}{}", t.album.as_deref().unwrap_or("")),
        None => format!("f:{}\u{0}{}", db::track_dir(&t.path), t.album.as_deref().unwrap_or("")),
    }
}

/// Number first (as a number), then text as written.
fn position_order(v: &Option<Value>) -> (u8, i64, String) {
    match v {
        Some(Value::Number(n)) => (0, n.as_i64().unwrap_or(0), String::new()),
        Some(Value::String(s)) => (1, 0, s.to_lowercase()),
        _ => (2, 0, String::new()),
    }
}

fn get_albums(state: &AppState, ids: Option<&[i64]>) -> AppResult<Vec<ApiAlbum>> {
    let tracks = get_tracks(state, None)?;
    let wanted: Option<HashSet<String>> = ids.map(|ids| {
        let ids: HashSet<i64> = ids.iter().copied().collect();
        tracks.iter().filter(|t| ids.contains(&t.id)).map(album_key).collect()
    });
    let mut groups: Vec<(String, Vec<ApiTrack>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for t in tracks {
        let key = album_key(&t);
        if wanted.as_ref().is_some_and(|w| !w.contains(&key)) {
            continue;
        }
        match index.get(&key) {
            Some(&i) => groups[i].1.push(t),
            None => {
                index.insert(key.clone(), groups.len());
                groups.push((key, vec![t]));
            }
        }
    }
    let mut albums: Vec<ApiAlbum> = groups
        .into_iter()
        .map(|(key, mut tracks)| {
            tracks.sort_by(|a, b| {
                position_order(&a.disc_number)
                    .cmp(&position_order(&b.disc_number))
                    .then(position_order(&a.track_number).cmp(&position_order(&b.track_number)))
                    .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            });
            let first = &tracks[0];
            let artist_of = |t: &ApiTrack| t.album_artist.clone().or(t.artist.clone()).unwrap_or_else(|| "Unknown Artist".into());
            let artist = match &first.album_artist {
                Some(aa) => aa.clone(),
                None => {
                    let a = artist_of(first);
                    if tracks.iter().all(|t| artist_of(t) == a) { a } else { "Various Artists".into() }
                }
            };
            ApiAlbum {
                album: first.album.clone(),
                album_artist: first.album_artist.clone(),
                folder: db::track_dir(&first.path).to_string(),
                year: tracks.iter().find_map(|t| t.year.clone()),
                track_ids: tracks.iter().map(|t| t.id).collect(),
                artist,
                key,
            }
        })
        .collect();
    albums.sort_by(|a, b| {
        a.artist
            .to_lowercase()
            .cmp(&b.artist.to_lowercase())
            .then(a.album.as_deref().unwrap_or("").to_lowercase().cmp(&b.album.as_deref().unwrap_or("").to_lowercase()))
    });
    Ok(albums)
}

// ---- Scan issues and leftover files ----------------------------------------------

fn scan_issues(state: &AppState) -> AppResult<Value> {
    state.ensure_db()?;
    let report = state.scanner.report();
    let conn = state.db.open()?;
    let mut stmt = conn.prepare_cached("SELECT id FROM tracks WHERE path = ?1")?;
    let mut issues = Vec::with_capacity(report.issues.len());
    for issue in &report.issues {
        let track_id: Option<i64> = stmt.query_row([&issue.path], |r| r.get(0)).ok();
        issues.push(json!({
            "kind": issue.kind,
            "path": issue.path,
            "message": issue.message,
            "trackId": track_id,
        }));
    }
    Ok(json!({
        "startedAt": report.started_at.map(|s| s * 1000),
        "finishedAt": report.finished_at.map(|s| s * 1000),
        "truncated": report.truncated,
        "issues": issues,
    }))
}

/// Job: `*.pulsar-tmp` / `*.pulsar-bak` files under the watched folders (left
/// behind when a tag write was interrupted, e.g. by a crash or power loss).
fn find_leftover_files(job: &mut super::jobs::JobContext, folders: &[String]) -> AppResult<Value> {
    let mut found = Vec::new();
    let mut folders_seen = 0u64;
    for root in folders {
        for entry in walkdir::WalkDir::new(root).follow_links(false).into_iter().flatten() {
            if job.cancelled() {
                return Ok(Value::Null);
            }
            if entry.file_type().is_dir() {
                folders_seen += 1;
                job.progress(folders_seen, None, Some(entry.path().to_string_lossy().into_owned()));
                continue;
            }
            let name = entry.file_name().to_string_lossy();
            let kind = if name.ends_with(tag_writer::TEMP_SUFFIX) {
                "temporary"
            } else if name.ends_with(tag_writer::BACKUP_SUFFIX) {
                "backup"
            } else {
                continue;
            };
            let meta = entry.metadata().ok();
            found.push(json!({
                "path": entry.path().to_string_lossy(),
                "kind": kind,
                "size": meta.as_ref().map(|m| m.len()),
                "modified": meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64),
            }));
        }
    }
    Ok(json!({ "files": found, "foldersSearched": folders_seen }))
}

// ---- Files the user picks --------------------------------------------------------

fn dialog_for<'a>(ctx: &Ctx<'a>, title: &Option<String>, filters: &[FileFilter]) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = ctx.app.dialog().file();
    if let Some(t) = title.as_deref().filter(|t| !t.trim().is_empty()) {
        dialog = dialog.set_title(t);
    }
    for f in filters {
        let exts: Vec<&str> = f.extensions.iter().map(|e| e.trim_start_matches('.')).collect();
        dialog = dialog.add_filter(&f.name, &exts);
    }
    dialog
}

/// `files.openText`: the user picks a text file in a dialog; its name and
/// text (UTF-8, else read as Latin-1) come back, or null when cancelled.
/// Only the file the user picked is read.
fn open_text(ctx: &Ctx, a: OpenTextArgs) -> AppResult<Value> {
    let Some(picked) = dialog_for(ctx, &a.title, &a.filters).blocking_pick_file() else {
        return Ok(Value::Null);
    };
    let path = picked.into_path().map_err(|e| AppError::Other(e.to_string()))?;
    let meta = std::fs::metadata(&path)?;
    if meta.len() as usize > MAX_TEXT_FILE_BYTES {
        return Err(AppError::Other("the file is larger than 16 MB".into()));
    }
    let bytes = std::fs::read(&path)?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    };
    log::info!("module \"{}\" read {} (picked by the user)", ctx.id, path.display());
    Ok(json!({
        "name": path.file_name().map(|n| n.to_string_lossy().into_owned()),
        "path": path.to_string_lossy(),
        "text": text,
    }))
}

/// `files.openImage`: the user picks an image in a dialog; it is copied into
/// the art cache (see `images.import`) and its info returned, or null when
/// cancelled. Only the file the user picked is read.
fn open_image(ctx: &Ctx, a: OpenImageArgs) -> AppResult<Value> {
    let filter = FileFilter {
        name: "Images".into(),
        extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"].iter().map(|e| e.to_string()).collect(),
    };
    let Some(picked) = dialog_for(ctx, &a.title, &[filter]).blocking_pick_file() else {
        return Ok(Value::Null);
    };
    let path = picked.into_path().map_err(|e| AppError::Other(e.to_string()))?;
    if std::fs::metadata(&path)?.len() as usize > pictures::MAX_IMPORT_BYTES {
        return Err(AppError::Other("the image is larger than 32 MB".into()));
    }
    let info = pictures::import(&ctx.state.art, &std::fs::read(&path)?).map_err(AppError::Other)?;
    log::info!("module \"{}\" read {} (picked by the user)", ctx.id, path.display());
    let mut value = to_value(info)?;
    value["name"] = json!(path.file_name().map(|n| n.to_string_lossy().into_owned()));
    Ok(value)
}

/// `files.saveText`: the user picks where to save in a dialog; the text is
/// written there (UTF-8). Resolves to the path, or null when cancelled.
fn save_text(ctx: &Ctx, a: SaveTextArgs) -> AppResult<Value> {
    if a.text.len() > MAX_TEXT_FILE_BYTES {
        return Err(AppError::Other("the text is larger than 16 MB".into()));
    }
    let mut dialog = dialog_for(ctx, &a.title, &a.filters);
    if let Some(name) = a.default_name.as_deref().filter(|n| !n.trim().is_empty()) {
        // Only a file name: the user picks the folder.
        let name: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
        dialog = dialog.set_file_name(name);
    }
    let Some(picked) = dialog.blocking_save_file() else {
        return Ok(Value::Null);
    };
    let path = picked.into_path().map_err(|e| AppError::Other(e.to_string()))?;
    if tag_writer::is_leftover(&path) || crate::library::scanner::is_supported(&path) {
        return Err(AppError::Other("choose a text file name, not a music file".into()));
    }
    std::fs::write(&path, a.text.as_bytes())?;
    log::info!("module \"{}\" saved {} (picked by the user)", ctx.id, path.display());
    Ok(Value::String(path.to_string_lossy().into_owned()))
}

// ---- Playback -----------------------------------------------------------------

fn api_state(s: &PlaybackSnapshot) -> Value {
    json!({
        "status": s.status,
        "trackId": s.track_id,
        "queueIndex": s.queue_index,
        "positionMs": s.position_ms,
        "durationMs": s.duration_ms,
        "sampledAt": s.sampled_at,
        "volume": s.volume,
        "muted": s.muted,
        "mode": s.mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_ids_follow_the_tag_table() {
        assert_eq!(neutral_id("TPE1"), "artist");
        assert_eq!(neutral_id("ARTIST"), "artist");
        assert_eq!(neutral_id("TYER"), "year");
        assert_eq!(neutral_id("LOVE RATING"), "LOVE RATING");
        assert_eq!(neutral_id("----:com.apple.iTunes:LOVE RATING"), "LOVE RATING");
        assert!(key_rank("TDRC") < key_rank("TYER"));
    }

    #[test]
    fn only_custom_fields_are_writable() {
        assert_eq!(writable_field("LOVE RATING").unwrap(), "LOVE RATING");
        assert_eq!(writable_field("favorite").unwrap(), "FAVORITE");
        assert_eq!(writable_field("----:com.apple.iTunes:MOOD SCORE").unwrap(), "MOOD SCORE");
        for standard in ["year", "artist", "TPE1", "ARTIST", "title_sort_order", "TDRC"] {
            assert!(writable_field(standard).is_err(), "{standard} must be refused");
        }
    }

    #[test]
    fn queue_items_are_checked() {
        assert!(expect_track(&[5, 6], 1, 6).is_ok());
        assert!(expect_track(&[5, 6], 1, 5).is_err());
        assert!(expect_track(&[5, 6], 2, 6).is_err());
    }
}
