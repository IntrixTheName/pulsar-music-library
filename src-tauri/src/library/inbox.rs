//! Bringing new files into the library on request (v0.4, the Library Manager's
//! Inbox view).
//!
//! The Inbox is a folder the user picked in a dialog: one of the module's
//! destination roots, so it is outside the watched folders, Pulsar's data
//! folder and the playlist folder ([`export`]'s check). It isn't watched or
//! scanned; modules see files there by their path relative to the root.
//!
//! `library.planImport` previews, `library.importFiles` shows Pulsar's own
//! confirmation and runs a job:
//!
//! 1. **Build.** A file that is converted or has tags to strip is made in a
//!    work folder in the Inbox (`.pulsar-inbox`), with the same conversion and
//!    checked tag edits as Sync, and read back.
//! 2. **Place.** Under the library lock, so a scan never sees a partial file:
//!    nothing is overwritten, and a copy to another drive goes to a temporary
//!    name, has its contents compared, and is then renamed.
//! 3. **Original.** A file that needed no changes is simply moved. Otherwise
//!    the original goes to the recycle bin, once the new file is in place. If
//!    that fails, the original stays and is reported.
//!
//! A scan then gives the new files their track ids.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use walkdir::WalkDir;

use crate::error::{AppError, AppResult};
use crate::export::{self, ArtRecipe, CustomFormat, Format, Recipe};
use crate::library::file_moves::{self, DirNames, ImageMove};
use crate::library::{db, scanner, tag_writer, tags};
use crate::modules::api::{fields_of, while_not_scanning, ApiField};
use crate::modules::jobs::JobContext;
use crate::state::AppState;

/// The work folder inside the Inbox.
const WORK_DIR: &str = ".pulsar-inbox";
/// Files read between progress reports while listing.
const LIST_CHUNK: usize = 32;
/// Longest wait for the scan that gives imported files their ids.
const SCAN_WAIT: Duration = Duration::from_secs(600);

// ---- Listing ---------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxFile {
    /// Relative to the Inbox, with `/`.
    pub file: String,
    pub size: u64,
    /// The extension, lower case.
    pub format: String,
    /// kbit/s.
    pub bitrate: Option<i64>,
    pub duration_ms: Option<i64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub fields: Vec<ApiField>,
    /// The file can't be read; it can't be imported.
    pub error: Option<String>,
}

fn is_work_path(path: &Path, root: &Path) -> bool {
    path.strip_prefix(root).ok().and_then(|p| p.components().next()).is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(WORK_DIR))
}

/// The music files under the Inbox. The work folder and `export`'s temporary
/// files aren't listed.
fn music_files(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !is_work_path(e.path(), root))
        .flatten()
        .filter(|e| e.file_type().is_file() && scanner::is_supported(e.path()))
        .map(|e| e.into_path())
        .collect();
    out.sort();
    out
}

fn read_inbox_file(root: &Path, path: &Path, names: &std::collections::HashMap<String, String>) -> InboxFile {
    let file = file_moves::rel_of(&root.to_string_lossy(), path);
    let format = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    match scanner::snapshot_file(path, None) {
        Ok(s) => {
            let mut counts: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
            let rows: Vec<(String, i64, String, String)> = s
                .tags
                .iter()
                .map(|(key, value)| {
                    let index = counts.entry(key).or_insert(0);
                    let row = (key.clone(), *index, value.clone(), names.get(key).cloned().unwrap_or_else(|| tags::lookup(key).map_or_else(|| key.clone(), |d| d.name.to_string())));
                    *index += 1;
                    row
                })
                .collect();
            InboxFile {
                file,
                size,
                format,
                bitrate: s.bitrate,
                duration_ms: (s.duration_ms > 0).then_some(s.duration_ms),
                sample_rate: s.sample_rate,
                channels: s.channels,
                fields: fields_of(&rows),
                error: None,
            }
        }
        Err(e) => InboxFile { file, size, format, bitrate: None, duration_ms: None, sample_rate: None, channels: None, fields: Vec::new(), error: Some(e) },
    }
}

/// `library.listInbox` (a job): what is in the Inbox now.
pub fn list(job: &mut JobContext, app: &AppHandle, module_id: &str, root_id: &str) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let root = export::root_path(&state, module_id, root_id)?;
    let names: std::collections::HashMap<String, String> = {
        let conn = state.db.open()?;
        db::get_tag_definitions(&conn)?.into_iter().map(|d| (d.tag, d.colloquial_name)).collect()
    };
    let paths = music_files(&root);
    let total = paths.len() as u64;
    let mut files = Vec::with_capacity(paths.len());
    for chunk in paths.chunks(LIST_CHUNK) {
        if job.cancelled() {
            break;
        }
        job.progress(files.len() as u64, Some(total), None);
        files.extend(chunk.par_iter().map(|p| read_inbox_file(&root, p, &names)).collect::<Vec<_>>());
    }
    job.progress(total, Some(total), None);
    Ok(json!({ "root": root.to_string_lossy(), "files": files }))
}

// ---- The plan --------------------------------------------------------------------

fn copy_format() -> String {
    "copy".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportItem {
    /// Relative to the Inbox.
    pub file: String,
    /// A watched folder (`library.getFolders`).
    pub folder_id: String,
    /// Relative to that folder, without the extension.
    pub path: String,
    /// A format preset; "copy" keeps the file's format.
    #[serde(default = "copy_format")]
    pub format: String,
    #[serde(default)]
    pub custom: Option<CustomFormat>,
    /// Fields to remove from the imported copy (as `library.writeTags`).
    #[serde(default)]
    pub strip: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub root_id: String,
    pub items: Vec<ImportItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedImport {
    pub file: String,
    /// The full path it will have.
    pub target: String,
    /// Relative to the watched folder, with the extension.
    pub target_rel: String,
    pub converted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportConflict {
    pub file: String,
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPlan {
    pub imports: Vec<PlannedImport>,
    /// Files that won't be imported, with the reason.
    pub conflicts: Vec<ImportConflict>,
    /// Folder images that come along.
    pub images: Vec<ImageMove>,
    /// A conversion needs ffmpeg.
    pub needs_ffmpeg: bool,
    /// The Inbox folder.
    pub root: String,
    /// The watched folders files go to.
    pub folders: Vec<String>,
}

struct Work {
    file: String,
    source: PathBuf,
    target: PathBuf,
    format: Format,
    recipe: Recipe,
}

struct Planned {
    plan: ImportPlan,
    work: Vec<Work>,
    root: PathBuf,
}

fn plan(state: &AppState, module_id: &str, req: &ImportRequest) -> AppResult<Planned> {
    state.ensure_db()?;
    if state.scanner.is_running() {
        return Err(AppError::Other("Pulsar is scanning the library. Try again when the scan has finished.".into()));
    }
    let root = export::root_path(state, module_id, &req.root_id)?;
    let folders = file_moves::library_folders(state);
    let art_names = state.config.read().library.art_file_names.clone();
    let conn = state.db.open()?;
    let mut out = ImportPlan { root: root.to_string_lossy().into_owned(), ..Default::default() };
    let mut candidates: Vec<(Work, String, bool)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in &req.items {
        let conflict = |path: String, reason: String| ImportConflict { file: item.file.clone(), path, reason };
        if !seen.insert(item.file.to_lowercase()) {
            out.conflicts.push(conflict(item.file.clone(), "this file is listed twice".into()));
            continue;
        }
        let Some(folder) = folders.iter().find(|f| f.id == item.folder_id) else {
            out.conflicts.push(conflict(item.path.clone(), "that watched folder isn't in the library any more".into()));
            continue;
        };
        if !folder.available {
            out.conflicts.push(conflict(folder.path.clone(), "the watched folder isn't available".into()));
            continue;
        }
        let parts = match export::check_rel(&item.file) {
            Ok(p) if !p[0].eq_ignore_ascii_case(WORK_DIR) => p,
            Ok(_) => {
                out.conflicts.push(conflict(item.file.clone(), "this is Pulsar's own folder".into()));
                continue;
            }
            Err(e) => {
                out.conflicts.push(conflict(item.file.clone(), e));
                continue;
            }
        };
        let source = export::join(&root, &parts);
        if !source.is_file() || !scanner::is_supported(&source) {
            out.conflicts.push(conflict(item.file.clone(), "this music file isn't in the Inbox any more".into()));
            continue;
        }
        let mut strip = BTreeMap::new();
        for key in item.strip.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
            tag_writer::check_removable(key).map_err(|e| AppError::Other(format!("\"{key}\" can't be removed: {e}")))?;
            strip.insert(key.to_string(), Vec::new());
        }
        let recipe = Recipe { format: item.format.clone(), custom: item.custom.clone(), tags: strip, lyrics: true, artwork: ArtRecipe::Keep };
        let format = match Format::of(&recipe) {
            Ok(f) => f,
            Err(e) => {
                out.conflicts.push(conflict(item.path.clone(), e));
                continue;
            }
        };
        let converted = format.encoder.is_some();
        let ext = match format.ext {
            Some(e) => e.to_string(),
            None => source.extension().and_then(|e| e.to_str()).unwrap_or("").to_string(),
        };
        let rel = format!("{}.{ext}", item.path.trim_end_matches(['/', '\\']));
        let target_parts = match export::check_rel(&rel) {
            Ok(p) => p,
            Err(e) => {
                out.conflicts.push(conflict(rel, e));
                continue;
            }
        };
        let target = export::join(Path::new(&folder.path), &target_parts);
        if target.to_string_lossy().chars().count() > export::MAX_PATH_CHARS {
            out.conflicts.push(conflict(rel, "the full path is longer than 260 characters".into()));
            continue;
        }
        candidates.push((Work { file: item.file.clone(), source, target, format, recipe }, folder.path.clone(), converted));
    }

    // Two files on one target, a file in the way, or a stale library row.
    let mut per_target: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (w, _, _) in &candidates {
        *per_target.entry(w.target.to_string_lossy().to_lowercase()).or_default() += 1;
    }
    let mut names = DirNames::default();
    let mut work = Vec::new();
    for (w, folder, converted) in candidates {
        let target = w.target.to_string_lossy().into_owned();
        let rel = file_moves::rel_of(&folder, &w.target);
        let conflict = |reason: String| ImportConflict { file: w.file.clone(), path: rel.clone(), reason };
        let n = per_target[&target.to_lowercase()];
        if n > 1 {
            out.conflicts.push(conflict(format!("{n} files would be imported to this path; change the template")));
        } else if names.occupied(&w.target) {
            out.conflicts.push(conflict("a file is already there".into()));
        } else if db::track_id_at(&conn, &target)?.is_some() {
            out.conflicts.push(conflict("the library has a track at this path; scan first".into()));
        } else {
            out.needs_ffmpeg |= converted;
            if !out.folders.contains(&folder) {
                out.folders.push(folder.clone());
            }
            out.imports.push(PlannedImport { file: w.file.clone(), target, target_rel: rel, converted });
            work.push(w);
        }
    }
    let pairs: Vec<(PathBuf, PathBuf)> = work.iter().map(|w| (w.source.clone(), w.target.clone())).collect();
    out.images = file_moves::images_that_follow(&pairs, &art_names);
    Ok(Planned { plan: out, work, root })
}

/// `library.planImport`: what an import would do, without changing anything.
pub fn preview(state: &AppState, module_id: &str, req: &ImportRequest) -> AppResult<ImportPlan> {
    Ok(plan(state, module_id, req)?.plan)
}

// ---- The import ------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOptions {
    /// Path of ffmpeg.exe (needed when an item converts).
    #[serde(default)]
    pub ffmpeg: Option<String>,
    /// Parallel conversions; 0 = CPU cores − 1.
    #[serde(default)]
    pub threads: usize,
}

/// What the build step made of a file.
enum Built {
    /// Nothing to change: the file itself moves.
    Unchanged,
    Made(PathBuf),
}

/// Whether the file holds a field the list removes.
fn holds_field(file_tags: &[(String, String)], strip: &str) -> bool {
    file_tags.iter().any(|(key, _)| {
        key.eq_ignore_ascii_case(strip)
            || tag_writer::field_name(key).eq_ignore_ascii_case(strip)
            || tags::by_id(strip).is_some_and(|d| tags::lookup(key).is_some_and(|l| l.id == d.id))
    })
}

/// The longest difference allowed between a source and its conversion.
fn duration_tolerance(ms: i64) -> i64 {
    2000.max(ms / 50)
}

fn build(w: &Work, work_dir: &Path, index: usize, ffmpeg: Option<&Path>) -> Result<Built, String> {
    let converted = w.format.encoder.is_some();
    let before = scanner::snapshot_file(&w.source, None)?;
    let mut recipe = w.recipe.clone();
    if !converted {
        // A file that holds nothing to strip needs no edit (and may be a format
        // Pulsar can't edit). A conversion always edits: ffmpeg adds such tags itself.
        recipe.tags.retain(|key, _| holds_field(&before.tags, key));
        if recipe.tags.is_empty() {
            return Ok(Built::Unchanged);
        }
    }
    fs::create_dir_all(work_dir).map_err(|e| format!("can't create {}: {e}", work_dir.display()))?;
    let ext = w.target.extension().and_then(|e| e.to_str()).unwrap_or("");
    let (a, b) = (work_dir.join(format!("{index}-1.{ext}")), work_dir.join(format!("{index}-2.{ext}")));
    let made = export::build_copy(&w.source, &w.format, &recipe, ffmpeg, &a, &b);
    let cleanup = || {
        let _ = fs::remove_file(&a);
        let _ = fs::remove_file(&b);
    };
    let made = match made {
        Ok(m) => m,
        Err(e) => {
            cleanup();
            return Err(e);
        }
    };
    let after = match scanner::snapshot_file(&made, None) {
        Ok(s) => s,
        Err(e) => {
            cleanup();
            return Err(format!("the new file can't be read: {e}"));
        }
    };
    if before.duration_ms > 0 && (before.duration_ms - after.duration_ms).abs() > duration_tolerance(before.duration_ms) {
        cleanup();
        return Err(format!("the new file is {} ms long, the original {} ms", after.duration_ms, before.duration_ms));
    }
    Ok(Built::Made(made))
}

fn file_hash(path: &Path) -> io::Result<blake3::Hash> {
    let mut file = fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hasher.finalize()),
            n => {
                hasher.update(&buffer[..n]);
            }
        }
    }
}

/// Copy to a temporary name beside `to`, compare the contents, then rename.
/// The caller holds the library lock, so a scan can't clean the temporary up.
fn copy_verified(from: &Path, to: &Path) -> Result<(), String> {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(tag_writer::TEMP_SUFFIX);
    let tmp = to.with_file_name(name);
    let result = (|| -> Result<(), String> {
        fs::copy(from, &tmp).map_err(|e| format!("can't copy: {e}"))?;
        if let Ok(meta) = fs::metadata(&tmp) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = fs::set_permissions(&tmp, perms);
            }
        }
        let (a, b) = (file_hash(from).map_err(|e| e.to_string())?, file_hash(&tmp).map_err(|e| e.to_string())?);
        if a != b {
            return Err("the copy doesn't match the original".into());
        }
        fs::rename(&tmp, to).map_err(|e| format!("can't save {}: {e}", to.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Rename, or across drives a verified copy. `Ok(true)`: `from` is still there.
fn move_file(from: &Path, to: &Path) -> Result<bool, String> {
    match fs::rename(from, to) {
        Ok(()) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => copy_verified(from, to).map(|()| true),
        Err(e) => Err(format!("can't move the file: {e}")),
    }
}

/// Put a built file in the library. `Ok(true)`: the original is to be recycled.
fn place(state: &AppState, w: &Work, built: &Built) -> AppResult<bool> {
    let _writers = tag_writer::lock_writers();
    if state.scanner.is_running() {
        return Err(AppError::Other("Pulsar is scanning the library".into()));
    }
    let _library = state.scanner.lock_library();
    if file_moves::occupied_now(&w.target) {
        return Err(AppError::Other("a file is already there".into()));
    }
    if let Some(dir) = w.target.parent() {
        fs::create_dir_all(dir).map_err(|e| AppError::Other(format!("can't create {}: {e}", dir.display())))?;
    }
    match built {
        Built::Unchanged => move_file(&w.source, &w.target).map_err(AppError::Other),
        Built::Made(made) => {
            let leftover = move_file(made, &w.target).map_err(AppError::Other)?;
            if leftover {
                let _ = fs::remove_file(made);
            }
            Ok(true)
        }
    }
}

/// Images that come along, then Inbox folders left empty.
fn tidy_inbox(state: &AppState, root: &Path, moved: &[(PathBuf, PathBuf)]) -> (Vec<ImageMove>, Vec<Value>) {
    let art_names = state.config.read().library.art_file_names.clone();
    let mut images = Vec::new();
    let mut kept = Vec::new();
    for image in file_moves::images_that_follow(moved, &art_names) {
        let (from, to) = (Path::new(&image.from), Path::new(&image.to));
        let result = move_file(from, to).and_then(|copied| {
            if copied {
                trash::delete(from).map_err(|e| format!("the original image can't go to the recycle bin: {e}"))?;
            }
            Ok(())
        });
        match result {
            Ok(()) => images.push(image),
            Err(reason) => kept.push(json!({ "path": image.from, "reason": reason })),
        }
    }
    let dirs: HashSet<PathBuf> = moved.iter().filter_map(|(from, _)| from.parent().map(Path::to_path_buf)).collect();
    for dir in dirs {
        file_moves::remove_empty_folders(&dir, root);
    }
    (images, kept)
}

/// `library.importFiles` (a job): run a plan the user confirmed.
pub fn import(job: &mut JobContext, app: &AppHandle, module_id: &str, module_name: &str, req: ImportRequest, opts: ImportOptions) -> AppResult<Value> {
    let state = app.state::<AppState>();
    // A scan may have started while the confirmation was open.
    let Planned { plan, work, root } = while_not_scanning(job, &state, || plan(&state, module_id, &req))?;
    let formats: Vec<&Format> = work.iter().map(|w| &w.format).collect();
    let ffmpeg = export::ffmpeg_for(&formats, opts.ffmpeg.as_deref()).map_err(AppError::Other)?;
    let threads = export::thread_count(opts.threads);
    let work_dir = root.join(WORK_DIR);
    let total = work.len() as u64;
    let mut failed: Vec<Value> = plan.conflicts.iter().map(|c| json!({ "file": c.file, "path": c.path, "reason": c.reason })).collect();
    let mut placed: Vec<(usize, bool)> = Vec::new();
    let mut not_recycled: Vec<Value> = Vec::new();
    let mut done = 0u64;

    let next = AtomicUsize::new(0);
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<(usize, Result<Built, String>)>();
    std::thread::scope(|scope| {
        for _ in 0..threads.min(work.len().max(1)) {
            let tx = tx.clone();
            let (work, work_dir, next, stop, ffmpeg) = (&work, &work_dir, &next, stop.clone(), ffmpeg.as_deref());
            scope.spawn(move || loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(w) = work.get(i) else { break };
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(w, work_dir, i, ffmpeg)))
                    .unwrap_or_else(|_| Err("internal error while making this file".into()));
                if tx.send((i, r)).is_err() {
                    break;
                }
            });
        }
        drop(tx);
        for (i, built) in rx {
            done += 1;
            let w = &work[i];
            let cancelled = job.cancelled();
            let result = match built {
                _ if cancelled => {
                    stop.store(true, Ordering::Relaxed);
                    Err("cancelled".to_string())
                }
                Ok(built) => {
                    let placed_file = while_not_scanning(job, &state, || place(&state, w, &built)).map_err(|e| e.to_string());
                    if placed_file.is_err() {
                        if let Built::Made(made) = &built {
                            let _ = fs::remove_file(made);
                        }
                    }
                    placed_file
                }
                Err(e) => Err(e),
            };
            match result {
                Ok(recycle) => {
                    log::info!("module \"{module_id}\" imported {} as {}", w.source.display(), w.target.display());
                    state.scanner.log_event(w.target.to_string_lossy().into_owned(), format!("Module \"{module_name}\" imported this file from {}", w.source.display()));
                    placed.push((i, recycle));
                    if recycle {
                        if let Err(e) = trash::delete(&w.source) {
                            log::warn!("import: {} can't go to the recycle bin: {e}", w.source.display());
                            not_recycled.push(json!({ "file": w.file, "reason": e.to_string() }));
                        }
                    }
                }
                Err(_) if cancelled => {}
                Err(reason) => {
                    log::warn!("import: {}: {reason}", w.file);
                    failed.push(json!({ "file": w.file, "path": w.target.to_string_lossy(), "reason": reason }));
                }
            }
            job.progress(done, Some(total), Some(w.file.clone()));
        }
    });
    let _ = fs::remove_dir_all(&work_dir);

    let moved: Vec<(PathBuf, PathBuf)> = placed.iter().map(|&(i, _)| (work[i].source.clone(), work[i].target.clone())).collect();
    let (images, images_kept) = tidy_inbox(&state, &root, &moved);

    // A scan gives the new files their ids.
    let mut ids = std::collections::HashMap::new();
    if !placed.is_empty() {
        state.scanner.request_scan(app.clone());
        let started = Instant::now();
        while state.scanner.is_running() && !job.cancelled() && started.elapsed() < SCAN_WAIT {
            std::thread::sleep(Duration::from_millis(200));
        }
        let conn = state.db.open()?;
        for &(i, _) in &placed {
            let path = work[i].target.to_string_lossy();
            if let Some(id) = db::track_id_at(&conn, &path)? {
                ids.insert(i, id);
            }
        }
    }
    job.progress(total, Some(total), None);
    log::info!("import: {} imported, {} failed, {} originals not recycled", placed.len(), failed.len(), not_recycled.len());
    Ok(json!({
        "imported": placed.iter().map(|&(i, _)| json!({
            "file": work[i].file,
            "path": work[i].target.to_string_lossy(),
            "trackId": ids.get(&i),
            "converted": work[i].format.encoder.is_some(),
        })).collect::<Vec<_>>(),
        "failed": failed,
        "notRecycled": not_recycled,
        "images": images,
        "imagesKept": images_kept,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("pulsar-inbox-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures/tag-writer").join(name)
    }

    fn work(source: PathBuf, target: PathBuf, format: &str, strip: &[&str]) -> Work {
        let recipe = Recipe {
            format: format.into(),
            custom: None,
            tags: strip.iter().map(|k| (k.to_string(), Vec::new())).collect(),
            lyrics: true,
            artwork: ArtRecipe::Keep,
        };
        Work { file: "f".into(), format: Format::of(&recipe).unwrap(), source, target, recipe }
    }

    fn read_values(path: &Path, key: &str) -> Vec<String> {
        scanner::snapshot_file(path, None).unwrap().tags.into_iter().filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v).collect()
    }

    /// A copy of a fixture with a custom field, through the checked writer.
    fn with_field(dir: &Path, field: &str) -> PathBuf {
        let path = dir.join("junk.mp3");
        let edit = tag_writer::Edit::Fields(BTreeMap::from([(field.to_string(), vec!["isom".to_string()])]));
        tag_writer::edit_into(&fixture("mp3v23.mp3"), &path, &edit).unwrap();
        assert_eq!(read_values(&path, field), ["isom"]);
        path
    }

    #[test]
    fn listing_skips_the_work_folder_and_other_files() {
        let root = Scratch::new("list");
        fs::create_dir_all(root.0.join("Album")).unwrap();
        fs::create_dir_all(root.0.join(WORK_DIR)).unwrap();
        fs::copy(fixture("flac.flac"), root.0.join("Album/a.flac")).unwrap();
        fs::copy(fixture("flac.flac"), root.0.join(WORK_DIR).join("0-1.flac")).unwrap();
        fs::write(root.0.join("Album/cover.jpg"), b"x").unwrap();
        let files = music_files(&root.0);
        assert_eq!(files.len(), 1);
        let info = read_inbox_file(&root.0, &files[0], &Default::default());
        assert_eq!(info.file, "Album/a.flac");
        assert_eq!(info.format, "flac");
        assert!(info.fields.iter().any(|f| f.id == "album" && f.values == ["Tests"]));
        assert!(info.error.is_none());
    }

    #[test]
    fn an_unreadable_file_is_listed_with_the_reason() {
        let root = Scratch::new("bad");
        fs::write(root.0.join("broken.mp3"), b"not audio").unwrap();
        let info = read_inbox_file(&root.0, &root.0.join("broken.mp3"), &Default::default());
        assert!(info.error.is_some());
    }

    #[test]
    fn a_file_with_nothing_to_strip_is_not_copied() {
        let root = Scratch::new("plain");
        let w = work(fixture("mp3v23.mp3"), root.0.join("out.mp3"), "copy", &["major_brand"]);
        assert!(matches!(build(&w, &root.0.join(WORK_DIR), 0, None).unwrap(), Built::Unchanged));
        assert!(!root.0.join(WORK_DIR).exists());
    }

    #[test]
    fn junk_is_stripped_from_the_copy_only() {
        let root = Scratch::new("strip");
        let source = with_field(&root.0, "major_brand");
        let w = work(source.clone(), root.0.join("out.mp3"), "copy", &["major_brand"]);
        let Built::Made(made) = build(&w, &root.0.join(WORK_DIR), 0, None).unwrap() else { panic!("an edit was needed") };
        assert!(read_values(&made, "major_brand").is_empty());
        assert_eq!(read_values(&made, "TALB"), ["Tests"], "other tags stay");
        assert_eq!(read_values(&source, "major_brand"), ["isom"], "the original is untouched");
    }

    #[test]
    fn only_removable_fields_can_be_stripped() {
        assert!(tag_writer::check_removable("major_brand").is_ok());
        assert!(tag_writer::check_removable("TSSE").is_err(), "Pulsar can't write TSSE yet");
        assert!(tag_writer::check_removable("APIC").is_err());
    }

    #[test]
    fn a_verified_copy_replaces_nothing_and_leaves_no_temporary() {
        let root = Scratch::new("copy");
        let (from, to) = (root.0.join("a.bin"), root.0.join("b.bin"));
        fs::write(&from, vec![7u8; 4096]).unwrap();
        copy_verified(&from, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), vec![7u8; 4096]);
        assert!(from.exists(), "the caller recycles the original");
        let names: Vec<String> = fs::read_dir(&root.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    #[test]
    fn moving_on_one_drive_is_a_rename() {
        let root = Scratch::new("rename");
        let (from, to) = (root.0.join("a.bin"), root.0.join("b.bin"));
        fs::write(&from, b"x").unwrap();
        assert!(!move_file(&from, &to).unwrap(), "nothing is left to recycle");
        assert!(!from.exists());
        assert!(to.exists());
    }

    #[test]
    fn conversions_are_checked_and_carry_the_strip_list() {
        let Ok(ffmpeg) = std::env::var("PULSAR_FFMPEG").or_else(|_| {
            [r"D:\Program Files\ffmpeg\bin\ffmpeg.exe", r"C:\Program Files\ffmpeg\bin\ffmpeg.exe"]
                .iter()
                .find(|p| Path::new(p).is_file())
                .map(|p| p.to_string())
                .ok_or(())
        }) else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let root = Scratch::new("convert");
        let w = work(fixture("flac.flac"), root.0.join("out.mp3"), "mp3-v2", &["major_brand"]);
        let Built::Made(made) = build(&w, &root.0.join(WORK_DIR), 0, Some(Path::new(&ffmpeg))).unwrap() else { panic!("a conversion makes a file") };
        assert_eq!(read_values(&made, "TALB"), ["Tests"]);
    }

    #[test]
    fn a_custom_format_converts_like_a_preset() {
        let Some(ffmpeg) = [r"D:\Program Files\ffmpeg\bin\ffmpeg.exe", r"C:\Program Files\ffmpeg\bin\ffmpeg.exe"]
            .iter()
            .map(|p| p.to_string())
            .chain(std::env::var("PULSAR_FFMPEG").ok())
            .find(|p| Path::new(p).is_file())
        else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let root = Scratch::new("custom");
        let recipe = Recipe {
            format: "custom".into(),
            custom: Some(CustomFormat { encoder: "mp3".into(), mode: "cbr".into(), value: 128.0, sample_rate: Some(44100), channels: Some(1) }),
            tags: BTreeMap::new(),
            lyrics: true,
            artwork: ArtRecipe::Keep,
        };
        let format = Format::of(&recipe).unwrap();
        assert_eq!(format.ext, Some("mp3"), "the extension comes from the encoder");
        let w = Work { file: "f".into(), format, source: fixture("flac.flac"), target: root.0.join("out.mp3"), recipe };
        let Built::Made(made) = build(&w, &root.0.join(WORK_DIR), 0, Some(Path::new(&ffmpeg))).unwrap() else { panic!("a conversion makes a file") };
        let snapshot = scanner::snapshot_file(&made, None).unwrap();
        assert_eq!(snapshot.channels, Some(1), "the profile's settings reach ffmpeg");
        assert_eq!(read_values(&made, "TALB"), ["Tests"]);
    }

    #[test]
    fn a_custom_format_without_settings_is_a_conflict_not_a_crash() {
        let recipe = Recipe { format: "custom".into(), custom: None, tags: BTreeMap::new(), lyrics: true, artwork: ArtRecipe::Keep };
        assert!(Format::of(&recipe).is_err());
    }

    #[test]
    fn durations_may_differ_a_little() {
        assert_eq!(duration_tolerance(1000), 2000);
        assert_eq!(duration_tolerance(600_000), 12_000);
    }
}
