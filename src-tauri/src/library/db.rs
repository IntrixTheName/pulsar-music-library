//! SQLite library database: connection setup, schema migrations, and queries.
//!
//! Every subsystem opens its own short-lived connection through [`Db::open`].
//! The database runs in WAL mode, so the scanner can write while the UI and
//! playback engine read without blocking each other.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;

use crate::config::ArtSource;
use crate::error::{AppError, AppResult};
use crate::library::favorites::FavoriteTag;
use crate::library::scanner::LyricsMeta;
use crate::library::tag_writer;
use crate::library::tags;

/// Current SQLite schema version, stored in `config.schema_version`.
/// - 2: `track_tags_val.allow_group` / `allow_sort` (Settings → Library → Tags).
/// - 3: `folder_art` table and the stable read-only views used by
///   auto-playlist SQL (`track_info`, `tag_values`, `tag_definitions`).
/// - 4: `track_lyrics_meta`: language and description of ID3v2 lyrics values.
/// - 5: `track_tags.custom`: how a value is stored (see [`NewTrack::custom`]),
///   and the same as the last column of the `tag_values` view.
/// - 6: `salvaged_date_added`: Date Added values Rebuild library recovered,
///   waiting for their files to be scanned.
pub const SCHEMA_VERSION: i64 = 6;

/// Pre-migration copies to keep (`library.db.before-v<N>`).
const SNAPSHOTS_KEPT: usize = 2;

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS config (
    config TEXT PRIMARY KEY,
    val    TEXT
);

CREATE TABLE IF NOT EXISTS tracks (
    id            INTEGER PRIMARY KEY,
    path          TEXT NOT NULL UNIQUE,
    file_size     INTEGER,
    format        TEXT,
    bitrate       INTEGER,
    duration_ms   INTEGER,
    art_hash      TEXT,
    date_added    INTEGER,
    date_modified INTEGER
);

CREATE TABLE IF NOT EXISTS track_tags_val (
    tag             TEXT PRIMARY KEY,
    colloquial_name TEXT
);

CREATE TABLE IF NOT EXISTS track_tags (
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    tag      TEXT NOT NULL REFERENCES track_tags_val(tag),
    idx      INTEGER NOT NULL DEFAULT 0,
    val      TEXT,
    PRIMARY KEY (track_id, tag, idx)
);

CREATE INDEX IF NOT EXISTS track_tags_tag_val ON track_tags (tag, val);
CREATE INDEX IF NOT EXISTS track_tags_val_colloquial ON track_tags_val (colloquial_name);

CREATE TABLE IF NOT EXISTS queue (
    position INTEGER PRIMARY KEY,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE
);
"#;

/// Whether a tag is offered in the library's "Group by" / "Sort by" pickers.
const SCHEMA_V2: &str = r#"
ALTER TABLE track_tags_val ADD COLUMN allow_group INTEGER NOT NULL DEFAULT 1;
ALTER TABLE track_tags_val ADD COLUMN allow_sort  INTEGER NOT NULL DEFAULT 1;
"#;

/// Folder artwork found next to tracks, and the stable views that
/// auto-playlist SQL queries. The views are a documented interface
/// (docs/playlists/sql-reference.md): add columns at the end, never rename.
const SCHEMA_V3: &str = r#"
CREATE TABLE IF NOT EXISTS folder_art (
    dir   TEXT PRIMARY KEY, -- folder, spelled as in tracks.path
    path  TEXT NOT NULL,    -- the image file used
    size  INTEGER NOT NULL,
    mtime INTEGER NOT NULL, -- ms, for change detection
    hash  TEXT NOT NULL     -- cache file name (see library::art)
);

CREATE VIEW IF NOT EXISTS track_info AS
SELECT id AS track_id,
       path,
       substr(path, length(rtrim(path, replace(replace(path, '\', ''), '/', ''))) + 1) AS file_name,
       format,
       bitrate,
       duration_ms,
       file_size,
       date_added,
       date_modified
FROM tracks;

CREATE VIEW IF NOT EXISTS tag_values AS
SELECT tt.track_id,
       COALESCE(v.colloquial_name, v.tag) AS tag_name,
       tt.tag AS tag_key,
       tt.idx AS value_index,
       tt.val AS value
FROM track_tags tt
JOIN track_tags_val v ON v.tag = tt.tag;

CREATE VIEW IF NOT EXISTS tag_definitions AS
SELECT tag AS tag_key,
       COALESCE(colloquial_name, tag) AS tag_name,
       allow_group,
       allow_sort
FROM track_tags_val;
"#;

/// The language and content description of ID3v2 lyrics values (`USLT`,
/// `SYLT`): one row per `track_tags` row that has them (same tag and idx).
const SCHEMA_V4: &str = r#"
CREATE TABLE IF NOT EXISTS track_lyrics_meta (
    track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    tag         TEXT NOT NULL,
    idx         INTEGER NOT NULL,
    language    TEXT NOT NULL,
    description TEXT NOT NULL,
    PRIMARY KEY (track_id, tag, idx)
);
"#;

/// Whether a value was stored as a custom tag (a `TXXX` frame, an MP4 `----`
/// field, a Vorbis or APE key outside the standard table). It is 0 until the
/// scan that follows this migration re-reads the file (scanner version 8).
const SCHEMA_V5: &str = r#"
ALTER TABLE track_tags ADD COLUMN custom INTEGER NOT NULL DEFAULT 0;

DROP VIEW IF EXISTS tag_values;
CREATE VIEW tag_values AS
SELECT tt.track_id,
       COALESCE(v.colloquial_name, v.tag) AS tag_name,
       tt.tag AS tag_key,
       tt.idx AS value_index,
       tt.val AS value,
       tt.custom AS custom
FROM track_tags tt
JOIN track_tags_val v ON v.tag = tt.tag;
"#;

/// Date Added can't be read from a file, so Rebuild library keeps what it could
/// recover here; [`write_track`] uses a row, then removes it, when that path is
/// scanned. A row can wait for a folder that is offline during the rebuild.
const SCHEMA_V6: &str = r#"
CREATE TABLE IF NOT EXISTS salvaged_date_added (
    path       TEXT PRIMARY KEY,
    date_added INTEGER NOT NULL
) WITHOUT ROWID;
"#;

/// Views auto-playlist SQL may read (see `playlists::sql`).
pub const PUBLIC_VIEWS: &[&str] = &["track_info", "tag_values", "tag_definitions"];

/// Colloquial names that are resolved into first-class [`TrackSummary`] fields.
const SUMMARY_FIELDS: &[&str] = &[
    "Title",
    "Artist",
    "Album",
    "Album Artist",
    "Genre",
    "Year",
    "Track Number",
    "Disc Number",
];

/// Separator used when displaying multi-value tags in a single field.
const MULTI_VALUE_SEPARATOR: &str = "; ";

/// Map a native tag key to its vanilla colloquial name (falls back to the key
/// itself). The defaults live in [`tags::DEFAULT_TAGS`].
pub fn colloquial_for(key: &str) -> &str {
    tags::lookup(key).map(|d| d.name).unwrap_or(key)
}

// ---------------------------------------------------------------------------
// Types shared with the frontend (mirrored in src/types/index.ts)
// ---------------------------------------------------------------------------

/// Flattened, display-ready view of a track. Multi-value tags are joined with
/// `"; "`; grouping by individual values uses [`get_tag_values`] instead.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSummary {
    pub id: i64,
    pub path: String,
    pub format: Option<String>,
    pub duration_ms: Option<i64>,
    pub bitrate: Option<i64>,
    pub date_added: Option<i64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<String>,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    /// The track number as written when it isn't a number (e.g. "A1");
    /// `track_no` is then `None`.
    pub track_text: Option<String>,
    /// The disc number as written when it isn't a number (e.g. "Disc A").
    pub disc_text: Option<String>,
    /// Artwork cache file name (see `library::art`), after applying the
    /// Settings → Library artwork source order.
    pub art: Option<String>,
    /// Marked as a favorite by the favorites tag (Settings → Library → Tags);
    /// always false while favorites are off.
    pub favorite: bool,
}

impl TrackSummary {
    /// Fold one (colloquial name, value) pair into the summary.
    pub fn apply_tag(&mut self, colloquial: &str, val: &str) {
        fn join(field: &mut Option<String>, val: &str) {
            match field {
                Some(existing) => {
                    existing.push_str(MULTI_VALUE_SEPARATOR);
                    existing.push_str(val);
                }
                None => *field = Some(val.to_string()),
            }
        }
        fn first(field: &mut Option<String>, val: &str) {
            if field.is_none() {
                *field = Some(val.to_string());
            }
        }
        match colloquial {
            "Title" => first(&mut self.title, val),
            "Artist" => join(&mut self.artist, val),
            "Album" => first(&mut self.album, val),
            "Album Artist" => join(&mut self.album_artist, val),
            "Genre" => join(&mut self.genre, val),
            "Year" => {
                if self.year.is_none() {
                    self.year = Some(normalize_year(val));
                }
            }
            "Track Number" => {
                if self.track_no.is_none() && self.track_text.is_none() {
                    (self.track_no, self.track_text) = parse_position(val);
                }
            }
            "Disc Number" => {
                if self.disc_no.is_none() && self.disc_text.is_none() {
                    (self.disc_no, self.disc_text) = parse_position(val);
                }
            }
            _ => {}
        }
    }
}

/// "2004-05-01" → "2004"; anything not starting with a 4-digit year is kept as-is.
fn normalize_year(val: &str) -> String {
    let digits: String = val.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() == 4 {
        digits
    } else {
        val.to_string()
    }
}

/// A track or disc number: "3/12" → (3, None), "07" → (7, None); anything
/// else is kept as text: "A1" → (None, "A1"), "2023 Final" → (None, "2023 Final").
fn parse_position(val: &str) -> (Option<i64>, Option<String>) {
    let val = val.trim();
    let number = val.split('/').next().unwrap_or("").trim();
    match number.parse::<i64>() {
        Ok(n) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => (Some(n), None),
        _ if val.is_empty() => (None, None),
        _ => (None, Some(val.to_string())),
    }
}

/// A track as read from disk by the scanner, ready to be written.
#[derive(Debug, Clone)]
pub struct NewTrack {
    pub path: String,
    pub file_size: i64,
    pub format: String,
    pub bitrate: Option<i64>,
    pub duration_ms: Option<i64>,
    pub mtime: i64,
    /// (native key, value) pairs in file order. Repeated keys = multi-value.
    pub tags: Vec<(String, String)>,
    /// Per entry of `tags`: stored as a custom tag. This records how the value
    /// is stored, not what it means, so `TXXX:REPLAYGAIN_TRACK_GAIN` is custom.
    /// One key can hold both kinds (`TXXX:USLT` beside a real `USLT`).
    pub custom: Vec<bool>,
    /// Language and description of ID3v2 lyrics values in `tags`.
    pub lyrics_meta: Vec<LyricsMeta>,
    /// Embedded picture, stored in the art cache (file name).
    pub art: Option<String>,
}

impl NewTrack {
    pub fn to_summary(&self, id: i64, date_added: Option<i64>, art: Option<String>) -> TrackSummary {
        let mut s = TrackSummary {
            id,
            path: self.path.clone(),
            format: Some(self.format.clone()),
            duration_ms: self.duration_ms,
            bitrate: self.bitrate,
            date_added,
            art,
            ..Default::default()
        };
        for (key, val) in &self.tags {
            s.apply_tag(colloquial_for(key), val);
        }
        s
    }
}

/// The folder a track lives in, spelled the way [`FolderArt`] rows key it.
pub fn track_dir(path: &str) -> &str {
    Path::new(path)
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("")
}

/// A track's artwork: the first available source in `sources` order.
pub fn effective_art(
    embedded: Option<&str>,
    folder: Option<&str>,
    sources: &[ArtSource],
) -> Option<String> {
    sources
        .iter()
        .find_map(|s| match s {
            ArtSource::Embedded => embedded,
            ArtSource::Folder => folder,
        })
        .map(str::to_string)
}

/// Existing track row, used by the scanner for change detection.
#[derive(Debug, Clone, Copy)]
pub struct ExistingTrack {
    pub id: i64,
    pub mtime: i64,
    pub file_size: i64,
}

// ---------------------------------------------------------------------------
// What can be wrong with the database
// ---------------------------------------------------------------------------

/// Decides what the UI offers: only damage is a reason to set the file aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DbProblemKind {
    /// Unreadable, or its contents don't fit the schema: offer Rebuild library.
    Damaged,
    /// Healthy, from a newer Pulsar: tell the user to update.
    Newer,
    /// Probably healthy, but can't be used now (locked, read-only, disk full):
    /// offer Try again, and never move it.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbProblem {
    pub kind: DbProblemKind,
    pub message: String,
}

impl DbProblem {
    pub fn from_error(error: &AppError) -> Self {
        Self { kind: problem_kind(error), message: error.to_string() }
    }
}

fn sqlite_code(error: &AppError) -> Option<rusqlite::ErrorCode> {
    match error {
        AppError::Db(rusqlite::Error::SqliteFailure(failure, _)) => Some(failure.code),
        _ => None,
    }
}

fn problem_kind(error: &AppError) -> DbProblemKind {
    use rusqlite::ErrorCode as Code;
    match error {
        AppError::DbTooNew(_) => DbProblemKind::Newer,
        AppError::Io(_) => DbProblemKind::Unavailable,
        _ => match sqlite_code(error) {
            Some(
                Code::DatabaseBusy
                | Code::DatabaseLocked
                | Code::ReadOnly
                | Code::CannotOpen
                | Code::PermissionDenied
                | Code::DiskFull
                | Code::SystemIoFailure
                | Code::OutOfMemory,
            ) => DbProblemKind::Unavailable,
            _ => DbProblemKind::Damaged,
        },
    }
}

/// Whether SQLite itself reported damage, so a failed query means more than
/// that one query failing.
pub fn is_corruption(error: &AppError) -> bool {
    matches!(
        sqlite_code(error),
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
    )
}

/// What [`Db::reset`] carried over from the old file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalvageCounts {
    /// Date Added values recovered, waiting for their files to be scanned.
    pub dates: usize,
    /// Tag keys with their names and Group/Sort switches.
    pub tags: usize,
}

/// What can be read from a database that is about to be set aside.
#[derive(Debug, Default)]
struct Salvage {
    dates: Vec<(String, i64)>,
    tags: Vec<(String, Option<String>, bool, bool)>,
}

impl Salvage {
    /// Read as much as `path` still gives. The rows before a damaged page are
    /// kept; nothing here can fail a rebuild. Read-only, so the file set aside
    /// stays exactly as it was found.
    fn read(path: &Path) -> Self {
        let mut salvage = Self::default();
        if !path.exists() {
            return salvage;
        }
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = match Connection::open_with_flags(path, flags) {
            Ok(conn) => conn,
            Err(e) => {
                log::warn!("rebuild: the old database can't be opened for salvage: {e}");
                return salvage;
            }
        };
        let latest = unix_now() + 86_400;
        let dates = read_rows(&conn, "SELECT path, date_added FROM tracks", |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
        });
        salvage.dates = dates
            .into_iter()
            .filter_map(|(path, date)| date.filter(|d| (1..=latest).contains(d)).map(|d| (path, d)))
            .collect();
        salvage.tags = read_rows(
            &conn,
            "SELECT tag, colloquial_name, allow_group, allow_sort FROM track_tags_val",
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        );
        salvage
    }

    fn apply(&self, db: &Db) -> AppResult<SalvageCounts> {
        let mut conn = db.open()?;
        let tx = conn.transaction()?;
        {
            let mut date = tx.prepare(
                "INSERT OR REPLACE INTO salvaged_date_added (path, date_added) VALUES (?1, ?2)",
            )?;
            for (path, date_added) in &self.dates {
                date.execute(params![path, date_added])?;
            }
            let mut tag = tx.prepare(
                "INSERT INTO track_tags_val (tag, colloquial_name, allow_group, allow_sort)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tag) DO UPDATE SET
                    colloquial_name = excluded.colloquial_name,
                    allow_group     = excluded.allow_group,
                    allow_sort      = excluded.allow_sort",
            )?;
            for (key, name, group, sort) in &self.tags {
                tag.execute(params![key, name, group, sort])?;
            }
        }
        tx.commit()?;
        Ok(SalvageCounts { dates: self.dates.len(), tags: self.tags.len() })
    }
}

/// Every row of `sql` up to the first error. A statement that can't even start
/// (table damaged, or missing from a newer schema) gives nothing.
fn read_rows<T>(
    conn: &Connection,
    sql: &str,
    row: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Vec<T> {
    let mut out = Vec::new();
    let mut stmt = match conn.prepare(sql) {
        Ok(stmt) => stmt,
        Err(e) => {
            log::warn!("rebuild: salvage stopped before \"{sql}\": {e}");
            return out;
        }
    };
    let rows = match stmt.query_map([], row) {
        Ok(rows) => rows,
        Err(e) => {
            log::warn!("rebuild: salvage stopped before \"{sql}\": {e}");
            return out;
        }
    };
    for item in rows {
        match item {
            Ok(item) => out.push(item),
            Err(e) => {
                log::warn!("rebuild: salvage stopped after {} row(s) of \"{sql}\": {e}", out.len());
                break;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Connection management
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Db {
    path: PathBuf,
}

impl Db {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Open a new connection with the standard pragmas applied.
    pub fn open(&self) -> AppResult<Connection> {
        let conn = Connection::open(&self.path)?;
        conn.busy_timeout(Duration::from_secs(10))?;
        // journal_mode returns a row, so it must be run as a query.
        conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;")?;
        Ok(conn)
    }

    /// Create/migrate the schema, after copying a database about to be migrated,
    /// and verify it can be read. [`DbProblem::from_error`] says what an error
    /// here means for the user. This is a quick look; [`Db::quick_check`] is the
    /// thorough one.
    pub fn initialize(&self) -> AppResult<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = self.open()?;
        if read_schema_version(&conn)?.is_some_and(|v| (1..SCHEMA_VERSION).contains(&v)) {
            self.snapshot_before_migration(&conn)?;
        }
        migrate(&mut conn)?;
        conn.query_row(
            "SELECT (SELECT COUNT(*) FROM tracks)
                  + (SELECT COUNT(*) FROM track_tags_val)
                  + (SELECT COUNT(*) FROM queue)",
            [],
            |r| r.get::<_, i64>(0),
        )?;
        Ok(())
    }

    /// Check every page of the database, which [`Db::initialize`] doesn't. Takes
    /// about half a second per 100,000 tracks, so it runs off the UI's path.
    /// Damage comes back as an error [`is_corruption`] recognizes.
    pub fn quick_check(&self) -> AppResult<()> {
        let conn = self.open()?;
        let result: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if result == "ok" {
            return Ok(());
        }
        Err(AppError::Db(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
            Some(result),
        )))
    }

    /// `library.db<suffix>`.
    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut path = self.path.clone().into_os_string();
        path.push(suffix);
        PathBuf::from(path)
    }

    /// Copy the database to `library.db.before-v<SCHEMA_VERSION>`, for a faulty
    /// migration or going back to an older build. The copy has to succeed: a
    /// database is never migrated without one.
    fn snapshot_before_migration(&self, conn: &Connection) -> AppResult<()> {
        let target = self.sibling(&format!(".before-v{SCHEMA_VERSION}"));
        let tmp = self.sibling(&format!(".before-v{SCHEMA_VERSION}.tmp"));
        let _ = std::fs::remove_file(&tmp);
        let Some(tmp_text) = tmp.to_str() else {
            return Err(AppError::Other(format!("the path {} is not valid UTF-8", tmp.display())));
        };
        conn.execute("VACUUM INTO ?1", [tmp_text])?;
        std::fs::rename(&tmp, &target)?;
        log::info!("library database copied to {} before migrating", target.display());
        self.prune_snapshots();
        Ok(())
    }

    /// Remove all but the newest [`SNAPSHOTS_KEPT`] pre-migration copies.
    fn prune_snapshots(&self) {
        let (Some(dir), Some(name)) = (self.path.parent(), self.path.file_name().and_then(|n| n.to_str())) else {
            return;
        };
        let prefix = format!("{name}.before-v");
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut snapshots: Vec<(i64, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let file_name = entry.file_name();
                let version = file_name.to_str()?.strip_prefix(&prefix)?.parse().ok()?;
                Some((version, entry.path()))
            })
            .collect();
        snapshots.sort_by_key(|s| std::cmp::Reverse(s.0));
        for (_, old) in snapshots.into_iter().skip(SNAPSHOTS_KEPT) {
            if let Err(e) = std::fs::remove_file(&old) {
                log::warn!("could not remove the old database copy {}: {e}", old.display());
            }
        }
    }

    /// Move the database aside as `library.db.<label>-<timestamp>` (never deleted)
    /// and create a fresh one, carrying over what the old file still gives:
    /// Date Added, tag names and Group/Sort switches.
    pub fn reset(&self, label: &str) -> AppResult<SalvageCounts> {
        // Before the move: the old -wal only counts under its original name.
        let salvage = Salvage::read(&self.path);
        let stamp = unix_now();
        for suffix in ["", "-wal", "-shm"] {
            let src = self.sibling(suffix);
            if src.exists() {
                let mut dst = src.clone().into_os_string();
                dst.push(format!(".{label}-{stamp}"));
                std::fs::rename(&src, PathBuf::from(dst))?;
            }
        }
        self.initialize()?;
        // The rebuild is what the user asked for; losing the extras doesn't stop it.
        Ok(salvage.apply(self).unwrap_or_else(|e| {
            log::warn!("rebuild: could not carry over recovered data: {e}");
            SalvageCounts::default()
        }))
    }
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Migrations
// ---------------------------------------------------------------------------

fn read_schema_version(conn: &Connection) -> AppResult<Option<i64>> {
    let has_config: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'config')",
        [],
        |r| r.get(0),
    )?;
    if !has_config {
        return Ok(None);
    }
    let val: Option<String> = conn
        .query_row(
            "SELECT val FROM config WHERE config = 'schema_version'",
            [],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();
    Ok(val.and_then(|v| v.parse().ok()))
}

fn migrate(conn: &mut Connection) -> AppResult<()> {
    let version = match read_schema_version(conn)? {
        Some(v) => v,
        None => {
            // Fresh database. One with tables but no version row fails at the
            // first ALTER TABLE below and is reported as damaged.
            log::info!("library database has no schema version; initializing as v{SCHEMA_VERSION}");
            0
        }
    };
    if version > SCHEMA_VERSION {
        return Err(AppError::DbTooNew(format!(
            "library database schema v{version} is newer than this build supports (v{SCHEMA_VERSION})"
        )));
    }

    let tx = conn.transaction()?;
    if version < 1 {
        tx.execute_batch(SCHEMA_V1)?;
    }
    if version < 2 {
        tx.execute_batch(SCHEMA_V2)?;
        // Nobody could have customized the flags yet: apply the defaults.
        let mut stmt = tx.prepare(
            "UPDATE track_tags_val SET allow_group = ?2, allow_sort = ?3 WHERE tag = ?1",
        )?;
        for (tag, def) in tags::all_keys() {
            stmt.execute(params![tag, def.allow_group, def.allow_sort])?;
        }
    }
    if version < 3 {
        tx.execute_batch(SCHEMA_V3)?;
    }
    if version < 4 {
        tx.execute_batch(SCHEMA_V4)?;
    }
    if version < 5 {
        tx.execute_batch(SCHEMA_V5)?;
    }
    if version < 6 {
        tx.execute_batch(SCHEMA_V6)?;
    }
    // Future: `if version < 7 { tx.execute_batch(SCHEMA_V7)?; }`

    seed_default_tags(&tx)?;
    tx.execute(
        "INSERT INTO config (config, val) VALUES ('schema_version', ?1)
         ON CONFLICT(config) DO UPDATE SET val = excluded.val",
        [SCHEMA_VERSION.to_string()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Insert the vanilla tag definitions ([`tags::DEFAULT_TAGS`]) that are missing.
///
/// A key the scanner found before it was added to the defaults was named after
/// itself and allowed in both pickers; it adopts the vanilla name (and flags,
/// if they are still at their initial value) unless the user renamed it since.
fn seed_default_tags(tx: &Transaction<'_>) -> AppResult<()> {
    let mut insert = tx.prepare(
        "INSERT OR IGNORE INTO track_tags_val (tag, colloquial_name, allow_group, allow_sort)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut adopt = tx.prepare(
        "UPDATE track_tags_val SET
             colloquial_name = ?2,
             allow_group = CASE WHEN allow_group AND allow_sort THEN ?3 ELSE allow_group END,
             allow_sort  = CASE WHEN allow_group AND allow_sort THEN ?4 ELSE allow_sort END
         WHERE tag = ?1 AND colloquial_name IS tag AND tag <> ?2",
    )?;
    for (tag, def) in tags::all_keys() {
        let row = params![tag, def.name, def.allow_group, def.allow_sort];
        insert.execute(row)?;
        adopt.execute(row)?;
    }
    Ok(())
}

/// "Force rescan": delete every track, tag value and tag definition (custom
/// names and flags included) and restore the vanilla definitions, so the next
/// scan behaves like a first-time scan. The internal `config` table is kept.
pub fn purge_library(conn: &mut Connection) -> AppResult<()> {
    let tx = conn.transaction()?;
    tx.execute_batch(
        "DELETE FROM queue;
         DELETE FROM track_lyrics_meta;
         DELETE FROM track_tags;
         DELETE FROM tracks;
         DELETE FROM track_tags_val;
         DELETE FROM folder_art;
         DELETE FROM salvaged_date_added;",
    )?;
    seed_default_tags(&tx)?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Internal key/value state (`config` table)
// ---------------------------------------------------------------------------

pub fn get_meta(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row("SELECT val FROM config WHERE config = ?1", [key], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten())
}

pub fn set_meta(conn: &Connection, key: &str, val: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO config (config, val) VALUES (?1, ?2)
         ON CONFLICT(config) DO UPDATE SET val = excluded.val",
        params![key, val],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Scanner queries
// ---------------------------------------------------------------------------

pub fn load_track_index(conn: &Connection) -> AppResult<HashMap<String, ExistingTrack>> {
    let mut stmt =
        conn.prepare("SELECT id, path, COALESCE(date_modified, 0), COALESCE(file_size, 0) FROM tracks")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(1)?,
            ExistingTrack {
                id: r.get(0)?,
                mtime: r.get(2)?,
                file_size: r.get(3)?,
            },
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (path, t) = row?;
        map.insert(path, t);
    }
    Ok(map)
}

/// Insert or update a track and replace its tags. Returns (id, date_added).
/// A new track gets the Date Added Rebuild library recovered for its path, if
/// any, else `now`.
pub fn write_track(tx: &Transaction<'_>, track: &NewTrack, now: i64) -> AppResult<(i64, i64)> {
    let (id, date_added): (i64, i64) = tx
        .prepare_cached(
            "INSERT INTO tracks (path, file_size, format, bitrate, duration_ms, date_added, date_modified, art_hash)
             VALUES (?1, ?2, ?3, ?4, ?5,
                     COALESCE((SELECT date_added FROM salvaged_date_added WHERE path = ?1), ?6),
                     ?7, ?8)
             ON CONFLICT(path) DO UPDATE SET
                file_size     = excluded.file_size,
                format        = excluded.format,
                bitrate       = excluded.bitrate,
                duration_ms   = excluded.duration_ms,
                date_modified = excluded.date_modified,
                art_hash      = excluded.art_hash
             RETURNING id, COALESCE(date_added, 0)",
        )?
        .query_row(
            params![
                track.path,
                track.file_size,
                track.format,
                track.bitrate,
                track.duration_ms,
                now,
                track.mtime,
                track.art
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
    tx.prepare_cached("DELETE FROM salvaged_date_added WHERE path = ?1")?
        .execute([&track.path])?;

    tx.prepare_cached("DELETE FROM track_tags WHERE track_id = ?1")?
        .execute([id])?;

    let mut ensure_tag = tx.prepare_cached(
        "INSERT OR IGNORE INTO track_tags_val (tag, colloquial_name) VALUES (?1, ?1)",
    )?;
    let mut insert_tag = tx.prepare_cached(
        "INSERT OR REPLACE INTO track_tags (track_id, tag, idx, val, custom) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut counters: HashMap<&str, i64> = HashMap::new();
    for (i, (key, val)) in track.tags.iter().enumerate() {
        ensure_tag.execute([key])?;
        let idx = counters.entry(key.as_str()).or_insert(0);
        let custom = track.custom.get(i).copied().unwrap_or(false);
        insert_tag.execute(params![id, key, *idx, val, custom])?;
        *idx += 1;
    }

    tx.prepare_cached("DELETE FROM track_lyrics_meta WHERE track_id = ?1")?
        .execute([id])?;
    let mut insert_meta = tx.prepare_cached(
        "INSERT OR REPLACE INTO track_lyrics_meta (track_id, tag, idx, language, description)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for m in &track.lyrics_meta {
        insert_meta.execute(params![id, m.key, m.index as i64, m.language, m.description])?;
    }
    Ok((id, date_added))
}

/// Language and description of the lyrics values of `ids`:
/// (track id, tag, idx) → (language, description).
pub fn get_lyrics_meta(conn: &Connection, ids: &[i64]) -> AppResult<HashMap<(i64, String, i64), (String, String)>> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut stmt = conn.prepare(&format!(
            "SELECT track_id, tag, idx, language, description FROM track_lyrics_meta WHERE track_id IN ({placeholders})"
        ))?;
        let mut rows = stmt.query(rusqlite::params_from_iter(chunk.iter()))?;
        while let Some(r) = rows.next()? {
            out.insert((r.get(0)?, r.get(1)?, r.get(2)?), (r.get(3)?, r.get(4)?));
        }
    }
    Ok(out)
}

/// A track's file was found at a new path: everything else about it stays.
pub fn set_track_path(tx: &Transaction<'_>, id: i64, path: &str) -> AppResult<()> {
    tx.execute("UPDATE tracks SET path = ?2 WHERE id = ?1", rusqlite::params![id, path])?;
    Ok(())
}

/// The track stored at exactly this path.
pub fn track_id_at(conn: &Connection, path: &str) -> AppResult<Option<i64>> {
    Ok(conn.query_row("SELECT id FROM tracks WHERE path = ?1", [path], |r| r.get(0)).optional()?)
}

pub fn delete_tracks(tx: &Transaction<'_>, ids: &[i64]) -> AppResult<()> {
    let mut stmt = tx.prepare_cached("DELETE FROM tracks WHERE id = ?1")?;
    for id in ids {
        stmt.execute([id])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Browser queries
// ---------------------------------------------------------------------------

fn summary_fields_sql() -> String {
    SUMMARY_FIELDS
        .iter()
        .map(|f| format!("'{}'", f.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// All tracks as display-ready summaries, ordered by id. `art_sources` is
/// the artwork preference order (Settings → Library).
pub fn get_track_summaries(conn: &Connection, art_sources: &[ArtSource]) -> AppResult<Vec<TrackSummary>> {
    let folder_art = folder_art_hashes(conn)?;
    let mut tracks: Vec<TrackSummary> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, path, format, duration_ms, bitrate, date_added, art_hash FROM tracks ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            let path: String = r.get(1)?;
            let embedded: Option<String> = r.get(6)?;
            let folder = folder_art.get(track_dir(&path)).map(String::as_str);
            Ok(TrackSummary {
                id: r.get(0)?,
                art: effective_art(embedded.as_deref(), folder, art_sources),
                path,
                format: r.get(2)?,
                duration_ms: r.get(3)?,
                bitrate: r.get(4)?,
                date_added: r.get(5)?,
                ..Default::default()
            })
        })?;
        for row in rows {
            let t = row?;
            index.insert(t.id, tracks.len());
            tracks.push(t);
        }
    }

    let sql = format!(
        "SELECT tt.track_id, v.colloquial_name, tt.val
         FROM track_tags tt
         JOIN track_tags_val v ON v.tag = tt.tag
         WHERE v.colloquial_name IN ({}) AND tt.val IS NOT NULL
         ORDER BY tt.track_id, tt.tag, tt.idx",
        summary_fields_sql()
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let track_id: i64 = row.get(0)?;
        let name: String = row.get(1)?;
        let val: String = row.get(2)?;
        if let Some(&i) = index.get(&track_id) {
            tracks[i].apply_tag(&name, &val);
        }
    }
    Ok(tracks)
}

/// Set [`TrackSummary::favorite`] on `tracks` from the favorites tag.
pub fn mark_favorites(conn: &Connection, tracks: &mut [TrackSummary], favorite: Option<&FavoriteTag>) -> AppResult<()> {
    let Some(favorite) = favorite else {
        return Ok(());
    };
    // Prefilter in SQL (exact value; the key itself or any MP4 freeform key),
    // then match the field name like everywhere else.
    let mut stmt = conn.prepare(
        "SELECT DISTINCT track_id, tag FROM track_tags
         WHERE val = ?1 AND (UPPER(tag) = UPPER(?2) OR tag LIKE '----:%')",
    )?;
    let mut rows = stmt.query(params![favorite.value, favorite.field])?;
    let mut ids = std::collections::HashSet::new();
    while let Some(row) = rows.next()? {
        let tag: String = row.get(1)?;
        if favorite.matches_key(&tag) {
            ids.insert(row.get::<_, i64>(0)?);
        }
    }
    for t in tracks.iter_mut() {
        t.favorite = ids.contains(&t.id);
    }
    Ok(())
}

/// What the tag writer needs to know about a track's file.
#[derive(Debug, Clone)]
pub struct TrackFile {
    pub path: String,
    pub format: String,
    /// File mtime (ms) and size the library last read the file at.
    pub mtime: i64,
    pub file_size: i64,
    /// Embedded artwork cache name (unchanged by tag writes).
    pub art_hash: Option<String>,
}

pub fn get_track_file(conn: &Connection, id: i64) -> AppResult<Option<TrackFile>> {
    Ok(conn
        .query_row(
            "SELECT path, COALESCE(format, ''), COALESCE(date_modified, 0), COALESCE(file_size, 0), art_hash
             FROM tracks WHERE id = ?1",
            [id],
            |r| {
                Ok(TrackFile {
                    path: r.get(0)?,
                    format: r.get(1)?,
                    mtime: r.get(2)?,
                    file_size: r.get(3)?,
                    art_hash: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// A track's (native key, value) pairs in file order, as the scanner stored them.
pub fn get_track_tags(conn: &Connection, id: i64) -> AppResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT tag, COALESCE(val, '') FROM track_tags WHERE track_id = ?1 ORDER BY tag, idx",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A single track summary (used for now-playing metadata).
pub fn get_track_summary(
    conn: &Connection,
    id: i64,
    art_sources: &[ArtSource],
) -> AppResult<Option<TrackSummary>> {
    let base = conn
        .query_row(
            "SELECT id, path, format, duration_ms, bitrate, date_added, art_hash FROM tracks WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    TrackSummary {
                        id: r.get(0)?,
                        path: r.get(1)?,
                        format: r.get(2)?,
                        duration_ms: r.get(3)?,
                        bitrate: r.get(4)?,
                        date_added: r.get(5)?,
                        ..Default::default()
                    },
                    r.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((mut summary, embedded)) = base else {
        return Ok(None);
    };
    let folder: Option<String> = conn
        .query_row(
            "SELECT hash FROM folder_art WHERE dir = ?1",
            [track_dir(&summary.path)],
            |r| r.get(0),
        )
        .optional()?;
    summary.art = effective_art(embedded.as_deref(), folder.as_deref(), art_sources);
    let sql = format!(
        "SELECT v.colloquial_name, tt.val
         FROM track_tags tt
         JOIN track_tags_val v ON v.tag = tt.tag
         WHERE tt.track_id = ?1 AND v.colloquial_name IN ({}) AND tt.val IS NOT NULL
         ORDER BY tt.tag, tt.idx",
        summary_fields_sql()
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let val: String = row.get(1)?;
        summary.apply_tag(&name, &val);
    }
    Ok(Some(summary))
}

// ---------------------------------------------------------------------------
// Artwork
// ---------------------------------------------------------------------------

/// A `folder_art` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderArt {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    pub hash: String,
}

/// Every `folder_art` row, keyed by folder.
pub fn load_folder_art(conn: &Connection) -> AppResult<HashMap<String, FolderArt>> {
    let mut stmt = conn.prepare("SELECT dir, path, size, mtime, hash FROM folder_art")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            FolderArt {
                path: r.get(1)?,
                size: r.get(2)?,
                mtime: r.get(3)?,
                hash: r.get(4)?,
            },
        ))
    })?;
    Ok(rows.collect::<Result<HashMap<_, _>, _>>()?)
}

/// Folder → artwork cache file name.
fn folder_art_hashes(conn: &Connection) -> AppResult<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT dir, hash FROM folder_art")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<HashMap<_, _>, _>>()?)
}

pub fn set_folder_art(conn: &Connection, dir: &str, art: &FolderArt) -> AppResult<()> {
    conn.execute(
        "INSERT INTO folder_art (dir, path, size, mtime, hash) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(dir) DO UPDATE SET
             path = excluded.path, size = excluded.size, mtime = excluded.mtime, hash = excluded.hash",
        params![dir, art.path, art.size, art.mtime, art.hash],
    )?;
    Ok(())
}

pub fn delete_folder_art(conn: &Connection, dir: &str) -> AppResult<()> {
    conn.execute("DELETE FROM folder_art WHERE dir = ?1", [dir])?;
    Ok(())
}

/// Every artwork cache file the library still uses.
pub fn referenced_art(conn: &Connection) -> AppResult<std::collections::HashSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT art_hash FROM tracks WHERE art_hash IS NOT NULL
         UNION SELECT hash FROM folder_art",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---------------------------------------------------------------------------
// Playback helpers
// ---------------------------------------------------------------------------

/// ReplayGain-related tag values of a track as (upper-case key, value). The
/// keys are native keys, so renaming the tags in Settings → Library → Tags doesn't
/// matter; MP4 freeform keys keep their `----:COM.APPLE.ITUNES:` prefix.
pub fn get_replaygain_tags(conn: &Connection, id: i64) -> AppResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT UPPER(tag), val FROM track_tags
         WHERE track_id = ?1 AND val IS NOT NULL
           AND (UPPER(tag) LIKE '%REPLAYGAIN\\_%' ESCAPE '\\'
                OR UPPER(tag) IN ('R128_TRACK_GAIN', 'R128_ALBUM_GAIN'))
         ORDER BY tag, idx",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What tells a track's album apart from others, like the Albums view does:
/// (album artist, album), or for tracks without an album artist (folder,
/// album), so a compilation whose tracks only carry their own artists stays
/// one album.
pub fn get_album_identity(conn: &Connection, id: i64) -> AppResult<Option<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT v.colloquial_name, tt.val FROM track_tags tt
         JOIN track_tags_val v ON v.tag = tt.tag
         WHERE tt.track_id = ?1 AND v.colloquial_name IN ('Album', 'Album Artist', 'Artist')
           AND tt.val IS NOT NULL AND tt.val <> ''
         ORDER BY tt.tag, tt.idx",
    )?;
    let mut summary = TrackSummary::default();
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let val: String = row.get(1)?;
        summary.apply_tag(&name, &val);
    }
    let Some(album) = summary.album else {
        return Ok(None);
    };
    if let Some(artist) = summary.album_artist {
        return Ok(Some((format!("artist:{artist}"), album)));
    }
    let path: Option<String> = conn
        .query_row("SELECT path FROM tracks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    let folder = path
        .as_deref()
        .and_then(|p| Path::new(p).parent())
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Some((format!("folder:{folder}"), album)))
}

/// Path and duration of a track (used by the playback engine).
pub fn get_track_path(conn: &Connection, id: i64) -> AppResult<Option<(String, Option<i64>)>> {
    Ok(conn
        .query_row(
            "SELECT path, duration_ms FROM tracks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// One colloquial tag name, for the "Group by" / "Sort by" pickers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagName {
    pub name: String,
    /// At least one track has a value for this name.
    pub in_library: bool,
    pub allow_group: bool,
    pub allow_sort: bool,
}

/// Every colloquial tag name (keys sharing a name are merged), sorted A–Z.
/// A name is allowed in a picker if any of its keys is.
pub fn get_tag_names(conn: &Connection) -> AppResult<Vec<TagName>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(v.colloquial_name, v.tag) AS name,
                MAX(EXISTS (SELECT 1 FROM track_tags tt WHERE tt.tag = v.tag)),
                MAX(v.allow_group),
                MAX(v.allow_sort)
         FROM track_tags_val v
         GROUP BY name
         ORDER BY name COLLATE NOCASE",
    )?;
    let names = stmt
        .query_map([], |r| {
            Ok(TagName {
                name: r.get(0)?,
                in_library: r.get(1)?,
                allow_group: r.get(2)?,
                allow_sort: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

/// One `(track id, value)` pair per track that has a value for a colloquial
/// tag name. Multi-value tags are joined with `"; "` in file order, exactly
/// like the display fields of [`TrackSummary`]. Used for sorting by any tag.
pub fn get_tag_display_values(conn: &Connection, colloquial: &str) -> AppResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT tt.track_id, tt.val
         FROM track_tags tt
         JOIN track_tags_val v ON v.tag = tt.tag
         WHERE COALESCE(v.colloquial_name, v.tag) = ?1 AND tt.val IS NOT NULL AND tt.val <> ''
         ORDER BY tt.track_id, tt.tag, tt.idx",
    )?;
    let mut rows = stmt.query([colloquial])?;
    let mut out: Vec<(i64, String)> = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let val: String = row.get(1)?;
        match out.last_mut() {
            Some((last, joined)) if *last == id => {
                joined.push_str(MULTI_VALUE_SEPARATOR);
                joined.push_str(&val);
            }
            _ => out.push((id, val)),
        }
    }
    Ok(out)
}

/// Every (track id, value) pair for a colloquial tag name. A track appears once
/// per value, so multi-value tags place the track in several groups.
pub fn get_tag_values(conn: &Connection, colloquial: &str) -> AppResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT tt.track_id, tt.val
         FROM track_tags tt
         JOIN track_tags_val v ON v.tag = tt.tag
         WHERE COALESCE(v.colloquial_name, v.tag) = ?1 AND tt.val IS NOT NULL AND tt.val <> ''",
    )?;
    let values = stmt
        .query_map([colloquial], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(values)
}

// ---------------------------------------------------------------------------
// Tag definitions (Settings → Library → Tags)
// ---------------------------------------------------------------------------

/// One `track_tags_val` row, as shown in the Settings → Library → Tags table.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDefinition {
    /// Native key as stored in files (e.g. "TPE1", "ARTIST", a TXXX description).
    pub tag: String,
    pub colloquial_name: String,
    /// What a blank name resets to: the [`tags::DEFAULT_TAGS`] name, else the key itself.
    pub default_name: String,
    /// Feeds a first-class [`TrackSummary`] field (Title, Artist, …). Renaming
    /// it would empty that column, so it can't be changed.
    pub locked: bool,
    pub track_count: i64,
    /// The most common value (truncated), so cryptic keys can be identified.
    pub sample: Option<String>,
    /// Offered in the "Group by" picker.
    pub allow_group: bool,
    /// Offered in the "Sort by" picker.
    pub allow_sort: bool,
    /// A custom field Pulsar can write (e.g. as the favorites tag); standard
    /// fields like Title never are.
    pub writable: bool,
}

/// Longest sample value sent to the UI, in characters.
const TAG_SAMPLE_CHARS: i64 = 120;

/// Longest accepted colloquial name, in characters.
const MAX_COLLOQUIAL_CHARS: usize = 100;

fn is_locked_tag(tag: &str) -> bool {
    SUMMARY_FIELDS.contains(&colloquial_for(tag))
}

/// Every known tag key with its colloquial name and usage, sorted by name.
pub fn get_tag_definitions(conn: &Connection) -> AppResult<Vec<TagDefinition>> {
    let mut stmt = conn.prepare(
        "SELECT v.tag,
                COALESCE(v.colloquial_name, v.tag) AS name,
                COALESCE(u.tracks, 0),
                (SELECT substr(tt.val, 1, ?1) FROM track_tags tt
                  WHERE tt.tag = v.tag AND tt.val <> ''
                  GROUP BY tt.val ORDER BY COUNT(*) DESC, tt.val LIMIT 1),
                v.allow_group,
                v.allow_sort
         FROM track_tags_val v
         LEFT JOIN (SELECT tag, COUNT(DISTINCT track_id) AS tracks
                      FROM track_tags GROUP BY tag) u ON u.tag = v.tag
         ORDER BY name COLLATE NOCASE, v.tag",
    )?;
    let rows = stmt.query_map([TAG_SAMPLE_CHARS], |r| {
        let tag: String = r.get(0)?;
        Ok(TagDefinition {
            writable: tag_writer::validate_field_name(tag_writer::field_name(&tag)).is_ok(),
            default_name: colloquial_for(&tag).to_string(),
            locked: is_locked_tag(&tag),
            colloquial_name: r.get(1)?,
            track_count: r.get(2)?,
            sample: r.get(3)?,
            allow_group: r.get(4)?,
            allow_sort: r.get(5)?,
            tag,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// What [`set_tag_colloquial_name`] changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRename {
    pub old_name: String,
    pub new_name: String,
    /// No key uses `old_name` any more, so saved references to it (settings,
    /// auto-playlist rules) should follow the rename. False when other keys
    /// still share the old name (a split) or the name didn't change.
    pub old_name_gone: bool,
}

/// Set the colloquial name of a native tag key. A blank name restores the default.
/// Keys sharing a colloquial name are merged for grouping and display.
pub fn set_tag_colloquial_name(conn: &Connection, tag: &str, name: &str) -> AppResult<TagRename> {
    let default = colloquial_for(tag);
    let name = match name.trim() {
        "" => default,
        n => n,
    };
    if name.chars().count() > MAX_COLLOQUIAL_CHARS {
        return Err(AppError::Other(format!(
            "tag names are limited to {MAX_COLLOQUIAL_CHARS} characters"
        )));
    }
    if is_locked_tag(tag) && name != default {
        return Err(AppError::Other(format!(
            "\"{tag}\" supplies the {default} column and can't be renamed"
        )));
    }
    let tx = conn.unchecked_transaction()?;
    let old_name: Option<String> = tx
        .query_row(
            "SELECT COALESCE(colloquial_name, tag) FROM track_tags_val WHERE tag = ?1",
            [tag],
            |r| r.get(0),
        )
        .optional()?;
    let Some(old_name) = old_name else {
        return Err(AppError::Other(format!("unknown tag \"{tag}\"")));
    };
    // Joining a name that other keys already use adopts that name's flags,
    // so the merged tag stays consistently allowed or hidden in the pickers.
    tx.execute(
        "UPDATE track_tags_val SET
             colloquial_name = ?2,
             allow_group = COALESCE((SELECT MAX(o.allow_group) FROM track_tags_val o
                                      WHERE o.colloquial_name = ?2 AND o.tag <> ?1), allow_group),
             allow_sort  = COALESCE((SELECT MAX(o.allow_sort) FROM track_tags_val o
                                      WHERE o.colloquial_name = ?2 AND o.tag <> ?1), allow_sort)
         WHERE tag = ?1",
        params![tag, name],
    )?;
    let old_name_gone = old_name != name
        && !tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM track_tags_val WHERE COALESCE(colloquial_name, tag) = ?1)",
                [&old_name],
                |r| r.get::<_, bool>(0),
            )?;
    tx.commit()?;
    Ok(TagRename { old_name, new_name: name.to_string(), old_name_gone })
}

/// Set whether a tag is offered in the "Group by" / "Sort by" pickers. The
/// pickers list colloquial names, so every key sharing `tag`'s name changes.
pub fn set_tag_flags(conn: &Connection, tag: &str, allow_group: bool, allow_sort: bool) -> AppResult<()> {
    let changed = conn.execute(
        "UPDATE track_tags_val SET allow_group = ?2, allow_sort = ?3
         WHERE colloquial_name = (SELECT colloquial_name FROM track_tags_val WHERE tag = ?1)
            OR tag = ?1",
        params![tag, allow_group, allow_sort],
    )?;
    if changed == 0 {
        return Err(AppError::Other(format!("unknown tag \"{tag}\"")));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Paths (playlists)
// ---------------------------------------------------------------------------

/// Resolves file paths to track ids: exact spelling first, then (on
/// case-insensitive file systems) ignoring case.
pub struct PathIndex {
    exact: HashMap<String, i64>,
    folded: HashMap<String, i64>,
}

impl PathIndex {
    pub fn load(conn: &Connection) -> AppResult<Self> {
        let mut stmt = conn.prepare("SELECT id, path FROM tracks")?;
        let mut exact = HashMap::new();
        let mut folded = HashMap::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let path: String = row.get(1)?;
            if cfg!(any(target_os = "windows", target_os = "macos")) {
                folded.insert(path.to_lowercase(), id);
            }
            exact.insert(path, id);
        }
        Ok(Self { exact, folded })
    }

    pub fn resolve(&self, path: &str) -> Option<i64> {
        self.exact
            .get(path)
            .or_else(|| self.folded.get(&path.to_lowercase()))
            .copied()
    }
}

/// Paths of the given tracks (missing ids are left out of the map).
pub fn get_track_paths(conn: &Connection, ids: &[i64]) -> AppResult<HashMap<i64, String>> {
    let mut stmt = conn.prepare_cached("SELECT path FROM tracks WHERE id = ?1")?;
    let mut out = HashMap::new();
    for &id in ids {
        if out.contains_key(&id) {
            continue;
        }
        if let Some(path) = stmt.query_row([id], |r| r.get::<_, String>(0)).optional()? {
            out.insert(id, path);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Queue persistence
// ---------------------------------------------------------------------------

pub const META_QUEUE_INDEX: &str = "queue.current_index";
pub const META_QUEUE_POSITION_MS: &str = "queue.position_ms";
/// Tag-reader version the library was last fully scanned with (see scanner).
pub const META_SCANNER_VERSION: &str = "scanner.version";

pub fn load_queue(conn: &Connection) -> AppResult<Vec<i64>> {
    let mut stmt = conn.prepare("SELECT track_id FROM queue ORDER BY position")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids)
}

pub fn save_queue(conn: &mut Connection, ids: &[i64]) -> AppResult<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM queue", [])?;
    {
        // Skip ids whose track no longer exists rather than failing the FK check.
        let mut stmt = tx.prepare(
            "INSERT INTO queue (position, track_id)
             SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM tracks WHERE id = ?2)",
        )?;
        for (pos, id) in ids.iter().enumerate() {
            stmt.execute(params![pos as i64, id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        conn
    }

    fn name_of(conn: &Connection, tag: &str) -> String {
        conn.query_row(
            "SELECT colloquial_name FROM track_tags_val WHERE tag = ?1",
            [tag],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn track_and_disc_numbers_keep_text() {
        assert_eq!(parse_position("3/12"), (Some(3), None));
        assert_eq!(parse_position(" 07 "), (Some(7), None));
        assert_eq!(parse_position("A1"), (None, Some("A1".into())));
        assert_eq!(parse_position("2023 Final"), (None, Some("2023 Final".into())));
        assert_eq!(parse_position("A1"), (None, Some("A1".into())));
        assert_eq!(parse_position(""), (None, None));

        let mut s = TrackSummary::default();
        s.apply_tag("Track Number", "A1");
        s.apply_tag("Track Number", "4");
        assert_eq!((s.track_no, s.track_text.as_deref()), (None, Some("A1")));
    }

    #[test]
    fn album_identity_without_album_artist_uses_the_folder() {
        let conn = test_db();
        let add = |path: &str, tags: &[(&str, &str)]| -> i64 {
            conn.execute(
                "INSERT INTO tracks (path, file_size, format, date_modified, date_added) VALUES (?1, 0, 'mp3', 0, 0)",
                [path],
            )
            .unwrap();
            let id = conn.last_insert_rowid();
            for (i, (k, v)) in tags.iter().enumerate() {
                conn.execute(
                    "INSERT INTO track_tags (track_id, tag, idx, val) VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![id, k, i as i64, v],
                )
                .unwrap();
            }
            id
        };
        let a = add("/m/Summer/a.mp3", &[("TALB", "Summer"), ("TPE1", "A")]);
        let b = add("/m/Summer/b.mp3", &[("TALB", "Summer"), ("TPE1", "B")]);
        let c = add("/m/Other/c.mp3", &[("TALB", "Summer"), ("TPE1", "A")]);
        let d = add("/m/X/d.mp3", &[("TALB", "Hits"), ("TPE2", "VA"), ("TPE1", "A")]);
        let e = add("/m/Y/e.mp3", &[("TALB", "Hits"), ("TPE2", "VA"), ("TPE1", "B")]);
        let id = |t| get_album_identity(&conn, t).unwrap();
        assert_eq!(id(a), id(b));
        assert_ne!(id(a), id(c));
        assert_eq!(id(d), id(e));
    }

    #[test]
    fn rename_custom_tag_and_reset() {
        let conn = test_db();
        conn.execute("INSERT INTO track_tags_val (tag, colloquial_name) VALUES ('TSER', 'TSER')", []).unwrap();

        set_tag_colloquial_name(&conn, "TSER", "  Series ").unwrap();
        assert_eq!(name_of(&conn, "TSER"), "Series");

        set_tag_colloquial_name(&conn, "TSER", "").unwrap();
        assert_eq!(name_of(&conn, "TSER"), "TSER");
    }

    #[test]
    fn column_tags_cannot_be_renamed() {
        let conn = test_db();
        assert!(set_tag_colloquial_name(&conn, "TPE1", "Performer").is_err());
        assert_eq!(name_of(&conn, "TPE1"), "Artist");
        // Re-setting the default is a harmless no-op.
        set_tag_colloquial_name(&conn, "TPE1", "").unwrap();
        // Other tags may still be merged into a column name.
        conn.execute("INSERT INTO track_tags_val (tag, colloquial_name) VALUES ('DISPLAY ARTIST', 'DISPLAY ARTIST')", [])
            .unwrap();
        set_tag_colloquial_name(&conn, "DISPLAY ARTIST", "Artist").unwrap();
    }

    #[test]
    fn rename_reports_whether_the_old_name_is_gone() {
        let conn = test_db();
        conn.execute_batch(
            "INSERT OR REPLACE INTO track_tags_val (tag, colloquial_name) VALUES
                 ('TXXX:LOVE RATING', 'LOVE RATING'),
                 ('LYRICS A', 'Notes'), ('LYRICS B', 'Notes');",
        )
        .unwrap();
        let rename = |tag: &str, name: &str| set_tag_colloquial_name(&conn, tag, name).unwrap();

        // Plain rename: nothing else had the old name.
        let r = rename("TXXX:LOVE RATING", "Love");
        assert_eq!((r.old_name.as_str(), r.new_name.as_str(), r.old_name_gone), ("LOVE RATING", "Love", true));
        // Case-only renames count too (names compare case-sensitively).
        assert!(rename("TXXX:LOVE RATING", "love").old_name_gone);
        // Same name: nothing changes.
        assert!(!rename("TXXX:LOVE RATING", "love").old_name_gone);
        // Reset to the default (the key itself) is a rename like any other.
        let r = rename("TXXX:LOVE RATING", "");
        assert_eq!((r.new_name.as_str(), r.old_name_gone), (colloquial_for("TXXX:LOVE RATING"), true));

        // Split: LYRICS B still uses "Notes", so references must not follow.
        assert!(!rename("LYRICS A", "Liner Notes").old_name_gone);
        // Merge back: "Liner Notes" is gone, "Notes" now covers both keys.
        let r = rename("LYRICS A", "Notes");
        assert_eq!((r.old_name.as_str(), r.old_name_gone), ("Liner Notes", true));
    }

    #[test]
    fn unknown_tag_is_an_error() {
        let conn = test_db();
        assert!(set_tag_colloquial_name(&conn, "NOPE", "x").is_err());
    }

    #[test]
    fn migration_adopts_new_known_names_but_keeps_renames() {
        let mut conn = test_db();
        conn.execute("UPDATE track_tags_val SET colloquial_name = tag WHERE tag = 'USLT'", [])
            .unwrap();
        conn.execute("UPDATE track_tags_val SET colloquial_name = 'Words' WHERE tag = 'LYRICS'", [])
            .unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(name_of(&conn, "USLT"), "Lyrics");
        assert_eq!(name_of(&conn, "LYRICS"), "Words");
    }

    fn flags_of(conn: &Connection, tag: &str) -> (bool, bool) {
        conn.query_row(
            "SELECT allow_group, allow_sort FROM track_tags_val WHERE tag = ?1",
            [tag],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }

    #[test]
    fn upgrade_from_v1_applies_default_names_and_flags() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(
            "INSERT INTO config VALUES ('schema_version', '1');
             INSERT INTO track_tags_val VALUES
                 ('TLAN', 'TLAN'),                                   -- seen before it was known
                 ('USLT', 'Lyrics'),                                 -- known in v1
                 ('REPLAYGAIN_TRACK_GAIN', 'REPLAYGAIN_TRACK_GAIN'),
                 ('TSER', 'Series');                            -- custom, renamed",
        )
        .unwrap();
        migrate(&mut conn).unwrap();

        assert_eq!(name_of(&conn, "TLAN"), "Language");
        assert_eq!(flags_of(&conn, "TLAN"), (true, true));
        assert_eq!(flags_of(&conn, "USLT"), (false, false));
        assert_eq!(name_of(&conn, "REPLAYGAIN_TRACK_GAIN"), "ReplayGain Track Gain");
        assert_eq!(flags_of(&conn, "REPLAYGAIN_TRACK_GAIN"), (false, false));
        assert_eq!(name_of(&conn, "TSER"), "Series");
        assert_eq!(flags_of(&conn, "TSER"), (true, true));
        // Newly listed keys are seeded.
        assert_eq!(name_of(&conn, "GRP1"), "Grouping");
    }

    #[test]
    fn user_flags_survive_restarts() {
        let mut conn = test_db();
        // A key whose default name equals the key itself.
        set_tag_flags(&conn, "Comment", true, true).unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(flags_of(&conn, "Comment"), (true, true));
    }

    #[test]
    fn flags_apply_to_every_key_sharing_a_name() {
        let conn = test_db();
        set_tag_flags(&conn, "TPE1", false, true).unwrap();
        assert_eq!(flags_of(&conn, "ARTIST"), (false, true));
        assert_eq!(flags_of(&conn, "TPE2"), (true, true), "Album Artist is a different name");

        // Merging a key into a name adopts that name's flags.
        conn.execute("INSERT INTO track_tags_val (tag, colloquial_name) VALUES ('TSER', 'TSER')", [])
            .unwrap();
        set_tag_colloquial_name(&conn, "TSER", "Artist").unwrap();
        assert_eq!(flags_of(&conn, "TSER"), (false, true));
    }

    #[test]
    fn tag_names_report_usage_and_flags() {
        let conn = test_db();
        conn.execute("INSERT INTO tracks (id, path) VALUES (1, 'a.mp3')", []).unwrap();
        conn.execute("INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'TPE1', 0, 'X'), (1, 'USLT', 0, 'la')", [])
            .unwrap();
        let names = get_tag_names(&conn).unwrap();
        let find = |n: &str| names.iter().find(|t| t.name == n).unwrap();
        assert!(find("Artist").in_library && find("Artist").allow_group);
        assert!(find("Lyrics").in_library && !find("Lyrics").allow_sort);
        assert!(!find("Composer").in_library);
        // One entry per name, not per key.
        assert_eq!(names.iter().filter(|t| t.name == "Artist").count(), 1);
    }

    #[test]
    fn display_values_join_multiple_values_in_order() {
        let conn = test_db();
        conn.execute("INSERT INTO tracks (id, path) VALUES (1, 'a.mp3'), (2, 'b.mp3')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'TPE1', 1, 'B'), (1, 'TPE1', 0, 'A'), (2, 'TPE1', 0, 'C')",
            [],
        )
        .unwrap();
        assert_eq!(
            get_tag_display_values(&conn, "Artist").unwrap(),
            vec![(1, "A; B".to_string()), (2, "C".to_string())]
        );
    }

    #[test]
    fn purge_restores_a_first_scan_state() {
        let mut conn = test_db();
        conn.execute("INSERT INTO tracks (id, path) VALUES (1, 'a.mp3')", []).unwrap();
        conn.execute("INSERT INTO track_tags_val (tag, colloquial_name) VALUES ('TSER', 'Series')", [])
            .unwrap();
        conn.execute("INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'TSER', 0, 'X')", []).unwrap();
        conn.execute("INSERT INTO queue VALUES (0, 1)", []).unwrap();
        set_tag_flags(&conn, "TCON", false, false).unwrap();
        set_meta(&conn, "queue.current_index", "0").unwrap();

        purge_library(&mut conn).unwrap();

        let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM tracks"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM track_tags"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM queue"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM track_tags_val WHERE tag = 'TSER'"), 0);
        assert_eq!(flags_of(&conn, "TCON"), (true, true));
        assert_eq!(
            count("SELECT COUNT(*) FROM track_tags_val"),
            tags::all_keys().count() as i64
        );
        assert_eq!(get_meta(&conn, "queue.current_index").unwrap().as_deref(), Some("0"));
    }

    #[test]
    fn public_views_expose_tracks_and_tags() {
        let conn = test_db();
        conn.execute(
            "INSERT INTO tracks (id, path, format) VALUES (1, 'C:\\Music\\A\\01 x.mp3', 'mp3'), (2, '/m/b.flac', 'flac')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'TPE1', 0, 'X'), (1, 'TPE1', 1, 'Y')", [])
            .unwrap();
        let names: Vec<String> = conn
            .prepare("SELECT file_name FROM track_info ORDER BY track_id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(names, vec!["01 x.mp3".to_string(), "b.flac".to_string()]);
        let artist: Vec<(String, i64)> = conn
            .prepare("SELECT value, value_index FROM tag_values WHERE track_id = 1 AND tag_name = 'Artist' ORDER BY value_index")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(artist, vec![("X".to_string(), 0), ("Y".to_string(), 1)]);
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM tag_definitions WHERE tag_name = 'Artist'", [], |r| r.get(0))
            .unwrap();
        assert!(n >= 2);
    }

    #[test]
    fn art_follows_the_source_order() {
        use crate::config::ArtSource::{Embedded, Folder};
        let conn = test_db();
        conn.execute(
            "INSERT INTO tracks (id, path, art_hash) VALUES (1, '/m/a/1.mp3', 'e.jpg'), (2, '/m/a/2.mp3', NULL)",
            [],
        )
        .unwrap();
        set_folder_art(
            &conn,
            "/m/a",
            &FolderArt { path: "/m/a/cover.jpg".into(), size: 1, mtime: 1, hash: "f.jpg".into() },
        )
        .unwrap();
        let art = |sources: &[ArtSource]| -> Vec<Option<String>> {
            get_track_summaries(&conn, sources).unwrap().into_iter().map(|t| t.art).collect()
        };
        let s = |x: &str| Some(x.to_string());
        assert_eq!(art(&[Embedded, Folder]), vec![s("e.jpg"), s("f.jpg")]);
        assert_eq!(art(&[Folder, Embedded]), vec![s("f.jpg"), s("f.jpg")]);
        assert_eq!(art(&[Embedded]), vec![s("e.jpg"), None]);
        assert_eq!(art(&[]), vec![None, None]);
        let referenced = referenced_art(&conn).unwrap();
        assert!(referenced.contains("e.jpg") && referenced.contains("f.jpg"));
    }

    #[test]
    fn replaygain_tags_and_album_identity() {
        let conn = test_db();
        conn.execute("INSERT INTO tracks (id, path) VALUES (1, 'a.mp3')", []).unwrap();
        conn.execute("INSERT OR IGNORE INTO track_tags_val (tag, colloquial_name) VALUES ('replaygain_track_gain', 'x')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'replaygain_track_gain', 0, '-6.5 dB'), (1, 'TALB', 0, 'Al'), (1, 'TPE1', 0, 'Ar')",
            [],
        )
        .unwrap();
        assert_eq!(
            get_replaygain_tags(&conn, 1).unwrap(),
            vec![("REPLAYGAIN_TRACK_GAIN".to_string(), "-6.5 dB".to_string())]
        );
        // No album artist: the folder (here none) identifies the album, not the artist.
        assert_eq!(get_album_identity(&conn, 1).unwrap(), Some(("folder:".into(), "Al".into())));
    }

    #[test]
    fn favorites_are_marked_from_the_favorites_tag() {
        let conn = test_db();
        conn.execute("INSERT INTO tracks (id, path) VALUES (1, 'a.mp3'), (2, 'b.m4a'), (3, 'c.mp3'), (4, 'd.mp3')", [])
            .unwrap();
        conn.execute_batch(
            "INSERT OR IGNORE INTO track_tags_val (tag, colloquial_name) VALUES
                 ('LOVE RATING', 'Love'), ('----:com.apple.iTunes:LOVE RATING', 'Love');
             INSERT INTO track_tags (track_id, tag, idx, val) VALUES
                 (1, 'LOVE RATING', 0, 'L'),
                 (2, '----:com.apple.iTunes:LOVE RATING', 0, 'L'),
                 (3, 'LOVE RATING', 0, 'B'),
                 (4, 'TPE1', 0, 'L');",
        )
        .unwrap();
        let mut tracks = get_track_summaries(&conn, &[]).unwrap();
        let love = FavoriteTag { field: "LOVE RATING".into(), value: "L".into() };
        mark_favorites(&conn, &mut tracks, Some(&love)).unwrap();
        let starred: Vec<i64> = tracks.iter().filter(|t| t.favorite).map(|t| t.id).collect();
        assert_eq!(starred, vec![1, 2]);
        // Favorites off: nobody is starred.
        let mut tracks = get_track_summaries(&conn, &[]).unwrap();
        mark_favorites(&conn, &mut tracks, None).unwrap();
        assert!(tracks.iter().all(|t| !t.favorite));
        // Only custom fields are offered as favorites tags.
        let defs = get_tag_definitions(&conn).unwrap();
        let writable = |tag: &str| defs.iter().find(|d| d.tag == tag).unwrap().writable;
        assert!(writable("LOVE RATING") && writable("----:com.apple.iTunes:LOVE RATING") && writable("FAVORITE"));
        assert!(!writable("TPE1") && !writable("RATING"));
    }

    #[test]
    fn tag_definitions_report_usage() {
        let conn = test_db();
        conn.execute("INSERT INTO tracks (id, path) VALUES (1, 'a.mp3'), (2, 'b.mp3')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'TPE1', 0, 'Z'), (1, 'TPE1', 1, 'Y'), (2, 'TPE1', 0, 'Y')",
            [],
        )
        .unwrap();
        let defs = get_tag_definitions(&conn).unwrap();
        let tpe1 = defs.iter().find(|d| d.tag == "TPE1").unwrap();
        assert_eq!(tpe1.track_count, 2);
        assert!(tpe1.locked);
        // The most common value, not an arbitrary row.
        assert_eq!(tpe1.sample.as_deref(), Some("Y"));
        assert!(tpe1.allow_group && tpe1.allow_sort);
        let unused = defs.iter().find(|d| d.tag == "COMPOSER").unwrap();
        assert_eq!(unused.track_count, 0);
        assert!(!unused.locked);
    }

    #[test]
    fn upgrade_to_v5_adds_the_custom_flag() {
        let mut conn = Connection::open_in_memory().unwrap();
        for schema in [SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4] {
            conn.execute_batch(schema).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO config VALUES ('schema_version', '4');
             INSERT INTO tracks (id, path, file_size, format) VALUES (1, 'a.mp3', 0, 'mp3');
             INSERT INTO track_tags_val (tag, colloquial_name) VALUES ('LOVE RATING', 'LOVE RATING');
             INSERT INTO track_tags (track_id, tag, idx, val) VALUES (1, 'LOVE RATING', 0, 'L');",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        // Existing rows wait for the re-read that scanner version 8 starts.
        let custom: i64 = conn
            .query_row("SELECT custom FROM tag_values WHERE tag_key = 'LOVE RATING'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(custom, 0);
        // The documented view only gains columns, at the end.
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('tag_values')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(columns, ["track_id", "tag_name", "tag_key", "value_index", "value", "custom"]);
    }

    #[test]
    fn write_track_stores_a_flag_per_value() {
        let conn = &mut test_db();
        let track = NewTrack {
            path: "a.mp3".into(),
            file_size: 1,
            format: "mp3".into(),
            bitrate: None,
            duration_ms: None,
            mtime: 1,
            tags: vec![("USLT".into(), "Real".into()), ("USLT".into(), "Custom".into()), ("TIT2".into(), "T".into())],
            custom: vec![false, true, false],
            lyrics_meta: Vec::new(),
            art: None,
        };
        let tx = conn.transaction().unwrap();
        write_track(&tx, &track, 1).unwrap();
        tx.commit().unwrap();
        let rows: Vec<(String, i64, bool)> = conn
            .prepare("SELECT tag, idx, custom FROM track_tags ORDER BY tag, idx")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows, [("TIT2".to_string(), 0, false), ("USLT".to_string(), 0, false), ("USLT".to_string(), 1, true)]);
    }

    // ---- Damage, recovery and pre-migration copies --------------------------

    /// A database file in its own folder, removed afterwards.
    struct FileDb {
        dir: PathBuf,
        db: Db,
    }

    impl FileDb {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("pulsar-db-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let db = Db::new(dir.join("library.db"));
            Self { dir, db }
        }

        /// Initialized, with one track per path, Date Added 1000 + its index, and
        /// a custom tag name and switch.
        fn with_library(name: &str, paths: &[&str]) -> Self {
            let f = Self::new(name);
            f.db.initialize().unwrap();
            let mut conn = f.db.open().unwrap();
            let tx = conn.transaction().unwrap();
            for (i, path) in paths.iter().enumerate() {
                write_track(&tx, &new_track(path), 1000 + i as i64).unwrap();
            }
            tx.execute("UPDATE track_tags_val SET colloquial_name = 'My Name' WHERE tag = 'TPE1'", []).unwrap();
            tx.execute("UPDATE track_tags_val SET allow_group = 0 WHERE tag = 'TCON'", []).unwrap();
            tx.commit().unwrap();
            f
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        /// Overwrite the root page of a table or index with garbage.
        fn damage(&self, object: &str) {
            let page: i64 = {
                let conn = self.db.open().unwrap();
                conn.query_row("SELECT rootpage FROM sqlite_master WHERE name = ?1", [object], |r| r.get(0)).unwrap()
            };
            self.overwrite((page - 1) as u64 * 4096, &[0xAB; 4096]);
        }

        fn overwrite(&self, offset: u64, bytes: &[u8]) {
            use std::io::{Seek, SeekFrom, Write};
            let mut file = std::fs::OpenOptions::new().write(true).open(self.db.path()).unwrap();
            file.seek(SeekFrom::Start(offset)).unwrap();
            file.write_all(bytes).unwrap();
        }

        /// A database as a build at `version` would have left it.
        fn at_version(name: &str, version: i64) -> Self {
            let f = Self::new(name);
            let conn = Connection::open(f.db.path()).unwrap();
            for schema in [SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4, SCHEMA_V5].iter().take(version as usize) {
                conn.execute_batch(schema).unwrap();
            }
            conn.execute("INSERT INTO config VALUES ('schema_version', ?1)", [version.to_string()]).unwrap();
            conn.execute(
                "INSERT INTO tracks (path, file_size, format, date_added) VALUES ('a.mp3', 0, 'mp3', 1234)",
                [],
            )
            .unwrap();
            f
        }
    }

    impl Drop for FileDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn new_track(path: &str) -> NewTrack {
        NewTrack {
            path: path.into(),
            file_size: 1,
            format: "mp3".into(),
            bitrate: None,
            duration_ms: None,
            mtime: 1,
            tags: Vec::new(),
            custom: Vec::new(),
            lyrics_meta: Vec::new(),
            art: None,
        }
    }

    fn sqlite_error(code: i32) -> AppError {
        AppError::Db(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None))
    }

    #[test]
    fn errors_are_classified_by_what_the_user_can_do_about_them() {
        use rusqlite::ffi;
        for code in [ffi::SQLITE_CORRUPT, ffi::SQLITE_NOTADB] {
            assert_eq!(problem_kind(&sqlite_error(code)), DbProblemKind::Damaged);
            assert!(is_corruption(&sqlite_error(code)));
        }
        for code in [ffi::SQLITE_BUSY, ffi::SQLITE_LOCKED, ffi::SQLITE_READONLY, ffi::SQLITE_CANTOPEN, ffi::SQLITE_FULL, ffi::SQLITE_IOERR] {
            assert_eq!(problem_kind(&sqlite_error(code)), DbProblemKind::Unavailable, "{code}");
            assert!(!is_corruption(&sqlite_error(code)));
        }
        let io = AppError::Io(std::io::Error::other("no access"));
        assert_eq!(problem_kind(&io), DbProblemKind::Unavailable);
        assert!(!is_corruption(&AppError::Other("anything".into())));
    }

    #[test]
    fn a_newer_database_is_refused_unchanged_and_not_called_damaged() {
        let f = FileDb::with_library("newer", &["a.mp3"]);
        f.db.open().unwrap().execute("UPDATE config SET val = '99' WHERE config = 'schema_version'", []).unwrap();
        let before = std::fs::read(f.db.path()).unwrap();

        let error = f.db.initialize().unwrap_err();
        let problem = DbProblem::from_error(&error);
        assert_eq!(problem.kind, DbProblemKind::Newer);
        assert_eq!(problem.message, format!("library database schema v99 is newer than this build supports (v{SCHEMA_VERSION})"));
        assert_eq!(std::fs::read(f.db.path()).unwrap(), before);
    }

    #[test]
    fn a_bad_header_is_damage() {
        let f = FileDb::with_library("header", &["a.mp3"]);
        f.overwrite(0, &[0xAB; 100]);
        let error = f.db.initialize().unwrap_err();
        assert_eq!(problem_kind(&error), DbProblemKind::Damaged);
        assert!(is_corruption(&error));
    }

    #[test]
    fn a_missing_version_row_is_reported_as_damage_not_a_crash() {
        let f = FileDb::with_library("no-version", &["a.mp3"]);
        f.db.open().unwrap().execute("DELETE FROM config WHERE config = 'schema_version'", []).unwrap();
        assert_eq!(problem_kind(&f.db.initialize().unwrap_err()), DbProblemKind::Damaged);
    }

    #[test]
    fn quick_check_finds_damage_initialize_does_not_touch() {
        let f = FileDb::with_library("quick-check", &["a.mp3"]);
        f.db.quick_check().unwrap();
        f.damage("track_tags");

        f.db.initialize().expect("the quick look doesn't reach track_tags");
        let error = f.db.quick_check().unwrap_err();
        assert!(is_corruption(&error), "{error}");
    }

    #[test]
    fn rebuild_carries_over_dates_names_and_switches() {
        let f = FileDb::with_library("salvage", &["a.mp3", "b.mp3"]);
        f.damage("track_tags");
        let damaged = std::fs::read(f.db.path()).unwrap();

        let counts = f.db.reset("corrupt").unwrap();
        assert_eq!(counts.dates, 2);
        assert!(counts.tags > 0);
        let kept = f.files().into_iter().filter(|n| n.starts_with("library.db.corrupt-") && !n.contains("-wal") && !n.contains("-shm")).collect::<Vec<_>>();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(std::fs::read(f.dir.join(&kept[0])).unwrap(), damaged, "the file set aside is exactly as found");
        f.db.quick_check().unwrap();

        let mut conn = f.db.open().unwrap();
        assert_eq!(name_of(&conn, "TPE1"), "My Name");
        assert_eq!(flags_of(&conn, "TCON").0, false);

        // A rescan: the old paths get their date back, a new one gets now.
        let tx = conn.transaction().unwrap();
        assert_eq!(write_track(&tx, &new_track("a.mp3"), 9000).unwrap().1, 1000);
        assert_eq!(write_track(&tx, &new_track("b.mp3"), 9000).unwrap().1, 1001);
        assert_eq!(write_track(&tx, &new_track("c.mp3"), 9000).unwrap().1, 9000);
        tx.commit().unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM salvaged_date_added", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "a recovered date is used once");
    }

    #[test]
    fn rebuild_succeeds_when_nothing_can_be_recovered() {
        for (name, damage) in [("salvage-header", true), ("salvage-tracks", false)] {
            let f = FileDb::with_library(name, &["a.mp3"]);
            if damage {
                f.overwrite(0, &[0xAB; 100]);
            } else {
                f.damage("tracks");
            }
            let counts = f.db.reset("corrupt").unwrap();
            assert_eq!(counts.dates, 0, "{name}");
            f.db.quick_check().unwrap();
            let conn = f.db.open().unwrap();
            let tracks: i64 = conn.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0)).unwrap();
            assert_eq!(tracks, 0, "{name}");
        }
    }

    #[test]
    fn rebuild_of_an_empty_file_recovers_nothing() {
        let f = FileDb::new("salvage-empty");
        std::fs::write(f.db.path(), b"").unwrap();
        assert_eq!(f.db.reset("corrupt").unwrap(), SalvageCounts::default());
    }

    #[test]
    fn rebuild_ignores_impossible_dates() {
        let f = FileDb::with_library("salvage-dates", &["a.mp3", "b.mp3", "c.mp3"]);
        {
            let conn = f.db.open().unwrap();
            conn.execute("UPDATE tracks SET date_added = NULL WHERE path = 'a.mp3'", []).unwrap();
            conn.execute("UPDATE tracks SET date_added = ?1 WHERE path = 'b.mp3'", [unix_now() + 10_000_000]).unwrap();
        }
        assert_eq!(f.db.reset("corrupt").unwrap().dates, 1);
    }

    #[test]
    fn rebuild_of_a_newer_database_labels_it_as_such() {
        let f = FileDb::with_library("newer-reset", &["a.mp3"]);
        f.db.open().unwrap().execute("UPDATE config SET val = '99' WHERE config = 'schema_version'", []).unwrap();
        assert_eq!(f.db.reset("newer").unwrap().dates, 1);
        assert!(f.files().iter().any(|n| n.starts_with("library.db.newer-")), "{:?}", f.files());
    }

    #[test]
    fn force_rescan_drops_recovered_dates() {
        let f = FileDb::with_library("purge", &["a.mp3"]);
        f.db.reset("corrupt").unwrap();
        let mut conn = f.db.open().unwrap();
        purge_library(&mut conn).unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM salvaged_date_added", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_migration_first_copies_the_database() {
        let f = FileDb::at_version("snapshot", 5);
        f.db.initialize().unwrap();

        let copy = f.db.sibling(&format!(".before-v{SCHEMA_VERSION}"));
        let old = Connection::open(&copy).unwrap();
        let version: String = old.query_row("SELECT val FROM config WHERE config = 'schema_version'", [], |r| r.get(0)).unwrap();
        assert_eq!(version, "5", "the copy is from before the migration");
        let date: i64 = old.query_row("SELECT date_added FROM tracks", [], |r| r.get(0)).unwrap();
        assert_eq!(date, 1234);
        let date: i64 = f.db.open().unwrap().query_row("SELECT date_added FROM tracks", [], |r| r.get(0)).unwrap();
        assert_eq!(date, 1234, "the migrated database keeps its rows");
        assert!(!f.files().iter().any(|n| n.ends_with(".tmp")), "{:?}", f.files());
    }

    #[test]
    fn no_copy_without_a_migration_to_protect() {
        let f = FileDb::new("no-snapshot");
        f.db.initialize().unwrap(); // fresh
        f.db.initialize().unwrap(); // already current
        assert!(!f.files().iter().any(|n| n.contains(".before-v")), "{:?}", f.files());
    }

    #[test]
    fn a_failed_copy_stops_the_migration() {
        let f = FileDb::at_version("snapshot-fails", 5);
        // Something in the way of the temporary file: a folder can't be replaced.
        std::fs::create_dir(f.db.sibling(&format!(".before-v{SCHEMA_VERSION}.tmp"))).unwrap();

        assert!(f.db.initialize().is_err());
        let conn = Connection::open(f.db.path()).unwrap();
        let version: String = conn.query_row("SELECT val FROM config WHERE config = 'schema_version'", [], |r| r.get(0)).unwrap();
        assert_eq!(version, "5");
    }

    #[test]
    fn only_the_newest_copies_are_kept() {
        let f = FileDb::at_version("snapshot-prune", 5);
        for old in [2, 3, 4] {
            std::fs::write(f.db.sibling(&format!(".before-v{old}")), b"old").unwrap();
        }
        // Not ours to remove.
        std::fs::write(f.db.sibling(".before-vacation"), b"keep").unwrap();
        f.db.initialize().unwrap();

        let copies: Vec<String> = f.files().into_iter().filter(|n| n.contains(".before-v")).collect();
        assert_eq!(copies, ["library.db.before-v4", &format!("library.db.before-v{SCHEMA_VERSION}"), "library.db.before-vacation"]);
    }
}
