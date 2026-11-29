//! Playlist module: manual playlists (`.m3u8`) and auto-playlists (`.toml`)
//! kept as files in the playlist folder (`<data dir>/Pulsar/playlists` unless
//! Settings → Playlists names another). Sub-folders on disk are folders in the
//! sidebar: creating, renaming, moving or deleting in the sidebar does the same
//! on disk, and files added by hand show up after a reload.
//!
//! A playlist's id is its path relative to the playlist folder with `/`
//! separators, e.g. `Rock/Road trip.m3u8`; a folder's id is its relative path
//! (`""` = the playlist folder itself).
//!
//! Auto-playlist results are kept in memory and refreshed on startup, after
//! each library scan and on request (see Settings → Playlists).

pub mod auto;
pub mod m3u;
pub mod sql;

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::library::db::{self, Db, PathIndex};
use crate::library::favorites::FavoriteTag;
use auto::{AutoMode, AutoPlaylist};
use m3u::{ManualFile, WriteEntry};

/// Deepest folder nesting listed.
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Folder,
    Manual,
    Auto,
}

/// One sidebar entry.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistNode {
    pub id: String,
    pub kind: NodeKind,
    /// Folder name or playlist title.
    pub name: String,
    pub children: Vec<PlaylistNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistTree {
    /// The playlist folder on disk.
    pub root: String,
    pub nodes: Vec<PlaylistNode>,
}

/// A playlist row: the file path, and the library track it resolves to.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    /// `None` = the file isn't in the library (moved, deleted, not scanned).
    pub track_id: Option<i64>,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistDetail {
    pub id: String,
    pub kind: NodeKind,
    pub title: String,
    pub description: String,
    /// Manual playlists: adding a track that is already in the list adds it again.
    pub allow_duplicates: bool,
    pub entries: Vec<PlaylistEntry>,
    /// Auto-playlists: the definition.
    pub auto: Option<AutoPlaylist>,
    /// Auto-playlists: the SQL that was run.
    pub sql: Option<String>,
    /// Auto-playlists: why the query failed (entries are then empty).
    pub error: Option<String>,
    /// Auto-playlists: when the result was computed (unix seconds).
    pub refreshed_at: Option<i64>,
}

/// Result of running an auto-playlist's query.
#[derive(Debug, Clone)]
struct AutoResult {
    track_ids: Vec<i64>,
    sql: String,
    error: Option<String>,
    refreshed_at: i64,
}

/// Editor preview of an auto-playlist definition.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoPreview {
    pub sql: String,
    pub count: Option<usize>,
    pub error: Option<String>,
}

/// Auto-playlists changed by [`PlaylistStore::rename_tag`].
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRenameUpdate {
    /// Ids of the rewritten playlists.
    pub updated: Vec<String>,
    /// `(id, reason)` for playlists that needed the rename but couldn't be rewritten.
    pub failed: Vec<(String, String)>,
}

struct Inner {
    root: PathBuf,
    results: HashMap<String, AutoResult>,
    /// What the `<Favorite>` rule and sort look for.
    favorite: Option<FavoriteTag>,
}

#[derive(Clone)]
pub struct PlaylistStore {
    inner: Arc<Mutex<Inner>>,
}

fn err(message: impl Into<String>) -> AppError {
    AppError::Other(message.into())
}

/// A title as a file name: characters Windows forbids become `_`, trailing dots
/// and spaces go, reserved device names get a suffix.
pub fn file_stem_for(title: &str) -> String {
    let mut stem: String = title
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    while stem.ends_with(['.', ' ']) {
        stem.pop();
    }
    if stem.chars().count() > 120 {
        stem = stem.chars().take(120).collect();
    }
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|r| stem.eq_ignore_ascii_case(r))
        || (stem.len() == 4
            && (stem[..3].eq_ignore_ascii_case("COM") || stem[..3].eq_ignore_ascii_case("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        stem.push('_');
    }
    if stem.is_empty() || stem.starts_with('.') {
        stem.insert_str(0, "Untitled");
    }
    stem
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// `dir/stem.ext`, or `dir/stem (2).ext`, … if taken (by something other than `current`).
fn unique_path(dir: &Path, stem: &str, ext: Option<&str>, current: Option<&Path>) -> PathBuf {
    for n in 1.. {
        let name = match (n, ext) {
            (1, Some(e)) => format!("{stem}.{e}"),
            (1, None) => stem.to_string(),
            (n, Some(e)) => format!("{stem} ({n}).{e}"),
            (n, None) => format!("{stem} ({n})"),
        };
        let path = dir.join(name);
        if !path.exists() || current.is_some_and(|c| same_path(c, &path)) {
            return path;
        }
    }
    unreachable!()
}

/// Write via a temporary file and rename, so a crash never leaves half a playlist.
fn write_atomic(path: &Path, text: &str) -> AppResult<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("pulsar-tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn kind_of(path: &Path) -> Option<NodeKind> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case(m3u::EXTENSION) {
        Some(NodeKind::Manual)
    } else if ext.eq_ignore_ascii_case(auto::EXTENSION) {
        Some(NodeKind::Auto)
    } else {
        None
    }
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Title from a manual playlist's header lines (stops at the first entry).
fn manual_title(path: &Path) -> String {
    use std::io::{BufRead, BufReader};
    if let Ok(f) = std::fs::File::open(path) {
        for line in BufReader::new(f).lines().map_while(Result::ok).take(64) {
            let line = line.trim_start_matches('\u{feff}').trim();
            if let Some(t) = line.strip_prefix("#PLAYLIST:") {
                if !t.trim().is_empty() {
                    return t.trim().to_string();
                }
            } else if !line.is_empty() && !line.starts_with('#') {
                break;
            }
        }
    }
    stem_of(path)
}

fn auto_title(path: &Path) -> String {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| auto::parse(&t).ok())
        .map(|d| d.title.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| stem_of(path))
}

fn read_manual(path: &Path) -> AppResult<ManualFile> {
    let text = std::fs::read_to_string(path)?;
    Ok(m3u::parse(&text, path.parent().unwrap_or(Path::new(""))))
}

fn read_auto(path: &Path) -> AppResult<AutoPlaylist> {
    let text = std::fs::read_to_string(path)?;
    let mut def = auto::parse(&text).map_err(err)?;
    if def.title.trim().is_empty() {
        def.title = stem_of(path);
    }
    Ok(def)
}

/// `#EXTINF` information for library tracks: (seconds, "Artist - Title").
fn extinf_for(conn: &rusqlite::Connection, ids: &[i64]) -> AppResult<HashMap<i64, (Option<i64>, String)>> {
    let mut out = HashMap::new();
    for &id in ids {
        if out.contains_key(&id) {
            continue;
        }
        if let Some(s) = db::get_track_summary(conn, id, &[])? {
            let title = s.title.clone().unwrap_or_else(|| {
                Path::new(&s.path)
                    .file_stem()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            let label = match &s.artist {
                Some(a) => format!("{a} - {title}"),
                None => title,
            };
            out.insert(id, (s.duration_ms.map(|ms| ms / 1000), label));
        }
    }
    Ok(out)
}

impl PlaylistStore {
    pub fn new(root: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                root,
                results: HashMap::new(),
                favorite: None,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn root(&self) -> PathBuf {
        self.lock().root.clone()
    }

    /// Switch to another playlist folder (Settings → Playlists).
    pub fn set_root(&self, root: PathBuf) {
        let mut inner = self.lock();
        inner.root = root;
        inner.results.clear();
    }

    /// The favorites tag changed (Settings → Library → Tags). Refresh the
    /// auto-playlists afterwards: a `<Favorite>` rule now means something else.
    pub fn set_favorite_tag(&self, favorite: Option<FavoriteTag>) {
        self.lock().favorite = favorite;
    }

    fn favorite_tag(&self) -> Option<FavoriteTag> {
        self.lock().favorite.clone()
    }

    /// Absolute path of an id. Ids are relative paths without `.`/`..`.
    fn path_of(&self, id: &str) -> AppResult<PathBuf> {
        let root = self.root();
        if id.is_empty() {
            return Ok(root);
        }
        let rel = Path::new(id);
        let valid = !rel.is_absolute()
            && rel.components().all(|c| matches!(c, Component::Normal(_)))
            && !id.contains('\\')
            && !id.split('/').any(str::is_empty);
        if !valid {
            return Err(err(format!("invalid playlist id \"{id}\"")));
        }
        Ok(root.join(rel))
    }

    fn id_of(&self, path: &Path) -> String {
        let root = self.root();
        path.strip_prefix(&root)
            .unwrap_or(path)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    fn existing(&self, id: &str) -> AppResult<(PathBuf, NodeKind)> {
        let path = self.path_of(id)?;
        if path.is_dir() {
            return Ok((path, NodeKind::Folder));
        }
        match kind_of(&path) {
            Some(kind) if path.is_file() => Ok((path, kind)),
            _ => Err(err(format!("playlist \"{id}\" no longer exists"))),
        }
    }

    // ---- Listing ------------------------------------------------------------

    pub fn tree(&self) -> AppResult<PlaylistTree> {
        let root = self.root();
        std::fs::create_dir_all(&root)?;
        let nodes = self.list_dir(&root, 0);
        Ok(PlaylistTree {
            root: root.to_string_lossy().into_owned(),
            nodes,
        })
    }

    fn list_dir(&self, dir: &Path, depth: usize) -> Vec<PlaylistNode> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut nodes = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                if depth < MAX_DEPTH {
                    nodes.push(PlaylistNode {
                        id: self.id_of(&path),
                        kind: NodeKind::Folder,
                        children: self.list_dir(&path, depth + 1),
                        name,
                    });
                }
            } else if let Some(kind) = kind_of(&path) {
                let title = match kind {
                    NodeKind::Manual => manual_title(&path),
                    _ => auto_title(&path),
                };
                nodes.push(PlaylistNode {
                    id: self.id_of(&path),
                    kind,
                    name: title,
                    children: Vec::new(),
                });
            }
        }
        nodes.sort_by(|a, b| {
            (a.kind != NodeKind::Folder)
                .cmp(&(b.kind != NodeKind::Folder))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.id.cmp(&b.id))
        });
        nodes
    }

    fn auto_ids(&self) -> AppResult<Vec<String>> {
        self.ids_of(NodeKind::Auto)
    }

    fn ids_of(&self, kind: NodeKind) -> AppResult<Vec<String>> {
        fn walk(nodes: &[PlaylistNode], kind: NodeKind, out: &mut Vec<String>) {
            for n in nodes {
                if n.kind == NodeKind::Folder {
                    walk(&n.children, kind, out);
                } else if n.kind == kind {
                    out.push(n.id.clone());
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.tree()?.nodes, kind, &mut out);
        Ok(out)
    }

    // ---- Reading ------------------------------------------------------------

    pub fn get(&self, db: &Db, id: &str) -> AppResult<PlaylistDetail> {
        let (path, kind) = self.existing(id)?;
        match kind {
            NodeKind::Folder => Err(err(format!("\"{id}\" is a folder"))),
            NodeKind::Manual => {
                let file = read_manual(&path)?;
                let conn = db.open()?;
                let index = PathIndex::load(&conn)?;
                let entries = file
                    .paths
                    .into_iter()
                    .map(|p| PlaylistEntry { track_id: index.resolve(&p), path: p })
                    .collect();
                Ok(PlaylistDetail {
                    id: id.to_string(),
                    kind,
                    title: file.title.unwrap_or_else(|| stem_of(&path)),
                    description: file.description,
                    allow_duplicates: file.allow_duplicates,
                    entries,
                    auto: None,
                    sql: None,
                    error: None,
                    refreshed_at: None,
                })
            }
            NodeKind::Auto => {
                let def = read_auto(&path)?;
                let cached = self.lock().results.get(id).cloned();
                let result = match cached {
                    Some(r) => r,
                    None => self.run_auto(db, id, &def),
                };
                let conn = db.open()?;
                let paths = db::get_track_paths(&conn, &result.track_ids)?;
                let entries = result
                    .track_ids
                    .iter()
                    .filter_map(|tid| {
                        paths.get(tid).map(|p| PlaylistEntry { track_id: Some(*tid), path: p.clone() })
                    })
                    .collect();
                Ok(PlaylistDetail {
                    id: id.to_string(),
                    kind,
                    title: def.title.clone(),
                    description: def.description.clone(),
                    allow_duplicates: true,
                    entries,
                    sql: Some(result.sql),
                    error: result.error,
                    refreshed_at: Some(result.refreshed_at),
                    auto: Some(def),
                })
            }
        }
    }

    // ---- Auto-playlist queries ----------------------------------------------

    /// Run a definition's query (no caching).
    fn query(&self, db: &Db, def: &AutoPlaylist) -> (String, Result<Vec<i64>, String>) {
        let sql = match def.effective_sql(self.favorite_tag().as_ref()) {
            Ok(s) => s,
            Err(e) => return (String::new(), Err(e)),
        };
        let result = sql::open_readonly(db.path()).and_then(|conn| sql::run(&conn, &sql, sql::TIME_LIMIT));
        (sql, result)
    }

    fn run_auto(&self, db: &Db, id: &str, def: &AutoPlaylist) -> AutoResult {
        let (sql, result) = self.query(db, def);
        let result = match result {
            Ok(track_ids) => AutoResult { track_ids, sql, error: None, refreshed_at: db::unix_now() },
            Err(e) => AutoResult { track_ids: Vec::new(), sql, error: Some(e), refreshed_at: db::unix_now() },
        };
        self.lock().results.insert(id.to_string(), result.clone());
        result
    }

    /// Re-run one auto-playlist (`Some(id)`) or all of them. Returns the ids refreshed.
    pub fn refresh(&self, db: &Db, id: Option<&str>) -> AppResult<Vec<String>> {
        let ids = match id {
            Some(id) => vec![id.to_string()],
            None => self.auto_ids()?,
        };
        let mut done = Vec::new();
        for id in ids {
            let (path, kind) = self.existing(&id)?;
            if kind != NodeKind::Auto {
                continue;
            }
            match read_auto(&path) {
                Ok(def) => {
                    let r = self.run_auto(db, &id, &def);
                    if let Some(e) = &r.error {
                        log::warn!("auto-playlist {id}: {e}");
                    }
                }
                Err(e) => log::warn!("auto-playlist {id} could not be read: {e}"),
            }
            done.push(id);
        }
        Ok(done)
    }

    /// The generated SQL and result count of an unsaved definition.
    pub fn preview(&self, db: &Db, def: &AutoPlaylist) -> AutoPreview {
        let (sql, result) = self.query(db, def);
        match result {
            Ok(ids) => AutoPreview { sql, count: Some(ids.len()), error: None },
            Err(e) => AutoPreview { sql, count: None, error: Some(e) },
        }
    }

    // ---- Creating -----------------------------------------------------------

    fn folder_path(&self, folder: &str) -> AppResult<PathBuf> {
        let path = self.path_of(folder)?;
        std::fs::create_dir_all(&path)?;
        if !path.is_dir() {
            return Err(err(format!("\"{folder}\" is not a folder")));
        }
        Ok(path)
    }

    pub fn create_folder(&self, parent: &str, name: &str) -> AppResult<String> {
        let dir = self.folder_path(parent)?;
        let path = unique_path(&dir, &file_stem_for(name), None, None);
        std::fs::create_dir(&path)?;
        Ok(self.id_of(&path))
    }

    pub fn create_manual(
        &self,
        db: &Db,
        folder: &str,
        title: &str,
        description: &str,
        allow_duplicates: bool,
        track_ids: &[i64],
    ) -> AppResult<String> {
        let title = title.trim();
        let title = if title.is_empty() { "New playlist" } else { title };
        let dir = self.folder_path(folder)?;
        let path = unique_path(&dir, &file_stem_for(title), Some(m3u::EXTENSION), None);
        let entries = self.entries_for_ids(db, track_ids, allow_duplicates, &[])?;
        self.write_manual(db, &path, title, description, allow_duplicates, &entries)?;
        Ok(self.id_of(&path))
    }

    pub fn create_auto(&self, db: &Db, folder: &str, mut def: AutoPlaylist) -> AppResult<String> {
        def.title = def.title.trim().to_string();
        if def.title.is_empty() {
            def.title = "New auto-playlist".into();
        }
        let dir = self.folder_path(folder)?;
        let path = unique_path(&dir, &file_stem_for(&def.title), Some(auto::EXTENSION), None);
        self.write_auto(&path, &mut def)?;
        let id = self.id_of(&path);
        self.run_auto(db, &id, &def);
        Ok(id)
    }

    /// Copy a playlist next to the original under a new title: a manual
    /// playlist with its description, duplicate setting and entries (missing
    /// files included), an auto-playlist with its whole definition. Returns
    /// the new id.
    pub fn duplicate(&self, db: &Db, id: &str, title: &str) -> AppResult<String> {
        let title = title.trim();
        if title.is_empty() {
            return Err(err("the title can't be empty"));
        }
        let (path, kind) = self.existing(id)?;
        let dir = path.parent().ok_or_else(|| err("playlist has no folder"))?;
        match kind {
            NodeKind::Folder => Err(err("folders can't be duplicated")),
            NodeKind::Manual => {
                let detail = self.get(db, id)?;
                let target = unique_path(dir, &file_stem_for(title), Some(m3u::EXTENSION), None);
                self.write_manual(db, &target, title, &detail.description, detail.allow_duplicates, &detail.entries)?;
                Ok(self.id_of(&target))
            }
            NodeKind::Auto => {
                let mut def = read_auto(&path)?;
                def.title = title.to_string();
                let target = unique_path(dir, &file_stem_for(title), Some(auto::EXTENSION), None);
                self.write_auto(&target, &mut def)?;
                let new_id = self.id_of(&target);
                self.run_auto(db, &new_id, &def);
                Ok(new_id)
            }
        }
    }

    // ---- Writing ------------------------------------------------------------

    /// Entries for library tracks (paths from the database). Without
    /// duplicates, tracks already in `existing` (or repeated) are left out.
    fn entries_for_ids(
        &self,
        db: &Db,
        ids: &[i64],
        allow_duplicates: bool,
        existing: &[String],
    ) -> AppResult<Vec<PlaylistEntry>> {
        let conn = db.open()?;
        let paths = db::get_track_paths(&conn, ids)?;
        let fold = |p: &str| if cfg!(windows) { p.to_lowercase() } else { p.to_string() };
        let mut seen: HashSet<String> = existing.iter().map(|p| fold(p)).collect();
        let mut out = Vec::new();
        for id in ids {
            let Some(path) = paths.get(id) else { continue };
            if !allow_duplicates && !seen.insert(fold(path)) {
                continue;
            }
            out.push(PlaylistEntry { track_id: Some(*id), path: path.clone() });
        }
        Ok(out)
    }

    fn write_manual(
        &self,
        db: &Db,
        path: &Path,
        title: &str,
        description: &str,
        allow_duplicates: bool,
        entries: &[PlaylistEntry],
    ) -> AppResult<()> {
        let conn = db.open()?;
        let ids: Vec<i64> = entries.iter().filter_map(|e| e.track_id).collect();
        let extinf = extinf_for(&conn, &ids)?;
        let current = db::get_track_paths(&conn, &ids)?;
        let rows: Vec<WriteEntry<'_>> = entries
            .iter()
            .map(|e| {
                let path = e
                    .track_id
                    .and_then(|id| current.get(&id))
                    .map(String::as_str)
                    .unwrap_or(&e.path);
                WriteEntry {
                    path,
                    extinf: e.track_id.and_then(|id| extinf.get(&id).cloned()),
                }
            })
            .collect();
        write_atomic(path, &m3u::render(title, description, allow_duplicates, &rows))
    }

    fn write_auto(&self, path: &Path, def: &mut AutoPlaylist) -> AppResult<()> {
        if def.mode == AutoMode::Simple {
            def.sql = auto::generate_sql(def, self.favorite_tag().as_ref()).map_err(err)?;
        }
        write_atomic(path, &auto::render(def).map_err(err)?)
    }

    /// Rename `path` so its file name follows `title`; returns the new path.
    fn follow_title(&self, path: &Path, title: &str) -> AppResult<PathBuf> {
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_string);
        let dir = path.parent().ok_or_else(|| err("playlist has no folder"))?;
        let stem = file_stem_for(title);
        if stem_of(path) == stem {
            return Ok(path.to_path_buf());
        }
        let target = unique_path(dir, &stem, ext.as_deref(), Some(path));
        std::fs::rename(path, &target)?;
        Ok(target)
    }

    fn forget(&self, id: &str) {
        let prefix = format!("{id}/");
        self.lock()
            .results
            .retain(|k, _| k != id && !k.starts_with(&prefix));
    }

    /// Title, description and duplicate setting of a manual playlist. Returns the (new) id.
    pub fn set_manual_info(
        &self,
        db: &Db,
        id: &str,
        title: &str,
        description: &str,
        allow_duplicates: bool,
    ) -> AppResult<String> {
        let (path, kind) = self.existing(id)?;
        if kind != NodeKind::Manual {
            return Err(err("not a manual playlist"));
        }
        let title = match title.trim() {
            "" => stem_of(&path),
            t => t.to_string(),
        };
        let detail = self.get(db, id)?;
        let path = self.follow_title(&path, &title)?;
        self.write_manual(db, &path, &title, description, allow_duplicates, &detail.entries)?;
        Ok(self.id_of(&path))
    }

    /// Replace a manual playlist's entries (Save order / remove tracks).
    pub fn save_entries(&self, db: &Db, id: &str, entries: &[PlaylistEntry]) -> AppResult<()> {
        let (path, kind) = self.existing(id)?;
        if kind != NodeKind::Manual {
            return Err(err("only manual playlists can be edited"));
        }
        let file = read_manual(&path)?;
        let title = file.title.unwrap_or_else(|| stem_of(&path));
        self.write_manual(db, &path, &title, &file.description, file.allow_duplicates, entries)
    }

    /// Files moved: manual playlists that list an old path now list the new one
    /// (auto-playlists re-resolve on their own). Returns the playlists changed.
    /// A playlist that can't be read or written is logged and skipped; its
    /// entries show as not in the library until they are fixed.
    pub fn rewrite_paths(&self, db: &Db, moves: &[(String, String)]) -> AppResult<Vec<String>> {
        let fold = |p: &str| if cfg!(any(target_os = "windows", target_os = "macos")) { p.to_lowercase() } else { p.to_string() };
        let moved: HashMap<String, &str> = moves.iter().map(|(old, new)| (fold(old), new.as_str())).collect();
        let index = PathIndex::load(&db.open()?)?;
        let mut changed = Vec::new();
        for id in self.ids_of(NodeKind::Manual)? {
            let rewrite = || -> AppResult<bool> {
                let (path, _) = self.existing(&id)?;
                let file = read_manual(&path)?;
                if !file.paths.iter().any(|p| moved.contains_key(&fold(p))) {
                    return Ok(false);
                }
                let entries: Vec<PlaylistEntry> = file
                    .paths
                    .iter()
                    .map(|p| {
                        let path = moved.get(&fold(p)).map_or(p.as_str(), |new| *new).to_string();
                        PlaylistEntry { track_id: index.resolve(&path), path }
                    })
                    .collect();
                self.save_entries(db, &id, &entries)?;
                Ok(true)
            };
            match rewrite() {
                Ok(true) => changed.push(id),
                Ok(false) => {}
                Err(e) => log::warn!("playlist {id}: could not follow moved files: {e}"),
            }
        }
        Ok(changed)
    }

    /// Append library tracks to a manual playlist. Returns how many were added
    /// (fewer than given when duplicates aren't allowed).
    pub fn add_tracks(&self, db: &Db, id: &str, track_ids: &[i64]) -> AppResult<usize> {
        let (path, kind) = self.existing(id)?;
        if kind != NodeKind::Manual {
            return Err(err("tracks can only be added to manual playlists"));
        }
        let detail = self.get(db, id)?;
        let existing: Vec<String> = detail.entries.iter().map(|e| e.path.clone()).collect();
        let added = self.entries_for_ids(db, track_ids, detail.allow_duplicates, &existing)?;
        if added.is_empty() {
            return Ok(0);
        }
        let mut entries = detail.entries;
        let n = added.len();
        entries.extend(added);
        self.write_manual(db, &path, &detail.title, &detail.description, detail.allow_duplicates, &entries)?;
        Ok(n)
    }

    /// Save an auto-playlist definition. The query must run; returns the (new) id.
    pub fn save_auto(&self, db: &Db, id: &str, mut def: AutoPlaylist) -> AppResult<String> {
        let (path, kind) = self.existing(id)?;
        if kind != NodeKind::Auto {
            return Err(err("not an auto-playlist"));
        }
        def.title = match def.title.trim() {
            "" => stem_of(&path),
            t => t.to_string(),
        };
        if let (_, Err(e)) = self.query(db, &def) {
            return Err(err(e));
        }
        let path = self.follow_title(&path, &def.title)?;
        self.write_auto(&path, &mut def)?;
        self.forget(id);
        let new_id = self.id_of(&path);
        self.run_auto(db, &new_id, &def);
        Ok(new_id)
    }

    /// Follow a tag rename: rules and sort fields of simple-mode auto-playlists
    /// that name `old` now name `new`, and their SQL is regenerated. SQL-mode
    /// playlists are left as written. A playlist that can't be read or written
    /// is reported and skipped; the others are still updated.
    pub fn rename_tag(&self, db: &Db, old: &str, new: &str) -> AppResult<TagRenameUpdate> {
        let mut update = TagRenameUpdate::default();
        if old == new {
            return Ok(update);
        }
        for id in self.auto_ids()? {
            match self.rename_tag_in(db, &id, old, new) {
                Ok(true) => update.updated.push(id),
                Ok(false) => {}
                Err(e) => {
                    log::warn!("auto-playlist {id}: could not follow the rename of \"{old}\" to \"{new}\": {e}");
                    update.failed.push((id, e.to_string()));
                }
            }
        }
        Ok(update)
    }

    /// [`rename_tag`](Self::rename_tag) for one playlist; true when it was rewritten.
    fn rename_tag_in(&self, db: &Db, id: &str, old: &str, new: &str) -> AppResult<bool> {
        let (path, _) = self.existing(id)?;
        // Parsed directly (not via `read_auto`) so an empty title stays empty.
        // An unreadable file can't be checked for the old name; it already
        // shows its error in the Playlists module, so it is only logged.
        let parsed = std::fs::read_to_string(&path)
            .map_err(AppError::from)
            .and_then(|text| auto::parse(&text).map_err(err));
        let mut def = match parsed {
            Ok(def) => def,
            Err(e) => {
                log::warn!("auto-playlist {id} could not be read, so it can't follow the rename of \"{old}\": {e}");
                return Ok(false);
            }
        };
        if def.mode != AutoMode::Simple {
            return Ok(false);
        }
        let mut changed = false;
        for field in def.rules.iter_mut().map(|r| &mut r.field).chain([&mut def.sort.field]) {
            if *field == old {
                *field = new.to_string();
                changed = true;
            }
        }
        if !changed {
            return Ok(false);
        }
        self.write_auto(&path, &mut def)?;
        self.forget(id);
        self.run_auto(db, id, &def);
        Ok(true)
    }

    // ---- Organizing ---------------------------------------------------------

    /// Rename a folder, or retitle a playlist (its file is renamed to match).
    pub fn rename(&self, db: &Db, id: &str, name: &str) -> AppResult<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(err("the name can't be empty"));
        }
        let (path, kind) = self.existing(id)?;
        let new_id = match kind {
            NodeKind::Folder => {
                if id.is_empty() {
                    return Err(err("the playlist folder itself can't be renamed here"));
                }
                let dir = path.parent().ok_or_else(|| err("folder has no parent"))?;
                let target = unique_path(dir, &file_stem_for(name), None, Some(&path));
                std::fs::rename(&path, &target)?;
                self.id_of(&target)
            }
            NodeKind::Manual => {
                let file = read_manual(&path)?;
                return self.set_manual_info(db, id, name, &file.description, file.allow_duplicates);
            }
            NodeKind::Auto => {
                let mut def = read_auto(&path)?;
                def.title = name.to_string();
                let target = self.follow_title(&path, name)?;
                self.write_auto(&target, &mut def)?;
                self.id_of(&target)
            }
        };
        self.forget(id);
        Ok(new_id)
    }

    /// Move a playlist or folder into `folder`. Returns the new id.
    pub fn move_to(&self, id: &str, folder: &str) -> AppResult<String> {
        let (path, kind) = self.existing(id)?;
        if id.is_empty() {
            return Err(err("the playlist folder itself can't be moved"));
        }
        let target_dir = self.folder_path(folder)?;
        if kind == NodeKind::Folder && target_dir.starts_with(&path) {
            return Err(err("a folder can't be moved into itself"));
        }
        if path.parent().is_some_and(|p| same_path(p, &target_dir)) {
            return Ok(id.to_string());
        }
        let name = path.file_name().ok_or_else(|| err("nothing to move"))?;
        let name = Path::new(name);
        let ext = name.extension().and_then(|e| e.to_str());
        let stem = match kind {
            NodeKind::Folder => name.to_string_lossy().into_owned(),
            _ => stem_of(name),
        };
        let target = unique_path(&target_dir, &stem, if kind == NodeKind::Folder { None } else { ext }, None);
        std::fs::rename(&path, &target)?;
        self.forget(id);
        Ok(self.id_of(&target))
    }

    /// Move a playlist or folder (with its contents) to the recycle bin / trash.
    pub fn delete(&self, id: &str) -> AppResult<()> {
        if id.is_empty() {
            return Err(err("the playlist folder itself can't be deleted"));
        }
        let (path, _) = self.existing(id)?;
        trash::delete(&path).map_err(|e| err(format!("could not move {} to the trash: {e}", path.display())))?;
        self.forget(id);
        Ok(())
    }

    /// Replace an auto-playlist with a manual playlist holding its current
    /// result (the query is run first). Returns the new id.
    pub fn convert_to_manual(&self, db: &Db, id: &str) -> AppResult<String> {
        let (path, kind) = self.existing(id)?;
        if kind != NodeKind::Auto {
            return Err(err("not an auto-playlist"));
        }
        let def = read_auto(&path)?;
        let (_, result) = self.query(db, &def);
        let ids = result.map_err(|e| err(format!("the query failed, nothing was converted: {e}")))?;
        let entries = self.entries_for_ids(db, &ids, true, &[])?;
        let dir = path.parent().ok_or_else(|| err("playlist has no folder"))?;
        let target = unique_path(dir, &stem_of(&path), Some(m3u::EXTENSION), None);
        self.write_manual(db, &target, &def.title, &def.description, true, &entries)?;
        if let Err(e) = trash::delete(&path) {
            log::warn!("could not move {} to the trash ({e}); deleting it", path.display());
            std::fs::remove_file(&path)?;
        }
        self.forget(id);
        Ok(self.id_of(&target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_files_are_rewritten_in_manual_playlists() {
        let f = Fixture::new("moves");
        let a = PlaylistEntry { track_id: Some(1), path: "/m/a.mp3".into() };
        let missing = PlaylistEntry { track_id: None, path: "/gone/x.mp3".into() };
        let with = f.store.create_manual(&f.db, "", "With", "", true, &[]).unwrap();
        f.store.save_entries(&f.db, &with, &[a.clone(), missing.clone(), a.clone()]).unwrap();
        let without = f.store.create_manual(&f.db, "", "Without", "", true, &[]).unwrap();
        f.store.save_entries(&f.db, &without, &[missing.clone()]).unwrap();

        // The scanner has already updated the library when playlists follow.
        f.db.open().unwrap().execute("UPDATE tracks SET path = '/n/renamed.mp3' WHERE id = 1", []).unwrap();
        let changed = f.store.rewrite_paths(&f.db, &[("/m/a.mp3".into(), "/n/renamed.mp3".into())]).unwrap();
        assert_eq!(changed, vec![with.clone()]);

        let detail = f.store.get(&f.db, &with).unwrap();
        let rows: Vec<(Option<i64>, &str)> = detail.entries.iter().map(|e| (e.track_id, e.path.as_str())).collect();
        assert_eq!(rows, vec![(Some(1), "/n/renamed.mp3"), (None, "/gone/x.mp3"), (Some(1), "/n/renamed.mp3")]);
        assert_eq!(f.store.get(&f.db, &without).unwrap().entries.len(), 1);
    }

    #[test]
    fn titles_become_safe_file_names() {
        assert_eq!(file_stem_for("Rock: 70s / 80s?"), "Rock_ 70s _ 80s_");
        assert_eq!(file_stem_for("  trailing.  "), "trailing");
        assert_eq!(file_stem_for("con"), "con_");
        assert_eq!(file_stem_for("COM1"), "COM1_");
        assert_eq!(file_stem_for(""), "Untitled");
        assert_eq!(file_stem_for(".hidden"), "Untitled.hidden");
    }

    struct Fixture {
        dir: PathBuf,
        store: PlaylistStore,
        db: Db,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("pulsar-pl-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let db = Db::new(dir.join("library.db"));
            db.initialize().unwrap();
            db.open()
                .unwrap()
                .execute_batch(
                    "INSERT INTO tracks (id, path, duration_ms) VALUES (1, '/m/a.mp3', 61000), (2, '/m/b.mp3', NULL);
                     INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'TIT2', 0, 'A'), (1, 'TPE1', 0, 'X'), (2, 'TCON', 0, 'Jazz');",
                )
                .unwrap();
            let store = PlaylistStore::new(dir.join("playlists"));
            Self { dir, store, db }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn manual_playlists_on_disk() {
        let f = Fixture::new("manual");
        let s = &f.store;
        let folder = s.create_folder("", "Rock").unwrap();
        assert_eq!(folder, "Rock");
        let id = s.create_manual(&f.db, "Rock", "Road: trip", "desc", true, &[1, 2, 1]).unwrap();
        assert_eq!(id, "Rock/Road_ trip.m3u8");
        let text = std::fs::read_to_string(s.path_of(&id).unwrap()).unwrap();
        assert!(text.contains("#PLAYLIST:Road: trip\n#PULSAR-DESCRIPTION:desc\n#EXTINF:61,X - A\n/m/a.mp3"), "{text}");

        let detail = s.get(&f.db, &id).unwrap();
        assert_eq!(detail.title, "Road: trip");
        assert_eq!(detail.entries.iter().map(|e| e.track_id).collect::<Vec<_>>(), vec![Some(1), Some(2), Some(1)]);

        // A missing file is kept, not dropped.
        let mut entries = detail.entries.clone();
        entries.insert(0, PlaylistEntry { track_id: None, path: "/gone.mp3".into() });
        s.save_entries(&f.db, &id, &entries).unwrap();
        let detail = s.get(&f.db, &id).unwrap();
        assert_eq!(detail.entries[0].track_id, None);
        assert_eq!(detail.entries.len(), 4);

        // A duplicate sits next to the original with the same settings and rows.
        let copy = s.duplicate(&f.db, &id, "Road: trip (copy)").unwrap();
        assert_eq!(copy, "Rock/Road_ trip (copy).m3u8");
        let copied = s.get(&f.db, &copy).unwrap();
        assert_eq!(copied.description, "desc");
        assert_eq!(copied.entries.iter().map(|e| e.track_id).collect::<Vec<_>>(), vec![None, Some(1), Some(2), Some(1)]);
        assert!(s.duplicate(&f.db, &id, "  ").is_err());

        // No duplicates: adding tracks already present adds nothing.
        let id = s.set_manual_info(&f.db, &id, "Trip", "", false).unwrap();
        assert_eq!(id, "Rock/Trip.m3u8");
        assert_eq!(s.add_tracks(&f.db, &id, &[1, 2]).unwrap(), 0);

        // Move to the top level and rename back via the tree.
        let id = s.move_to(&id, "").unwrap();
        assert_eq!(id, "Trip.m3u8");
        let tree = s.tree().unwrap();
        assert_eq!(tree.nodes[0].kind, NodeKind::Folder);
        assert_eq!(tree.nodes[1].name, "Trip");
        assert!(s.move_to("Rock", "Rock").is_err());
        assert!(s.path_of("../x").is_err());
    }

    #[test]
    fn auto_playlists_and_conversion() {
        let f = Fixture::new("auto");
        let s = &f.store;
        let def = AutoPlaylist {
            title: "Jazz".into(),
            rules: vec![auto::Rule { field: "Genre".into(), op: auto::RuleOp::Is, value: "jazz".into() }],
            ..Default::default()
        };
        let id = s.create_auto(&f.db, "", def).unwrap();
        assert_eq!(id, "Jazz.toml");
        let detail = s.get(&f.db, &id).unwrap();
        assert_eq!(detail.entries.iter().map(|e| e.track_id).collect::<Vec<_>>(), vec![Some(2)]);
        assert!(detail.sql.unwrap().starts_with("SELECT DISTINCT"));

        // Invalid SQL is refused and the file keeps its old definition.
        let mut bad = detail.auto.clone().unwrap();
        bad.mode = AutoMode::Sql;
        bad.sql = "SELECT id FROM tracks".into();
        assert!(s.save_auto(&f.db, &id, bad).is_err());
        assert_eq!(s.get(&f.db, &id).unwrap().entries.len(), 1);

        let preview = s.preview(&f.db, &AutoPlaylist::default());
        assert_eq!(preview.count, Some(2));

        // A duplicate keeps the rules; converting the copy leaves the original.
        let copy = s.duplicate(&f.db, &id, "Jazz (copy)").unwrap();
        assert_eq!(copy, "Jazz (copy).toml");
        let copied = s.get(&f.db, &copy).unwrap();
        assert_eq!(copied.title, "Jazz (copy)");
        assert_eq!(copied.auto.unwrap().rules, detail.auto.clone().unwrap().rules);
        assert_eq!(copied.entries.len(), 1);
        let converted = s.convert_to_manual(&f.db, &copy).unwrap();
        assert_eq!(s.get(&f.db, &converted).unwrap().kind, NodeKind::Manual);
        assert!(s.path_of(&id).unwrap().exists());

        let manual = s.convert_to_manual(&f.db, &id).unwrap();
        assert_eq!(manual, "Jazz.m3u8");
        let detail = s.get(&f.db, &manual).unwrap();
        assert_eq!(detail.kind, NodeKind::Manual);
        assert_eq!(detail.entries.len(), 1);
        assert!(!s.path_of(&id).unwrap().exists());
    }

    #[test]
    fn auto_playlists_follow_the_favorites_tag() {
        let f = Fixture::new("favorites");
        let s = &f.store;
        f.db.open()
            .unwrap()
            .execute_batch(
                "INSERT OR IGNORE INTO track_tags_val (tag, colloquial_name) VALUES ('LOVE RATING', 'LOVE RATING'), ('FAVORITE', 'Favorite');
                 INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'LOVE RATING', 0, 'L'), (2, 'FAVORITE', 0, '1');",
            )
            .unwrap();
        let def = AutoPlaylist {
            title: "Loved".into(),
            rules: vec![auto::Rule { field: auto::FAVORITE_FIELD.into(), op: auto::RuleOp::IsNotEmpty, value: String::new() }],
            ..Default::default()
        };
        let id = s.create_auto(&f.db, "", def).unwrap();
        let tracks = || s.get(&f.db, &id).unwrap().entries.iter().filter_map(|e| e.track_id).collect::<Vec<_>>();
        assert!(tracks().is_empty(), "favorites are off");

        s.set_favorite_tag(Some(FavoriteTag { field: "LOVE RATING".into(), value: "L".into() }));
        s.refresh(&f.db, None).unwrap();
        assert_eq!(tracks(), vec![1]);

        s.set_favorite_tag(Some(FavoriteTag { field: "FAVORITE".into(), value: "1".into() }));
        s.refresh(&f.db, None).unwrap();
        assert_eq!(tracks(), vec![2]);

        s.set_favorite_tag(None);
        s.refresh(&f.db, None).unwrap();
        assert!(tracks().is_empty());
    }

    #[test]
    fn auto_playlists_follow_tag_renames() {
        let f = Fixture::new("rename");
        let s = &f.store;
        let conn = f.db.open().unwrap();
        conn.execute_batch(
            "INSERT OR REPLACE INTO track_tags_val (tag, colloquial_name) VALUES ('TXXX:LOVE RATING', 'LOVE RATING');
             INSERT INTO track_tags (track_id, tag, idx, val) VALUES (2, 'TXXX:LOVE RATING', 0, 'L');",
        )
        .unwrap();
        let loved = |title: &str| AutoPlaylist {
            title: title.into(),
            rules: vec![auto::Rule { field: "LOVE RATING".into(), op: auto::RuleOp::Is, value: "L".into() }],
            ..Default::default()
        };
        let by_rule = s.create_auto(&f.db, "", loved("Loved")).unwrap();
        let mut sorted = loved("Sorted");
        sorted.rules.clear();
        sorted.sort.field = "LOVE RATING".into();
        let by_sort = s.create_auto(&f.db, "", sorted).unwrap();
        let mut jazz = loved("Jazz");
        jazz.rules[0] = auto::Rule { field: "Genre".into(), op: auto::RuleOp::Is, value: "jazz".into() };
        let unrelated = s.create_auto(&f.db, "", jazz).unwrap();
        let mut hand_written = loved("Hand written");
        hand_written.mode = AutoMode::Sql;
        hand_written.sql = "SELECT track_id FROM tag_values WHERE tag_name = 'LOVE RATING'".into();
        let sql_mode = s.create_auto(&f.db, "", hand_written).unwrap();
        // A broken file is skipped, not reported: it can't be checked.
        std::fs::write(s.root().join("Broken.toml"), "rules = 3").unwrap();
        assert_eq!(s.get(&f.db, &by_rule).unwrap().entries.len(), 1);
        let text = |id: &str| std::fs::read_to_string(s.path_of(id).unwrap()).unwrap();
        let (unrelated_before, sql_before) = (text(&unrelated), text(&sql_mode));

        let rename = db::set_tag_colloquial_name(&conn, "TXXX:LOVE RATING", "Love").unwrap();
        assert!(rename.old_name_gone);
        // Before the cascade the rule names a tag that no longer exists.
        s.refresh(&f.db, Some(&by_rule)).unwrap();
        assert!(s.get(&f.db, &by_rule).unwrap().entries.is_empty());

        let mut update = s.rename_tag(&f.db, &rename.old_name, &rename.new_name).unwrap();
        update.updated.sort();
        assert_eq!(update.updated, vec![by_rule.clone(), by_sort.clone()]);
        assert!(update.failed.is_empty(), "{:?}", update.failed);

        // Rules follow, the SQL is regenerated and the cached result re-run.
        let detail = s.get(&f.db, &by_rule).unwrap();
        assert_eq!(detail.auto.as_ref().unwrap().rules[0].field, "Love");
        assert!(detail.sql.unwrap().contains("'Love'"));
        assert_eq!(detail.entries.iter().map(|e| e.track_id).collect::<Vec<_>>(), vec![Some(2)]);
        assert_eq!(s.get(&f.db, &by_sort).unwrap().auto.unwrap().sort.field, "Love");
        // Playlists that don't use the tag, and SQL mode, are left as written.
        assert_eq!(text(&unrelated), unrelated_before);
        assert_eq!(text(&sql_mode), sql_before);

        // Nothing to do for a same-name "rename".
        let update = s.rename_tag(&f.db, "Love", "Love").unwrap();
        assert!(update.updated.is_empty() && update.failed.is_empty());
    }
}
