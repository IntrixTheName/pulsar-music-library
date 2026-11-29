//! Moving library files on request (v0.4, the Library Manager's Organize view).
//!
//! `library.planMoves` previews, `library.moveFiles` shows Pulsar's own
//! confirmation and runs a job. The rules are enforced here, whatever a module
//! asks for:
//!
//! - A target stays inside the file's own watched folder ([`export::check_rel`]).
//! - The extension is kept and nothing is overwritten; targets that collide
//!   within a run are reported (letter case ignored).
//! - The file must be unchanged since the last scan, and isn't the playing track.
//! - Rename only, never copy-then-delete: a rename that fails leaves the file
//!   where it is, and is reported.
//! - Each file moves under the library lock, so a scan never sees a rename
//!   without its database update. A scan that ran between the preview and the
//!   move may have paired the file already; that counts as moved. If Pulsar is
//!   killed between a rename and the update, the next scan pairs the file up
//!   ([`scanner`]'s move detection), so nothing is lost.
//! - A folder image moves only when every music file leaves its folder, and
//!   only folders left empty are removed.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult};
use crate::export;
use crate::library::db::{self, TrackFile};
use crate::library::scanner::{self, MovedTrack};
use crate::library::{art, tag_writer};
use crate::modules::api::while_not_scanning;
use crate::modules::jobs::JobContext;
use crate::state::AppState;

/// `library:tracks_moved` and playlists are updated at least this often, so an
/// interrupted run leaves little to fix.
const ANNOUNCE_EVERY: usize = 100;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFolder {
    pub id: String,
    pub path: String,
    pub available: bool,
}

/// `library.getFolders`: the watched folders.
pub fn library_folders(state: &AppState) -> Vec<LibraryFolder> {
    state
        .config
        .read()
        .library
        .watched_folders
        .iter()
        .map(|p| LibraryFolder { id: export::root_id(p), path: p.clone(), available: Path::new(p).is_dir() })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveItem {
    pub track_id: i64,
    /// Relative to the file's watched folder, without the extension.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedMove {
    pub track_id: i64,
    pub from: String,
    pub to: String,
    /// Both relative to the watched folder, with the extension.
    pub from_rel: String,
    pub to_rel: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveConflict {
    pub track_id: i64,
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageMove {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovePlan {
    pub moves: Vec<PlannedMove>,
    /// Items that won't move, with the reason.
    pub conflicts: Vec<MoveConflict>,
    /// Already where the template puts them.
    pub unchanged: usize,
    /// Folder images that follow their music.
    pub images: Vec<ImageMove>,
    /// The watched folders involved.
    pub folders: Vec<String>,
}

// ---- Shared with Inbox -----------------------------------------------------------

/// Lower-case names in a folder and how many entries hold each, read once per
/// plan. Letter case is ignored on every OS because a folder on Linux may be on
/// FAT/exFAT; at worst that refuses a target that would have been safe.
#[derive(Default)]
pub(crate) struct DirNames(HashMap<PathBuf, HashMap<String, usize>>);

impl DirNames {
    /// How many entries hold the name at `path` (any letter case). More than
    /// one only happens on a case-sensitive file system.
    fn holders(&mut self, path: &Path) -> usize {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return 0 };
        let names = self.0.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut names = HashMap::new();
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                *names.entry(entry.file_name().to_string_lossy().to_lowercase()).or_default() += 1;
            }
            names
        });
        names.get(&name.to_string_lossy().to_lowercase()).copied().unwrap_or(0)
    }

    /// Whether something (any letter case) is at `path`.
    pub(crate) fn occupied(&mut self, path: &Path) -> bool {
        self.holders(path) > 0
    }

    /// Whether moving `from` to `to` would land on something other than `from`.
    /// A new spelling of its own name counts `from` itself as one holder of
    /// that name, so any second holder is another file, which `rename` replaces.
    fn taken_by_another(&mut self, from: &Path, to: &Path, fold: bool) -> bool {
        self.holders(to) > usize::from(respells(from, to, fold))
    }
}

/// Whether something (any letter case) is at `path` right now.
pub(crate) fn occupied_now(path: &Path) -> bool {
    DirNames::default().occupied(path)
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Path text for comparing. `fold`: this OS ignores letter case (`cfg!(windows)`).
fn path_key(path: &Path, fold: bool) -> String {
    if fold {
        lower(path)
    } else {
        path.to_string_lossy().into_owned()
    }
}

/// Whether `to` is `from`'s own name in its own folder, in another letter case.
fn respells(from: &Path, to: &Path, fold: bool) -> bool {
    match (from.parent(), to.parent(), from.file_name(), to.file_name()) {
        (Some(a), Some(b), Some(x), Some(y)) => path_key(a, fold) == path_key(b, fold) && lower(Path::new(x)) == lower(Path::new(y)),
        _ => false,
    }
}

/// The folder images that follow a set of moves: a folder's images go when
/// every music file in it is among the moved files and they all land in one
/// other folder. An image is never put where a file already is.
pub(crate) fn images_that_follow(moves: &[(PathBuf, PathBuf)], art_names: &[String]) -> Vec<ImageMove> {
    images_following(moves, art_names, cfg!(windows))
}

fn images_following(moves: &[(PathBuf, PathBuf)], art_names: &[String], fold: bool) -> Vec<ImageMove> {
    let moving: HashSet<String> = moves.iter().map(|(from, _)| path_key(from, fold)).collect();
    let mut by_dir: HashMap<PathBuf, HashSet<PathBuf>> = HashMap::new();
    for (from, to) in moves {
        if let (Some(a), Some(b)) = (from.parent(), to.parent()) {
            by_dir.entry(a.to_path_buf()).or_default().insert(b.to_path_buf());
        }
    }
    let mut dirs: Vec<&PathBuf> = by_dir.keys().collect();
    dirs.sort();
    let mut names = DirNames::default();
    let mut taken: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let targets = &by_dir[dir];
        let [target] = targets.iter().collect::<Vec<_>>()[..] else { continue };
        if path_key(target, fold) == path_key(dir, fold) {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else { continue };
        let files: Vec<PathBuf> = entries.flatten().filter(|e| e.path().is_file()).map(|e| e.path()).collect();
        if files.iter().any(|f| scanner::is_supported(f) && !moving.contains(&path_key(f, fold))) {
            continue; // music stays behind, and the image belongs to it
        }
        for file in files {
            let Some(name) = file.file_name().and_then(|n| n.to_str()) else { continue };
            if art::folder_art_rank(name, art_names).is_none() {
                continue;
            }
            let to = target.join(name);
            if names.occupied(&to) || !taken.insert(lower(&to)) {
                continue;
            }
            out.push(ImageMove { from: file.to_string_lossy().into_owned(), to: to.to_string_lossy().into_owned() });
        }
    }
    out
}

/// Remove `dir` and its parents while they are empty, stopping before `stop`.
pub(crate) fn remove_empty_folders(dir: &Path, stop: &Path) -> usize {
    let mut removed = 0;
    let mut cur = dir;
    while export::inside(cur, stop) && lower(cur) != lower(stop) {
        if fs::remove_dir(cur).is_err() {
            break; // not empty
        }
        removed += 1;
        let Some(parent) = cur.parent() else { break };
        cur = parent;
    }
    removed
}

// ---- The plan --------------------------------------------------------------------

/// The watched folder holding `file` (the deepest, if they overlap).
pub(crate) fn own_folder<'a>(folders: &'a [String], file: &Path) -> Option<&'a String> {
    folders
        .iter()
        .filter(|f| export::inside(file, Path::new(f)))
        .max_by_key(|f| Path::new(f).components().count())
}

/// `file` relative to `folder`, with `/`.
pub(crate) fn rel_of(folder: &str, file: &Path) -> String {
    file.components()
        .skip(Path::new(folder).components().count())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// What a plan is checked against.
pub(crate) struct PlanContext<'a> {
    pub folders: &'a [String],
    pub playing: Option<i64>,
    pub art_names: &'a [String],
}

/// Decide what each item does. `library_id` finds the track stored at a path.
pub(crate) fn plan_moves(
    ctx: &PlanContext,
    items: &[MoveItem],
    tracks: &HashMap<i64, TrackFile>,
    library_id: &dyn Fn(&str) -> Option<i64>,
) -> MovePlan {
    let mut plan = MovePlan::default();
    let mut candidates: Vec<(PlannedMove, String)> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for item in items {
        let conflict = |path: String, reason: String| MoveConflict { track_id: item.track_id, path, reason };
        if !seen.insert(item.track_id) {
            plan.conflicts.push(conflict(item.path.clone(), "this track is listed twice".into()));
            continue;
        }
        let Some(track) = tracks.get(&item.track_id) else {
            plan.conflicts.push(conflict(item.path.clone(), "the track is no longer in the library".into()));
            continue;
        };
        let from = Path::new(&track.path);
        let Some(folder) = own_folder(ctx.folders, from) else {
            plan.conflicts.push(conflict(track.path.clone(), "the file isn't in a watched folder".into()));
            continue;
        };
        let target = match from.extension().and_then(|e| e.to_str()) {
            Some(ext) => format!("{}.{ext}", item.path.trim_end_matches(['/', '\\'])),
            None => item.path.trim_end_matches(['/', '\\']).to_string(),
        };
        let parts = match export::check_rel(&target) {
            Ok(p) => p,
            Err(e) => {
                plan.conflicts.push(conflict(target, e));
                continue;
            }
        };
        let to_rel = parts.join("/");
        let from_rel = rel_of(folder, from);
        if to_rel == from_rel {
            plan.unchanged += 1;
            continue;
        }
        let to = export::join(Path::new(folder), &parts);
        if to.to_string_lossy().chars().count() > export::MAX_PATH_CHARS {
            plan.conflicts.push(conflict(to_rel, "the full path is longer than 260 characters".into()));
            continue;
        }
        if ctx.playing == Some(item.track_id) {
            plan.conflicts.push(conflict(from_rel, "this track is playing".into()));
            continue;
        }
        match fs::metadata(from) {
            Err(e) => {
                plan.conflicts.push(conflict(from_rel, format!("the file can't be read: {e}")));
                continue;
            }
            Ok(m) if (scanner::mtime_ms(&m), m.len() as i64) != (track.mtime, track.file_size) => {
                plan.conflicts.push(conflict(from_rel, "the file changed since the last scan".into()));
                continue;
            }
            Ok(_) => {}
        }
        let mut backup = from.as_os_str().to_os_string();
        backup.push(tag_writer::BACKUP_SUFFIX);
        if Path::new(&backup).exists() {
            plan.conflicts.push(conflict(from_rel, "a backup from an interrupted tag write is next to the file".into()));
            continue;
        }
        let m = PlannedMove {
            track_id: item.track_id,
            from: track.path.clone(),
            to: to.to_string_lossy().into_owned(),
            from_rel,
            to_rel,
        };
        candidates.push((m, folder.clone()));
    }

    // Two tracks on one target, a file in the way, or a stale library row.
    let mut per_target: HashMap<String, usize> = HashMap::new();
    for (m, _) in &candidates {
        *per_target.entry(m.to.to_lowercase()).or_default() += 1;
    }
    let mut names = DirNames::default();
    for (m, folder) in candidates {
        let conflict = |reason: String| MoveConflict { track_id: m.track_id, path: m.to_rel.clone(), reason };
        let n = per_target[&m.to.to_lowercase()];
        if n > 1 {
            plan.conflicts.push(conflict(format!("{n} tracks would be moved to this path; change the template")));
        } else if names.taken_by_another(Path::new(&m.from), Path::new(&m.to), cfg!(windows)) {
            plan.conflicts.push(conflict("a file is already there".into()));
        } else if library_id(&m.to).is_some_and(|id| id != m.track_id) {
            plan.conflicts.push(conflict("the library has another track at this path; scan first".into()));
        } else {
            if !plan.folders.contains(&folder) {
                plan.folders.push(folder);
            }
            plan.moves.push(m);
        }
    }
    let pairs: Vec<(PathBuf, PathBuf)> = plan.moves.iter().map(|m| (PathBuf::from(&m.from), PathBuf::from(&m.to))).collect();
    plan.images = images_that_follow(&pairs, ctx.art_names);
    plan
}

/// `library.planMoves`: what a move would do, without changing anything.
pub fn preview(state: &AppState, items: &[MoveItem]) -> AppResult<MovePlan> {
    state.ensure_db()?;
    if state.scanner.is_running() {
        return Err(AppError::Other("Pulsar is scanning the library. Try again when the scan has finished.".into()));
    }
    let (folders, art_names) = {
        let config = state.config.read();
        (config.library.watched_folders.clone(), config.library.art_file_names.clone())
    };
    let conn = state.db.open()?;
    let mut tracks = HashMap::with_capacity(items.len());
    for item in items {
        if let Some(t) = db::get_track_file(&conn, item.track_id)? {
            tracks.insert(item.track_id, t);
        }
    }
    let ctx = PlanContext { folders: &folders, playing: state.playback.snapshot().track_id, art_names: &art_names };
    Ok(plan_moves(&ctx, items, &tracks, &|path| db::track_id_at(&conn, path).ok().flatten()))
}

// ---- The move --------------------------------------------------------------------

/// Move one file and update its row. `Ok(false)`: a scan had already paired it.
fn move_one(state: &AppState, conn: &mut rusqlite::Connection, m: &PlannedMove) -> AppResult<bool> {
    let refused = |reason: &str| AppError::Other(reason.to_string());
    let _writers = tag_writer::lock_writers();
    if state.scanner.is_running() {
        return Err(refused("Pulsar is scanning the library"));
    }
    let _library = state.scanner.lock_library();
    let track = db::get_track_file(conn, m.track_id)?.ok_or_else(|| refused("the track is no longer in the library"))?;
    if track.path == m.to {
        return Ok(false);
    }
    if track.path != m.from {
        return Err(refused("the track moved since the preview"));
    }
    if state.playback.snapshot().track_id == Some(m.track_id) {
        return Err(refused("this track is playing"));
    }
    let (from, to) = (Path::new(&m.from), Path::new(&m.to));
    let meta = fs::metadata(from).map_err(|e| AppError::Other(format!("the file can't be read: {e}")))?;
    if (scanner::mtime_ms(&meta), meta.len() as i64) != (track.mtime, track.file_size) {
        return Err(refused("the file changed since the last scan"));
    }
    if DirNames::default().taken_by_another(from, to, cfg!(windows)) {
        return Err(refused("a file is already there"));
    }
    if db::track_id_at(conn, &m.to)?.is_some_and(|id| id != m.track_id) {
        return Err(refused("the library has another track at this path; scan first"));
    }
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(|e| AppError::Other(format!("can't create {}: {e}", dir.display())))?;
    }
    fs::rename(from, to).map_err(|e| AppError::Other(format!("can't rename the file: {e}")))?;
    let updated = (|| -> AppResult<()> {
        let tx = conn.transaction()?;
        db::set_track_path(&tx, m.track_id, &m.to)?;
        tx.commit()?;
        Ok(())
    })();
    if let Err(e) = updated {
        // The file goes back, so file and library still agree.
        if let Err(back) = fs::rename(to, from) {
            log::error!("moving files: {} could not go back to {} ({back}); the next scan pairs it up", m.to, m.from);
        }
        return Err(e);
    }
    Ok(true)
}

/// `library.moveFiles` (a job): run a plan the user confirmed.
pub fn run(job: &mut JobContext, app: &AppHandle, module_id: &str, module_name: &str, plan: MovePlan) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let total = plan.moves.len() as u64;
    let mut conn = state.db.open()?;
    let (folders, art_names) = {
        let config = state.config.read();
        (config.library.watched_folders.clone(), config.library.art_file_names.clone())
    };
    let mut moved: Vec<&PlannedMove> = Vec::new();
    let mut failed: Vec<Value> = plan
        .conflicts
        .iter()
        .map(|c| json!({ "trackId": c.track_id, "path": c.path, "reason": c.reason }))
        .collect();
    let mut pending: Vec<MovedTrack> = Vec::new();
    for (i, m) in plan.moves.iter().enumerate() {
        if job.cancelled() {
            break;
        }
        job.progress(i as u64, Some(total), Some(m.to_rel.clone()));
        match while_not_scanning(job, &state, || move_one(&state, &mut conn, m)) {
            Ok(renamed) => {
                moved.push(m);
                if renamed {
                    log::info!("module \"{module_id}\" moved {} to {}", m.from, m.to);
                    state.scanner.log_event(m.to.clone(), format!("Module \"{module_name}\" moved this file from {}", m.from));
                    pending.push(MovedTrack { id: m.track_id, old_path: m.from.clone(), new_path: m.to.clone() });
                }
            }
            Err(e) => {
                log::warn!("moving files: {}: {e}", m.from);
                failed.push(json!({ "trackId": m.track_id, "path": m.from_rel, "reason": e.to_string() }));
            }
        }
        if pending.len() >= ANNOUNCE_EVERY {
            announce(app, &state, &conn, &mut pending);
        }
    }
    announce(app, &state, &conn, &mut pending);

    // Folders: images follow the music that actually moved, then empty ones go.
    let pairs: Vec<(PathBuf, PathBuf)> = moved.iter().map(|m| (PathBuf::from(&m.from), PathBuf::from(&m.to))).collect();
    // The files have moved by now, so a problem here mustn't lose that result.
    let (images, kept, removed) = while_not_scanning(job, &state, || tidy_folders(&state, &pairs, &folders, &art_names)).unwrap_or_else(|e| {
        log::warn!("moving files: folders weren't tidied: {e}");
        (Vec::new(), Vec::new(), 0)
    });
    for image in &images {
        state.scanner.log_event(image.to.clone(), format!("Module \"{module_name}\" moved this image from {}", image.from));
    }
    // Folder artwork follows the files; the scan works it out.
    if !moved.is_empty() {
        state.scanner.request_scan(app.clone());
    }
    job.progress(total, Some(total), None);
    log::info!("moving files: {} moved, {} failed, {} images, {removed} folders removed", moved.len(), failed.len(), images.len());
    Ok(json!({
        "moved": moved.iter().map(|m| json!({
            "trackId": m.track_id,
            "from": m.from,
            "to": m.to,
            "fromRel": m.from_rel,
            "toRel": m.to_rel,
        })).collect::<Vec<_>>(),
        "failed": failed,
        "images": images,
        "imagesKept": kept,
        "foldersRemoved": removed,
    }))
}

/// Playlists and listeners learn about a batch of moves.
fn announce(app: &AppHandle, state: &AppState, conn: &rusqlite::Connection, pending: &mut Vec<MovedTrack>) {
    if pending.is_empty() {
        return;
    }
    if let Err(e) = scanner::announce_moves(app, state, conn, pending) {
        log::warn!("moving files: the moves couldn't be announced: {e}");
    }
    pending.clear();
}

/// Images that follow, then empty folders. Returns (moved images, images that
/// couldn't move with the reason, folders removed).
fn tidy_folders(
    state: &AppState,
    pairs: &[(PathBuf, PathBuf)],
    folders: &[String],
    art_names: &[String],
) -> AppResult<(Vec<ImageMove>, Vec<Value>, usize)> {
    let _writers = tag_writer::lock_writers();
    if state.scanner.is_running() {
        return Err(AppError::Other("Pulsar is scanning the library".into()));
    }
    let _library = state.scanner.lock_library();
    let mut images = Vec::new();
    let mut kept = Vec::new();
    for image in images_that_follow(pairs, art_names) {
        match fs::rename(&image.from, &image.to) {
            Ok(()) => images.push(image),
            Err(e) => kept.push(json!({ "path": image.from, "reason": format!("can't rename the image: {e}") })),
        }
    }
    let mut removed = 0;
    let dirs: HashSet<PathBuf> = pairs.iter().filter_map(|(from, _)| from.parent().map(Path::to_path_buf)).collect();
    for dir in dirs {
        if let Some(root) = own_folder(folders, &dir) {
            removed += remove_empty_folders(&dir, Path::new(root));
        }
    }
    Ok((images, kept, removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("pulsar-moves-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
        fn folder(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
        /// A file with content, as (id, library row).
        fn track(&self, id: i64, rel: &str) -> (i64, TrackFile) {
            let path = self.write(rel);
            let meta = fs::metadata(&path).unwrap();
            (
                id,
                TrackFile {
                    path: path.to_string_lossy().into_owned(),
                    format: "mp3".into(),
                    mtime: scanner::mtime_ms(&meta),
                    file_size: meta.len() as i64,
                    art_hash: None,
                },
            )
        }
        fn write(&self, rel: &str) -> PathBuf {
            // Native separators, as a scan stores paths.
            let path = rel.split('/').fold(self.0.clone(), |p, part| p.join(part));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, rel.as_bytes()).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn item(track_id: i64, path: &str) -> MoveItem {
        MoveItem { track_id, path: path.into() }
    }

    fn plan_with(root: &Scratch, tracks: Vec<(i64, TrackFile)>, items: &[MoveItem], playing: Option<i64>) -> MovePlan {
        let folders = [root.folder()];
        let names = ["cover".to_string()];
        let ctx = PlanContext { folders: &folders, playing, art_names: &names };
        plan_moves(&ctx, items, &tracks.into_iter().collect(), &|_| None)
    }

    #[test]
    fn a_target_keeps_the_extension_and_stays_in_the_folder() {
        let root = Scratch::new("basic");
        let t = root.track(1, "old/song.MP3");
        let plan = plan_with(&root, vec![t.clone()], &[item(1, "New/Artist - Song")], None);
        assert_eq!(plan.moves[0].to_rel, "New/Artist - Song.MP3");
        assert_eq!(plan.moves[0].from_rel, "old/song.MP3");
        assert_eq!(plan.folders, [root.folder()]);

        for bad in ["../outside", "a/../../outside", "C:/outside", "a//b", "a/b?"] {
            let plan = plan_with(&root, vec![t.clone()], &[item(1, bad)], None);
            assert!(plan.moves.is_empty(), "{bad} must be refused");
            assert_eq!(plan.conflicts.len(), 1, "{bad}");
        }
    }

    #[test]
    fn a_file_in_place_is_unchanged() {
        let root = Scratch::new("same");
        let plan = plan_with(&root, vec![root.track(1, "a/song.mp3")], &[item(1, "a/song")], None);
        assert_eq!(plan.unchanged, 1);
        assert!(plan.moves.is_empty());
    }

    #[test]
    fn nothing_is_overwritten() {
        let root = Scratch::new("exists");
        root.write("b/Other.mp3");
        let track = root.track(1, "a/song.mp3");
        let plan = plan_with(&root, vec![track.clone()], &[item(1, "b/other")], None);
        assert!(plan.moves.is_empty(), "letter case is ignored");
        assert!(plan.conflicts[0].reason.contains("already there"));

        // `B` is `b` on Windows or FAT/exFAT, and another folder elsewhere.
        let one_folder = root.0.join("B").exists();
        let plan = plan_with(&root, vec![track], &[item(1, "B/other")], None);
        assert_eq!(plan.moves.is_empty(), one_folder);
    }

    #[test]
    fn only_a_second_holder_of_the_name_blocks_a_new_letter_case() {
        let (from, to) = (Path::new("/m/a/Foo.mp3"), Path::new("/m/a/foo.mp3"));
        let listing = |holders: usize| DirNames(HashMap::from([(PathBuf::from("/m/a"), HashMap::from([("foo.mp3".to_string(), holders)]))]));
        for fold in [true, false] {
            assert!(!listing(1).taken_by_another(from, to, fold), "only the file itself");
            assert!(listing(2).taken_by_another(from, to, fold), "another file, on a case-sensitive file system");
            assert!(listing(1).taken_by_another(Path::new("/m/b/Foo.mp3"), to, fold), "from another folder");
        }

        // `a` and `A`: one folder to Windows, two to Linux.
        let other_folder = Path::new("/m/A/foo.mp3");
        let in_a = |holders: usize| DirNames(HashMap::from([(PathBuf::from("/m/A"), HashMap::from([("foo.mp3".to_string(), holders)]))]));
        assert!(!in_a(1).taken_by_another(from, other_folder, true));
        assert!(in_a(1).taken_by_another(from, other_folder, false));
    }

    #[test]
    fn a_change_of_letter_case_may_move_onto_itself() {
        let root = Scratch::new("case");
        let plan = plan_with(&root, vec![root.track(1, "a/song.mp3")], &[item(1, "a/SONG")], None);
        assert_eq!(plan.moves.len(), 1);
    }

    #[test]
    fn a_new_letter_case_never_lands_on_another_file() {
        // Two files on a case-sensitive file system. On Windows or FAT/exFAT the
        // second write replaces the first file's contents, so there is one.
        let root = Scratch::new("case-other");
        root.write("a/foo.mp3");
        let track = root.track(1, "a/Foo.mp3");
        let two_files = fs::read_dir(root.0.join("a")).unwrap().count() == 2;

        let plan = plan_with(&root, vec![track], &[item(1, "a/foo")], None);
        for m in &plan.moves {
            fs::rename(&m.from, &m.to).unwrap(); // as move_one does
        }

        let at_target = fs::read_to_string(root.0.join("a").join("foo.mp3")).unwrap();
        if two_files {
            assert_eq!(at_target, "a/foo.mp3", "the other file was overwritten");
            assert_eq!(fs::read_to_string(root.0.join("a").join("Foo.mp3")).unwrap(), "a/Foo.mp3");
            assert!(plan.moves.is_empty());
            assert!(plan.conflicts[0].reason.contains("already there"));
        } else {
            assert_eq!(at_target, "a/Foo.mp3");
            assert_eq!(plan.moves.len(), 1);
        }
    }

    #[test]
    fn targets_that_collide_in_a_run_are_reported() {
        let root = Scratch::new("collide");
        let plan = plan_with(&root, vec![root.track(1, "a/one.mp3"), root.track(2, "a/two.mp3"), root.track(3, "a/three.mp3")], &[item(1, "x/Song"), item(2, "X/song"), item(3, "x/fine")], None);
        assert_eq!(plan.conflicts.len(), 2);
        assert_eq!(plan.moves.iter().map(|m| m.track_id).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn a_changed_or_playing_file_stays() {
        let root = Scratch::new("guards");
        let (id, mut changed) = root.track(1, "a/one.mp3");
        changed.file_size += 1;
        let plan = plan_with(&root, vec![(id, changed), root.track(2, "a/two.mp3")], &[item(1, "x/one"), item(2, "x/two")], Some(2));
        assert!(plan.moves.is_empty());
        assert!(plan.conflicts[0].reason.contains("changed"));
        assert!(plan.conflicts[1].reason.contains("playing"));
    }

    #[test]
    fn a_stale_library_row_blocks_the_target() {
        let root = Scratch::new("stale");
        let folders = [root.folder()];
        let ctx = PlanContext { folders: &folders, playing: None, art_names: &[] };
        let tracks: HashMap<i64, TrackFile> = [root.track(1, "a/one.mp3")].into_iter().collect();
        let plan = plan_moves(&ctx, &[item(1, "x/one")], &tracks, &|_| Some(9));
        assert!(plan.moves.is_empty());
        assert!(plan.conflicts[0].reason.contains("another track"));
    }

    #[test]
    fn a_folder_image_follows_only_when_all_the_music_leaves() {
        let root = Scratch::new("images");
        root.write("a/cover.jpg");
        root.write("a/notes.txt");
        let (one, two) = (root.track(1, "a/one.mp3"), root.track(2, "a/two.mp3"));

        let partly = plan_with(&root, vec![one.clone(), two.clone()], &[item(1, "b/one")], None);
        assert!(partly.images.is_empty(), "two.mp3 stays with the image");

        let split = plan_with(&root, vec![one.clone(), two.clone()], &[item(1, "b/one"), item(2, "c/two")], None);
        assert!(split.images.is_empty(), "no single folder for it to follow");

        let all = plan_with(&root, vec![one.clone(), two.clone()], &[item(1, "b/one"), item(2, "b/two")], None);
        assert_eq!(all.images.len(), 1);
        assert!(all.images[0].to.ends_with("cover.jpg"));
        assert!(Path::new(&all.images[0].to).parent().unwrap().ends_with("b"));

        root.write("b/COVER.jpg");
        let taken = plan_with(&root, vec![one, two], &[item(1, "b/one"), item(2, "b/two")], None);
        assert!(taken.images.is_empty(), "an image is never put over a file");
    }

    #[test]
    fn music_in_another_letter_case_keeps_its_image_on_linux() {
        let root = Scratch::new("images-case");
        root.write("a/cover.jpg");
        let staying = root.write("a/song.mp3");
        // Only `SONG.mp3` moves. To Linux, the `song.mp3` on disk is another file.
        let moving = staying.with_file_name("SONG.mp3");
        let moves = [(moving, root.0.join("b").join("SONG.mp3"))];
        let names = ["cover".to_string()];
        assert_eq!(images_following(&moves, &names, true).len(), 1);
        assert!(images_following(&moves, &names, false).is_empty());
    }

    #[test]
    fn an_image_follows_into_a_folder_only_linux_tells_apart() {
        let root = Scratch::new("images-folder");
        root.write("a/cover.jpg");
        let from = root.write("a/one.mp3");
        let moves = [(from, root.0.join("A").join("one.mp3"))];
        let names = ["cover".to_string()];
        assert!(images_following(&moves, &names, true).is_empty(), "the same folder");
        // Where `A` is `a`, the image is already there and doesn't move onto itself.
        let two_folders = !root.0.join("A").exists();
        assert_eq!(images_following(&moves, &names, false).len(), usize::from(two_folders));
    }

    #[test]
    fn only_empty_folders_are_removed() {
        let root = Scratch::new("empty");
        root.write("a/b/keep.txt");
        fs::create_dir_all(root.0.join("a/b/c/d")).unwrap();
        assert_eq!(remove_empty_folders(&root.0.join("a/b/c/d"), &root.0), 2, "d, c; b holds a file");
        assert!(root.0.join("a/b/keep.txt").exists());
        // Never the watched folder itself.
        let bare = Scratch::new("bare");
        fs::create_dir_all(bare.0.join("x")).unwrap();
        assert_eq!(remove_empty_folders(&bare.0.join("x"), &bare.0), 1);
        assert!(bare.0.exists());
    }

    #[test]
    fn empty_folders_in_another_watched_folder_stay_on_linux() {
        let root = Scratch::new("empty-case");
        fs::create_dir_all(root.0.join("music").join("x")).unwrap();
        let removed = remove_empty_folders(&root.0.join("music").join("x"), &root.0.join("Music"));
        assert_eq!(removed, usize::from(cfg!(windows)), "x is inside `Music` only on Windows");
        assert!(root.0.join("music").exists(), "the folder itself is never removed");
    }

    #[test]
    fn the_deepest_watched_folder_owns_a_file() {
        // Forward slashes: a backslash only separates on Windows, and this runs on both.
        let folders = ["D:/Music".to_string(), "D:/Music/Sub".to_string()];
        assert_eq!(own_folder(&folders, Path::new("D:/Music/Sub/x.mp3")).unwrap(), "D:/Music/Sub");
        assert_eq!(own_folder(&folders, Path::new("D:/Music/x.mp3")).unwrap(), "D:/Music");
        assert!(own_folder(&folders, Path::new("D:/Musical/x.mp3")).is_none());
    }

    #[test]
    fn letter_case_decides_a_files_folder_only_on_linux() {
        let folders = ["D:/Music".to_string(), "D:/Music/Sub".to_string()];
        let other_case = own_folder(&folders, Path::new("d:/music/sub/x.mp3"));
        if cfg!(windows) {
            assert_eq!(other_case.unwrap(), "D:/Music/Sub");
        } else {
            assert!(other_case.is_none());
        }

        // On Linux these are two folders, and a file stays with its own.
        if !cfg!(windows) {
            let folders = ["/srv/music".to_string(), "/srv/Music".to_string()];
            assert_eq!(own_folder(&folders, Path::new("/srv/music/x.mp3")).unwrap(), "/srv/music");
            assert_eq!(own_folder(&folders, Path::new("/srv/Music/x.mp3")).unwrap(), "/srv/Music");
        }
    }
}
