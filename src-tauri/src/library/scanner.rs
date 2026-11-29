//! Library scanner: walks watched folders, diffs against the database, reads
//! tags in parallel (rayon + lofty), and writes in batched transactions.
//!
//! Music files on disk are the single source of truth:
//! - new files are added, files with a changed mtime/size are re-read,
//! - files that disappeared are removed,
//! - tracks outside every watched folder are removed (folder was un-watched),
//! - tracks under a watched folder that is currently *unreachable* (unplugged
//!   drive, offline NAS) are kept, so a temporary outage never wipes the library.
//!   A folder with no music at all counts as unreachable too: it may be the empty
//!   mount point of an unmounted drive, and Date Added can't be read back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, UNIX_EPOCH};

use lofty::aac::AacFile;
use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{FileType, TaggedFile};
use lofty::id3::v2::{Frame, Id3v2Tag};
use lofty::iff::aiff::AiffFile;
use lofty::iff::wav::WavFile;
use lofty::mpeg::MpegFile;
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::picture::PictureType;
use lofty::tag::{ItemKey, ItemValue, TagType};
use rayon::prelude::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use walkdir::WalkDir;

use crate::error::AppResult;
use crate::library::art::{self, ArtCache};
use crate::library::db::{self, FolderArt, NewTrack, TrackSummary};
use crate::library::favorites::FavoriteTag;
use crate::library::{tag_writer, tags};
use crate::state::AppState;

/// Extensions the scanner picks up. OPUS is scanned and tagged, but playback
/// is deferred to v0.2 (symphonia has no Opus decoder).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "flac", "wav", "aif", "aiff",
];

/// Tracks per write transaction / per streamed UI batch.
const BATCH_SIZE: usize = 500;

/// Maximum entries kept in the in-memory scan log.
const LOG_CAPACITY: usize = 5_000;

/// Version of the tag-reading logic. Bump it whenever [`read_track`] starts
/// extracting tags it previously missed: the next scan then re-reads every
/// file instead of skipping those whose mtime/size are unchanged.
/// - 2: four-character ID3v2 `TXXX` descriptions (e.g. a custom `TXXX/TSER`)
///   and synchronized lyrics (`SYLT`).
/// - 3: `TXXX` frames with an empty description, and items whose generic key
///   has no native key in the file's own format (MusicBrainz recording ID in
///   ID3v2, `TIPL` credits), stored under their Vorbis comment key.
/// - 4: embedded artwork (copied into the art cache).
/// - 5: non-numeric disc and track numbers (ID3v2 `TPOS`/`TRCK` such as
///   "Disc A" or "A1") are stored under their own key instead of the
///   synthetic `DISCTOTAL`/`TRACKTOTAL`.
/// - 6: the language and content description of ID3v2 lyrics frames
///   (`USLT`/`SYLT`, [`LyricsMeta`]); synchronized lyrics keep millisecond
///   stamps and empty entries (instrumental gaps).
/// - 7: a trailing line break on a `SYLT` entry, how taggers mark the end of
///   a section, is kept as a blank line in the stored LRC text.
/// - 8: whether each value was stored as a custom tag (`track_tags.custom`).
const SCANNER_VERSION: i64 = 8;

/// How many moved files a scan lists one by one in the session log.
const MOVES_LOGGED: usize = 50;

/// The language and content description of an ID3v2 lyrics frame (`USLT` or
/// `SYLT`), for the value at `index` among the values of `key` (the same
/// numbering as `track_tags.idx`). Other formats have no such fields.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LyricsMeta {
    pub key: String,
    pub index: usize,
    /// ISO 639-2 code as written ("eng", "jpn"); empty when unset or not a code.
    pub language: String,
    pub description: String,
}

/// A 3-byte ID3v2 language field as text: lower-case letters only, else "".
fn language_code(lang: &[u8]) -> String {
    if lang.len() == 3 && lang.iter().all(|b| b.is_ascii_alphabetic()) {
        String::from_utf8_lossy(lang).to_ascii_lowercase()
    } else {
        String::new()
    }
}

/// A file's modification time in ms, as used for change detection.
pub(crate) fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanPhase {
    #[default]
    Discovering,
    Reading,
    Removing,
    Done,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub phase: ScanPhase,
    /// Supported files found on disk so far.
    pub discovered: usize,
    /// New/changed files that need their tags read.
    pub total: usize,
    pub processed: usize,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Files found at a new path; their tracks keep their ids and tags.
    pub moved: usize,
    /// Files that could not be imported (see [`ScanReport`]).
    pub skipped: usize,
    /// Files imported with a problem, e.g. unreadable synced lyrics.
    pub warnings: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanLogEntry {
    pub timestamp: i64,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    /// The file (or folder) was not imported.
    Skipped,
    /// Imported, but something was left out or kept as-is.
    Warning,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanIssue {
    pub kind: IssueKind,
    pub path: String,
    pub message: String,
}

/// Problems found by the most recent scan (Settings → Library → Last scan).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    /// Unix seconds; `None` until the first scan of this session starts.
    pub started_at: Option<i64>,
    /// `None` while that scan is still running.
    pub finished_at: Option<i64>,
    pub issues: Vec<ScanIssue>,
    /// More than [`LOG_CAPACITY`] issues were found; the rest are only logged.
    pub truncated: bool,
}

#[derive(Default)]
struct Inner {
    running: AtomicBool,
    requested: AtomicBool,
    progress: Mutex<Option<ScanProgress>>,
    log: Mutex<VecDeque<ScanLogEntry>>,
    report: Mutex<ScanReport>,
    /// Held for a whole scan and for every tag write (see `tag_writer`), so
    /// files are never written while a scan reads them or the database.
    library: Mutex<()>,
}

impl Inner {
    /// Record a problem in the session log and the last-scan report.
    fn issue(&self, kind: IssueKind, path: impl Into<String>, message: impl Into<String>) {
        let entry = ScanLogEntry {
            timestamp: db::unix_now(),
            path: path.into(),
            message: message.into(),
        };
        log::warn!("scan: {} — {}", entry.path, entry.message);
        self.push_log(entry.clone());
        let mut report = self.report.lock().unwrap_or_else(|p| p.into_inner());
        if report.issues.len() < LOG_CAPACITY {
            report.issues.push(ScanIssue {
                kind,
                path: entry.path,
                message: entry.message,
            });
        } else {
            report.truncated = true;
        }
    }

    fn push_log(&self, entry: ScanLogEntry) {
        let mut log = self.log.lock().unwrap_or_else(|p| p.into_inner());
        if log.len() >= LOG_CAPACITY {
            log.pop_front();
        }
        log.push_back(entry);
    }

    fn skipped(&self, path: impl Into<String>, message: impl Into<String>) {
        self.issue(IssueKind::Skipped, path, message);
    }

    fn warning(&self, path: impl Into<String>, message: impl Into<String>) {
        self.issue(IssueKind::Warning, path, message);
    }

    fn start_report(&self) {
        *self.report.lock().unwrap_or_else(|p| p.into_inner()) = ScanReport {
            started_at: Some(db::unix_now()),
            ..Default::default()
        };
    }

    fn finish_report(&self) {
        self.report.lock().unwrap_or_else(|p| p.into_inner()).finished_at = Some(db::unix_now());
    }

    fn set_progress(&self, app: &AppHandle, progress: &ScanProgress) {
        *self.progress.lock().unwrap_or_else(|p| p.into_inner()) = Some(progress.clone());
        let _ = app.emit("library:scan_progress", progress);
    }
}

#[derive(Clone, Default)]
pub struct Scanner {
    inner: Arc<Inner>,
}

impl Scanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::SeqCst)
    }

    pub fn progress(&self) -> Option<ScanProgress> {
        self.inner
            .progress
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn report(&self) -> ScanReport {
        self.inner
            .report
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Add an entry to the session log (Settings → Library), e.g. a failed
    /// tag write. Not part of the last-scan report.
    pub fn log_event(&self, path: impl Into<String>, message: impl Into<String>) {
        self.inner.push_log(ScanLogEntry {
            timestamp: db::unix_now(),
            path: path.into(),
            message: message.into(),
        });
    }

    /// Exclusive access to the music files and the library tables, waiting
    /// for a running scan (or another tag write) to finish.
    pub fn lock_library(&self) -> MutexGuard<'_, ()> {
        self.inner.library.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn log_entries(&self) -> Vec<ScanLogEntry> {
        self.inner
            .log
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// Request a full rescan of all watched folders. If a scan is already
    /// running, another pass is queued to run right after it.
    pub fn request_scan(&self, app: AppHandle) {
        self.inner.requested.store(true, Ordering::SeqCst);
        if self
            .inner
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return; // the running scan thread will pick the request up
        }
        let inner = self.inner.clone();
        let spawned = std::thread::Builder::new()
            .name("pulsar-scanner".into())
            .spawn(move || loop {
                while inner.requested.swap(false, Ordering::SeqCst) {
                    inner.start_report();
                    let _ = app.emit("library:scan_started", ());
                    if let Err(e) = run_scan(&inner, &app) {
                        log::error!("library scan failed: {e}");
                        app.state::<AppState>().note_db_error(&app, &e);
                        inner.skipped("", format!("scan stopped early: {e}"));
                        let _ = app.emit("library:scan_error", e.to_string());
                    }
                    inner.finish_report();
                    crate::commands::playlists::on_scan_finished(&app);
                }
                inner.running.store(false, Ordering::SeqCst);
                // A request may have raced with the store above.
                if inner.requested.load(Ordering::SeqCst)
                    && inner
                        .running
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    continue;
                }
                break;
            });
        if let Err(e) = spawned {
            log::error!("failed to spawn scanner thread: {e}");
            self.inner.running.store(false, Ordering::SeqCst);
        }
    }
}

/// A track whose file was found at a new path (`library:tracks_moved`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedTrack {
    pub id: i64,
    pub old_path: String,
    pub new_path: String,
}

/// Lower-case extension, part of what identifies a moved file.
fn extension_of(path: &str) -> String {
    Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Tracks whose file disappeared, paired with new files of the same size,
/// modification time and extension. Only a match that is unique on both sides
/// counts; two identical files stay remove + add, and a file that also changed
/// doesn't match. `seen` holds what mustn't count as gone: every path found,
/// and the tracks of unreachable folders.
fn find_moves(existing: &HashMap<String, db::ExistingTrack>, seen: &HashSet<String>, work: &[FileEntry]) -> Vec<MovedTrack> {
    type Key = (i64, i64, String);
    let mut gone: HashMap<Key, Vec<(&String, i64)>> = HashMap::new();
    for (path, t) in existing {
        if !seen.contains(path) {
            gone.entry((t.file_size, t.mtime, extension_of(path))).or_default().push((path, t.id));
        }
    }
    let mut new: HashMap<Key, Vec<&String>> = HashMap::new();
    for f in work.iter().filter(|f| !f.is_update) {
        new.entry((f.file_size, f.mtime, extension_of(&f.path_str))).or_default().push(&f.path_str);
    }
    let mut moves: Vec<MovedTrack> = gone
        .iter()
        .filter_map(|(key, old)| match (old.as_slice(), new.get(key).map(Vec::as_slice)) {
            ([(old_path, id)], Some([new_path])) => {
                Some(MovedTrack { id: *id, old_path: (*old_path).clone(), new_path: (*new_path).clone() })
            }
            _ => None,
        })
        .collect();
    moves.sort_by_key(|m| m.id);
    moves
}

/// Files moved (found by a scan, or moved on request): manual playlists follow,
/// and the UI and modules learn the new paths. Artwork is sent again because
/// folder artwork can differ in the new folder.
pub(crate) fn announce_moves(app: &AppHandle, state: &AppState, conn: &rusqlite::Connection, moved: &[MovedTrack]) -> AppResult<()> {
    // Manual playlists list paths; auto-playlists re-resolve after the scan.
    let pairs: Vec<(String, String)> = moved.iter().map(|m| (m.old_path.clone(), m.new_path.clone())).collect();
    match state.playlists.rewrite_paths(&state.db, &pairs) {
        Ok(changed) if !changed.is_empty() => {
            let _ = app.emit("playlists:content", &changed);
        }
        Ok(_) => {}
        Err(e) => log::warn!("could not update playlists after files moved: {e}"),
    }
    let (art_sources, favorite) = {
        let config = state.config.read();
        (config.library.art_sources.clone(), FavoriteTag::from_config(&config.library.favorites))
    };
    let mut summaries = Vec::with_capacity(moved.len());
    for m in moved {
        if let Some(summary) = db::get_track_summary(conn, m.id, &art_sources)? {
            summaries.push(summary);
        }
    }
    db::mark_favorites(conn, &mut summaries, favorite.as_ref())?;
    let _ = app.emit("library:tracks_moved", moved);
    let _ = app.emit("library:tracks_upserted", &summaries);
    Ok(())
}

/// Count the tracks under `root` as found, so this scan keeps them. Returns how many.
fn keep_tracks_under(existing: &HashMap<String, db::ExistingTrack>, root: &Path, seen: &mut HashSet<String>) -> usize {
    let mut kept = 0;
    for path in existing.keys() {
        if Path::new(path).starts_with(root) {
            seen.insert(path.clone());
            kept += 1;
        }
    }
    kept
}

struct FileEntry {
    path: PathBuf,
    path_str: String,
    file_size: i64,
    mtime: i64,
    is_update: bool,
}

fn run_scan(inner: &Inner, app: &AppHandle) -> AppResult<()> {
    let started = Instant::now();
    let state = app.state::<AppState>();
    state.ensure_db()?;
    // Waits for a tag write in progress; blocks new ones until the scan ends.
    let _library = inner.library.lock().unwrap_or_else(|p| p.into_inner());
    let (folders, art_sources, art_names, favorite) = {
        let config = state.config.read();
        (
            config.library.watched_folders.clone(),
            config.library.art_sources.clone(),
            config.library.art_file_names.clone(),
            FavoriteTag::from_config(&config.library.favorites),
        )
    };
    let art_cache = state.art.clone();
    let mut conn = state.db.open()?;

    let mut progress = ScanProgress::default();
    inner.set_progress(app, &progress);

    // ---- 1. Discover files and diff against the database --------------------
    let existing = db::load_track_index(&conn)?;
    let mut seen: HashSet<String> = HashSet::with_capacity(existing.len());
    let mut work: Vec<FileEntry> = Vec::new();

    let scanned_version = db::get_meta(&conn, db::META_SCANNER_VERSION)?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1);
    let reread_all = scanned_version < SCANNER_VERSION;
    if reread_all && !existing.is_empty() {
        log::info!("tag reader updated (v{scanned_version} → v{SCANNER_VERSION}); re-reading all files");
    }
    let mut all_reachable = true;
    let mut reachable_roots: Vec<&Path> = Vec::new();
    // Best folder-art image per folder: (rank, path, size, mtime).
    let mut art_candidates: HashMap<String, ((usize, usize), String, i64, i64)> = HashMap::new();

    for root in &folders {
        let root_path = Path::new(root);
        if !root_path.is_dir() {
            all_reachable = false;
            inner.warning(root.clone(), "watched folder is unreachable; keeping its tracks");
            keep_tracks_under(&existing, root_path, &mut seen);
            continue;
        }

        let mut music_files = 0usize;
        for entry in WalkDir::new(root_path).follow_links(true) {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    let p = e
                        .path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| root.clone());
                    inner.skipped(p, format!("could not read directory entry: {e}"));
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            if !is_supported(entry.path()) {
                if tag_writer::is_leftover(entry.path()) {
                    handle_leftover(inner, entry.path());
                    continue;
                }
                consider_folder_art(&entry, &art_names, &mut art_candidates);
                continue;
            }
            music_files += 1;
            let Some(path_str) = entry.path().to_str().map(str::to_owned) else {
                inner.skipped(entry.path().display().to_string(), "path is not valid UTF-8");
                continue;
            };
            if !seen.insert(path_str.clone()) {
                continue; // overlapping watched folders
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(e) => {
                    inner.skipped(path_str, format!("could not read file metadata: {e}"));
                    continue;
                }
            };
            let file_size = meta.len() as i64;
            let mtime = mtime_ms(&meta);

            progress.discovered += 1;
            if progress.discovered % 1000 == 0 {
                inner.set_progress(app, &progress);
            }

            match existing.get(&path_str) {
                Some(t) if !reread_all && t.mtime == mtime && t.file_size == file_size => {}
                Some(_) => work.push(FileEntry {
                    path: entry.into_path(),
                    path_str,
                    file_size,
                    mtime,
                    is_update: true,
                }),
                None => work.push(FileEntry {
                    path: entry.into_path(),
                    path_str,
                    file_size,
                    mtime,
                    is_update: false,
                }),
            }
        }

        if music_files == 0 {
            let kept = keep_tracks_under(&existing, root_path, &mut seen);
            if kept > 0 {
                all_reachable = false;
                inner.warning(
                    root.clone(),
                    format!("watched folder has no music files; keeping its {kept} track(s) in case it is offline. Remove the folder in Settings if it was emptied on purpose"),
                );
                continue;
            }
        }
        reachable_roots.push(root_path);
    }

    // Files that moved keep their track (id, tags, date added), so the queue
    // and everything else keyed by id stay valid. Their tags aren't read again
    // unless the reader changed.
    let moved = find_moves(&existing, &seen, &work);
    if !moved.is_empty() {
        let tx = conn.transaction()?;
        for m in &moved {
            db::set_track_path(&tx, m.id, &m.new_path)?;
            seen.insert(m.old_path.clone());
        }
        tx.commit()?;
        let new_paths: HashSet<&str> = moved.iter().map(|m| m.new_path.as_str()).collect();
        if reread_all {
            work.iter_mut().filter(|f| new_paths.contains(f.path_str.as_str())).for_each(|f| f.is_update = true);
        } else {
            work.retain(|f| !new_paths.contains(f.path_str.as_str()));
        }
        progress.moved = moved.len();
    }

    // ---- 2. Folder artwork ----------------------------------------------------
    let folder_art = update_folder_art(inner, &conn, &art_cache, &reachable_roots, art_candidates)?;

    if !moved.is_empty() {
        announce_moves(app, &state, &conn, &moved)?;
        for m in moved.iter().take(MOVES_LOGGED) {
            log::info!("file moved: {} -> {}", m.old_path, m.new_path);
        }
    }

    // ---- 3. Read tags for new/changed files and write in batches -------------
    progress.phase = ScanPhase::Reading;
    progress.total = work.len();
    inner.set_progress(app, &progress);

    let now = db::unix_now();
    for chunk in work.chunks(BATCH_SIZE) {
        let parsed: Vec<Result<ReadTrack, String>> =
            chunk.par_iter().map(|f| read_track(f, &art_cache)).collect();

        let mut summaries: Vec<TrackSummary> = Vec::with_capacity(chunk.len());
        let tx = conn.transaction()?;
        for (file, result) in chunk.iter().zip(parsed) {
            match result {
                Ok(ReadTrack { track, warnings }) => match db::write_track(&tx, &track, now) {
                    Ok((id, date_added)) => {
                        let folder = folder_art.get(db::track_dir(&track.path)).map(String::as_str);
                        let art = db::effective_art(track.art.as_deref(), folder, &art_sources);
                        let mut summary = track.to_summary(id, Some(date_added), art);
                        summary.favorite = favorite.as_ref().is_some_and(|f| f.is_favorite(&track.tags));
                        summaries.push(summary);
                        if file.is_update {
                            progress.updated += 1;
                        } else {
                            progress.added += 1;
                        }
                        if !warnings.is_empty() {
                            progress.warnings += 1;
                        }
                        for w in warnings {
                            inner.warning(file.path_str.clone(), w);
                        }
                    }
                    Err(e) => {
                        progress.skipped += 1;
                        inner.skipped(file.path_str.clone(), format!("database write failed: {e}"));
                    }
                },
                Err(message) => {
                    progress.skipped += 1;
                    inner.skipped(file.path_str.clone(), message);
                }
            }
        }
        tx.commit()?;
        progress.processed += chunk.len();

        if !summaries.is_empty() {
            let _ = app.emit("library:tracks_upserted", &summaries);
        }
        inner.set_progress(app, &progress);
    }

    // ---- 4. Remove tracks whose files are gone -------------------------------
    let removed: Vec<i64> = existing
        .iter()
        .filter(|(path, _)| !seen.contains(*path))
        .map(|(_, t)| t.id)
        .collect();

    if !removed.is_empty() {
        progress.phase = ScanPhase::Removing;
        inner.set_progress(app, &progress);
        for chunk in removed.chunks(BATCH_SIZE) {
            let tx = conn.transaction()?;
            db::delete_tracks(&tx, chunk)?;
            tx.commit()?;
        }
        progress.removed = removed.len();

        let removed_set: HashSet<i64> = removed.iter().copied().collect();
        let changed = state
            .queue
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain_tracks(&removed_set);
        if changed {
            crate::state::notify_queue_changed(app);
        }
        state
            .playback
            .send(crate::playback::engine::EngineCommand::TracksRemoved(removed_set));
        let _ = app.emit("library:tracks_removed", &removed);
    }

    // Tracks under an unreachable folder still hold tags from the old reader,
    // so only record the new version once every folder has been re-read.
    if reread_all && all_reachable {
        db::set_meta(&conn, db::META_SCANNER_VERSION, &SCANNER_VERSION.to_string())?;
    }

    // ---- 5. Drop artwork no track uses any more -------------------------------
    match db::referenced_art(&conn) {
        Ok(keep) => {
            let removed = art_cache.retain(&keep);
            if removed > 0 {
                log::info!("removed {removed} unused artwork file(s) from the cache");
            }
        }
        Err(e) => log::warn!("could not check the artwork cache: {e}"),
    }

    progress.phase = ScanPhase::Done;
    inner.set_progress(app, &progress);
    let _ = app.emit("library:scan_finished", &progress);
    log::info!(
        "scan finished in {:.1?}: {} discovered, {} added, {} updated, {} moved, {} removed, {} skipped, {} with warnings",
        started.elapsed(),
        progress.discovered,
        progress.added,
        progress.updated,
        progress.moved,
        progress.removed,
        progress.skipped,
        progress.warnings
    );
    Ok(())
}

/// A file left by an interrupted tag write. Temporary copies never replaced
/// anything and are deleted; a backup may be the only copy of the original
/// file, so it is only reported.
fn handle_leftover(inner: &Inner, path: &Path) {
    let shown = path.display().to_string();
    if tag_writer::is_backup(path) {
        inner.warning(
            shown,
            "backup left by an interrupted tag write. Compare it with the music file next to it,              keep the right one under the original name and delete the other",
        );
        return;
    }
    match std::fs::remove_file(path) {
        Ok(()) => log::info!("removed temporary file left by an interrupted tag write: {shown}"),
        Err(e) => inner.warning(shown, format!("could not remove a temporary file left by a tag write: {e}")),
    }
}

/// Remember `entry` if it is a folder-art image that beats the folder's best so far.
fn consider_folder_art(
    entry: &walkdir::DirEntry,
    names: &[String],
    best: &mut HashMap<String, ((usize, usize), String, i64, i64)>,
) {
    let Some(rank) = entry
        .file_name()
        .to_str()
        .and_then(|n| art::folder_art_rank(n, names))
    else {
        return;
    };
    let (Some(path), Some(dir)) = (
        entry.path().to_str(),
        entry.path().parent().and_then(|p| p.to_str()),
    ) else {
        return;
    };
    if best.get(dir).is_some_and(|(r, ..)| *r <= rank) {
        return;
    }
    let Ok(meta) = entry.metadata() else { return };
    let mtime = mtime_ms(&meta);
    best.insert(dir.to_string(), (rank, path.to_string(), meta.len() as i64, mtime));
}

/// Bring `folder_art` in line with the images found by this scan: new or
/// changed images are copied into the cache, folders (under a reachable watched
/// folder) that no longer have one lose their row. Returns folder → cache name.
fn update_folder_art(
    inner: &Inner,
    conn: &rusqlite::Connection,
    cache: &ArtCache,
    reachable_roots: &[&Path],
    candidates: HashMap<String, ((usize, usize), String, i64, i64)>,
) -> AppResult<HashMap<String, String>> {
    let mut rows = db::load_folder_art(conn)?;
    for (dir, row) in rows.clone() {
        let under_reachable = reachable_roots.iter().any(|r| Path::new(&dir).starts_with(r));
        if under_reachable && !candidates.contains_key(&dir) {
            db::delete_folder_art(conn, &dir)?;
            rows.remove(&dir);
        } else if !cache.path_of(&row.hash).is_some_and(|p| p.exists()) {
            // The cached copy went missing: store it again below.
            rows.remove(&dir);
        }
    }
    for (dir, (_, path, size, mtime)) in candidates {
        let unchanged = rows
            .get(&dir)
            .is_some_and(|r| r.path == path && r.size == size && r.mtime == mtime);
        if unchanged {
            continue;
        }
        match cache.store_file(Path::new(&path)) {
            Ok(Some(hash)) => {
                let art = FolderArt { path, size, mtime, hash };
                db::set_folder_art(conn, &dir, &art)?;
                rows.insert(dir, art);
            }
            Ok(None) => {
                inner.warning(path, "folder artwork is not a supported image (JPEG, PNG, GIF, WebP, BMP)");
                if rows.remove(&dir).is_some() {
                    db::delete_folder_art(conn, &dir)?;
                }
            }
            Err(e) => {
                inner.warning(path, format!("could not read folder artwork: {e}"));
            }
        }
    }
    Ok(rows.into_iter().map(|(dir, r)| (dir, r.hash)).collect())
}

/// A file's track data plus non-fatal problems met while reading it.
struct ReadTrack {
    track: NewTrack,
    /// Shown in the scan report; the track is still imported.
    warnings: Vec<String>,
}

/// Open and parse one file with lofty, recovering the ID3v2 extras. Never
/// panics on malformed media. `file_type` overrides the type lofty would guess
/// from the extension (the tag writer reads `*.pulsar-tmp` copies).
pub(crate) fn read_tagged(path: &Path, file_type: Option<FileType>) -> Result<(TaggedFile, Id3v2Extra), String> {
    let options = ParseOptions::new()
        .read_cover_art(true)
        .parsing_mode(ParsingMode::Relaxed);

    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut probe = Probe::open(path)
            .map_err(|e| format!("could not open file: {e}"))?
            .options(options);
        if let Some(t) = file_type {
            probe = probe.set_file_type(t);
        }
        let file_type = probe.file_type();
        let read = match file_type {
            Some(FileType::Mpeg) => read_with_id3v2(probe, options, MpegFile::id3v2),
            Some(FileType::Aac) => read_with_id3v2(probe, options, AacFile::id3v2),
            Some(FileType::Aiff) => read_with_id3v2(probe, options, AiffFile::id3v2),
            Some(FileType::Wav) => read_with_id3v2(probe, options, WavFile::id3v2),
            _ => probe.read().map(|t| (t, Id3v2Extra::default())),
        };
        read.map_err(|e| format!("could not read tags: {e}"))
    }))
    .map_err(|_| "tag reader panicked on malformed file".to_string())?
}

/// The tag the library reads (the primary tag, else the first one) as
/// (native key, value) pairs in file order, with multi-values split, plus the
/// language and description of ID3v2 lyrics values.
fn tag_pairs(tagged: &TaggedFile, id3v2_extra: &Id3v2Extra) -> TagPairs {
    // (key, value, (language, description) of an ID3v2 lyrics frame, custom)
    let mut raw: Vec<(String, &str, Option<(String, String)>, bool)> = Vec::new();
    // lofty also passes most TXXX frames through as ordinary items, under keys
    // that say nothing of where they came from.
    let mut txxx_items = id3v2_extra.txxx_items.clone();
    let read_tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    if let Some(tag) = read_tag {
        let tag_type = tag.tag_type();
        // lofty splits "3/12" into a number and a total. A value it can't
        // split ("Disc A", "A1") comes back whole as a *total* with no number;
        // such values belong to the shared native key (ID3 "TPOS"/"TRCK").
        let raw_number_key = |number: ItemKey, total: &ItemKey| -> Option<String> {
            if tag.get(&number).is_some() {
                return None;
            }
            let native = number.map_key(tag_type, false)?;
            (total.map_key(tag_type, false) == Some(native)).then(|| native.to_string())
        };
        for item in tag.items() {
            // Totals share a native key with their number in some formats
            // (ID3 "TRCK" = "3/12", MP4 "trkn"), so store them under synthetic keys.
            let key = match item.key() {
                total @ ItemKey::TrackTotal => raw_number_key(ItemKey::TrackNumber, total)
                    .unwrap_or_else(|| "TRACKTOTAL".to_string()),
                total @ ItemKey::DiscTotal => raw_number_key(ItemKey::DiscNumber, total)
                    .unwrap_or_else(|| "DISCTOTAL".to_string()),
                // Some items have no native key in their own format (ID3v2's
                // MusicBrainz recording ID comes from a UFID frame, TIPL credits
                // become Producer/Engineer/...). Vorbis comments name nearly
                // every item, so their key is the fallback.
                other => match other
                    .map_key(tag_type, true)
                    .or_else(|| other.map_key(TagType::VorbisComments, false))
                {
                    Some(k) => k.to_string(),
                    None => continue,
                },
            };
            let value = match item.value() {
                ItemValue::Text(s) | ItemValue::Locator(s) => s,
                ItemValue::Binary(_) => continue,
            };
            let meta = (tag_type == TagType::Id3v2 && key == "USLT")
                .then(|| (language_code(item.lang()), item.description().to_string()));
            let custom = match tag_type {
                TagType::Id3v2 => match txxx_items.iter().position(|(k, v)| *k == key && v == value) {
                    Some(i) => {
                        txxx_items.swap_remove(i);
                        true
                    }
                    None => false,
                },
                TagType::Mp4Ilst => key.starts_with("----"),
                // These formats have no separate container for custom tags.
                _ => tags::lookup(&key).is_none(),
            };
            raw.push((key, value, meta, custom));
        }
        if tag_type == TagType::Id3v2 {
            raw.extend(id3v2_extra.tags.iter().map(|(k, v, meta, custom)| (k.clone(), v.as_str(), meta.clone(), *custom)));
        }
    }

    let mut tags: Vec<(String, String)> = Vec::new();
    let mut custom_flags = Vec::new();
    let mut lyrics_meta = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (key, value, meta, custom) in raw {
        // ID3v2.4 encodes multiple values as NUL-separated strings.
        for part in value.split('\0') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let index = counts.entry(key.clone()).or_insert(0);
            if let Some((language, description)) = &meta {
                lyrics_meta.push(LyricsMeta {
                    key: key.clone(),
                    index: *index,
                    language: language.clone(),
                    description: description.clone(),
                });
            }
            *index += 1;
            tags.push((key.clone(), part.to_string()));
            custom_flags.push(custom);
        }
    }
    TagPairs { tag_type: read_tag.map(|t| t.tag_type()), tags, custom: custom_flags, lyrics_meta }
}

/// Read properties and tags from one file. Never panics on malformed media;
/// errors are returned as a message for the scan log.
fn read_track(file: &FileEntry, art_cache: &ArtCache) -> Result<ReadTrack, String> {
    let (tagged, id3v2_extra) = read_tagged(&file.path, None)?;

    let props = tagged.properties();
    let duration_ms = props.duration().as_millis() as i64;
    let bitrate = props.audio_bitrate().map(i64::from);

    let format = file
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    let TagPairs { tags, custom, lyrics_meta, .. } = tag_pairs(&tagged, &id3v2_extra);
    let mut warnings = id3v2_extra.warnings;

    let art = match store_cover(&tagged, art_cache) {
        Ok(art) => art,
        Err(warning) => {
            warnings.push(warning);
            None
        }
    };

    Ok(ReadTrack {
        track: NewTrack {
            path: file.path_str.clone(),
            file_size: file.file_size,
            format,
            bitrate,
            duration_ms: (duration_ms > 0).then_some(duration_ms),
            mtime: file.mtime,
            tags,
            custom,
            lyrics_meta,
            art,
        },
        warnings,
    })
}

/// Embedded artwork: the front cover if there is one, else the first picture,
/// copied into the art cache. `Err` is a warning for the scan report.
fn store_cover(tagged: &TaggedFile, art_cache: &ArtCache) -> Result<Option<String>, String> {
    let pictures = generic_pictures(tagged);
    let pictures = pictures.iter().map(|(_, p)| p);
    let picture = pictures
        .clone()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.clone().next());
    match picture.map(|p| art_cache.store(p.data())) {
        None => Ok(None),
        Some(Ok(Some(name))) => Ok(Some(name)),
        Some(Ok(None)) => Err("embedded artwork is not a supported image (JPEG, PNG, GIF, WebP, BMP)".into()),
        Some(Err(e)) => Err(format!("could not save embedded artwork: {e}")),
    }
}

/// The cover a scan would store for the file at `path` (after a picture write).
pub(crate) fn embedded_art(path: &Path, art_cache: &ArtCache) -> Result<Option<String>, String> {
    let (tagged, _) = read_tagged(path, None)?;
    store_cover(&tagged, art_cache)
}

/// What the library would read from a file, plus what must not change when
/// one tag field is written (see `tag_writer`).
#[derive(Debug, Clone)]
pub(crate) struct FileSnapshot {
    pub file_type: Option<FileType>,
    /// Type of the tag the library reads; `None` = the file has no tag.
    pub tag_type: Option<TagType>,
    /// (native key, value) pairs, exactly as a scan stores them.
    pub tags: Vec<(String, String)>,
    /// Per entry of `tags`, see [`NewTrack::custom`].
    pub custom: Vec<bool>,
    /// Language and description of the ID3v2 lyrics values in `tags`.
    pub lyrics_meta: Vec<LyricsMeta>,
    pub duration_ms: i64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    /// (tag type, picture type, MIME type, BLAKE3 of the data) of every
    /// picture in every tag, sorted.
    pub pictures: Vec<PictureKey>,
}

/// How a snapshot records one picture: (tag type, picture type, MIME type,
/// BLAKE3 of the data).
pub(crate) type PictureKey = (String, String, String, [u8; 32]);

pub(crate) fn picture_key(tag_type: TagType, p: &lofty::picture::Picture) -> PictureKey {
    (
        format!("{tag_type:?}"),
        format!("{:?}", p.pic_type()),
        p.mime_type().map(|m| m.as_str().to_string()).unwrap_or_default(),
        *blake3::hash(p.data()).as_bytes(),
    )
}

/// The pictures of lofty's generic view of every tag, with their tag type.
/// APE "Cover Art (…)" items stay binary items in that view; they are
/// converted here.
fn generic_pictures(tagged: &TaggedFile) -> Vec<(TagType, lofty::picture::Picture)> {
    let mut out = Vec::new();
    for t in tagged.tags() {
        out.extend(t.pictures().iter().map(|p| (t.tag_type(), p.clone())));
        if t.tag_type() == TagType::Ape {
            for item in t.items() {
                if let (ItemKey::Unknown(key), ItemValue::Binary(data)) = (item.key(), item.value()) {
                    if key.to_ascii_lowercase().starts_with("cover art (") {
                        if let Ok(p) = lofty::picture::Picture::from_ape_bytes(key, data) {
                            out.push((TagType::Ape, p));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Every embedded picture of every tag of `tagged` (read from `path`), with
/// its tag type. MP4 pictures are read from the `ilst` itself: lofty's
/// generic view keeps only the first image of a `covr` atom.
pub(crate) fn tagged_pictures(tagged: &TaggedFile, path: &Path) -> Result<Vec<(TagType, lofty::picture::Picture)>, String> {
    let mut out: Vec<(TagType, lofty::picture::Picture)> =
        generic_pictures(tagged).into_iter().filter(|(t, _)| *t != TagType::Mp4Ilst).collect();
    if tagged.file_type() == FileType::Mp4 {
        let options = ParseOptions::new().read_cover_art(true).parsing_mode(ParsingMode::Relaxed);
        let mut file = std::fs::File::open(path).map_err(|e| format!("could not open file: {e}"))?;
        let mp4 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            lofty::mp4::Mp4File::read_from(&mut file, options)
        }))
        .map_err(|_| "tag reader panicked on malformed file".to_string())?
        .map_err(|e| format!("could not read tags: {e}"))?;
        let pictures: Vec<lofty::picture::Picture> = mp4.ilst().and_then(|i| i.pictures()).into_iter().flatten().cloned().collect();
        out.extend(pictures.into_iter().map(|p| (TagType::Mp4Ilst, p)));
    }
    Ok(out)
}

/// Every embedded picture of the file at `path` (see [`tagged_pictures`]).
pub(crate) fn file_pictures(path: &Path) -> Result<Vec<(TagType, lofty::picture::Picture)>, String> {
    let (tagged, _) = read_tagged(path, None)?;
    tagged_pictures(&tagged, path)
}

/// Read a [`FileSnapshot`]. `file_type` overrides the extension-based guess.
pub(crate) fn snapshot_file(path: &Path, file_type: Option<FileType>) -> Result<FileSnapshot, String> {
    let (tagged, extra) = read_tagged(path, file_type)?;
    let props = tagged.properties();
    let TagPairs { tag_type, tags, custom, lyrics_meta } = tag_pairs(&tagged, &extra);
    let mut pictures: Vec<PictureKey> = tagged_pictures(&tagged, path)?
        .iter()
        .map(|(t, p)| picture_key(*t, p))
        .collect();
    pictures.sort();
    Ok(FileSnapshot {
        file_type: Some(tagged.file_type()),
        tag_type,
        tags,
        custom,
        lyrics_meta,
        duration_ms: props.duration().as_millis() as i64,
        bitrate: props.audio_bitrate().map(i64::from),
        sample_rate: props.sample_rate(),
        channels: props.channels(),
        pictures,
    })
}

/// ID3v2 frames that lofty's generic tag conversion leaves out.
#[derive(Default)]
pub(crate) struct Id3v2Extra {
    /// (native key, value, lyrics (language, description), custom).
    tags: Vec<(String, String, Option<(String, String)>, bool)>,
    /// (key, value) of each value of the TXXX frames lofty passes through as
    /// ordinary items, to tell those items from real frames.
    txxx_items: Vec<(String, String)>,
    warnings: Vec<String>,
}

/// What [`tag_pairs`] reads from a file.
struct TagPairs {
    tag_type: Option<TagType>,
    tags: Vec<(String, String)>,
    /// Per entry of `tags`, see [`NewTrack::custom`].
    custom: Vec<bool>,
    lyrics_meta: Vec<LyricsMeta>,
}

/// Read a file that may carry an ID3v2 tag through its concrete lofty type, so
/// the raw frames can be inspected before conversion to a generic [`TaggedFile`].
/// See [`id3v2_extra`] for what is recovered.
fn read_with_id3v2<F>(
    probe: Probe<std::io::BufReader<std::fs::File>>,
    options: ParseOptions,
    id3v2: for<'a> fn(&'a F) -> Option<&'a Id3v2Tag>,
) -> lofty::error::Result<(TaggedFile, Id3v2Extra)>
where
    F: AudioFile + Into<TaggedFile>,
{
    let mut reader = probe.into_inner();
    let file = F::read_from(&mut reader, options)?;
    let extra = id3v2(&file)
        .map(|tag| {
            // These frames are optional extras: if reading them panics, import
            // the track without them rather than skipping the whole file.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| id3v2_extra(tag)))
                .unwrap_or_else(|_| Id3v2Extra {
                    tags: Vec::new(),
                    txxx_items: Vec::new(),
                    warnings: vec![
                        "custom TXXX and synced lyrics frames could not be read; imported without them"
                            .into(),
                    ],
                })
        })
        .unwrap_or_default();
    Ok((file.into(), extra))
}

/// Recover frames that lofty's generic conversion silently drops:
///
/// - `TXXX` frames whose description is exactly four characters long (lofty
///   reserves those for its own frame-ID round trips). Real libraries use such
///   descriptions: custom tags such as `TXXX/TSER` (other players let users
///   pick any name), and ffmpeg writes frames it can't represent in ID3v2.3
///   as `TXXX:TSO2`, … They are keyed by their description.
/// - `TXXX` frames with an empty description, keyed as `TXXX`.
/// - Synchronized lyrics (`SYLT`), converted to LRC text and keyed as `SYLT`.
fn id3v2_extra(tag: &Id3v2Tag) -> Id3v2Extra {
    let mut extra = Id3v2Extra::default();
    for frame in tag {
        match frame {
            Frame::UserText(f) if f.description.is_empty() => {
                extra.tags.push(("TXXX".to_string(), f.content.clone(), None, true));
            }
            Frame::UserText(f) if f.description.len() == 4 => {
                extra.tags.push((f.description.clone(), f.content.clone(), None, true));
            }
            Frame::UserText(f) => {
                let key = ItemKey::from_key(TagType::Id3v2, &f.description);
                if let Some(key) = key.map_key(TagType::Id3v2, true) {
                    extra.txxx_items.extend(f.content.split('\0').map(|v| (key.to_string(), v.to_string())));
                }
            }
            Frame::Binary(f) if f.id().as_str() == "SYLT" => match parse_sylt(&f.data) {
                Ok(sylt) if sylt.is_lyrics() => match sylt_to_lrc(&sylt) {
                    Ok(Some(lrc)) => {
                        let meta = (sylt.language.clone(), sylt.description.clone());
                        extra.tags.push(("SYLT".to_string(), lrc, Some(meta), false));
                    }
                    Ok(None) => {}
                    Err(e) => extra.warnings.push(format!("synced lyrics (SYLT) skipped: {e}")),
                },
                Ok(_) => {} // chords, events, trivia, … aren't lyrics
                Err(e) => extra
                    .warnings
                    .push(format!("synced lyrics (SYLT) could not be read: {e}; imported without them")),
            },
            _ => {}
        }
    }
    extra
}

/// A parsed ID3v2 `SYLT` (synchronized lyrics/text) frame.
#[derive(Debug)]
struct SyncedText {
    /// See [`language_code`].
    language: String,
    description: String,
    /// 1 = MPEG frames, 2 = milliseconds.
    timestamp_format: u8,
    /// 0 = other, 1 = lyrics, 2 = text transcription, 3+ = movements, chords, …
    content_type: u8,
    /// (timestamp, text) in frame order.
    entries: Vec<(u32, String)>,
}

impl SyncedText {
    fn is_lyrics(&self) -> bool {
        self.content_type <= 2
    }
}

/// Parse a `SYLT` frame body:
/// `encoding (1) · language (3) · timestamp format (1) · content type (1) ·
/// description (terminated text) · { text (terminated) · timestamp (u32 BE) }*`
///
/// Hand-written because lofty 0.22's parser panics on UTF-16 frames whose
/// (empty) description has no byte-order mark, which is how common taggers
/// write them. This one is lenient instead: a string missing its BOM uses the
/// frame's other BOMs, and a truncated final entry is dropped.
fn parse_sylt(data: &[u8]) -> Result<SyncedText, String> {
    let [encoding, l1, l2, l3, timestamp_format, content_type, body @ ..] = data else {
        return Err("frame is too short".into());
    };
    let encoding = match encoding {
        0 => TextEncoding::Latin1,
        1 => TextEncoding::Utf16 {
            // Strings without a BOM follow the first one found in the frame.
            little_endian: !body
                .chunks_exact(2)
                .find(|c| matches!(c, [0xFF, 0xFE] | [0xFE, 0xFF]))
                .is_some_and(|c| c == [0xFE, 0xFF]),
        },
        2 => TextEncoding::Utf16 { little_endian: false },
        3 => TextEncoding::Utf8,
        other => return Err(format!("unknown text encoding {other}")),
    };
    if !matches!(timestamp_format, 1 | 2) {
        return Err(format!("unknown timestamp format {timestamp_format}"));
    }

    let mut rest = body;
    let description = encoding.read_terminated(&mut rest);
    let mut entries = Vec::new();
    while !rest.is_empty() {
        let text = encoding.read_terminated(&mut rest);
        let Some((stamp, tail)) = rest.split_first_chunk::<4>() else {
            break; // truncated final entry
        };
        entries.push((u32::from_be_bytes(*stamp), text));
        rest = tail;
    }
    Ok(SyncedText {
        language: language_code(&[*l1, *l2, *l3]),
        description,
        timestamp_format: *timestamp_format,
        content_type: *content_type,
        entries,
    })
}

#[derive(Debug, Clone, Copy)]
enum TextEncoding {
    Latin1,
    Utf16 { little_endian: bool },
    Utf8,
}

impl TextEncoding {
    /// Decode one NUL-terminated string from the front of `data` and advance
    /// past its terminator. An unterminated string runs to the end of `data`.
    fn read_terminated(self, data: &mut &[u8]) -> String {
        match self {
            Self::Latin1 | Self::Utf8 => {
                let end = data.iter().position(|&b| b == 0);
                let bytes = &data[..end.unwrap_or(data.len())];
                *data = &data[end.map_or(data.len(), |e| e + 1)..];
                let text: String = match self {
                    Self::Latin1 => bytes.iter().map(|&b| char::from(b)).collect(),
                    _ => String::from_utf8_lossy(bytes).into_owned(),
                };
                text.trim_start_matches('\u{feff}').to_string()
            }
            Self::Utf16 { mut little_endian } => {
                let end = data.chunks_exact(2).position(|c| c == [0, 0]).map(|i| i * 2);
                let bytes = &data[..end.unwrap_or(data.len() & !1)];
                *data = &data[end.map_or(data.len(), |e| e + 2)..];
                let mut units = bytes.chunks_exact(2).peekable();
                match units.peek() {
                    Some([0xFF, 0xFE]) => {
                        little_endian = true;
                        units.next();
                    }
                    Some([0xFE, 0xFF]) => {
                        little_endian = false;
                        units.next();
                    }
                    _ => {}
                }
                let units = units.map(|c| {
                    let pair = [c[0], c[1]];
                    if little_endian {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                });
                char::decode_utf16(units)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect()
            }
        }
    }
}

/// An LRC time stamp: `[mm:ss.xx]`, or `[mm:ss.xxx]` when the time isn't a
/// whole number of hundredths (so stamps written by Pulsar read back exactly).
pub fn lrc_stamp(ms: u32) -> String {
    let (min, sec, frac) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
    if frac % 10 == 0 {
        format!("[{min:02}:{sec:02}.{:02}]", frac / 10)
    } else {
        format!("[{min:02}:{sec:02}.{frac:03}]")
    }
}

/// Convert synchronized lyrics to LRC text (`[mm:ss.xx]line`, one line per
/// entry; an entry without text, which clears the display during an
/// instrumental part, becomes a bare stamp; an entry ending in a line break,
/// the end of a section, is followed by a blank line). Lines that already are LRC
/// header tags (`[ar: …]`) are kept as-is. Returns `Ok(None)` for a frame
/// without text. Only millisecond timestamps are supported; MPEG-frame
/// timestamps are rare and would need the stream's frame duration.
fn sylt_to_lrc(sylt: &SyncedText) -> Result<Option<String>, String> {
    if sylt.timestamp_format != 2 {
        return Err("uses MPEG-frame timestamps, which aren't supported".into());
    }
    if sylt.entries.iter().all(|(_, text)| text.trim().is_empty()) {
        return Ok(None);
    }
    let ends_in_break = |text: &str| !text.trim().is_empty() && text.trim_end_matches([' ', '\t']).ends_with(['\r', '\n']);
    // When every entry ends in a line break, that is how the tagger separates
    // entries rather than a mark for sections.
    let marks_sections = sylt.entries.iter().any(|(_, t)| !t.trim().is_empty() && !ends_in_break(t));
    let mut lrc = String::new();
    for (ms, text) in &sylt.entries {
        let stamp = lrc_stamp(*ms);
        if text.trim().is_empty() {
            lrc.push_str(&stamp);
            lrc.push('\n');
            continue;
        }
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let is_header = line.starts_with('[')
                && line.ends_with(']')
                && line[1..].split_once(':').is_some_and(|(k, _)| {
                    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphabetic())
                });
            if !is_header {
                lrc.push_str(&stamp);
            }
            lrc.push_str(line);
            lrc.push('\n');
        }
        if marks_sections && ends_in_break(text) {
            lrc.push('\n');
        }
    }
    Ok((!lrc.is_empty()).then_some(lrc))
}


/// Scanner regression fixtures: small synthetic MP3s that reproduce tag
/// layouts found in real libraries.
#[cfg(test)]
mod tests {
    use super::*;

    /// An ID3v2.3 frame: id, size, empty flags, body.
    fn frame(id: &str, body: &[u8]) -> Vec<u8> {
        let mut frame = id.as_bytes().to_vec();
        frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(body);
        frame
    }

    fn entry(path: &str, file_size: i64, mtime: i64, is_update: bool) -> FileEntry {
        FileEntry { path: PathBuf::from(path), path_str: path.into(), file_size, mtime, is_update }
    }

    fn index(tracks: &[(&str, i64, i64, i64)]) -> HashMap<String, db::ExistingTrack> {
        tracks.iter().map(|(p, id, size, mtime)| (p.to_string(), db::ExistingTrack { id: *id, file_size: *size, mtime: *mtime })).collect()
    }

    fn pairs(moves: &[MovedTrack]) -> Vec<(i64, &str, &str)> {
        moves.iter().map(|m| (m.id, m.old_path.as_str(), m.new_path.as_str())).collect()
    }

    #[test]
    fn moved_files_are_matched_by_size_time_and_extension() {
        let existing = index(&[("/m/a.mp3", 1, 100, 5), ("/m/x/b.mp3", 2, 200, 5), ("/m/stay.mp3", 3, 300, 5)]);
        let seen: HashSet<String> = ["/m/stay.mp3".to_string(), "/m/renamed.mp3".to_string(), "/m/y/b.mp3".to_string()].into();
        // A rename, and a move to another folder.
        let work = [entry("/m/renamed.mp3", 100, 5, false), entry("/m/y/b.mp3", 200, 5, false)];
        assert_eq!(
            pairs(&find_moves(&existing, &seen, &work)),
            vec![(1, "/m/a.mp3", "/m/renamed.mp3"), (2, "/m/x/b.mp3", "/m/y/b.mp3")]
        );
    }

    #[test]
    fn ambiguous_or_changed_files_are_not_moves() {
        let seen = HashSet::new();
        // Two identical files gone, or two identical files new: no match either way.
        let two_gone = index(&[("/m/a.mp3", 1, 100, 5), ("/m/b.mp3", 2, 100, 5)]);
        assert!(find_moves(&two_gone, &seen, &[entry("/n/a.mp3", 100, 5, false)]).is_empty());
        let one_gone = index(&[("/m/a.mp3", 1, 100, 5)]);
        assert!(find_moves(&one_gone, &seen, &[entry("/n/a.mp3", 100, 5, false), entry("/n/b.mp3", 100, 5, false)]).is_empty());
        // Moved and edited: the size or the time differs.
        assert!(find_moves(&one_gone, &seen, &[entry("/n/a.mp3", 101, 5, false)]).is_empty());
        assert!(find_moves(&one_gone, &seen, &[entry("/n/a.mp3", 100, 6, false)]).is_empty());
        // Another extension is another file.
        assert!(find_moves(&one_gone, &seen, &[entry("/n/a.flac", 100, 5, false)]).is_empty());
        // A file re-read at its own path isn't new.
        assert!(find_moves(&one_gone, &seen, &[entry("/n/a.mp3", 100, 5, true)]).is_empty());
    }

    #[test]
    fn tracks_of_an_unreachable_folder_never_count_as_gone() {
        let existing = index(&[("/offline/a.mp3", 1, 100, 5)]);
        // run_scan keeps them by adding their paths to `seen`.
        let seen: HashSet<String> = ["/offline/a.mp3".to_string()].into();
        assert!(find_moves(&existing, &seen, &[entry("/m/copy of a.mp3", 100, 5, false)]).is_empty());
    }

    /// An `APIC` frame (Latin-1, no description).
    fn apic(mime: &str, pic_type: u8, data: &[u8]) -> Vec<u8> {
        let mut body = vec![0u8];
        body.extend_from_slice(mime.as_bytes());
        body.extend_from_slice(&[0, pic_type, 0]);
        body.extend_from_slice(data);
        frame("APIC", &body)
    }

    /// A Latin-1 text frame (`TIT2`, …).
    fn text(id: &str, value: &str) -> Vec<u8> {
        let mut body = vec![0u8];
        body.extend_from_slice(value.as_bytes());
        frame(id, &body)
    }

    /// A Latin-1 `TXXX` frame.
    fn txxx(description: &str, value: &str) -> Vec<u8> {
        let mut body = vec![0u8];
        body.extend_from_slice(description.as_bytes());
        body.push(0);
        body.extend_from_slice(value.as_bytes());
        frame("TXXX", &body)
    }

    /// UTF-16LE with a byte-order mark, as Windows taggers write it.
    fn utf16_bom(s: &str) -> Vec<u8> {
        let mut out = vec![0xFF, 0xFE];
        out.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        out
    }

    /// A UTF-16 `TXXX` frame (BOM on both strings).
    fn txxx_utf16(description: &str, value: &str) -> Vec<u8> {
        let mut body = vec![1u8];
        body.extend(utf16_bom(description));
        body.extend_from_slice(&[0, 0]);
        body.extend(utf16_bom(value));
        frame("TXXX", &body)
    }

    /// A Latin-1 `SYLT` body: "eng", millisecond stamps, lyrics, no description.
    fn sylt_latin1(entries: &[(&str, u32)]) -> Vec<u8> {
        let mut body = vec![0u8, b'e', b'n', b'g', 2, 1, 0];
        for (text, ms) in entries {
            body.extend_from_slice(text.as_bytes());
            body.push(0);
            body.extend_from_slice(&ms.to_be_bytes());
        }
        body
    }

    /// A UTF-16 `SYLT` body shaped like the frames that crashed lofty 0.22:
    /// the empty description is a bare `00 00` (no BOM), every entry has its
    /// own BOM, and multi-line entries use CRLF.
    fn sylt_utf16(entries: &[(&str, u32)]) -> Vec<u8> {
        let mut body = vec![1u8, b'e', b'n', b'g', 2, 1, 0, 0];
        for (text, ms) in entries {
            body.extend(utf16_bom(text));
            body.extend_from_slice(&[0, 0]);
            body.extend_from_slice(&ms.to_be_bytes());
        }
        body
    }

    /// A temporary minimal MP3 (ID3v2.3 tag + silent MPEG-1 Layer III frames),
    /// deleted on drop.
    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str, frames: &[Vec<u8>]) -> Self {
            let path = std::env::temp_dir()
                .join(format!("pulsar-test-{name}-{}.mp3", std::process::id()));
            let body: Vec<u8> = frames.concat();
            let size = body.len() as u32;
            let mut data = b"ID3\x03\x00\x00".to_vec();
            data.extend((0..4).rev().map(|i| ((size >> (7 * i)) & 0x7f) as u8));
            data.extend(body);
            // 128 kbps, 44.1 kHz, no padding → 417-byte frames.
            for _ in 0..8 {
                let mut frame = vec![0u8; 417];
                frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
                data.extend(frame);
            }
            std::fs::write(&path, data).unwrap();
            Self(path)
        }

        fn read(&self) -> ReadTrack {
            self.read_with(&ArtCache::new(self.0.with_extension("art")))
        }

        fn read_with(&self, cache: &ArtCache) -> ReadTrack {
            read_track(
                &FileEntry {
                    path: self.0.clone(),
                    path_str: self.0.display().to_string(),
                    file_size: 0,
                    mtime: 0,
                    is_update: false,
                },
                cache,
            )
            .expect("fixture should be readable")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn value<'a>(read: &'a ReadTrack, key: &str) -> Option<&'a str> {
        read.track
            .tags
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn reads_four_character_txxx_descriptions() {
        let read = Fixture::new(
            "txxx4",
            &[
                text("TIT2", "Song"),
                txxx("TSER", "Space Saga"),
                txxx("TSO2", "Sort Artist"),
                txxx("COLLECTION", "Box Set"),
            ],
        )
        .read();
        assert_eq!(value(&read, "TIT2"), Some("Song"));
        assert_eq!(value(&read, "TSER"), Some("Space Saga"));
        // ffmpeg's TXXX:TSO2 lands on the same key as a real TSO2 frame.
        assert_eq!(value(&read, "TSO2"), Some("Sort Artist"));
        assert_eq!(value(&read, "COLLECTION"), Some("Box Set"));
    }

    #[test]
    fn reads_txxx_with_empty_description_as_txxx() {
        let read = Fixture::new("txxx-empty", &[txxx("", "https://example.com/watch")]).read();
        assert_eq!(value(&read, "TXXX"), Some("https://example.com/watch"));
    }

    /// Diagnosis of the "one-character shift" (e.g. `albumsortorder` = "lbumsort"):
    /// those bytes are literally on disk, as confirmed with a raw frame dump
    /// and mutagen. Some tagger wrote the value from the wrong offset. The
    /// scanner must keep reading description/value boundaries exactly, in
    /// both encodings, and must not try to "repair" values.
    #[test]
    fn txxx_values_are_read_verbatim() {
        let read = Fixture::new(
            "txxx-verbatim",
            &[
                txxx("albumsortorder", "Real Album"),
                txxx_utf16("titlesortorder", "Real Title"),
                txxx("Software", "oftware"),
            ],
        )
        .read();
        assert_eq!(value(&read, "albumsortorder"), Some("Real Album"));
        assert_eq!(value(&read, "titlesortorder"), Some("Real Title"));
        assert_eq!(value(&read, "Software"), Some("oftware"));
    }

    #[test]
    fn reads_synchronized_lyrics_as_lrc() {
        let body = sylt_latin1(&[
            ("[ti: Test Song]\n[ar: Test Artist]", 0),
            ("Line one", 14_108),
            ("\nLine two", 75_685),
        ]);
        let read = Fixture::new("sylt-latin1", &[frame("SYLT", &body)]).read();
        assert_eq!(
            value(&read, "SYLT"),
            Some("[ti: Test Song]\n[ar: Test Artist]\n[00:14.108]Line one\n[01:15.685]Line two"),
        );
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        assert_eq!(
            read.track.lyrics_meta,
            vec![LyricsMeta { key: "SYLT".into(), index: 0, language: "eng".into(), description: String::new() }]
        );
    }

    #[test]
    fn keeps_lyrics_language_description_and_gaps() {
        let mut uslt = vec![0u8, b'j', b'p', b'n'];
        uslt.extend_from_slice(b"Romaji\0Kimi no koe");
        let mut sylt = vec![0u8, b'X', b'X', b'X', 2, 1];
        sylt.extend_from_slice(b"Orig\0");
        for (text, ms) in [("A", 1_000u32), ("", 2_000), ("B", 3_250)] {
            sylt.extend_from_slice(text.as_bytes());
            sylt.push(0);
            sylt.extend_from_slice(&ms.to_be_bytes());
        }
        let read = Fixture::new("lyrics-meta", &[frame("USLT", &uslt), frame("SYLT", &sylt)]).read();
        assert_eq!(value(&read, "USLT"), Some("Kimi no koe"));
        assert_eq!(value(&read, "SYLT"), Some("[00:01.00]A\n[00:02.00]\n[00:03.25]B"));
        let mut meta = read.track.lyrics_meta.clone();
        meta.sort();
        assert_eq!(
            meta,
            vec![
                LyricsMeta { key: "SYLT".into(), index: 0, language: "xxx".into(), description: "Orig".into() },
                LyricsMeta { key: "USLT".into(), index: 0, language: "jpn".into(), description: "Romaji".into() },
            ]
        );
    }

    /// Regression: these frames made lofty panic and the whole track was skipped.
    #[test]
    fn section_breaks_in_synced_lyrics_are_kept() {
        let sylt = |entries: &[(u32, &str)]| SyncedText {
            timestamp_format: 2,
            content_type: 1,
            language: String::new(),
            description: String::new(),
            entries: entries.iter().map(|(ms, t)| (*ms, t.to_string())).collect(),
        };
        let lrc = sylt_to_lrc(&sylt(&[(1000, "One"), (2000, "Two\r\n"), (3000, "Three"), (4000, "\r\n"), (5000, "Four\n")])).unwrap().unwrap();
        assert_eq!(lrc, "[00:01.00]One\n[00:02.00]Two\n\n[00:03.00]Three\n[00:04.00]\n[00:05.00]Four\n\n");

        // Every entry ending in a line break says nothing about sections.
        let lrc = sylt_to_lrc(&sylt(&[(1000, "One\n"), (2000, "Two\n")])).unwrap().unwrap();
        assert_eq!(lrc, "[00:01.00]One\n[00:02.00]Two\n");
    }

    #[test]
    fn reads_utf16_synced_lyrics_without_description_bom() {
        let body = sylt_utf16(&[
            ("[ti: Test Song]\r\n[ar: Test Artist]", 0),
            ("Line one", 8_044),
            ("Line two\r\nLine three", 9_633),
        ]);
        let read = Fixture::new("sylt-utf16", &[text("TIT2", "Song"), frame("SYLT", &body)]).read();
        assert_eq!(value(&read, "TIT2"), Some("Song"));
        assert_eq!(
            value(&read, "SYLT"),
            Some("[ti: Test Song]\n[ar: Test Artist]\n[00:08.044]Line one\n[00:09.633]Line two\n[00:09.633]Line three"),
        );
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    }

    #[test]
    fn malformed_sylt_keeps_the_track() {
        let mut bad_encoding = sylt_latin1(&[("Line", 0)]);
        bad_encoding[0] = 7;
        for (name, body) in [("sylt-bad-encoding", bad_encoding), ("sylt-short", vec![1, b'e'])] {
            let read = Fixture::new(name, &[text("TIT2", "Song"), frame("SYLT", &body)]).read();
            assert_eq!(value(&read, "TIT2"), Some("Song"), "{name}");
            assert_eq!(value(&read, "SYLT"), None, "{name}");
            assert_eq!(read.warnings.len(), 1, "{name}: {:?}", read.warnings);
        }
    }

    #[test]
    fn parse_sylt_is_lenient() {
        // UTF-16BE via BOM, and a truncated final entry (no timestamp).
        let mut body = vec![1u8, b'e', b'n', b'g', 2, 1, 0xFE, 0xFF, 0, 0];
        body.extend_from_slice(&[0xFE, 0xFF, 0, b'A', 0, 0]);
        body.extend_from_slice(&5u32.to_be_bytes());
        body.extend_from_slice(&[0xFE, 0xFF, 0, b'B', 0, 0, 0]);
        let sylt = parse_sylt(&body).unwrap();
        assert_eq!(sylt.entries, vec![(5, "A".to_string())]);

        // MPEG-frame timestamps are reported, not guessed.
        let mut mpeg = sylt_latin1(&[("Line", 10)]);
        mpeg[4] = 1;
        assert!(sylt_to_lrc(&parse_sylt(&mpeg).unwrap()).is_err());

        // Non-lyric content (here: chords) is recognized and left out.
        let mut chords = sylt_latin1(&[("Am", 10)]);
        chords[5] = 5;
        assert!(!parse_sylt(&chords).unwrap().is_lyrics());
    }

    #[test]
    fn embedded_front_cover_is_cached() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR-front".to_vec();
        let back = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR-back".to_vec();
        let f = Fixture::new(
            "apic",
            &[text("TIT2", "x"), apic("image/png", 4, &back), apic("image/png", 3, &png)],
        );
        let cache = ArtCache::new(std::env::temp_dir().join(format!("pulsar-test-apic-{}", std::process::id())));
        let read = f.read_with(&cache);
        let name = read.track.art.clone().expect("front cover stored");
        assert_eq!(std::fs::read(cache.path_of(&name).unwrap()).unwrap(), png);
        assert!(read.warnings.is_empty());
        let _ = std::fs::remove_dir_all(cache.dir());

        let none = Fixture::new("no-apic", &[text("TIT2", "x")]).read();
        assert_eq!(none.track.art, None);
    }

    #[test]
    fn non_numeric_disc_and_track_numbers_keep_their_key() {
        // ID3v2.3 allows any text in TPOS/TRCK; lofty can't split these.
        let read = Fixture::new(
            "text-numbers",
            &[text("TIT2", "x"), text("TPOS", "2023 Final"), text("TRCK", "A1")],
        )
        .read();
        assert_eq!(value(&read, "TPOS"), Some("2023 Final"));
        assert_eq!(value(&read, "TRCK"), Some("A1"));
        assert_eq!(value(&read, "DISCTOTAL"), None);
        assert_eq!(value(&read, "TRACKTOTAL"), None);

        // A total lofty can't parse keeps the whole value under the number's key.
        let read = Fixture::new("text-total", &[text("TIT2", "x"), text("TRCK", "3/A1")]).read();
        assert_eq!(value(&read, "TRCK"), Some("3/A1"));
        assert_eq!(value(&read, "TRACKTOTAL"), None);

        // Numeric pairs are still split.
        let read = Fixture::new(
            "num-numbers",
            &[text("TIT2", "x"), text("TPOS", "1/2"), text("TRCK", "3/12")],
        )
        .read();
        assert_eq!(value(&read, "TPOS"), Some("1"));
        assert_eq!(value(&read, "DISCTOTAL"), Some("2"));
        assert_eq!(value(&read, "TRCK"), Some("3"));
        assert_eq!(value(&read, "TRACKTOTAL"), Some("12"));
    }

    /// (key, value, custom) of every stored value.
    fn flags(read: &ReadTrack) -> Vec<(&str, &str, bool)> {
        assert_eq!(read.track.tags.len(), read.track.custom.len(), "one flag per value");
        read.track.tags.iter().zip(&read.track.custom).map(|((k, v), c)| (k.as_str(), v.as_str(), *c)).collect()
    }

    fn uslt(words: &str) -> Vec<u8> {
        let mut body = vec![0];
        body.extend(b"eng\0");
        body.extend(words.as_bytes());
        frame("USLT", &body)
    }

    #[test]
    fn custom_uslt_is_told_apart_from_a_real_one() {
        // The same key holds both kinds, one flag per value.
        let read = Fixture::new("custom-both", &[uslt("Real words"), txxx("USLT", "Custom words")]).read();
        let rows = flags(&read);
        assert!(rows.contains(&("USLT", "Real words", false)), "{rows:?}");
        assert!(rows.contains(&("USLT", "Custom words", true)), "{rows:?}");

        let alone = Fixture::new("custom-alone", &[text("TIT2", "x"), txxx("USLT", "Custom words")]).read();
        assert!(flags(&alone).contains(&("USLT", "Custom words", true)));
        assert!(flags(&alone).contains(&("TIT2", "x", false)));

        let real = Fixture::new("custom-real", &[uslt("Real words")]).read();
        assert!(flags(&real).contains(&("USLT", "Real words", false)));
    }

    #[test]
    fn every_txxx_description_is_custom() {
        let read = Fixture::new(
            "custom-lengths",
            &[
                text("TSO2", "Real sort"),
                txxx("TSER", "Four"),
                txxx("LOVE RATING", "Longer"),
                txxx("REPLAYGAIN_TRACK_GAIN", "-6.5 dB"),
                txxx("", "Empty"),
                text("TALB", "An album"),
                txxx("Album", "An album"),
            ],
        )
        .read();
        let rows = flags(&read);
        assert!(rows.contains(&("TSO2", "Real sort", false)), "{rows:?}");
        assert!(rows.contains(&("TSER", "Four", true)), "{rows:?}");
        assert!(rows.contains(&("LOVE RATING", "Longer", true)), "{rows:?}");
        // The flag says how it is stored, not what it means.
        assert!(rows.contains(&("REPLAYGAIN_TRACK_GAIN", "-6.5 dB", true)), "{rows:?}");
        assert!(rows.contains(&("TXXX", "Empty", true)), "{rows:?}");
        assert!(rows.contains(&("TALB", "An album", false)), "{rows:?}");
    }

    #[test]
    fn multi_value_txxx_flags_each_value() {
        let read = Fixture::new("custom-multi", &[txxx("MOODS OF", "Calm\0Warm")]).read();
        let rows = flags(&read);
        assert!(rows.contains(&("MOODS OF", "Calm", true)), "{rows:?}");
        assert!(rows.contains(&("MOODS OF", "Warm", true)), "{rows:?}");
    }

    /// (key, custom) of a copy of a tag-writer fixture after adding `key`.
    fn fixture_flags(name: &str, key: ItemKey) -> Vec<(String, bool)> {
        use lofty::config::WriteOptions;
        use lofty::tag::TagItem;
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures/tag-writer").join(name);
        let dir = std::env::temp_dir().join(format!("pulsar-custom-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::copy(&source, &path).unwrap();
        let mut tagged = Probe::open(&path).unwrap().read().unwrap();
        let tag = tagged.primary_tag_mut().unwrap();
        tag.insert_unchecked(TagItem::new(key, ItemValue::Text("v".into())));
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        let snapshot = snapshot_file(&path, None).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(snapshot.tags.len(), snapshot.custom.len());
        snapshot.tags.into_iter().map(|(k, _)| k).zip(snapshot.custom).collect()
    }

    #[test]
    fn mp4_freeform_fields_are_custom() {
        let rows = fixture_flags("m4a.m4a", ItemKey::Unknown("----:com.apple.iTunes:LOVE RATING".into()));
        assert!(rows.contains(&("----:com.apple.iTunes:LOVE RATING".to_string(), true)), "{rows:?}");
        assert!(rows.iter().all(|(k, c)| *c == k.starts_with("----")), "{rows:?}");
    }

    #[test]
    fn vorbis_keys_are_custom_outside_the_standard_table() {
        let rows = fixture_flags("flac.flac", ItemKey::Unknown("LOVE RATING".into()));
        assert!(rows.contains(&("LOVE RATING".to_string(), true)), "{rows:?}");
        assert!(rows.contains(&("ALBUM".to_string(), false)), "{rows:?}");
    }

    #[test]
    fn keeping_a_folder_counts_only_its_own_tracks() {
        let track = |id| db::ExistingTrack { id, mtime: 0, file_size: 0 };
        let existing: HashMap<String, db::ExistingTrack> = [
            ("/music/a/1.mp3".to_string(), track(1)),
            ("/music/a/deep/2.mp3".to_string(), track(2)),
            ("/music/ab/3.mp3".to_string(), track(3)),
            ("/other/4.mp3".to_string(), track(4)),
        ]
        .into_iter()
        .collect();
        let mut seen = HashSet::new();
        assert_eq!(keep_tracks_under(&existing, Path::new("/music/a"), &mut seen), 2);
        assert!(seen.contains("/music/a/1.mp3") && seen.contains("/music/a/deep/2.mp3"));
        assert!(!seen.contains("/music/ab/3.mp3"), "a folder name is not a text prefix");
        assert_eq!(keep_tracks_under(&existing, Path::new("/empty"), &mut seen), 0);
    }
}
