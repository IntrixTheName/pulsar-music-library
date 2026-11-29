// Type declarations for Pulsar's module API, version 1.
//
// Copy this file next to your module (or reference it with JSDoc:
// `/** @param {import("./pulsar").Pulsar} pulsar */`) to get completion and
// type checking in your editor. The full reference is
// docs/modules/api-reference.md.
//
// Stability: names in this file are API 1. They can gain optional fields and
// new methods, but nothing is renamed or removed without a new API version.

/** Calling it undoes a registration or subscription. */
export type Unsubscribe = () => void;

/**
 * Draws into `element`, an empty <div> Pulsar owns. Return a cleanup function
 * if you need to stop timers or listeners when the element goes away.
 */
export type Mount = (element: HTMLElement) => void | (() => void);

// ---- Library -------------------------------------------------------------------

export interface Track {
  /** Stays the same when a scan finds the file moved or renamed; changes after Force rescan (see `library.reset`). */
  id: number;
  path: string;
  /** The title tag, or the file name without extension. */
  title: string;
  /** Multi-value tags are joined with "; ". */
  artist: string | null;
  album: string | null;
  albumArtist: string | null;
  genre: string | null;
  /** The year as written ("2004", or "2004-05-01" shortened to the year). */
  year: string | null;
  /** A number, or the text as written when it isn't one ("A1"). */
  trackNumber: number | string | null;
  discNumber: number | string | null;
  durationMs: number | null;
  /** "MP3", "FLAC", … */
  format: string | null;
  /** kbit/s. */
  bitrate: number | null;
  /** Unix ms. */
  dateAdded: number | null;
  /** Always false while favorites are off. */
  favorite: boolean;
}

/** One field of a track, by format-neutral id. */
export interface TrackField {
  /** Permanent id: "artist", "year", "track_number"…, or a custom field's own name ("LOVE RATING"). */
  id: string;
  /** Current display name (follows renames in Settings › Library › Tags). */
  name: string;
  /** The native key the values were read from ("TPE1", "ARTIST", "TXXX" description…). */
  key: string;
  /** Always an array; multi-value tags have several entries. */
  values: string[];
}

export interface RawTag {
  key: string;
  index: number;
  value: string;
  /**
   * How this value is stored: a TXXX frame, an MP4 `----` field, or a
   * Vorbis or APE key outside the standard table. `TXXX:REPLAYGAIN_TRACK_GAIN` is
   * custom here, though its field isn't (`FieldInfo.custom`), and one key can hold
   * both kinds (`TXXX:USLT` beside a real `USLT`).
   */
  custom: boolean;
}

export interface TrackTags {
  trackId: number;
  fields: TrackField[];
  /** Every stored row, for tag-editor-style modules. */
  raw: RawTag[];
}

export interface FieldInfo {
  id: string;
  name: string;
  /** Native keys stored under this field in the library. */
  keys: string[];
  trackCount: number;
  /**
   * Not one of Pulsar's standard fields. This is what a field means, not how it is
   * stored: `replaygain_track_gain` isn't custom, though its TXXX values are (`RawTag.custom`).
   */
  custom: boolean;
  /** `setTag` (custom fields) or `writeTags` (standard fields) can write it. */
  writable: boolean;
}

/** A standard field `writeTags` can write. */
export interface EditableField {
  id: string;
  /** Current display name. */
  name: string;
  /** Usually several values (artists, genres); editors split input on ";". */
  multiValue: boolean;
  /** Tag types it can be stored in: "id3v24", "id3v23", "vorbis", "mp4", "ape". */
  formats: string[];
}

/**
 * Fields to write: neutral ids ("artist", "year") or native keys
 * ("TDRC") for standard fields, names for custom fields → the new values
 * (an empty array removes the field).
 */
export type TagChanges = Record<string, string[]>;

export interface WriteResult {
  /** Tracks whose files were written. */
  updated: number[];
  /** Tracks left unchanged, with the reason. */
  failed: { trackId: number; reason: string }[];
}

export interface LyricLine {
  timeMs: number;
  /** Empty for a timed gap (an instrumental part). */
  text: string;
  /** A section break follows this line (absent when there is none). */
  breakAfter?: boolean;
}

/** One lyrics text of a track. */
export interface Lyrics {
  /** Native key it was read from: "SYLT" (synchronized), "USLT", "LYRICS"… */
  key: string;
  /** Has timestamps (`lines` is set): a SYLT frame, or LRC text in a lyrics field. */
  synced: boolean;
  /** ID3v2 language ("eng"; "" when unset) and content description; null in formats without them. */
  language: string | null;
  description: string | null;
  /** The text as stored (SYLT frames as LRC text). */
  text: string;
  /** Timed lines sorted by time, when the text has timestamps. */
  lines: LyricLine[] | null;
}

export interface TrackLyrics {
  trackId: number;
  /** Synchronized versions first; empty when the track has none. */
  lyrics: Lyrics[];
  /**
   * The file can hold several versions told apart by language and
   * description (ID3v2: MP3, AAC, WAV, AIFF). Other formats hold one.
   */
  multipleVersions: boolean;
}

/** One lyrics text for `setLyrics`. */
export interface LyricsInput {
  /** Synchronized: `lines` is written (a SYLT frame, or LRC text in other formats); else `text`. */
  synced: boolean;
  /** ID3v2 only: three letters ("eng"); "" = unknown. */
  language?: string;
  /** ID3v2 only: tells versions with the same language apart ("Romaji"). */
  description?: string;
  text?: string;
  lines?: LyricLine[];
}

/** An album as Pulsar groups them in the Albums view. */
export interface Album {
  /** Album artist + album, or (no album artist) folder + album. */
  key: string;
  album: string | null;
  /** The album artist, else the one artist all tracks share, else "Various Artists". */
  artist: string;
  albumArtist: string | null;
  /** Folder of the first track. */
  folder: string;
  year: string | null;
  /** In album order: disc, track number, title. */
  trackIds: number[];
}

/** A `library.query` result. Blobs come back as null. */
export interface QueryResult {
  columns: string[];
  rows: (number | string | null)[][];
}

export interface ScanIssue {
  /** "skipped": not imported; "warning": imported with something left out. */
  kind: "skipped" | "warning";
  path: string;
  message: string;
  /** The track, when the file is in the library. */
  trackId: number | null;
}

export interface ScanIssues {
  /** Unix ms; null until the first scan of this session. */
  startedAt: number | null;
  /** null while that scan runs. */
  finishedAt: number | null;
  /** More issues were found than are kept. */
  truncated: boolean;
  issues: ScanIssue[];
}

export interface LeftoverFiles {
  /** `*.pulsar-tmp` / `*.pulsar-bak` files under the watched folders. */
  files: { path: string; kind: "temporary" | "backup"; size: number | null; modified: number | null }[];
  foldersSearched: number;
}

/** One tag of a file, as stored (`getFileTags`). */
export interface FileTagRow {
  /** ID3v2: the frame ("TIT2", "TXXX:USLT", "TXXX:" for an empty description). Otherwise the native key. */
  frame: string;
  /** The key a scan stores it under: what to count in `tag_values`. A `TXXX:USLT` frame counts under "USLT". */
  key: string;
  /** Pulsar's name for that key, when it has one. */
  field: string | null;
  /** Stored as a custom tag: TXXX, an MP4 `----` field, a Vorbis or APE key outside the standard table. Null isn't used since scans record it. */
  custom: boolean | null;
  /** Empty for a frame that isn't text. */
  values: string[];
  /** Bytes of a frame that isn't text, or whose text can't be read. */
  size: number | null;
  /** "language eng", "empty description", "compressed or encrypted…". */
  note: string | null;
}

/** What a track's file holds, read now (`getFileTags`). */
export interface FileTags {
  trackId: number;
  path: string;
  /** "ID3v2.3", "Vorbis comments", …; null when the file has no tag. */
  tag: string | null;
  /** The rows are the file's ID3v2 frames in file order, rather than what the scanner reads. */
  frames: boolean;
  /** Why an ID3v2 tag's frames can't be listed. */
  notice: string | null;
  rows: FileTagRow[];
  /** An ID3v1 tag's fields, when the file has one. */
  id3v1: { name: string; value: string }[] | null;
}

/** A watched folder. */
export interface LibraryFolder {
  id: string;
  path: string;
  /** The folder exists now (a drive may be unplugged). */
  available: boolean;
}

/** Where a track should go (`planMoves`, `moveFiles`). */
export interface MoveItem {
  trackId: number;
  /** Relative to the track's watched folder, with `/`, without the extension. */
  path: string;
}

export interface PlannedMove {
  trackId: number;
  from: string;
  to: string;
  /** Both relative to the watched folder, with the extension. */
  fromRel: string;
  toRel: string;
}

/** A folder image that follows its music. */
export interface ImageMove {
  from: string;
  to: string;
}

/** What a move would do. */
export interface MovePlan {
  moves: PlannedMove[];
  /** Items that won't move, with the reason. */
  conflicts: { trackId: number; path: string; reason: string }[];
  /** Already where the item says. */
  unchanged: number;
  images: ImageMove[];
  /** The watched folders involved. */
  folders: string[];
}

/** What a move did. */
export interface MoveResult {
  moved: PlannedMove[];
  failed: { trackId: number; path: string; reason: string }[];
  images: ImageMove[];
  imagesKept: { path: string; reason: string }[];
  foldersRemoved: number;
}

/** A music file in an Inbox folder (`listInbox`). */
export interface InboxFile {
  /** Relative to the Inbox, with `/`. */
  file: string;
  size: number;
  /** The extension, lower case. */
  format: string;
  /** kbit/s. */
  bitrate: number | null;
  durationMs: number | null;
  sampleRate: number | null;
  channels: number | null;
  fields: TrackField[];
  /** The file can't be read, so it can't be imported. */
  error: string | null;
}

/** Where a file in the Inbox goes, and how. */
export interface ImportItem {
  /** Relative to the Inbox. */
  file: string;
  /** A watched folder, from `getFolders`. */
  folderId: string;
  /** Relative to that folder, with `/`, without the extension. */
  path: string;
  /** A preset from `export.presets()`, or "custom" with `custom`; "copy" (the default) keeps the file's format. */
  format?: string;
  /** The settings when `format` is "custom", as in `SyncRecipe`. */
  custom?: CustomFormat;
  /** Fields to remove from the imported copy (`checkRemovable` says which can be). */
  strip?: string[];
}

/** What an import would do. */
export interface ImportPlan {
  imports: { file: string; target: string; targetRel: string; converted: boolean }[];
  /** Files that won't be imported, with the reason. */
  conflicts: { file: string; path: string; reason: string }[];
  /** Folder images that come along. */
  images: ImageMove[];
  needsFfmpeg: boolean;
  /** The Inbox folder. */
  root: string;
  /** The watched folders files go to. */
  folders: string[];
}

/** One track's `measureLoudness` values. */
export interface TrackLoudness {
  trackId: number;
  /** EBU R128 integrated loudness in LUFS. Null when silent, under 400 ms long, or an error. */
  loudness: number | null;
  /** True peak, linear: 1 is full scale, and it can exceed that. */
  peak: number | null;
  /** Opus audio, whichever the file's extension: it takes `r128_*` fields rather than `replaygain_*`. */
  opus: boolean;
  /** Why it couldn't be measured. */
  error: string | null;
}

/** One group's `measureLoudness` values. */
export interface GroupLoudness {
  /** Its position in the request: a cancelled job leaves out unfinished groups. */
  index: number;
  /** In the order asked. */
  tracks: TrackLoudness[];
  /** Across the group's tracks, as if played in one go (not an average). Null when nothing could be measured. */
  loudness: number | null;
  /** The highest of its tracks. */
  peak: number | null;
  /** False when a track failed, so `loudness` and `peak` leave it out. */
  complete: boolean;
}

/** A `measureLoudness` result. A cancelled job lists the groups that finished. */
export interface LoudnessResult {
  groups: GroupLoudness[];
}

/** What an import did. */
export interface ImportResult {
  /** `trackId` is null when the scan that assigns it didn't reach the file. */
  imported: { file: string; path: string; trackId: number | null; converted: boolean }[];
  failed: { file: string; path: string; reason: string }[];
  /** Imported, but the original couldn't go to the recycle bin, so it stayed. */
  notRecycled: { file: string; reason: string }[];
  images: ImageMove[];
  imagesKept: { path: string; reason: string }[];
}

export interface LibraryApi {
  /** The given tracks in the order asked (unknown ids left out), or every track. */
  getTracks(trackIds?: number[]): Promise<Track[]>;
  getTags(trackIds: number[]): Promise<TrackTags[]>;
  /** Every field present in the library. */
  getFields(): Promise<FieldInfo[]>;
  /** Image URLs usable in <img src>; null when a track has no artwork. */
  getArtwork(trackIds: number[]): Promise<{ trackId: number; url: string | null }[]>;
  /** Same matching as the search box: every word in title, artist, album or album artist. */
  search(query: string, options?: { limit?: number }): Promise<number[]>;
  /** Start a scan of the watched folders. Refused while one is running. */
  rescan(): Promise<void>;
  /** Star or un-star tracks (refused while favorites are off). */
  setFavorite(trackIds: number[], favorite: boolean): Promise<WriteResult>;
  /**
   * Write a custom field (e.g. "LOVE RATING", or "favorite") through Pulsar's
   * safe-write protocol, replacing its values. Standard fields are refused.
   * An empty `values` removes the field.
   */
  setTag(trackId: number, key: string, values: string[]): Promise<WriteResult>;
  /**
   * Remove value `index` (0-based, file order) of a custom field.
   * Without `index`, the WHOLE field is removed (every value); pass an index
   * to remove a single value. Removing the last value deletes the field.
   */
  removeTag(trackId: number, key: string, index?: number): Promise<WriteResult>;
  /** Lyrics of each track, with timed lines for synchronized lyrics. */
  getLyrics(trackIds: number[]): Promise<TrackLyrics[]>;
  /** Every album, or only the albums containing `trackIds` (with all their tracks). */
  getAlbums(trackIds?: number[]): Promise<Album[]>;
  /**
   * One read-only SQL query over the views `track_info`,
   * `tag_values` and `tag_definitions` (the same rules as auto-playlist SQL,
   * but any columns). `?` placeholders take `params` in order. Stopped after
   * 10 seconds.
   */
  query(sql: string, params?: (string | number | boolean | null)[]): Promise<QueryResult>;
  /** Files the most recent scan skipped or imported with a problem. */
  getScanIssues(): Promise<ScanIssues>;
  /** Look for leftover temporary/backup files of interrupted tag writes (a job). */
  findLeftoverFiles(): Promise<Job<LeftoverFiles>>;
  /**
   * Replace ALL lyrics of a track (every lyrics text `getLyrics`
   * returns) with `lyrics`, through the safe-write protocol. ID3v2 files get
   * one USLT/SYLT frame per entry (language + description must be unique per
   * kind); other formats hold one entry. An empty array removes the lyrics.
   */
  setLyrics(trackId: number, lyrics: LyricsInput[]): Promise<WriteResult>;
  /**
   * Write several fields of one track in one safe write (standard
   * fields included). The whole write is refused when one field can't be
   * stored in the file (the reason is in `failed`).
   */
  writeTags(trackId: number, changes: TagChanges): Promise<WriteResult>;
  /** `writeTags` for many tracks, file by file, as a job (result: a WriteResult). */
  writeTagsBatch(entries: { trackId: number; changes: TagChanges }[]): Promise<Job<WriteResult>>;
  /**
   * Decode tracks with Pulsar's own decoders and measure their
   * loudness and true peak, as a job. Writes nothing. Each group's tracks are
   * also measured together, which is what album gain needs: pass an album's
   * tracks as one group. `threads`: files decoded at once; 0 (the default) is
   * one less than the number of CPU cores.
   */
  measureLoudness(groups: number[][], options?: { threads?: number }): Promise<Job<LoudnessResult>>;
  /** The standard fields `writeTags` can write. */
  getEditableFields(): Promise<EditableField[]>;
  /**
   * Read one track's file now, without writing anything. ID3v2
   * tags list every frame as stored, duplicates included; frames that aren't
   * text give their id and size only. Other formats, and ID3v2 tags Pulsar's
   * frame parser refuses, give what the scanner reads.
   */
  getFileTags(trackId: number): Promise<FileTags>;
  /** The watched folders. */
  getFolders(): Promise<LibraryFolder[]>;
  /** What `moveFiles` would do, changing nothing. Refused while a scan runs. */
  planMoves(items: MoveItem[]): Promise<MovePlan>;
  /**
   * Move library files inside their own watched folders, as a job.
   * Pulsar asks the user to confirm each run; null when they decline. A file
   * is renamed only: nothing is overwritten, and the track keeps its id, tags
   * and date added. Refused if a scan is running when the call starts.
   */
  moveFiles(items: MoveItem[]): Promise<Job<MoveResult> | null>;
  /** For each key, why it can't be removed from a file (`reason`), or null. */
  checkRemovable(keys: string[]): Promise<{ key: string; reason: string | null }[]>;
  /**
   * The music files in an Inbox folder: a root from `export.pickRoot`.
   * The folder isn't scanned or watched; call this to refresh. A job.
   */
  listInbox(rootId: string): Promise<Job<{ root: string; files: InboxFile[] }>>;
  /** What `importFiles` would do, changing nothing. Refused while a scan runs. */
  planImport(request: { rootId: string; items: ImportItem[] }): Promise<ImportPlan>;
  /**
   * Bring files from an Inbox folder into a watched folder, as a
   * job. Pulsar asks the user to confirm each run; null when they decline.
   * Nothing is overwritten. A file with nothing to change is moved; otherwise
   * a new file is made and checked, and the original goes to the recycle bin.
   * A scan then gives the files their track ids.
   */
  importFiles(request: { rootId: string; items: ImportItem[] }, options?: { ffmpeg?: string; threads?: number }): Promise<Job<ImportResult> | null>;
  /**
   * Every embedded picture of each track (all tags, file order)
   * and the folder image of its folder. The images are copied into Pulsar's
   * artwork cache for this session, so their URLs and names stay valid.
   */
  getPictures(trackIds: number[]): Promise<TrackPictures[]>;
  /**
   * Per track, the embedded cover the library shows (front
   * cover, else the first picture) and the folder image: an overview of many
   * albums without reading every file. Omit `trackIds` for all tracks.
   */
  getArtSources(trackIds?: number[]): Promise<ArtSources>;
  /**
   * Change the embedded pictures of each track, file by file, as
   * a job (the safe-write protocol: the read-back must hold exactly the new
   * pictures, every tag value and the audio unchanged).
   */
  writePictures(trackIds: number[], action: PictureAction): Promise<Job<PictureWriteResult>>;
  /**
   * Save `image` (JPEG or PNG) as the folder image of every
   * folder holding one of the tracks, named after the first name in Settings
   * › Library › Artwork ("cover.jpg"). Where an image would be replaced (or
   * would still be used instead), nothing is written and the file is listed
   * in `existing`, unless `replace` is set: those files then go to the
   * recycle bin first.
   */
  saveFolderImage(trackIds: number[], image: string, options?: { replace?: boolean }): Promise<FolderImageResult>;
}

/** An image in Pulsar's artwork cache. */
export interface ImageInfo {
  /** The cache name ("<hash>.jpg"); API calls refer to images by it. */
  image: string;
  /** For `<img src>`. */
  url: string;
  mime: string;
  /** Pixels (0 when unknown). */
  width: number;
  height: number;
  bytes: number;
}

/** ID3v2 picture types (MP4 pictures have none and read as "other"). */
export type PictureType =
  | "other" | "icon" | "other-icon" | "front" | "back" | "leaflet" | "media" | "lead-artist" | "artist"
  | "conductor" | "band" | "composer" | "lyricist" | "recording-location" | "during-recording"
  | "during-performance" | "screen-capture" | "bright-fish" | "illustration" | "band-logo" | "publisher-logo";

export interface EmbeddedPicture extends ImageInfo {
  type: PictureType;
  description: string;
}

export interface TrackPictures {
  trackId: number;
  pictures: EmbeddedPicture[];
  /** The image the library uses as the folder image of the track's folder. */
  folderImage: (ImageInfo & { path: string }) | null;
  /** Why the file couldn't be read. */
  error: string | null;
}

export interface ArtSources {
  /** Image names; look them up in `images`. */
  tracks: { trackId: number; embedded: string | null; folder: string | null }[];
  images: Record<string, ImageInfo>;
}

/**
 * What `writePictures` does to each file. Images are cache names
 * (from `getPictures`, `images.import`, `files.openImage`).
 * - `set`: embed `image` (JPEG/PNG) as a picture of `type` (default "front"),
 *   replacing the pictures of that type, or every picture with `replaceAll`.
 *   A front cover goes first.
 * - `remove`: the pictures of `types` or with the content of `images`; all when neither is given.
 * - `setType`: give the picture with the content of `image` (default: the one
 *   shown as the cover) the type; a new front cover turns others into "other".
 * - `resize`: re-encode pictures larger than `maxSize` px as JPEG at `quality` (1–100).
 */
export type PictureAction =
  | { kind: "set"; image: string; type?: PictureType; description?: string; replaceAll?: boolean }
  | { kind: "remove"; types?: PictureType[]; images?: string[] }
  | { kind: "setType"; image?: string; type: PictureType }
  | { kind: "resize"; maxSize: number; quality: number; images?: string[] };

export interface PictureWriteResult extends WriteResult {
  /** Tracks that already were as asked. */
  unchanged: number[];
}

export interface FolderImageResult {
  written: string[];
  /** Files moved to the recycle bin. */
  recycled: string[];
  /** Without `replace`: files in the way (nothing written in their folders). */
  existing: string[];
  failed: { folder: string; reason: string }[];
  /** Tracks whose artwork changed. */
  updated: number[];
}

/** Images in Pulsar's artwork cache. */
export interface ImagesApi {
  /**
   * Copy an image (a pasted or dropped file, fetched bytes) into the cache.
   * JPEG and PNG are kept as they are; WebP, GIF and BMP become PNG. Up to 32 MB.
   */
  import(data: Blob | ArrayBuffer | Uint8Array): Promise<ImageInfo>;
  get(image: string): Promise<ImageInfo | null>;
  /** A copy fitted into `maxSize` px as JPEG (`quality` default 90); the image itself when it fits. */
  resize(image: string, options: { maxSize: number; quality?: number }): Promise<ImageInfo>;
}

export interface PlaylistsApi {
  /** The tracks of a playlist in order (entries whose file isn't in the library are left out). */
  getTrackIds(playlistId: string): Promise<number[]>;
  /** Every playlist (not folders), in sidebar order; `folder` is "A/B" or "". */
  list(): Promise<PlaylistInfo[]>;
}

export interface PlaylistInfo {
  id: string;
  name: string;
  kind: "manual" | "auto";
  folder: string;
}

// ---- Export (Sync) -------------------------------------------------------

/** A destination folder the user picked for this module. */
export interface ExportRoot {
  id: string;
  path: string;
  /** The folder exists now (a removable drive may be unplugged). */
  available: boolean;
}

export interface FormatPreset {
  /** "copy", "mp3-v0", "mp3-v2", "mp3-320", "aac-256", "aac-128", "opus-160", "opus-96". */
  id: string;
  label: string;
  /** Null for "copy" (the source's extension). */
  extension: string | null;
  /** The ffmpeg encoder it needs. */
  encoder: string | null;
}

/** A format from checked fields; see `export.encoders`. */
export interface CustomFormat {
  /** An `EncoderInfo` id. */
  encoder: string;
  /** One of the encoder's `modes`. */
  mode: string;
  /** Within the mode's min and max; unused for "lossless". */
  value?: number;
  /** One of the encoder's `sampleRates`; null keeps the source's. */
  sampleRate?: number | null;
  /** 1 or 2; null keeps the source's. */
  channels?: number | null;
}

/** An encoder a `CustomFormat` can use. */
export interface EncoderInfo {
  /** "mp3", "aac", "opus", "vorbis", "flac", "alac". */
  id: string;
  label: string;
  /** The copy's extension. */
  extension: string;
  /** The ffmpeg encoder it needs; `checkFfmpeg` says whether it exists. */
  encoder: string;
  modes: { mode: "cbr" | "vbr" | "lossless"; label: string; min: number; max: number; step: number; default: number; unit: string }[];
  sampleRates: number[];
}

/** How one copy is made; changing it makes the next sync write the file again. */
export interface SyncRecipe {
  /** A `FormatPreset` id, or "custom" with `custom`; default "copy". */
  format?: string;
  /** The settings when `format` is "custom". */
  custom?: CustomFormat;
  /** Fields to change on the copy, as for `library.writeTags`. */
  tags?: TagChanges;
  /** Keep lyrics (default true). */
  lyrics?: boolean;
  artwork?: { mode: "keep" } | { mode: "strip" } | { mode: "resize"; maxSize: number; quality: number };
}

export interface SyncRequest {
  /** From `export.pickRoot` / `export.roots`. */
  rootId: string;
  /** Several profiles may share a folder; each owns only the files it wrote. */
  profileId: string;
  /** `path`: relative to the root with "/", without extension (added from the format). */
  items: { trackId: number; path: string; recipe: SyncRecipe }[];
  /** Written as `<path>.m3u8` with paths relative to it; tracks not in `items` are left out. */
  playlists?: { path: string; title: string; trackIds: number[] }[];
  /**
   * Put before each playlist entry, for a player that needs its own paths; each entry is then this
   * plus the track's path from the root, joined with "/" (or "\" if the prefix only uses that).
   * Empty or omitted: entries relative to the playlist.
   */
  playlistPrefix?: string;
  /**
   * Pulsar 0.5. With a prefix: leave out this many folders from the front of each track's path
   * before the prefix is put on (the file name always stays). Ignored without a prefix. Default 0.
   */
  playlistCut?: number;
  /** Write every item again, even when nothing changed. Files Pulsar didn't write stay protected. */
  force?: boolean;
}

export interface SyncPlan {
  add: { trackId: number | null; path: string; reason: string }[];
  update: { trackId: number | null; path: string; reason: string }[];
  /** Files this profile wrote that are no longer selected. */
  remove: string[];
  /** Items that won't be written (two tracks on one path, a file Pulsar didn't write in the way, a path too long…). */
  conflicts: { path: string; trackIds: number[]; reason: string }[];
  unchanged: number;
  /** This profile never wrote to the folder. */
  firstSync: boolean;
  /** Estimated bytes written, and bytes of the files to remove. */
  bytes: number;
  bytesRemoved: number;
  /** Unix ms of the last finished sync. */
  lastSync: number | null;
  /** The first entry of the first playlist that has any, as it will be written. */
  playlistExample: string | null;
}

export interface SyncOptions {
  /** Delete the files `plan.remove` lists (default false: they stay). */
  allowRemovals?: boolean;
  /** Path of ffmpeg.exe, needed for conversions. */
  ffmpeg?: string;
  /** Parallel copies/conversions; 0 or omitted: CPU cores − 1. */
  threads?: number;
  /** For the job label. */
  name?: string;
}

export interface SyncResult {
  written: number;
  removed: number;
  /** Removals not done because `allowRemovals` was false. */
  removalsSkipped: number;
  /** Files no longer selected that changed at the destination since Pulsar wrote them: left in place and forgotten. */
  kept: { path: string; reason: string }[];
  failed: { path: string; reason: string }[];
  cancelled: boolean;
}

/**
 * Copies of library tracks in folders outside the library (Pulsar
 * Sync). A module writes only under folders the user picked, and only
 * deletes files it wrote there.
 */
export interface ExportApi {
  /** The user picks a folder in a dialog; it becomes one of this module's roots. Null when cancelled. */
  pickRoot(options?: { title?: string }): Promise<ExportRoot | null>;
  roots(): Promise<ExportRoot[]>;
  /** Stop writing there (the files stay). */
  forgetRoot(rootId: string): Promise<boolean>;
  presets(): Promise<FormatPreset[]>;
  /** The encoders a custom format can use. */
  encoders(): Promise<EncoderInfo[]>;
  /** What a custom format does, for showing it read-only. Rejects when a field isn't allowed. */
  formatInfo(format: CustomFormat): Promise<{ extension: string; encoder: string; kbps: number; command: string }>;
  /** The version line and which encoders (`EncoderInfo.encoder`) the ffmpeg at `path` has. */
  checkFfmpeg(path: string): Promise<{ version: string; encoders: Record<string, boolean> }>;
  /** What a sync would do; writes nothing. */
  plan(request: SyncRequest): Promise<SyncPlan>;
  /** Run the sync as a job (copies and conversions in parallel). */
  sync(request: SyncRequest, options?: SyncOptions): Promise<Job<SyncResult>>;
}

/** Tracks selected in the Library, or in the Playlists view while it is shown. */
export interface Selection {
  trackIds: number[];
  /** "library", or "playlist:<id>". */
  source: string;
}

// ---- Files the user picks ------------------------------------------------------

export interface FileFilter {
  name: string;
  /** Without dots: ["lrc", "txt"]. */
  extensions: string[];
}

/** Text files the user chooses in a system dialog. Modules never pass paths. */
export interface FilesApi {
  /** Pick a text file; resolves to its name and text, or null when cancelled. */
  openText(options?: { title?: string; filters?: FileFilter[] }): Promise<{ name: string; path: string; text: string } | null>;
  /** Pick where to save `text` (UTF-8); resolves to the path, or null when cancelled. Music files are refused. */
  saveText(text: string, options?: { title?: string; defaultName?: string; filters?: FileFilter[] }): Promise<string | null>;
  /** Pick an image (JPEG, PNG, WebP, GIF, BMP); it is imported like `images.import`. */
  openImage(options?: { title?: string }): Promise<(ImageInfo & { name: string }) | null>;
}

// ---- Playback and queue --------------------------------------------------------

export type PlaybackStatus = "stopped" | "playing" | "paused";
export type PlaybackMode = "sequential" | "repeat_one" | "repeat_all" | "shuffle";

export interface PlaybackState {
  status: PlaybackStatus;
  trackId: number | null;
  queueIndex: number | null;
  positionMs: number;
  durationMs: number | null;
  /** Unix ms when positionMs was measured: while playing, the position now is positionMs + (Date.now() - sampledAt). */
  sampledAt: number;
  /** 0–1. */
  volume: number;
  muted: boolean;
  mode: PlaybackMode;
}

export interface Position {
  trackId: number | null;
  positionMs: number;
  durationMs: number | null;
  sampledAt: number;
}

export interface PlaybackApi {
  getState(): Promise<PlaybackState>;
  getPosition(): Promise<Position>;
  play(): Promise<void>;
  pause(): Promise<void>;
  toggle(): Promise<void>;
  stop(): Promise<void>;
  next(): Promise<void>;
  previous(): Promise<void>;
  seek(positionMs: number): Promise<void>;
}

export interface QueueSnapshot {
  trackIds: number[];
  currentIndex: number | null;
}

export interface UpcomingItem {
  /** Queue index (for `playAt`). */
  index: number;
  trackId: number;
}

export interface QueueApi {
  get(): Promise<QueueSnapshot>;
  /** At the end, right after the playing track, or before queue index `at`. */
  insert(trackIds: number[], at: "end" | "next" | number): Promise<void>;
  /** Each item names the track expected at that index; refused (nothing removed) on a mismatch. */
  remove(items: { index: number; trackId: number }[]): Promise<void>;
  /** Move one item so it ends up at index `to`; refused when `trackId` isn't at `index`. */
  move(index: number, trackId: number, to: number): Promise<void>;
  /** Play queue item `index`; refused when `trackId` isn't at `index`. */
  playAt(index: number, trackId: number): Promise<void>;
  clear(): Promise<void>;
  /**
   * What plays after the current track if nothing changes, in
   * the order of the playback mode (default 50, at most 1000). Shuffle's order
   * is decided in advance and drawn again when the queue changes; repeat-one
   * lists what Next would play; repeat-all wraps around once.
   */
  upcoming(count?: number): Promise<UpcomingItem[]>;
}

// ---- Jobs ----------------------------------------------------------------------

export type JobState = "running" | "finished" | "failed" | "cancelled";

export interface JobInfo {
  id: number;
  /** The method that started it ("library.findLeftoverFiles"). */
  kind: string;
  /** What it is doing, for a status line. */
  label: string;
  state: JobState;
  /** Steps done, and the total when known. */
  done: number;
  total: number | null;
  /** The step in progress. */
  message: string | null;
  /** Set when finished. */
  result: unknown;
  /** Set when failed. */
  error: string | null;
  /** Unix ms. */
  startedAt: number;
  finishedAt: number | null;
}

/**
 * Long-running work in Pulsar's backend. It keeps running when the view that
 * started it closes, and is cancelled when the module is turned off.
 */
export interface Job<T = unknown> {
  readonly id: number;
  /** The latest state. */
  info(): JobInfo;
  /** Called on progress and when the job ends. */
  onProgress(handler: (info: JobInfo) => void): Unsubscribe;
  /** Ask the job to stop. Resolves false when it had already ended. */
  cancel(): Promise<boolean>;
  /** The result; rejects with the job's error, or an Error named "AbortError" when cancelled. */
  readonly done: Promise<T>;
}

export interface JobsApi {
  /** This module's running and recently finished jobs. */
  list(): Promise<JobInfo[]>;
  /** A handle for a job started earlier (e.g. by a view that has closed since). */
  get<T = unknown>(jobId: number): Promise<Job<T>>;
}

// ---- Settings and data ---------------------------------------------------------

export type SettingValue = boolean | number | string | null | SettingValue[] | { [key: string]: SettingValue };

export interface SettingsApi {
  /** A setting, falling back to the default in module.toml. */
  get<T = SettingValue>(key: string): Promise<T>;
  getAll(): Promise<Record<string, SettingValue>>;
  /** Declared fields are checked against their type (numbers are clamped). `null` restores the default. */
  set(key: string, value: SettingValue): Promise<SettingValue>;
  /** Called when a setting changes, from the Settings page or `set`. */
  onChange(handler: (key: string, value: SettingValue) => void): Unsubscribe;
}

export interface DataEntry {
  name: string;
  isFolder: boolean;
  size: number;
  /** Unix ms. */
  modified: number | null;
}

/** Files in the module's own data folder; paths are relative ("logs/2026.jsonl"). */
export interface DataApi {
  /** Absolute path of the data folder. */
  folder(): Promise<string>;
  /** null when the file doesn't exist. */
  readText(path: string): Promise<string | null>;
  /** Replaces the file in one step (temporary file + rename). */
  writeText(path: string, text: string): Promise<void>;
  appendText(path: string, text: string): Promise<void>;
  readJson<T = unknown>(path: string): Promise<T | null>;
  writeJson(path: string, value: unknown): Promise<void>;
  /** "" or omitted = the data folder itself. */
  list(path?: string): Promise<DataEntry[]>;
  /** A file or an empty folder. Resolves false when it didn't exist. */
  remove(path: string): Promise<boolean>;
  /**
   * A URL for a file in the data folder, for `import()` (a user's
   * own script, e.g. a custom view), `<img src>` or `fetch`.
   */
  fileUrl(path: string): string;
}

// ---- Events --------------------------------------------------------------------

export interface PulsarEvents {
  "playback.track_changed": { trackId: number | null; previousTrackId: number | null; queueIndex: number | null };
  "playback.state_changed": PlaybackState;
  /** About 4 times a second while playing, and after seeks. */
  "playback.position": Position;
  /** A track stopped being the playing track. `playedMs` is audible time actually heard. */
  "playback.track_finished": {
    trackId: number;
    playedMs: number;
    durationMs: number | null;
    reason: "ended" | "skipped" | "stopped";
  };
  "queue.changed": QueueSnapshot;
  /** Tracks added or re-read (scan, tag write). */
  "library.tracks_changed": { trackIds: number[] };
  "library.tracks_removed": { trackIds: number[] };
  /** A scan found files at a new path; the tracks keep their ids and tags. */
  "library.tracks_moved": { trackIds: number[]; moves: { trackId: number; oldPath: string; newPath: string }[] };
  /** Force rescan or database reset: every track id is gone. */
  "library.reset": Record<string, never>;
  "scan.started": Record<string, never>;
  "scan.finished": { added: number; updated: number; removed: number; moved: number; skipped: number; warnings: number };
  "favorites.changed": { added: number[]; removed: number[] };
  /** One of this module's jobs progressed or ended. */
  "jobs.changed": JobInfo;
  /** The selection `ui.getSelection` returns changed. */
  "library.selection_changed": Selection;
  /**
   * Pulsar 0.5. What `playlists.list()` returns may have changed: a playlist
   * or folder was added, renamed, moved, converted or deleted, the folder was
   * re-read, or another playlist folder was chosen. Not sent when only a
   * playlist's tracks change.
   */
  "playlists.changed": Record<string, never>;
}

export interface EventsApi {
  on<E extends keyof PulsarEvents>(event: E, handler: (payload: PulsarEvents[E]) => void): Unsubscribe;
}

// ---- UI ------------------------------------------------------------------------

export interface MenuItem {
  label: string;
  action?: () => void | Promise<void>;
  disabled?: boolean;
  /** Shows a check mark state. */
  checked?: boolean;
  /** Red, for destructive actions. */
  danger?: boolean;
  /** Draw a divider above this item. */
  separator?: boolean;
  submenu?: MenuItem[];
}

export interface MenuContexts {
  /** Track menus in the Library views and playlists. `source` is "library" or "playlist:<id>". */
  tracks: { trackIds: number[]; source: string };
  /** An album (or disc) header in the Albums view. */
  album: { trackIds: number[]; album: string | null; albumArtist: string | null };
  /** Queue items (right sidebar). */
  queue: { indices: number[]; trackIds: number[] };
  /** A playlist or folder in the Playlists sidebar. */
  playlist: { playlistId: string; kind: "manual" | "auto" | "folder"; name: string };
}

export type MenuKind = keyof MenuContexts;

export interface ViewOptions {
  /** Unique within the module. */
  id: string;
  /** Nav-bar tooltip. */
  label: string;
  /** SVG markup for the nav-bar button (24×24 viewBox, `currentColor`). */
  icon?: string;
  /** The main panel. */
  main: Mount;
  /**
   * The left sidebar; a plain header with the label when omitted. `false`:
   * no left sidebar, the main panel takes its space.
   */
  sidebar?: Mount | false;
  /** The right sidebar; the play queue when omitted. `false`: none. */
  right?: Mount | false;
}

export interface PanelOptions {
  id: string;
  /** Tab label beside "Queue" in the right sidebar. */
  label: string;
  mount: Mount;
}

export interface UiApi {
  registerView(view: ViewOptions): Unsubscribe;
  registerPanel(panel: PanelOptions): Unsubscribe;
  registerMenu<K extends MenuKind>(menu: K, contribute: (context: MenuContexts[K]) => MenuItem[]): Unsubscribe;
  /** Drawn under the fields declared in module.toml, in the module's Settings group. */
  registerSettingsPage(mount: Mount): Unsubscribe;
  /**
   * "Ctrl+Shift+L", "Alt+K", "F7"… Must use Ctrl or Alt (or be F1–F12). Throws
   * when Pulsar or another module already uses the combination.
   */
  registerShortcut(keys: string, run: () => void): Unsubscribe;
  /** A short message in the status bar. */
  showNotice(text: string): void;
  /** Switch to one of this module's views. */
  openView(viewId: string): void;
  /** Open this module's Settings group. */
  openSettings(): void;
  /**
   * Open Pulsar's track menu (play, queue, favorites, Add to
   * playlist, other modules' items) for these tracks at the mouse position.
   * `extra`: the module's own items, above the track items.
   */
  showTrackMenu(trackIds: number[], at: { clientX: number; clientY: number }, extra?: MenuItem[]): void;
  /** Open a menu of the module's own items at the mouse position. */
  showMenu(items: MenuItem[], at: { clientX: number; clientY: number }): void;
  /** Switch to the Library and select these tracks (filters and search are cleared). */
  revealTracks(trackIds: number[]): void;
  /** The tracks selected in the Library, or in the Playlists view while it is shown. */
  getSelection(): Selection;
}

export interface Pulsar {
  readonly apiVersion: 1;
  /** Pulsar's version, e.g. "0.3.0". */
  readonly pulsarVersion: string;
  readonly module: { id: string; name: string; version: string; folder: string };
  readonly library: LibraryApi;
  readonly playback: PlaybackApi;
  readonly queue: QueueApi;
  readonly settings: SettingsApi;
  readonly data: DataApi;
  readonly events: EventsApi;
  readonly ui: UiApi;
  readonly jobs: JobsApi;
  readonly files: FilesApi;
  readonly playlists: PlaylistsApi;
  readonly images: ImagesApi;
  readonly export: ExportApi;
  /** console.* with the module's id in front. */
  readonly log: {
    info(...args: unknown[]): void;
    warn(...args: unknown[]): void;
    error(...args: unknown[]): void;
  };
}

/** What a module's entry point exports. */
export interface PulsarModule {
  activate(pulsar: Pulsar): void | Promise<void>;
  /** Optional: called before the module's registrations are removed. */
  deactivate?(): void | Promise<void>;
}
