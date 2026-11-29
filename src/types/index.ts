// Shared IPC types — these mirror the Rust structs serialized by serde.
// Keep in sync with src-tauri/src (file noted on each type).

// ---- config.rs (TOML shape, snake_case on purpose: it IS the config file) ----

export type PlaybackMode = "sequential" | "repeat_one" | "repeat_all" | "shuffle";
export type Theme = "dark" | "light";
export type SortDir = "asc" | "desc";

/** Where album artwork comes from. */
export type ArtSource = "embedded" | "folder";

export interface LibraryConfig {
  watched_folders: string[];
  /** In order of preference; a source left out is not used. */
  art_sources: ArtSource[];
  /** Folder-art file names without extension, in order of preference. */
  art_file_names: string[];
  favorites: FavoritesConfig;
}

/** off: no favorites (Pulsar never writes files); pulsar: FAVORITE = 1; custom: a library field. */
export type FavoritesMode = "off" | "pulsar" | "custom";

export interface FavoritesConfig {
  mode: FavoritesMode;
  /** Custom mode: the field name (TXXX description / Vorbis field / MP4 freeform name). */
  tag: string;
  /** Custom mode: the value that means favorite. */
  value: string;
}

export type ReplayGainMode = "off" | "track" | "album" | "auto";

export interface ReplayGainConfig {
  mode: ReplayGainMode;
  /** dB, -15..15; added to tagged gain. */
  preamp_db: number;
  /** dB, -15..15; for tracks without ReplayGain tags. */
  untagged_db: number;
  prevent_clipping: boolean;
}

export interface PlaybackConfig {
  volume: number;
  muted: boolean;
  /** Empty string = system default device. */
  output_device: string;
  mode: PlaybackMode;
  replaygain: ReplayGainConfig;
}

export interface PlaylistsConfig {
  /** Empty = <data dir>/Pulsar/playlists. */
  folder: string;
  refresh_on_startup: boolean;
  refresh_after_scan: boolean;
}

export interface UiConfig {
  theme: Theme;
  /** "#rrggbb". */
  accent: string;
  window_x?: number;
  window_y?: number;
  window_width: number;
  window_height: number;
  window_maximized: boolean;
  panel_left_width: number;
  panel_right_width: number;
  panel_bottom_height: number;
  library_group_by: string;
  /** Albums view block order: a colloquial tag name, or "<Date Added>". */
  library_sort_by: string;
  /** Library main panel layout: "albums" | "tracks". */
  library_view: string;
  albums_view: AlbumsViewConfig;
  tracks_view: TracksViewConfig;
  /** The first-run welcome was finished or skipped (or a library existed). */
  setup_complete: boolean;
}

// Display fields are colloquial tag names ("Title", any custom name) or
// non-tag fields in angle brackets ("<Time>", "<Format>", ...); see utils/fields.ts.

/** What each Albums view track entry shows. */
export interface AlbumsViewConfig {
  show_track_number: boolean;
  main_fields: string[];
  secondary_fields: string[];
  right_fields: string[];
  /** 1–4; fewer columns are used when the panel is narrow. */
  max_columns: number;
  /** Star button before each entry (while favorites are on). */
  show_favorites: boolean;
}

export interface ColumnConfig {
  field: string;
  /** Pixels. */
  width: number;
}

export interface TracksViewConfig {
  /** "" = library order (album artist → album → disc/track). */
  sort_field: string;
  sort_dir: SortDir;
  columns: ColumnConfig[];
}

export interface Config {
  version: number;
  library: LibraryConfig;
  playback: PlaybackConfig;
  ui: UiConfig;
  playlists: PlaylistsConfig;
  modules: ModulesConfig;
  updates: UpdatesConfig;
}

/** The opt-in update check (Settings → General → Updates). */
export interface UpdatesConfig {
  /** Ask GitHub for the latest release when Pulsar starts (off by default). */
  check_on_startup: boolean;
  /** A version whose notice the user chose not to see again. */
  skipped_version: string;
}

/** The result of an update check. */
export interface UpdateCheck {
  current: string;
  /** Latest published release, e.g. "0.5.0"; null when nothing is published. */
  latest: string | null;
  newer: boolean;
  /** The release's page, or the Releases page. */
  url: string;
  publishedAt: string | null;
}

/** Installed modules (Settings → General → Modules). */
export interface ModulesConfig {
  /** Nav-bar order: "library", "playlists" and module ids. */
  order: string[];
  /** Ids of the user-installed modules that are switched on. */
  enabled: string[];
  /** The one-time "only enable modules you trust" warning was confirmed. */
  trust_acknowledged: boolean;
}

// ---- library/db.rs ----

export interface TrackSummary {
  id: number;
  path: string;
  format: string | null;
  durationMs: number | null;
  bitrate: number | null;
  dateAdded: number | null;
  title: string | null;
  /** Multi-value tags are joined with "; ". */
  artist: string | null;
  album: string | null;
  albumArtist: string | null;
  genre: string | null;
  year: string | null;
  trackNo: number | null;
  discNo: number | null;
  /** The track number as written when it isn't a number (e.g. "A1"); trackNo is then null. */
  trackText: string | null;
  /** The disc number as written when it isn't a number (e.g. "Disc A"); discNo is then null. */
  discText: string | null;
  /** Artwork cache file name (load with `artUrl`), per the artwork source order. */
  art: string | null;
  /** Has the favorites tag (always false while favorites are off). */
  favorite: boolean;
}

/** [trackId, value] — one entry per value of a (possibly multi-value) tag. */
export type TagValuePair = [number, string];

/** One colloquial tag name, for the "Group by" / "Sort by" pickers. */
export interface TagName {
  name: string;
  /** At least one track has a value for it. */
  inLibrary: boolean;
  allowGroup: boolean;
  allowSort: boolean;
}

/** One native tag key and the colloquial name it is grouped/displayed under. */
export interface TagDefinition {
  tag: string;
  colloquialName: string;
  /** What a blank name resets to. */
  defaultName: string;
  /** Supplies a track-list column (Title, Artist, …); can't be renamed. */
  locked: boolean;
  trackCount: number;
  /** Most common value (truncated). */
  sample: string | null;
  allowGroup: boolean;
  allowSort: boolean;
  /** A custom field Pulsar can write (e.g. as the favorites tag). */
  writable: boolean;
}

/** Result of a tag write (library/tag_writer.rs `TagWriteResult`). */
export interface TagWriteResult {
  /** New summaries of the tracks whose files were written. */
  updated: TrackSummary[];
  /** [trackId, reason] for tracks that couldn't be written (files left unchanged). */
  failed: [number, string][];
}

/** Result of renaming a tag (commands/library.rs `TagNameResult`). */
export interface TagNameResult {
  definitions: TagDefinition[];
  /** Simple-mode auto-playlists that followed the rename, and `[id, reason]` for any that couldn't. */
  playlists: { updated: string[]; failed: [string, string][] };
}

// ---- library/scanner.rs ----

export type ScanPhase = "discovering" | "reading" | "removing" | "done";

export interface ScanProgress {
  phase: ScanPhase;
  discovered: number;
  total: number;
  processed: number;
  added: number;
  updated: number;
  removed: number;
  /** Files found at a new path; their tracks keep their ids. */
  moved: number;
  /** Files not imported. */
  skipped: number;
  /** Files imported with a problem (e.g. unreadable synced lyrics). */
  warnings: number;
}

export type ScanIssueKind = "skipped" | "warning";

export interface ScanIssue {
  kind: ScanIssueKind;
  path: string;
  message: string;
}

/** Problems found by the most recent scan. */
export interface ScanReport {
  /** Unix seconds; null until the first scan of this session. */
  startedAt: number | null;
  /** null while that scan is running. */
  finishedAt: number | null;
  issues: ScanIssue[];
  truncated: boolean;
}

export interface ScanLogEntry {
  timestamp: number;
  path: string;
  message: string;
}

// ---- commands/library.rs ----

export interface LibraryStatus {
  dbProblem: DbProblem | null;
  scanning: boolean;
  progress: ScanProgress | null;
}

/** Why the library database can't be used, which decides what the UI offers. */
export interface DbProblem {
  kind: "damaged" | "newer" | "unavailable";
  message: string;
}

/** What Rebuild library recovered from the old file. */
export interface SalvageCounts {
  dates: number;
  tags: number;
}

// ---- playback/engine.rs ----

export type PlaybackStatus = "stopped" | "playing" | "paused";

export interface PlaybackSnapshot {
  status: PlaybackStatus;
  trackId: number | null;
  queueIndex: number | null;
  positionMs: number;
  durationMs: number | null;
  volume: number;
  muted: boolean;
  mode: PlaybackMode;
  deviceName: string | null;
  /** Unix ms when positionMs was measured. */
  sampledAt: number;
}

export interface PositionEvent {
  trackId: number | null;
  positionMs: number;
  durationMs: number | null;
  /** Unix ms when the position was measured. */
  sampledAt: number;
}

/** A track stopped being the playing track (engine.rs `TrackFinishedEvent`). */
export interface TrackFinishedEvent {
  trackId: number;
  /** Audible time actually played. */
  playedMs: number;
  durationMs: number | null;
  reason: "ended" | "skipped" | "stopped";
}

export interface PlaybackErrorEvent {
  trackId: number | null;
  message: string;
}

// ---- playback/queue.rs ----

export interface QueueSnapshot {
  trackIds: number[];
  currentIndex: number | null;
}

// ---- playlists/ (auto.rs: TOML shape, snake_case on purpose: it IS the file) ----

export type PlaylistKind = "folder" | "manual" | "auto";

export interface PlaylistNode {
  /** Path relative to the playlist folder, "/"-separated (e.g. "Rock/Trip.m3u8"). */
  id: string;
  kind: PlaylistKind;
  /** Folder name or playlist title. */
  name: string;
  children: PlaylistNode[];
}

export interface PlaylistTree {
  root: string;
  nodes: PlaylistNode[];
}

export interface PlaylistEntry {
  /** null = the file isn't in the library. */
  trackId: number | null;
  path: string;
}

export type AutoMode = "simple" | "sql";
export type MatchMode = "all" | "any";
export type RuleOp =
  | "is"
  | "is_not"
  | "contains"
  | "not_contains"
  | "starts_with"
  | "ends_with"
  | "matches"
  | "in"
  | "less_than"
  | "greater_than"
  | "is_empty"
  | "is_not_empty";

export interface AutoRule {
  /** Colloquial tag name or a file field ("<Time>", ...). */
  field: string;
  op: RuleOp;
  value: string;
}

export interface AutoPlaylist {
  title: string;
  description: string;
  mode: AutoMode;
  match: MatchMode;
  /** 0 = no limit. */
  limit: number;
  sql: string;
  /** field "" = none, "<Random>" = shuffle. */
  sort: { field: string; dir: SortDir };
  rules: AutoRule[];
}

export interface PlaylistDetail {
  id: string;
  kind: PlaylistKind;
  title: string;
  description: string;
  allowDuplicates: boolean;
  entries: PlaylistEntry[];
  auto: AutoPlaylist | null;
  sql: string | null;
  error: string | null;
  refreshedAt: number | null;
}

export interface AutoPreview {
  sql: string;
  count: number | null;
  error: string | null;
}

// ---- modules/mod.rs, commands/modules.rs ----

export type SettingKind = "boolean" | "number" | "text" | "choice";

/** One field of a module's settings page, from its module.toml. */
export interface ModuleSettingField {
  key: string;
  type: SettingKind;
  label: string;
  help: string;
  /** Sub-section of the module's Settings group. */
  section?: string;
  default: unknown;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  options?: { value: string; label: string }[];
}

/** ok: can be enabled; error: broken manifest/folder; incompatible: needs a newer module API or Pulsar (see `error`). */
export type ModuleStatus = "ok" | "error" | "incompatible";

export interface ModuleInfo {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  api: number;
  /** The oldest Pulsar the module runs on (`min_pulsar`), or "" when the manifest doesn't say. */
  minPulsar: string;
  main: string;
  folder: string;
  settings: ModuleSettingField[];
  status: ModuleStatus;
  error: string | null;
  /** An official module from Pulsar's bundled folder. */
  official: boolean;
  /** A module in the user's folder that replaces the official module of the same id. */
  overridesOfficial: boolean;
  /** With `overridesOfficial`: the version of the official module it replaces. */
  officialVersion: string | null;
}

export interface ModuleList {
  modules: ModuleInfo[];
  config: ModulesConfig;
  apiVersion: number;
  folder: string;
}

/** "Install from zip…": a checked, staged module waiting for confirmation. */
export interface ZipPreview {
  /** Passed back to install or cancel. */
  token: string;
  /** The module in the zip. */
  module: ModuleInfo;
  /** The module with the same id that is installed now (official or the user's). */
  installed: ModuleInfo | null;
}
