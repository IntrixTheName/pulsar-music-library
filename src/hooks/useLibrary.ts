import { useDeferredValue, useEffect, useMemo } from "react";
import { api, errorMessage, on, subscribeAll } from "../ipc";
import { DATE_ADDED_SORT, FALLBACK_TAG, UNKNOWN_GROUP, useLibraryStore } from "../store/libraryStore";
import { useSettingsStore } from "../store/settingsStore";
import { usePlaybackStore } from "../store/playbackStore";
import { useUiStore } from "../store/uiStore";
import type { SalvageCounts, SortDir, TagName, TrackSummary } from "../types";
import { fieldValue, needsFetch, ownValue, type TagValues } from "../utils/fields";
import {
  UNKNOWN_ALBUM,
  albumArtistOf,
  albumArtistOfTracks,
  albumKey,
  collator,
  discLabel,
  displayTitle,
} from "../utils/format";
import { isSortableField, renameDisplayField, updateTracksView } from "./useLibraryDisplay";

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

function reportLibraryError(e: unknown) {
  const message = errorMessage(e);
  console.error("library:", message);
  useLibraryStore.getState().setScanState({ scanError: message });
}

export async function loadTracks() {
  try {
    useLibraryStore.getState().setTracks(await api.library.getTracks());
  } catch (e) {
    reportLibraryError(e);
  }
}

export async function loadTagNames() {
  try {
    useLibraryStore.getState().setTagNames(await api.library.getTagNames());
    await validatePickers();
  } catch (e) {
    reportLibraryError(e);
  }
}

export async function loadGroups() {
  const groupBy = useLibraryStore.getState().groupBy;
  try {
    const pairs = await api.library.getTagValues(groupBy);
    // Ignore the result if the user switched tags while it was loading.
    if (useLibraryStore.getState().groupBy === groupBy) {
      useLibraryStore.getState().setTagPairs(pairs);
    }
  } catch (e) {
    reportLibraryError(e);
  }
}

export async function refreshLibrary() {
  clearTagValueCache();
  await Promise.all([loadTracks(), loadTagNames(), loadGroups()]);
}

export async function changeGroupBy(name: string) {
  useLibraryStore.getState().setGroupBy(name);
  useSettingsStore.getState().patchUi({ library_group_by: name });
  await Promise.all([api.settings.setGroupBy(name).catch(reportLibraryError), loadGroups()]);
}

export async function changeAlbumSort(name: string) {
  useLibraryStore.getState().setAlbumSort(name);
  useSettingsStore.getState().patchUi({ library_sort_by: name });
  await api.settings.setSortBy(name).catch(reportLibraryError);
}

/**
 * Reload everything keyed by colloquial tag names after one was renamed in
 * Settings → Library → Tags. A Group by / Sort by choice, Tracks view column or Albums
 * view field that used a name which no longer exists follows the rename.
 */
export async function reloadAfterTagRename(oldName: string, newName: string) {
  clearTagValueCache();
  const names = await api.library.getTagNames().catch((e: unknown) => {
    reportLibraryError(e);
    return null;
  });
  if (names) {
    const store = useLibraryStore.getState();
    store.setTagNames(names);
    const gone = !names.some((t) => t.name === oldName);
    if (gone && store.groupBy === oldName) await changeGroupBy(newName);
    if (gone && store.albumSort === oldName) await changeAlbumSort(newName);
    if (gone) renameDisplayField(oldName, newName);
    await validatePickers();
  }
  await Promise.all([loadTracks(), loadGroups()]);
}

export async function rescanLibrary() {
  try {
    await api.library.rescan();
  } catch (e) {
    reportLibraryError(e);
  }
}

/**
 * Settings → "Force rescan": wipe tracks and tag definitions (custom names and
 * picker flags included) and scan as if for the first time. Group by / Sort by
 * choices whose tag no longer exists fall back to Album.
 */
export async function forceRescanLibrary() {
  await api.library.forceRescan();
  const store = useLibraryStore.getState();
  store.setTracks([]);
  store.setTagPairs([]);
  store.setSelectedGroup(null);
  clearTagValueCache();
  await loadTagNames();
  await loadGroups();
}

/** Keep the kind of problem the dialog is showing, with what just went wrong. */
function reportDatabaseActionFailed(e: unknown) {
  const store = useLibraryStore.getState();
  store.setScanState({ dbProblem: { kind: store.dbProblem?.kind ?? "damaged", message: errorMessage(e) } });
}

function salvageNotice({ dates, tags }: SalvageCounts) {
  const kept = dates > 0 ? `Date Added recovered for ${dates} track${dates === 1 ? "" : "s"}` : "Date Added couldn't be recovered";
  const settings = tags > 0 ? "tag names and Group/Sort choices kept" : "tag names and Group/Sort choices couldn't be recovered";
  return `Library rebuilt. ${kept}; ${settings}.`;
}

export async function rebuildDatabase() {
  try {
    const salvaged = await api.library.resetDatabase();
    useLibraryStore.getState().setScanState({ dbProblem: null, scanError: null });
    useLibraryStore.getState().setTracks([]);
    useUiStore.getState().showNotice(salvageNotice(salvaged));
  } catch (e) {
    reportDatabaseActionFailed(e);
  }
}

/** Use a database that was out of reach again; nothing is moved. */
export async function retryDatabase() {
  try {
    await api.library.retryDatabase();
    useLibraryStore.getState().setScanState({ dbProblem: null, scanError: null });
    await refreshLibrary();
  } catch {
    // The backend recorded what is wrong now, which may be a different kind.
    try {
      const status = await api.library.getStatus();
      useLibraryStore.getState().setScanState({ dbProblem: status.dbProblem });
    } catch (e) {
      reportDatabaseActionFailed(e);
    }
  }
}

// ---------------------------------------------------------------------------
// Group by / Sort by pickers
// ---------------------------------------------------------------------------

/** Common tags pinned above the A–Z list, offered even before the library has them. */
const PINNED_GROUP_TAGS = ["Artist", "Album Artist", "Album", "Genre", "Year", "Composer"];
const PINNED_SORT_TAGS = ["Album Artist", "Album", "Artist", "Year", "Genre", "Composer"];

export interface PickerOptions {
  /** Shown first, above a divider. */
  pinned: string[];
  /** Every other allowed tag in the library, A–Z (case-insensitive). */
  rest: string[];
}

function pickerOptions(
  tagNames: TagName[],
  pinnedNames: string[],
  allowed: (t: TagName) => boolean,
): PickerOptions {
  const byName = new Map(tagNames.map((t) => [t.name, t]));
  // A pinned name missing from the table (every key renamed away) is still a
  // valid choice; it just has no values.
  const pinned = pinnedNames.filter((n) => {
    const t = byName.get(n);
    return !t || allowed(t);
  });
  const rest = tagNames
    .filter((t) => t.inLibrary && allowed(t) && !pinnedNames.includes(t.name))
    .map((t) => t.name)
    .sort((a, b) => collator.compare(a, b) || a.localeCompare(b));
  return { pinned, rest };
}

export function groupByOptions(tagNames: TagName[]): PickerOptions {
  return pickerOptions(tagNames, PINNED_GROUP_TAGS, (t) => t.allowGroup);
}

export function sortByOptions(tagNames: TagName[]): PickerOptions {
  const options = pickerOptions(tagNames, PINNED_SORT_TAGS, (t) => t.allowSort);
  return { pinned: [...options.pinned, DATE_ADDED_SORT], rest: options.rest };
}

function fallbackFor({ pinned, rest }: PickerOptions): string {
  return pinned.includes(FALLBACK_TAG) ? FALLBACK_TAG : (pinned[0] ?? rest[0] ?? FALLBACK_TAG);
}

const offers = ({ pinned, rest }: PickerOptions, name: string) =>
  pinned.includes(name) || rest.includes(name);

/**
 * Fall back to Album when the Group by / Sort by tag is no longer offered
 * (renamed or reset by Force rescan, its "Allow" flag unchecked, or no track
 * has it any more). A Tracks view sort column whose "Sort" flag was unchecked
 * falls back to library order.
 */
async function validatePickers() {
  const { tagNames, groupBy, albumSort } = useLibraryStore.getState();
  const groupOptions = groupByOptions(tagNames);
  const sortOptions = sortByOptions(tagNames);
  const updates: Promise<void>[] = [];
  if (!offers(groupOptions, groupBy)) updates.push(changeGroupBy(fallbackFor(groupOptions)));
  if (!offers(sortOptions, albumSort)) updates.push(changeAlbumSort(fallbackFor(sortOptions)));
  const sortField = useSettingsStore.getState().config?.ui.tracks_view.sort_field ?? "";
  if (sortField && !isSortableField(sortField, tagNames)) updateTracksView({ sort_field: "" });
  await Promise.all(updates);
}

// ---------------------------------------------------------------------------
// Per-track values of any tag (fetched on demand, cached until the library changes)
// ---------------------------------------------------------------------------

const tagValueCache = new Map<string, Promise<Map<number, string>>>();
/** Bumped on every clear so a fetch that started before it is discarded. */
let tagValueGeneration = 0;

/** Forget fetched tag values (e.g. after Pulsar wrote a tag); views fetch them again. */
export function clearTagValueCache() {
  tagValueCache.clear();
  tagValueGeneration++;
  useLibraryStore.getState().clearTagValues();
}

/** One display value per track (multi-value tags joined with "; ") for a colloquial tag name. */
export function getTagDisplayValues(name: string): Promise<Map<number, string>> {
  let values = tagValueCache.get(name);
  if (!values) {
    values = api.library.getTagDisplayValues(name).then((pairs) => new Map(pairs));
    values.catch(() => tagValueCache.delete(name));
    tagValueCache.set(name, values);
  }
  return values;
}

/** Load the values of these fields into the store (fields that need no fetch are ignored). */
export function ensureTagValues(fields: Iterable<string>) {
  const loaded = useLibraryStore.getState().tagValues;
  for (const name of new Set(fields)) {
    if (!name || !needsFetch(name) || loaded.has(name) || tagValueCache.has(name)) continue;
    const generation = tagValueGeneration;
    getTagDisplayValues(name).then((values) => {
      if (generation === tagValueGeneration) useLibraryStore.getState().setTagValues(name, values);
    }, reportLibraryError);
  }
}

/**
 * Per-track values for the given fields, loaded on demand and cached until the
 * library reloads or a tag is renamed. Fields still loading have no values yet.
 */
export function useTagValues(fields: string[]): TagValues {
  const tagValues = useLibraryStore((s) => s.tagValues);
  const key = fields.join("\u0000");
  useEffect(() => {
    ensureTagValues(key ? key.split("\u0000") : []);
  }, [key, tagValues]);
  return tagValues;
}

/** Album-block sort values that differ from the plain field value. */
const ALBUM_SORT_VALUES: Record<string, (t: TrackSummary) => string | number | null> = {
  // Untitled tracks sort by nothing rather than by file name.
  Title: (t) => t.title,
};

/** Load initial library state and keep it in sync with backend events. */
export function useLibraryBootstrap() {
  useEffect(() => {
    const store = useLibraryStore.getState;
    let pending: TrackSummary[] = [];
    let flushTimer: number | null = null;
    let groupTimer: number | null = null;

    // Streamed scan results are batched so the 100k-row list isn't rebuilt per event.
    const flush = () => {
      if (flushTimer !== null) window.clearTimeout(flushTimer);
      flushTimer = null;
      if (pending.length > 0) {
        const batch = pending;
        pending = [];
        store().upsertTracks(batch);
      }
    };

    const unsubscribe = subscribeAll([
      on("library:scan_progress", (progress) =>
        store().setScanState({ scanning: progress.phase !== "done", progress, scanError: null }),
      ),
      on("library:tracks_upserted", (batch) => {
        pending.push(...batch);
        if (flushTimer === null) flushTimer = window.setTimeout(flush, 400);
        if (groupTimer === null) {
          groupTimer = window.setTimeout(() => {
            groupTimer = null;
            void loadGroups();
            void loadTagNames();
          }, 3000);
        }
      }),
      on("library:scan_finished", (progress) => {
        flush();
        store().setScanState({ scanning: false, progress });
        void refreshLibrary();
      }),
      on("library:scan_error", (message) => store().setScanState({ scanning: false, scanError: message })),
      on("library:db_problem", (dbProblem) => store().setScanState({ dbProblem })),
    ]);

    const config = useSettingsStore.getState().config;
    if (config) {
      store().setGroupBy(config.ui.library_group_by || "Artist");
      store().setAlbumSort(config.ui.library_sort_by || "Album Artist");
    }

    void (async () => {
      try {
        const status = await api.library.getStatus();
        store().setScanState({
          dbProblem: status.dbProblem,
          scanning: status.scanning,
          progress: status.progress,
        });
        if (!status.dbProblem) await refreshLibrary();
      } catch (e) {
        reportLibraryError(e);
      }
    })();

    return () => {
      unsubscribe();
      if (flushTimer !== null) window.clearTimeout(flushTimer);
      if (groupTimer !== null) window.clearTimeout(groupTimer);
    };
  }, []);
}

// ---------------------------------------------------------------------------
// Grouping (left sidebar)
// ---------------------------------------------------------------------------

export interface GroupEntry {
  value: string;
  count: number;
}

export interface Groups {
  entries: GroupEntry[];
  idsByValue: Map<string, number[]>;
  unknownIds: number[];
}

export function useGroups(): Groups {
  const tagPairs = useLibraryStore((s) => s.tagPairs);
  const tracks = useLibraryStore((s) => s.tracks);
  return useMemo(() => {
    const idsByValue = new Map<string, number[]>();
    const tagged = new Set<number>();
    for (const [id, value] of tagPairs) {
      let ids = idsByValue.get(value);
      if (!ids) {
        ids = [];
        idsByValue.set(value, ids);
      }
      ids.push(id);
      tagged.add(id);
    }
    const unknownIds = tracks.filter((t) => !tagged.has(t.id)).map((t) => t.id);
    const entries = [...idsByValue.entries()]
      .map(([value, ids]) => ({ value, count: ids.length }))
      .sort((a, b) => collator.compare(a.value, b.value));
    return { entries, idsByValue, unknownIds };
  }, [tagPairs, tracks]);
}

// ---------------------------------------------------------------------------
// Visible track list (main panel)
// ---------------------------------------------------------------------------

/** A disc header inside an album block, above the disc's tracks. */
export interface DiscHeader {
  label: string;
  /** Index in the block's `tracks` of the disc's first track. */
  start: number;
  /** Index after the disc's last track. */
  end: number;
}

/** One album in the Albums view: consecutive tracks with the same `albumKey`. */
export interface AlbumBlock {
  key: string;
  album: string;
  artist: string;
  year: string | null;
  tracks: TrackSummary[];
  durationMs: number;
  /** One header per disc when the tracks span several discs, else null. */
  discs: DiscHeader[] | null;
  /** Some track number is text ("A1"), so the number slot is wider. */
  wideNumbers: boolean;
}

export interface VisibleTracks {
  /** Tracks in display order, after the sidebar group and search filters. */
  tracks: TrackSummary[];
  /** Albums view only: `tracks` split into album blocks. */
  albums: AlbumBlock[] | null;
  /** Track ids in display order (what "replace queue with view" uses). */
  orderedIds: number[];
  orderIndex: Map<number, number>;
}

const haystackCache = new WeakMap<TrackSummary, string>();

function haystack(t: TrackSummary): string {
  let h = haystackCache.get(t);
  if (h === undefined) {
    h = [displayTitle(t), t.artist, t.album, t.albumArtist]
      .filter(Boolean)
      .join("\n")
      .toLocaleLowerCase();
    haystackCache.set(t, h);
  }
  return h;
}

/** Null-last comparison for optional values. */
function cmpOpt<T>(a: T | null, b: T | null, cmp: (x: T, y: T) => number): number {
  if (a === null && b === null) return 0;
  if (a === null) return 1;
  if (b === null) return -1;
  return cmp(a, b);
}

const cmpNum = (a: number, b: number) => a - b;
const cmpStr = (a: string, b: string) => collator.compare(a, b);

/**
 * Order within an album: disc, track number, title. Numbers come first, then
 * text values ("Disc A", "A1"), then tracks without one.
 */
function cmpWithinAlbum(a: TrackSummary, b: TrackSummary): number {
  return (
    cmpOpt(a.discNo, b.discNo, cmpNum) ||
    cmpOpt(a.discText, b.discText, cmpStr) ||
    cmpOpt(a.trackNo, b.trackNo, cmpNum) ||
    cmpOpt(a.trackText, b.trackText, cmpStr) ||
    cmpStr(displayTitle(a), displayTitle(b)) ||
    a.id - b.id
  );
}

/** Library order: album artist → album → disc/track. */
function cmpLibraryOrder(a: TrackSummary, b: TrackSummary): number {
  return (
    cmpStr(albumArtistOf(a), albumArtistOf(b)) ||
    cmpOpt(a.album, b.album, cmpStr) ||
    cmpWithinAlbum(a, b)
  );
}

/**
 * Null-last comparison of sort values; numbers numerically, text with the
 * numeric-aware collator ("9" < "10"). Empty text counts as no value.
 */
function cmpSortValue(a: string | number | null, b: string | number | null): number {
  return cmpOpt(a === "" ? null : a, b === "" ? null : b, (x, y) =>
    typeof x === "number" && typeof y === "number" ? x - y : cmpStr(String(x), String(y)),
  );
}

/**
 * Order album blocks by the Sort by tag. An album's value is its first track's
 * (in disc/track order); multi-value tags compare by their joined text
 * ("A; B"). Ties fall back to album artist → year → album title.
 */
function sortAlbums(tracks: TrackSummary[], albumSort: string, tagValues: TagValues): TrackSummary[] {
  const special = ownValue(ALBUM_SORT_VALUES, albumSort);
  const valueOf = (t: TrackSummary) => (special ? special(t) : fieldValue(albumSort, t, tagValues));
  const buckets = new Map<string, TrackSummary[]>();
  for (const t of tracks) {
    const key = albumKey(t);
    const bucket = buckets.get(key);
    if (bucket) bucket.push(t);
    else buckets.set(key, [t]);
  }
  const albums = [...buckets.values()].map((items) => {
    items.sort(cmpWithinAlbum);
    const first = items[0];
    const artist = albumArtistOfTracks(items);
    return {
      items,
      artist,
      album: first.album ?? UNKNOWN_ALBUM,
      year: items.find((t) => t.year)?.year ?? null,
      added: items.reduce((max, t) => Math.max(max, t.dateAdded ?? 0), 0),
      // Albums sort under the artist their header shows.
      sortValue:
        albumSort === DATE_ADDED_SORT ? null : albumSort === "Album Artist" ? artist : valueOf(first),
    };
  });
  type Album = (typeof albums)[number];
  const byArtist = (a: Album, b: Album) => cmpStr(a.artist, b.artist);
  const byAlbum = (a: Album, b: Album) => cmpStr(a.album, b.album);
  const byYear = (a: Album, b: Album) => cmpOpt(a.year, b.year, cmpStr);
  albums.sort(
    albumSort === DATE_ADDED_SORT
      ? (a, b) => b.added - a.added || byArtist(a, b) || byAlbum(a, b)
      : (a, b) =>
          cmpSortValue(a.sortValue, b.sortValue) || byArtist(a, b) || byYear(a, b) || byAlbum(a, b),
  );
  return albums.flatMap((a) => a.items);
}

/**
 * Tracks view order: by `field` (any tag or non-tag field), empty values last
 * in both directions, ties in library order. "" = library order only.
 */
function sortFlat(
  tracks: TrackSummary[],
  field: string,
  dir: SortDir,
  tagValues: TagValues,
): TrackSummary[] {
  if (!field) return tracks.slice().sort(cmpLibraryOrder);
  const sign = dir === "asc" ? 1 : -1;
  const values = new Map(tracks.map((t) => [t.id, fieldValue(field, t, tagValues)]));
  return tracks.slice().sort((a, b) => {
    const va = values.get(a.id) ?? null;
    const vb = values.get(b.id) ?? null;
    const aEmpty = va === null || va === "";
    const bEmpty = vb === null || vb === "";
    let c: number;
    if (aEmpty || bEmpty) c = aEmpty === bEmpty ? 0 : aEmpty ? 1 : -1; // empty last either way
    else c = sign * cmpSortValue(va, vb);
    return c || cmpLibraryOrder(a, b);
  });
}

/** Disc headers of an album's tracks (in disc order), or null for one disc. */
function discHeaders(tracks: TrackSummary[]): DiscHeader[] | null {
  const discs: DiscHeader[] = [];
  let label: string | null = null;
  tracks.forEach((t, i) => {
    const l = discLabel(t);
    if (l !== label) {
      if (discs.length) discs[discs.length - 1].end = i;
      discs.push({ label: l, start: i, end: tracks.length });
      label = l;
    }
  });
  return discs.length > 1 ? discs : null;
}

function buildAlbums(tracks: TrackSummary[]): AlbumBlock[] {
  const albums: AlbumBlock[] = [];
  let album: AlbumBlock | null = null;
  for (const t of tracks) {
    const key = `a:${albumKey(t)}`;
    if (!album || album.key !== key) {
      album = {
        key,
        album: t.album ?? UNKNOWN_ALBUM,
        artist: "",
        year: t.year,
        tracks: [],
        durationMs: 0,
        discs: null,
        wideNumbers: false,
      };
      albums.push(album);
    }
    album.tracks.push(t);
    album.durationMs += t.durationMs ?? 0;
    if (!album.year && t.year) album.year = t.year;
    if (t.trackText !== null) album.wideNumbers = true;
  }
  for (const a of albums) {
    a.artist = albumArtistOfTracks(a.tracks);
    a.discs = discHeaders(a.tracks);
  }
  return albums;
}

export function useVisibleTracks(): VisibleTracks {
  const tracks = useLibraryStore((s) => s.tracks);
  const search = useLibraryStore((s) => s.search);
  const selectedGroup = useLibraryStore((s) => s.selectedGroup);
  const albumSort = useLibraryStore((s) => s.albumSort);
  const tagNames = useLibraryStore((s) => s.tagNames);
  const libraryView = useSettingsStore((s) => s.config?.ui.library_view ?? "albums");
  const sortField = useSettingsStore((s) => s.config?.ui.tracks_view.sort_field ?? "");
  const sortDir = useSettingsStore((s) => s.config?.ui.tracks_view.sort_dir ?? "asc");
  const groups = useGroups();

  const albumsMode = libraryView === "albums";
  // A tag whose "Sort" flag is off can't order the Tracks view.
  const trackSort = isSortableField(sortField, tagNames) ? sortField : "";
  const sortName = albumsMode ? albumSort : trackSort;
  // Only the sort field's values are a dependency, so loading other fields
  // (e.g. a newly added column) doesn't re-sort the library.
  const sortValues = useTagValues([sortName]).get(sortName);

  // Keep typing responsive on 100k-row libraries.
  const deferredSearch = useDeferredValue(search);

  const sorted = useMemo(() => {
    const tv: TagValues = new Map(sortValues ? [[sortName, sortValues]] : []);
    return albumsMode ? sortAlbums(tracks, sortName, tv) : sortFlat(tracks, sortName, sortDir, tv);
  }, [tracks, albumsMode, sortName, sortValues, sortDir]);

  const groupFilter = useMemo(() => {
    if (selectedGroup === null) return null;
    const ids =
      selectedGroup === UNKNOWN_GROUP
        ? groups.unknownIds
        : (groups.idsByValue.get(selectedGroup) ?? []);
    return new Set(ids);
  }, [selectedGroup, groups]);

  const filtered = useMemo(() => {
    const terms = deferredSearch.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    if (!groupFilter && terms.length === 0) return sorted;
    return sorted.filter((t) => {
      if (groupFilter && !groupFilter.has(t.id)) return false;
      if (terms.length === 0) return true;
      const h = haystack(t);
      return terms.every((term) => h.includes(term));
    });
  }, [sorted, groupFilter, deferredSearch]);

  return useMemo(() => {
    const orderedIds = filtered.map((t) => t.id);
    const orderIndex = new Map(orderedIds.map((id, i) => [id, i]));
    return {
      tracks: filtered,
      albums: albumsMode ? buildAlbums(filtered) : null,
      orderedIds,
      orderIndex,
    };
  }, [filtered, albumsMode]);
}

// ---------------------------------------------------------------------------
// Selection & actions
// ---------------------------------------------------------------------------

export interface SelectModifiers {
  shift: boolean;
  ctrl: boolean;
}

/** Click / Shift+click (range) / Ctrl+click (toggle) selection over the visible order. */
export function selectTrack(id: number, mods: SelectModifiers, view: VisibleTracks) {
  const { selection, anchorId, setSelection } = useLibraryStore.getState();
  const anchorPos = anchorId !== null ? view.orderIndex.get(anchorId) : undefined;
  const pos = view.orderIndex.get(id);

  if (mods.shift && anchorPos !== undefined && pos !== undefined) {
    const [lo, hi] = anchorPos < pos ? [anchorPos, pos] : [pos, anchorPos];
    const range = view.orderedIds.slice(lo, hi + 1);
    setSelection(mods.ctrl ? [...selection, ...range] : range, anchorId);
  } else if (mods.ctrl) {
    const next = new Set(selection);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setSelection(next, id);
  } else {
    setSelection([id], id);
  }
}

/** Selected ids in display order. */
export function selectedInOrder(view: VisibleTracks): number[] {
  const { selection } = useLibraryStore.getState();
  return view.orderedIds.filter((id) => selection.has(id));
}

function reportPlaybackError(e: unknown) {
  usePlaybackStore.getState().setError({ trackId: null, message: errorMessage(e) });
}

/** Double-click behaviour: replace the queue with the current view, start at `trackId`. */
export function playFromView(view: VisibleTracks, trackId: number) {
  const index = view.orderIndex.get(trackId) ?? 0;
  api.queue.replace(view.orderedIds, index, true).catch(reportPlaybackError);
}

/** Replace the queue with exactly these tracks and play from the first. */
export function playTracks(ids: number[]) {
  if (ids.length === 0) return;
  api.queue.replace(ids, 0, true).catch(reportPlaybackError);
}

export function enqueueTracks(ids: number[]) {
  if (ids.length === 0) return;
  api.queue.append(ids).catch(reportPlaybackError);
}

export function enqueueNext(ids: number[]) {
  if (ids.length === 0) return;
  api.queue.insertNext(ids).catch(reportPlaybackError);
}
