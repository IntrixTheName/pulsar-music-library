// Library display settings: which view the main panel shows, the Albums view
// entry format and the Tracks view columns / sort order. They live in
// config.toml (`[ui]`, `[ui.albums_view]`, `[ui.tracks_view]`).

import { api, errorMessage } from "../ipc";
import { useLibraryStore } from "../store/libraryStore";
import { useSettingsStore } from "../store/settingsStore";
import type { AlbumsViewConfig, ColumnConfig, TagName, TracksViewConfig } from "../types";
import { defaultColumnWidth, isTagField } from "../utils/fields";

function report(e: unknown) {
  const message = errorMessage(e);
  console.error("settings:", message);
  useLibraryStore.getState().setScanState({ scanError: message });
}

/** The delivered Tracks view columns (mirrors `TracksViewConfig::default_columns`). */
export const DEFAULT_COLUMNS: ColumnConfig[] = [
  { field: "Title", width: 280 },
  { field: "Artist", width: 200 },
  { field: "Album", width: 200 },
  { field: "Track Number", width: 44 },
  { field: "Year", width: 56 },
  { field: "<Time>", width: 60 },
  { field: "<Format>", width: 64 },
];

/** Mirrors `AlbumsViewConfig::default`. */
export const DEFAULT_ALBUMS_VIEW: AlbumsViewConfig = {
  show_track_number: true,
  main_fields: ["Title"],
  secondary_fields: ["Artist"],
  right_fields: ["<Time>"],
  max_columns: 3,
  show_favorites: true,
};

export const MIN_COLUMN_WIDTH = 32;
export const MAX_COLUMN_WIDTH = 1200;

function ui() {
  return useSettingsStore.getState().config?.ui;
}

export async function changeLibraryView(view: string) {
  useSettingsStore.getState().patchUi({ library_view: view });
  await api.settings.setLibraryView(view).catch(report);
}

// Saves are debounced so dragging a column edge doesn't write config.toml on
// every pointer move (the backend debounces the file write as well).
let albumsTimer: number | null = null;
let tracksTimer: number | null = null;

export function updateAlbumsView(patch: Partial<AlbumsViewConfig>) {
  const current = ui()?.albums_view;
  if (!current) return;
  const next = { ...current, ...patch };
  useSettingsStore.getState().patchUi({ albums_view: next });
  if (albumsTimer !== null) window.clearTimeout(albumsTimer);
  albumsTimer = window.setTimeout(() => {
    albumsTimer = null;
    api.settings.setAlbumsView(ui()?.albums_view ?? next).catch(report);
  }, 300);
}

export function updateTracksView(patch: Partial<TracksViewConfig>) {
  const current = ui()?.tracks_view;
  if (!current) return;
  const next = { ...current, ...patch };
  useSettingsStore.getState().patchUi({ tracks_view: next });
  if (tracksTimer !== null) window.clearTimeout(tracksTimer);
  tracksTimer = window.setTimeout(() => {
    tracksTimer = null;
    api.settings.setTracksView(ui()?.tracks_view ?? next).catch(report);
  }, 300);
}

// ---------------------------------------------------------------------------
// Tracks view columns
// ---------------------------------------------------------------------------

/**
 * Whether the Tracks view may be sorted by a field. Non-tag fields always can;
 * a tag only if its "Sort" checkbox (Settings → Library → Tags) is on. A name the table
 * doesn't know yet (library still loading) is treated as sortable.
 */
export function isSortableField(field: string, tagNames: TagName[]): boolean {
  if (!isTagField(field)) return true;
  const t = tagNames.find((n) => n.name === field);
  return t ? t.allowSort : true;
}

/** Header click: sort by `field`, or reverse when it is already the sort column. */
export function sortTracksBy(field: string) {
  const tv = ui()?.tracks_view;
  if (!tv || !isSortableField(field, useLibraryStore.getState().tagNames)) return;
  if (tv.sort_field === field) {
    updateTracksView({ sort_dir: tv.sort_dir === "asc" ? "desc" : "asc" });
  } else {
    updateTracksView({ sort_field: field, sort_dir: "asc" });
  }
}

export function setColumns(columns: ColumnConfig[]) {
  updateTracksView({ columns: columns.length > 0 ? columns : DEFAULT_COLUMNS });
}

export function resetColumns() {
  updateTracksView({ columns: DEFAULT_COLUMNS });
}

/** Show or hide a column (added at the end with a width suited to the field). */
export function toggleColumn(field: string) {
  const columns = ui()?.tracks_view.columns ?? DEFAULT_COLUMNS;
  if (columns.some((c) => c.field === field)) {
    setColumns(columns.filter((c) => c.field !== field));
  } else {
    setColumns([...columns, { field, width: defaultColumnWidth(field) }]);
  }
}

export function resizeColumn(field: string, width: number) {
  const columns = ui()?.tracks_view.columns ?? DEFAULT_COLUMNS;
  const w = Math.round(Math.min(MAX_COLUMN_WIDTH, Math.max(MIN_COLUMN_WIDTH, width)));
  setColumns(columns.map((c) => (c.field === field ? { ...c, width: w } : c)));
}

/** Move the column `field` so it sits at `toIndex` (index in the current list). */
export function moveColumn(field: string, toIndex: number) {
  const columns = (ui()?.tracks_view.columns ?? DEFAULT_COLUMNS).slice();
  const from = columns.findIndex((c) => c.field === field);
  if (from < 0) return;
  const [col] = columns.splice(from, 1);
  const to = Math.max(0, Math.min(columns.length, toIndex > from ? toIndex - 1 : toIndex));
  columns.splice(to, 0, col);
  setColumns(columns);
}

/**
 * After a tag rename, fields that used the old name (which no longer exists)
 * follow it to the new name.
 */
export function renameDisplayField(oldName: string, newName: string) {
  const current = ui();
  if (!current) return;
  const rename = (fields: string[]) => fields.map((f) => (f === oldName ? newName : f));
  const av = current.albums_view;
  const all = [...av.main_fields, ...av.secondary_fields, ...av.right_fields];
  if (all.includes(oldName)) {
    updateAlbumsView({
      main_fields: rename(av.main_fields),
      secondary_fields: rename(av.secondary_fields),
      right_fields: rename(av.right_fields),
    });
  }
  const tv = current.tracks_view;
  if (tv.sort_field === oldName || tv.columns.some((c) => c.field === oldName)) {
    // A column already showing the new name absorbs the renamed one.
    const seen = new Set<string>();
    const columns = tv.columns
      .map((c) => (c.field === oldName ? { ...c, field: newName } : c))
      .filter((c) => !seen.has(c.field) && seen.add(c.field));
    updateTracksView({
      sort_field: tv.sort_field === oldName ? newName : tv.sort_field,
      columns,
    });
  }
}
