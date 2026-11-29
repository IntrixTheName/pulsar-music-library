// Typed IPC layer: every Tauri command and event the frontend uses.
// No `any` here — all payloads are typed against src/types.

import { invoke } from "@tauri-apps/api/core";
import type { JobEvent } from "./modules/jobs";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AlbumsViewConfig,
  ArtSource,
  AutoPlaylist,
  AutoPreview,
  Config,
  DbProblem,
  FavoritesConfig,
  LibraryStatus,
  ModuleList,
  ZipPreview,
  UpdateCheck,
  UpdatesConfig,
  ModulesConfig,
  PlaybackErrorEvent,
  PlaybackMode,
  PlaybackSnapshot,
  PlaylistDetail,
  PlaylistEntry,
  PlaylistsConfig,
  PlaylistTree,
  PositionEvent,
  QueueSnapshot,
  ReplayGainConfig,
  SalvageCounts,
  ScanLogEntry,
  ScanProgress,
  ScanReport,
  TagDefinition,
  TagName,
  TagNameResult,
  TagValuePair,
  TagWriteResult,
  Theme,
  TrackFinishedEvent,
  TracksViewConfig,
  TrackSummary,
} from "./types";

export const api = {
  library: {
    getTracks: () => invoke<TrackSummary[]>("library_get_tracks"),
    getTagNames: () => invoke<TagName[]>("library_get_tag_names"),
    /** One pair per (track, value): multi-value tags yield several pairs per track. */
    getTagValues: (name: string) => invoke<TagValuePair[]>("library_get_tag_values", { name }),
    /** One pair per track; multi-value tags are joined with "; ". */
    getTagDisplayValues: (name: string) =>
      invoke<TagValuePair[]>("library_get_tag_display_values", { name }),
    getTagDefinitions: () => invoke<TagDefinition[]>("library_get_tag_definitions"),
    /**
     * Blank `name` restores the default. Returns the updated table and the
     * auto-playlists that followed the rename.
     */
    setTagName: (tag: string, name: string) =>
      invoke<TagNameResult>("library_set_tag_name", { tag, name }),
    /** Applies to every key sharing `tag`'s name. Returns the updated table. */
    setTagFlags: (tag: string, allowGroup: boolean, allowSort: boolean) =>
      invoke<TagDefinition[]>("library_set_tag_flags", { tag, allowGroup, allowSort }),
    /**
     * Write one value into a custom field (e.g. "LOVE RATING") of a track's
     * file and the library, following the safe write protocol. Standard
     * fields are refused. Returns the track's new summary.
     */
    writeTag: (trackId: number, tag: string, value: string) =>
      invoke<TrackSummary>("library_write_tag", { trackId, tag, value }),
    /** Remove value `idx` (default the first) of a custom field; the last value removes the field. */
    removeTag: (trackId: number, tag: string, idx?: number) =>
      invoke<TrackSummary>("library_remove_tag", { trackId, tag, idx: idx ?? null }),
    /** Star or un-star tracks with the favorites tag. */
    setFavorite: (trackIds: number[], favorite: boolean) =>
      invoke<TagWriteResult>("library_set_favorite", { trackIds, favorite }),
    rescan: () => invoke<void>("library_rescan"),
    /** Delete all tracks and tag definitions, restore defaults, rescan. */
    forceRescan: () => invoke<void>("library_force_rescan"),
    getStatus: () => invoke<LibraryStatus>("library_get_status"),
    getScanReport: () => invoke<ScanReport>("library_get_scan_report"),
    getScanLog: () => invoke<ScanLogEntry[]>("library_get_scan_log"),
    resetDatabase: () => invoke<SalvageCounts>("library_reset_database"),
    retryDatabase: () => invoke<void>("library_retry_database"),
  },

  playback: {
    getState: () => invoke<PlaybackSnapshot>("playback_get_state"),
    play: () => invoke<void>("playback_play"),
    pause: () => invoke<void>("playback_pause"),
    toggle: () => invoke<void>("playback_toggle"),
    stop: () => invoke<void>("playback_stop"),
    next: () => invoke<void>("playback_next"),
    previous: () => invoke<void>("playback_previous"),
    seek: (positionMs: number) =>
      invoke<void>("playback_seek", { positionMs: Math.max(0, Math.round(positionMs)) }),
    setVolume: (volume: number) => invoke<void>("playback_set_volume", { volume }),
    setMuted: (muted: boolean) => invoke<void>("playback_set_muted", { muted }),
    setMode: (mode: PlaybackMode) => invoke<void>("playback_set_mode", { mode }),
    listDevices: () => invoke<string[]>("playback_list_devices"),
    /** `null` = system default. */
    setDevice: (name: string | null) => invoke<void>("playback_set_device", { name }),
  },

  queue: {
    get: () => invoke<QueueSnapshot>("queue_get"),
    replace: (trackIds: number[], startIndex: number | null, play: boolean) =>
      invoke<void>("queue_replace", { trackIds, startIndex, play }),
    append: (trackIds: number[]) => invoke<void>("queue_append", { trackIds }),
    insertNext: (trackIds: number[]) => invoke<void>("queue_insert_next", { trackIds }),
    insertAt: (trackIds: number[], index: number) =>
      invoke<void>("queue_insert_at", { trackIds, index }),
    remove: (indices: number[]) => invoke<void>("queue_remove", { indices }),
    move: (indices: number[], to: number) => invoke<void>("queue_move", { indices, to }),
    clear: () => invoke<void>("queue_clear"),
    playIndex: (index: number) => invoke<void>("queue_play_index", { index }),
  },

  settings: {
    get: () => invoke<Config>("settings_get"),
    addFolder: (path: string) => invoke<Config>("settings_add_folder", { path }),
    removeFolder: (path: string) => invoke<Config>("settings_remove_folder", { path }),
    /** The first-run welcome was finished or skipped. */
    completeSetup: () => invoke<Config>("settings_complete_setup"),
    /** The system's Music folder, if there is one. */
    defaultMusicFolder: () => invoke<string | null>("settings_default_music_folder"),
    setTheme: (theme: Theme) => invoke<void>("settings_set_theme", { theme }),
    setPanels: (left: number, right: number, bottom: number) =>
      invoke<void>("settings_set_panels", { left, right, bottom }),
    setGroupBy: (tag: string) => invoke<void>("settings_set_group_by", { tag }),
    setSortBy: (tag: string) => invoke<void>("settings_set_sort_by", { tag }),
    setLibraryView: (view: string) => invoke<void>("settings_set_library_view", { view }),
    /** Returns the stored (sanitized) value. */
    setAlbumsView: (albumsView: AlbumsViewConfig) =>
      invoke<AlbumsViewConfig>("settings_set_albums_view", { albumsView }),
    /** Returns the stored (sanitized) value. */
    setTracksView: (tracksView: TracksViewConfig) =>
      invoke<TracksViewConfig>("settings_set_tracks_view", { tracksView }),
    /** Returns the stored "#rrggbb" value. */
    setAccent: (accent: string) => invoke<string>("settings_set_accent", { accent }),
    /** Returns the stored (clamped) value; the playing track picks it up at once. */
    setReplayGain: (replaygain: ReplayGainConfig) =>
      invoke<ReplayGainConfig>("settings_set_replaygain", { replaygain }),
    /** New file names trigger a rescan. Returns the whole config. */
    setArtwork: (artSources: ArtSource[], artFileNames: string[]) =>
      invoke<Config>("settings_set_artwork", { artSources, artFileNames }),
    setPlaylists: (playlists: PlaylistsConfig) =>
      invoke<PlaylistsConfig>("settings_set_playlists", { playlists }),
    /** Refused for a field Pulsar can't write. Returns the stored value. */
    setFavorites: (favorites: FavoritesConfig) =>
      invoke<FavoritesConfig>("settings_set_favorites", { favorites }),
  },

  playlists: {
    getTree: () => invoke<PlaylistTree>("playlists_get_tree"),
    /** Re-read the playlist folder and refresh auto-playlists. */
    reload: () => invoke<PlaylistTree>("playlists_reload"),
    get: (id: string) => invoke<PlaylistDetail>("playlists_get", { id }),
    /** Returns the new folder's id. */
    createFolder: (parent: string, name: string) =>
      invoke<string>("playlists_create_folder", { parent, name }),
    /** Returns the new playlist's id. */
    createManual: (
      folder: string,
      title: string,
      description: string,
      allowDuplicates: boolean,
      trackIds: number[],
    ) =>
      invoke<string>("playlists_create_manual", {
        folder,
        title,
        description,
        allowDuplicates,
        trackIds,
      }),
    /** Returns the new playlist's id. */
    createAuto: (folder: string, def: AutoPlaylist) =>
      invoke<string>("playlists_create_auto", { folder, def }),
    /** Returns the new id (playlist files follow their title). */
    rename: (id: string, name: string) => invoke<string>("playlists_rename", { id, name }),
    /** Copies a playlist next to the original; returns the copy's id. */
    duplicate: (id: string, title: string) => invoke<string>("playlists_duplicate", { id, title }),
    /** Returns the new id. */
    move: (id: string, folder: string) => invoke<string>("playlists_move", { id, folder }),
    /** Moves the file or folder to the trash. */
    remove: (id: string) => invoke<void>("playlists_delete", { id }),
    /** Returns the (new) id. */
    setInfo: (id: string, title: string, description: string, allowDuplicates: boolean) =>
      invoke<string>("playlists_set_info", { id, title, description, allowDuplicates }),
    saveEntries: (id: string, entries: PlaylistEntry[]) =>
      invoke<void>("playlists_save_entries", { id, entries }),
    /** Returns how many tracks were added. */
    addTracks: (id: string, trackIds: number[]) =>
      invoke<number>("playlists_add_tracks", { id, trackIds }),
    /** Refused when the query fails. Returns the (new) id. */
    saveAuto: (id: string, def: AutoPlaylist) => invoke<string>("playlists_save_auto", { id, def }),
    preview: (def: AutoPlaylist) => invoke<AutoPreview>("playlists_preview", { def }),
    /** One auto-playlist, or all when `id` is omitted. */
    refresh: (id?: string) => invoke<void>("playlists_refresh", { id: id ?? null }),
    /** Returns the new manual playlist's id. */
    convertToManual: (id: string) => invoke<string>("playlists_convert_to_manual", { id }),
  },

  updates: {
    /** One request to GitHub for the latest release. */
    check: () => invoke<UpdateCheck>("updates_check"),
    setCheckOnStartup: (enabled: boolean) => invoke<UpdatesConfig>("updates_set_check_on_startup", { enabled }),
    skipVersion: (version: string) => invoke<UpdatesConfig>("updates_skip_version", { version }),
    /** Only Pulsar's Releases page and pages under it; null = the Releases page. */
    openRelease: (url: string | null) => invoke<void>("updates_open_release", { url }),
  },

  modules: {
    list: () => invoke<ModuleList>("modules_list"),
    /** Re-read the modules folder. */
    reload: () => invoke<ModuleList>("modules_reload"),
    /** Refused when a newly enabled module can't load. Returns the stored section. */
    setConfig: (order: string[], enabled: string[]) =>
      invoke<ModulesConfig>("modules_set_config", { order, enabled }),
    acknowledgeTrust: () => invoke<void>("modules_acknowledge_trust"),
    openFolder: () => invoke<void>("modules_open_folder"),
    /** "Install from zip…" step 1: check and unpack the zip into a staging folder. */
    stageZip: (path: string) => invoke<ZipPreview>("modules_stage_zip", { path }),
    /** Step 2: move the staged module into the modules folder. */
    installZip: (token: string, replace: boolean) => invoke<ModuleList>("modules_install_zip", { token, replace }),
    cancelZip: (token: string) => invoke<void>("modules_cancel_zip", { token }),
    /** "Revert to bundled": the user's copy of an official module goes to the recycle bin. */
    revertToOfficial: (id: string) => invoke<ModuleList>("modules_revert_to_official", { id }),
    /** One module API call (src/modules/api.ts); the backend logs it with the module id. */
    call: <T>(moduleId: string, method: string, args: Record<string, unknown> = {}) =>
      invoke<T>("module_call", { moduleId, method, args }),
  },
} as const;

/** Backend → frontend events and their payloads. */
export interface EventMap {
  "library:scan_progress": ScanProgress;
  "library:scan_finished": ScanProgress;
  "library:scan_error": string;
  /** A query found the database damaged after startup. */
  "library:db_problem": DbProblem;
  "library:tracks_upserted": TrackSummary[];
  /** Ids a scan removed from the library. */
  "library:tracks_removed": number[];
  /** Files a scan found at a new path; the tracks keep their ids. */
  "library:tracks_moved": { id: number; oldPath: string; newPath: string }[];
  /** Force rescan / database reset: every track id is gone. */
  "library:reset": null;
  "library:scan_started": null;
  "playback:state": PlaybackSnapshot;
  "playback:position": PositionEvent;
  "playback:error": PlaybackErrorEvent;
  "playback:track_finished": TrackFinishedEvent;
  "queue:changed": QueueSnapshot;
  "playlists:changed": PlaylistTree;
  /** Ids of playlists whose tracks changed. */
  "playlists:content": string[];
  /** A module job progressed or ended (src/modules/jobs.ts). */
  "module:job": JobEvent;
}

export function on<K extends keyof EventMap>(
  event: K,
  handler: (payload: EventMap[K]) => void,
): Promise<UnlistenFn> {
  return listen<EventMap[K]>(event, (e) => handler(e.payload));
}

/** Subscribe to several events; returns a single cleanup function for useEffect. */
export function subscribeAll(subscriptions: Promise<UnlistenFn>[]): () => void {
  let disposed = false;
  const unlisteners: UnlistenFn[] = [];
  for (const sub of subscriptions) {
    sub.then((unlisten) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    });
  }
  return () => {
    disposed = true;
    unlisteners.forEach((u) => u());
  };
}

/** Normalize an unknown thrown value (IPC errors arrive as strings). */
export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
