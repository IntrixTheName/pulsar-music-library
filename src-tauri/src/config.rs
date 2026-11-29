//! User-facing configuration, stored as human-readable TOML.
//!
//! Location: `<platform config dir>/Pulsar/config.toml`
//! (`%APPDATA%\Pulsar\config.toml` on Windows, `~/.config/Pulsar/config.toml` on Linux).
//!
//! Everything a user might reasonably edit by hand lives here. Internal,
//! system-owned state (schema version, queue position, ...) lives in the
//! SQLite `config` table instead — see `library::db`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, RwLock, RwLockReadGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Current TOML config schema version. Bump when the shape changes and add a
/// migration step to [`migrate`].
/// - 2 (v0.3): `[modules]` (enabled modules and nav-bar order).
pub const CONFIG_VERSION: u32 = 2;

/// How long to wait after the last change before writing the file. Keeps
/// slider drags (volume, panel sizes) from hammering the disk.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 0 means "not present in the file" — handled by [`migrate`].
    pub version: u32,
    pub library: LibraryConfig,
    pub playback: PlaybackConfig,
    pub ui: UiConfig,
    pub playlists: PlaylistsConfig,
    pub modules: ModulesConfig,
    pub updates: UpdatesConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            library: LibraryConfig::default(),
            playback: PlaybackConfig::default(),
            ui: UiConfig::default(),
            playlists: PlaylistsConfig::default(),
            modules: ModulesConfig::default(),
            updates: UpdatesConfig::default(),
        }
    }
}

/// The opt-in update check (Settings → General → Updates). Off unless the
/// user turns it on: Pulsar makes no network requests by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatesConfig {
    /// Ask GitHub for the latest release when Pulsar starts.
    pub check_on_startup: bool,
    /// A version the user chose to skip: its notice isn't shown again.
    pub skipped_version: String,
}

/// Built-in modules: always on, but placed in the nav-bar order like the others.
pub const BUILTIN_MODULES: &[&str] = &["library", "playlists"];

/// Installed modules (Settings → General → Modules).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModulesConfig {
    /// Nav-bar order: built-in ids (`library`, `playlists`) and module ids.
    /// Ids of modules that are no longer installed are kept, so reinstalling
    /// one puts it back in its place.
    pub order: Vec<String>,
    /// Ids of the user-installed modules that are switched on.
    pub enabled: Vec<String>,
    /// The "only enable modules from authors you trust" warning was confirmed.
    pub trust_acknowledged: bool,
    /// Destination folders a module may write to (v0.4, Sync), each
    /// picked by the user in a folder dialog: module id → folders.
    pub export_roots: std::collections::BTreeMap<String, Vec<ExportRoot>>,
}

/// A destination folder outside the library (see `crate::export`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportRoot {
    /// Stable id derived from the path.
    pub id: String,
    pub path: String,
}

impl Default for ModulesConfig {
    fn default() -> Self {
        Self {
            order: BUILTIN_MODULES.iter().map(|s| s.to_string()).collect(),
            enabled: Vec::new(),
            trust_acknowledged: false,
            export_roots: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryConfig {
    pub watched_folders: Vec<String>,
    /// Where album artwork comes from, in order of preference. A source left
    /// out is not used.
    pub art_sources: Vec<ArtSource>,
    /// Image file names (without extension, case-insensitive) used as folder
    /// artwork, in order of preference, e.g. "cover" matches cover.jpg/.png.
    pub art_file_names: Vec<String>,
    /// Which tag marks favorite tracks (Settings → Library → Tags).
    pub favorites: FavoritesConfig,
}

impl Default for LibraryConfig {
    fn default() -> Self {
        Self {
            watched_folders: Vec::new(),
            art_sources: vec![ArtSource::Embedded, ArtSource::Folder],
            art_file_names: default_art_file_names(),
            favorites: FavoritesConfig::default(),
        }
    }
}

/// Where favorites are stored (see `library::favorites`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FavoritesMode {
    /// No favorites; Pulsar never writes to music files.
    #[default]
    Off,
    /// Pulsar's own tag: `FAVORITE` = `1`.
    Pulsar,
    /// A custom field already used in the library, e.g. MusicBee's `LOVE RATING` = `L`.
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FavoritesConfig {
    pub mode: FavoritesMode,
    /// Custom mode: the field name (TXXX description / Vorbis field / MP4
    /// freeform name), e.g. "LOVE RATING".
    pub tag: String,
    /// Custom mode: the value that means favorite, e.g. "L".
    pub value: String,
}

pub fn default_art_file_names() -> Vec<String> {
    ["cover", "folder", "front", "album", "albumart"]
        .into_iter()
        .map(String::from)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtSource {
    /// A picture stored in the file's tags (front cover preferred).
    Embedded,
    /// An image file next to the track, e.g. folder.jpg.
    Folder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackConfig {
    /// 0.0–1.0, linear slider position (a perceptual curve is applied at output).
    pub volume: f32,
    pub muted: bool,
    /// Empty string = system default device.
    pub output_device: String,
    pub mode: PlaybackMode,
    pub replaygain: ReplayGainConfig,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            volume: 0.8,
            muted: false,
            output_device: String::new(),
            mode: PlaybackMode::Sequential,
            replaygain: ReplayGainConfig::default(),
        }
    }
}

/// Which ReplayGain value levels a track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayGainMode {
    Off,
    Track,
    Album,
    /// Album gain when a neighbouring queue entry is from the same album,
    /// otherwise track gain.
    #[default]
    Auto,
}

/// ReplayGain volume leveling (Settings → General → Playback).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayGainConfig {
    pub mode: ReplayGainMode,
    /// Added to the tagged gain, in dB (-15..=15).
    pub preamp_db: f32,
    /// Gain for tracks without ReplayGain tags, in dB (-15..=15).
    pub untagged_db: f32,
    /// Lower the gain so the track's peak doesn't clip; without a peak tag,
    /// samples are limited to full scale.
    pub prevent_clipping: bool,
}

impl Default for ReplayGainConfig {
    fn default() -> Self {
        Self {
            mode: ReplayGainMode::Auto,
            preamp_db: 0.0,
            untagged_db: 0.0,
            prevent_clipping: true,
        }
    }
}

impl ReplayGainConfig {
    pub const MIN_DB: f32 = -15.0;
    pub const MAX_DB: f32 = 15.0;

    pub fn sanitized(mut self) -> Self {
        let clamp = |v: f32| {
            if v.is_finite() {
                v.clamp(Self::MIN_DB, Self::MAX_DB)
            } else {
                0.0
            }
        };
        self.preamp_db = clamp(self.preamp_db);
        self.untagged_db = clamp(self.untagged_db);
        self
    }
}

/// Playlist module settings (Settings → Playlists).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistsConfig {
    /// Folder holding the playlist files; empty = `<data dir>/Pulsar/playlists`.
    pub folder: String,
    /// Re-run auto-playlist queries when Pulsar starts.
    pub refresh_on_startup: bool,
    /// Re-run auto-playlist queries after every library scan.
    pub refresh_after_scan: bool,
}

impl Default for PlaylistsConfig {
    fn default() -> Self {
        Self {
            folder: String::new(),
            refresh_on_startup: true,
            refresh_after_scan: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackMode {
    #[default]
    Sequential,
    RepeatOne,
    RepeatAll,
    Shuffle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub theme: Theme,
    /// Accent color as `#rrggbb` (highlights, selection, buttons).
    pub accent: String,
    /// Window geometry in physical pixels. `None` = let the OS place the window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_y: Option<i32>,
    pub window_width: u32,
    pub window_height: u32,
    pub window_maximized: bool,
    pub panel_left_width: u32,
    pub panel_right_width: u32,
    pub panel_bottom_height: u32,
    /// Colloquial tag name the library sidebar groups by (e.g. "Artist").
    pub library_group_by: String,
    /// What album blocks in the Albums view are ordered by: a colloquial tag
    /// name (e.g. "Album Artist"), or "<Date Added>" for newest first.
    pub library_sort_by: String,
    /// Main panel layout of the Library: "albums" or "tracks".
    pub library_view: String,
    pub albums_view: AlbumsViewConfig,
    pub tracks_view: TracksViewConfig,
    /// The first-run welcome was finished or skipped. Set at startup for
    /// anyone who already watches a folder, so it never appears for an
    /// existing library.
    pub setup_complete: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            accent: DEFAULT_ACCENT.into(),
            window_x: None,
            window_y: None,
            window_width: 1400,
            window_height: 900,
            window_maximized: false,
            panel_left_width: 220,
            panel_right_width: 280,
            panel_bottom_height: 80,
            library_group_by: "Artist".into(),
            library_sort_by: "Album Artist".into(),
            library_view: "albums".into(),
            albums_view: AlbumsViewConfig::default(),
            tracks_view: TracksViewConfig::default(),
            setup_complete: false,
        }
    }
}

/// The "Purple" preset.
pub const DEFAULT_ACCENT: &str = "#8b5cf6";

/// `#RGB` / `#RRGGBB` (any case) → `#rrggbb`; anything else → `None`.
pub fn normalize_accent(color: &str) -> Option<String> {
    let hex = color.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => Some(format!("#{}", hex.to_ascii_lowercase())),
        3 => Some(format!(
            "#{}",
            hex.chars().flat_map(|c| [c, c]).collect::<String>().to_ascii_lowercase()
        )),
        _ => None,
    }
}

// Library display fields are colloquial tag names ("Title", "Grouping", any
// custom name) or non-tag fields in angle brackets: "<Time>", "<Format>",
// "<Bitrate>", "<Date Added>", "<Path>", "<File Name>".

/// What each track entry in the Albums view shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumsViewConfig {
    pub show_track_number: bool,
    /// Normal font.
    pub main_fields: Vec<String>,
    /// Secondary font, after the main fields.
    pub secondary_fields: Vec<String>,
    /// Right-aligned.
    pub right_fields: Vec<String>,
    /// Upper limit for the number of track columns beside the artwork (1-4);
    /// fewer are used when the panel is narrow.
    pub max_columns: u32,
    /// Star button before each entry (only while favorites are on).
    pub show_favorites: bool,
}

impl Default for AlbumsViewConfig {
    fn default() -> Self {
        Self {
            show_track_number: true,
            main_fields: vec!["Title".into()],
            secondary_fields: vec!["Artist".into()],
            right_fields: vec!["<Time>".into()],
            max_columns: 3,
            show_favorites: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

/// One column of the Tracks view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnConfig {
    pub field: String,
    /// Pixels.
    pub width: u32,
}

impl ColumnConfig {
    fn new(field: &str, width: u32) -> Self {
        Self { field: field.into(), width }
    }
}

/// The Tracks view's columns and sort order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TracksViewConfig {
    /// Column the list is sorted by; empty = library order
    /// (album artist, album, disc/track).
    pub sort_field: String,
    pub sort_dir: SortDir,
    pub columns: Vec<ColumnConfig>,
}

impl TracksViewConfig {
    /// The delivered column layout ("Reset to default").
    pub fn default_columns() -> Vec<ColumnConfig> {
        vec![
            ColumnConfig::new("Title", 280),
            ColumnConfig::new("Artist", 200),
            ColumnConfig::new("Album", 200),
            ColumnConfig::new("Track Number", 44),
            ColumnConfig::new("Year", 56),
            ColumnConfig::new("<Time>", 60),
            ColumnConfig::new("<Format>", 64),
        ]
    }
}

impl Default for TracksViewConfig {
    fn default() -> Self {
        Self {
            sort_field: "Artist".into(),
            sort_dir: SortDir::Asc,
            columns: Self::default_columns(),
        }
    }
}

/// Bring an older (or version-less) config up to [`CONFIG_VERSION`].
fn migrate(mut config: Config) -> Config {
    match config.version {
        0 => {
            // No `version` key in the file: treat it as the current schema and
            // stamp it. Missing fields were already filled by serde defaults.
            log::info!("config has no version field; assuming v{CONFIG_VERSION}");
            config.version = CONFIG_VERSION;
        }
        1 => {
            // v0.2 → v0.3: `[modules]` is new; serde already filled in its
            // defaults (no modules enabled, built-ins in their usual order).
            log::info!("config migrated from v1 to v{CONFIG_VERSION} (modules section added)");
            config.version = CONFIG_VERSION;
        }
        v if v > CONFIG_VERSION => {
            log::warn!(
                "config version {v} is newer than this build supports ({CONFIG_VERSION}); \
                 reading it best-effort"
            );
        }
        _ => {}
    }
    config
}

/// Thread-safe handle to the live config with debounced persistence.
#[derive(Clone)]
pub struct ConfigStore {
    inner: Arc<RwLock<Config>>,
    path: PathBuf,
    save_tx: Sender<()>,
}

impl ConfigStore {
    /// Load the config from `path`, falling back to defaults when the file is
    /// missing or unreadable (an unreadable file is backed up, never deleted).
    pub fn load(path: PathBuf) -> Self {
        let config = match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(c) => {
                    let mut c = migrate(c);
                    sanitize(&mut c);
                    c
                }
                Err(e) => {
                    let backup = path.with_extension("toml.bak");
                    log::error!(
                        "config file {} is invalid ({e}); backing it up to {} and using defaults",
                        path.display(),
                        backup.display()
                    );
                    let _ = std::fs::copy(&path, &backup);
                    Config::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(e) => {
                log::error!("could not read config {}: {e}; using defaults", path.display());
                Config::default()
            }
        };

        let inner = Arc::new(RwLock::new(config));
        let (save_tx, save_rx) = mpsc::channel::<()>();

        // Debounced saver thread.
        {
            let inner = inner.clone();
            let path = path.clone();
            std::thread::Builder::new()
                .name("pulsar-config-saver".into())
                .spawn(move || {
                    while save_rx.recv().is_ok() {
                        // Coalesce bursts of changes.
                        loop {
                            match save_rx.recv_timeout(SAVE_DEBOUNCE) {
                                Ok(()) => continue,
                                Err(RecvTimeoutError::Timeout) => break,
                                Err(RecvTimeoutError::Disconnected) => break,
                            }
                        }
                        let snapshot = inner.read().map(|c| c.clone());
                        if let Ok(c) = snapshot {
                            if let Err(e) = write_config(&path, &c) {
                                log::error!("failed to save config: {e}");
                            }
                        }
                    }
                })
                .expect("failed to spawn config saver thread");
        }

        let store = Self { inner, path, save_tx };
        // Make sure a file exists on disk (and stamp migrations) from first launch.
        store.save_now();
        store
    }

    pub fn read(&self) -> RwLockReadGuard<'_, Config> {
        self.inner.read().unwrap_or_else(|p| p.into_inner())
    }

    pub fn snapshot(&self) -> Config {
        self.read().clone()
    }

    /// Mutate the config and schedule a debounced save.
    pub fn update<R>(&self, f: impl FnOnce(&mut Config) -> R) -> R {
        let result = {
            let mut guard = self.inner.write().unwrap_or_else(|p| p.into_inner());
            f(&mut guard)
        };
        let _ = self.save_tx.send(());
        result
    }

    /// Mutate the config in memory only (no save scheduled). Used for window
    /// geometry, which changes constantly while dragging and is saved on exit.
    pub fn update_silent(&self, f: impl FnOnce(&mut Config)) {
        let mut guard = self.inner.write().unwrap_or_else(|p| p.into_inner());
        f(&mut guard);
    }

    /// Write immediately (used on exit).
    pub fn save_now(&self) {
        let snapshot = self.snapshot();
        if let Err(e) = write_config(&self.path, &snapshot) {
            log::error!("failed to save config: {e}");
        }
    }
}

/// Tracks view column width limits in pixels.
pub const MIN_COLUMN_WIDTH: u32 = 32;
pub const MAX_COLUMN_WIDTH: u32 = 1200;

/// Clamp hand-edited values into a usable range.
pub fn sanitize(config: &mut Config) {
    sanitize_display(&mut config.ui);
    config.ui.accent =
        normalize_accent(&config.ui.accent).unwrap_or_else(|| DEFAULT_ACCENT.into());
    config.playback.replaygain = config.playback.replaygain.sanitized();
    sanitize_art(&mut config.library);
    sanitize_favorites(&mut config.library.favorites);
    sanitize_modules(&mut config.modules);
}

/// Unique, well-formed ids; the built-ins always present in the order (added
/// at the front when missing) and never in `enabled` (they can't be off).
pub fn sanitize_modules(modules: &mut ModulesConfig) {
    let valid = |id: &String| crate::modules::is_valid_id(id) || BUILTIN_MODULES.contains(&id.as_str());
    let mut seen = std::collections::HashSet::new();
    modules.order.retain(|id| valid(id) && seen.insert(id.clone()));
    for (i, builtin) in BUILTIN_MODULES.iter().enumerate() {
        if !modules.order.iter().any(|id| id == builtin) {
            modules.order.insert(i.min(modules.order.len()), builtin.to_string());
        }
    }
    let mut seen = std::collections::HashSet::new();
    modules
        .enabled
        .retain(|id| crate::modules::is_valid_id(id) && !BUILTIN_MODULES.contains(&id.as_str()) && seen.insert(id.clone()));
}

/// Trim the custom tag; an unusable one turns favorites off (logged), so a
/// hand-edited typo can never make Pulsar write an unintended field.
pub fn sanitize_favorites(favorites: &mut FavoritesConfig) {
    favorites.tag = favorites.tag.trim().to_string();
    favorites.value = favorites.value.trim().to_string();
    if favorites.mode == FavoritesMode::Custom {
        let problem = crate::library::tag_writer::validate_field_name(&favorites.tag)
            .err()
            .or_else(|| favorites.value.is_empty().then(|| "no favorite value".to_string()));
        if let Some(problem) = problem {
            log::warn!("favorites turned off: custom tag \"{}\" can't be used ({problem})", favorites.tag);
            favorites.mode = FavoritesMode::Off;
        }
    }
}

/// Unique art sources; file names trimmed, unique (case-insensitive) and without
/// path separators. An empty name list falls back to the defaults.
pub fn sanitize_art(library: &mut LibraryConfig) {
    let mut seen = std::collections::HashSet::new();
    library.art_sources.retain(|s| seen.insert(*s));
    let mut seen = std::collections::HashSet::new();
    library.art_file_names = library
        .art_file_names
        .iter()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty() && !n.contains(['/', '\\']) && seen.insert(n.to_lowercase()))
        .collect();
    if library.art_file_names.is_empty() {
        library.art_file_names = default_art_file_names();
    }
}

/// Clamp hand-edited library display settings into a usable range.
pub fn sanitize_display(ui: &mut UiConfig) {
    if ui.library_view != "albums" && ui.library_view != "tracks" {
        ui.library_view = "albums".into();
    }
    let albums = &mut ui.albums_view;
    albums.max_columns = albums.max_columns.clamp(1, 4);
    if albums.main_fields.is_empty() {
        albums.main_fields = vec!["Title".into()];
    }
    let tracks = &mut ui.tracks_view;
    let mut seen = std::collections::HashSet::new();
    tracks
        .columns
        .retain(|c| !c.field.trim().is_empty() && seen.insert(c.field.clone()));
    for c in &mut tracks.columns {
        c.width = c.width.clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH);
    }
    if tracks.columns.is_empty() {
        tracks.columns = TracksViewConfig::default_columns();
    }
}

/// Atomic-ish write: write to a temp file, then rename over the original.
fn write_config(path: &Path, config: &Config) -> AppResult<()> {
    let text = toml::to_string_pretty(config).map_err(|e| AppError::Config(e.to_string()))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_without_display_settings_gets_defaults() {
        let c: Config = toml::from_str(
            "version = 1\n[ui]\ntheme = \"light\"\nlibrary_group_by = \"Genre\"\n",
        )
        .unwrap();
        assert_eq!(c.ui.library_group_by, "Genre");
        assert_eq!(c.ui.library_view, "albums");
        assert_eq!(c.ui.albums_view.main_fields, vec!["Title".to_string()]);
        assert_eq!(c.ui.tracks_view.columns, TracksViewConfig::default_columns());
    }

    #[test]
    fn display_settings_round_trip() {
        let mut c = Config::default();
        c.ui.library_view = "tracks".into();
        c.ui.albums_view.secondary_fields = vec!["Artist".into(), "Grouping".into()];
        c.ui.tracks_view.sort_dir = SortDir::Desc;
        c.ui.tracks_view.columns = vec![ColumnConfig::new("Title", 300), ColumnConfig::new("<Path>", 400)];
        let text = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.ui.library_view, "tracks");
        assert_eq!(back.ui.albums_view.secondary_fields, c.ui.albums_view.secondary_fields);
        assert_eq!(back.ui.tracks_view.sort_dir, SortDir::Desc);
        assert_eq!(back.ui.tracks_view.columns, c.ui.tracks_view.columns);
    }

    #[test]
    fn v01_config_gets_v02_defaults() {
        let c: Config = toml::from_str("version = 1\n[playback]\nvolume = 0.5\n").unwrap();
        assert_eq!(c.playback.replaygain, ReplayGainConfig::default());
        assert_eq!(c.ui.accent, DEFAULT_ACCENT);
        assert_eq!(c.library.art_sources, vec![ArtSource::Embedded, ArtSource::Folder]);
        assert!(c.playlists.refresh_on_startup);
    }

    #[test]
    fn sanitize_fixes_v02_values() {
        let mut c = Config::default();
        c.ui.accent = "#ABC".into();
        c.playback.replaygain.preamp_db = 40.0;
        c.playback.replaygain.untagged_db = f32::NAN;
        c.library.art_sources = vec![ArtSource::Folder, ArtSource::Folder];
        c.library.art_file_names = vec![" Cover ".into(), "cover".into(), "a/b".into()];
        sanitize(&mut c);
        assert_eq!(c.ui.accent, "#aabbcc");
        assert_eq!(c.playback.replaygain.preamp_db, 15.0);
        assert_eq!(c.playback.replaygain.untagged_db, 0.0);
        assert_eq!(c.library.art_sources, vec![ArtSource::Folder]);
        assert_eq!(c.library.art_file_names, vec!["Cover".to_string()]);

        c.ui.accent = "purple".into();
        sanitize(&mut c);
        assert_eq!(c.ui.accent, DEFAULT_ACCENT);
    }

    #[test]
    fn favorites_default_off_and_bad_custom_tags_turn_off() {
        let c: Config = toml::from_str("version = 1
").unwrap();
        assert_eq!(c.library.favorites.mode, FavoritesMode::Off);
        assert!(c.ui.albums_view.show_favorites);

        let mut f = FavoritesConfig { mode: FavoritesMode::Custom, tag: " LOVE RATING ".into(), value: "L".into() };
        sanitize_favorites(&mut f);
        assert_eq!((f.mode, f.tag.as_str()), (FavoritesMode::Custom, "LOVE RATING"));
        // A standard field (Title) or a missing value is never written.
        let mut f = FavoritesConfig { mode: FavoritesMode::Custom, tag: "TITLE".into(), value: "x".into() };
        sanitize_favorites(&mut f);
        assert_eq!(f.mode, FavoritesMode::Off);
        let mut f = FavoritesConfig { mode: FavoritesMode::Custom, tag: "LOVE RATING".into(), value: " ".into() };
        sanitize_favorites(&mut f);
        assert_eq!(f.mode, FavoritesMode::Off);
    }

    #[test]
    fn v1_config_migrates_to_v2_with_module_defaults() {
        let c: Config = toml::from_str("version = 1
[ui]
theme = \"light\"
").unwrap();
        let c = migrate(c);
        assert_eq!(c.version, CONFIG_VERSION);
        assert_eq!(c.modules, ModulesConfig::default());
        assert_eq!(c.modules.order, vec!["library".to_string(), "playlists".to_string()]);
        assert!(c.modules.enabled.is_empty());
    }

    #[test]
    fn sanitize_modules_keeps_builtins_and_valid_ids() {
        let mut m = ModulesConfig {
            order: vec!["listen-log".into(), "playlists".into(), "Bad Id".into(), "listen-log".into()],
            enabled: vec!["listen-log".into(), "library".into(), "../x".into()],
            trust_acknowledged: true,
            export_roots: Default::default(),
        };
        sanitize_modules(&mut m);
        assert_eq!(m.order, vec!["library".to_string(), "listen-log".into(), "playlists".into()]);
        assert_eq!(m.enabled, vec!["listen-log".to_string()]);
    }

    #[test]
    fn sanitize_fixes_hand_edited_values() {
        let mut ui = UiConfig::default();
        ui.library_view = "grid".into();
        ui.albums_view.max_columns = 9;
        ui.albums_view.main_fields.clear();
        ui.tracks_view.columns = vec![
            ColumnConfig::new("Title", 5),
            ColumnConfig::new("Title", 100),
            ColumnConfig::new(" ", 100),
        ];
        sanitize_display(&mut ui);
        assert_eq!(ui.library_view, "albums");
        assert_eq!(ui.albums_view.max_columns, 4);
        assert_eq!(ui.albums_view.main_fields, vec!["Title".to_string()]);
        assert_eq!(ui.tracks_view.columns, vec![ColumnConfig::new("Title", MIN_COLUMN_WIDTH)]);
    }
}
