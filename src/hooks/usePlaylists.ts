// Playlist module state and actions. The files on disk are the source of
// truth; manual playlists edited in the main panel collect changes in a draft
// until "Save" writes the file once (see store/playlistStore.ts).

import { useEffect, useMemo } from "react";
import { api, errorMessage, on, subscribeAll } from "../ipc";
import { useLibraryStore } from "../store/libraryStore";
import { usePlaybackStore } from "../store/playbackStore";
import { usePlaylistStore, type Draft, type PlaylistRow } from "../store/playlistStore";
import { useUiStore, type ContextMenuItem } from "../store/uiStore";
import type { PlaylistDetail, PlaylistNode, PlaylistTree, SortDir, TrackSummary } from "../types";
import { fieldValue, needsFetch, type TagValues } from "../utils/fields";
import { collator, displayTitle, fileStem, formatCount } from "../utils/format";
import { getTagDisplayValues } from "./useLibrary";
import { registerMenu } from "../panels/menuContributions";

/** Id of the Playlists entry in the view registry (layout/views.tsx). */
export const PLAYLISTS_VIEW = "playlists";

function report(e: unknown) {
  usePlaybackStore.getState().setError({ trackId: null, message: errorMessage(e) });
}

const store = usePlaylistStore.getState;

let rowCounter = 0;
function toRows(detail: PlaylistDetail): PlaylistRow[] {
  return detail.entries.map((e) => ({ key: `r${rowCounter++}`, trackId: e.trackId, path: e.path }));
}

function sameFile(a: string, b: string): boolean {
  return navigator.userAgent.includes("Windows") ? a.toLowerCase() === b.toLowerCase() : a === b;
}

// ---------------------------------------------------------------------------
// Tree
// ---------------------------------------------------------------------------

export async function loadTree() {
  try {
    store().setTree(await api.playlists.getTree());
  } catch (e) {
    store().setTreeError(errorMessage(e));
  }
}

export async function reloadFromDisk() {
  try {
    store().setTree(await api.playlists.reload());
    await reloadDetail();
  } catch (e) {
    store().setTreeError(errorMessage(e));
  }
}

export function findNode(nodes: PlaylistNode[], id: string): PlaylistNode | null {
  for (const n of nodes) {
    if (n.id === id) return n;
    const inner = findNode(n.children, id);
    if (inner) return inner;
  }
  return null;
}

/** The folder a node lives in ("" = top level). */
export function parentFolder(id: string): string {
  const i = id.lastIndexOf("/");
  return i < 0 ? "" : id.slice(0, i);
}

/** "Rock / Road trip" style label for a playlist id. */
export function playlistLabel(tree: PlaylistTree | null, id: string): string {
  return findNode(tree?.nodes ?? [], id)?.name ?? fileStem(id);
}

// ---------------------------------------------------------------------------
// The open playlist
// ---------------------------------------------------------------------------

export async function selectPlaylist(id: string | null) {
  store().setSelected(id);
  useUiStore.getState().setActiveView(PLAYLISTS_VIEW);
  await reloadDetail();
}

/** Re-read the open playlist (keeps its unsaved draft). */
export async function reloadDetail() {
  const id = store().selectedId;
  if (id === null) {
    store().setDetail(null, []);
    return;
  }
  store().setLoading(true);
  try {
    const detail = await api.playlists.get(id);
    if (store().selectedId === id) store().setDetail(detail, toRows(detail));
  } catch (e) {
    if (store().selectedId === id) {
      store().setDetail(null, []);
      store().setLoading(false, errorMessage(e));
    }
  }
}

/** Rows shown for the open playlist: the draft if there is one, else the saved rows. */
export function currentRows(): PlaylistRow[] {
  const { selectedId, drafts, rows } = store();
  return (selectedId !== null ? drafts.get(selectedId)?.rows : undefined) ?? rows;
}

/** Library track ids of rows, in order (missing files left out). */
export function rowTrackIds(rows: PlaylistRow[]): number[] {
  return rows.flatMap((r) => (r.trackId !== null ? [r.trackId] : []));
}

// ---------------------------------------------------------------------------
// Drafts (manual playlists)
// ---------------------------------------------------------------------------

function updateDraft(change: (rows: PlaylistRow[]) => PlaylistRow[], sort?: { field: string; dir: SortDir }) {
  const { selectedId, detail, drafts } = store();
  if (selectedId === null || detail?.kind !== "manual") return;
  const current = drafts.get(selectedId);
  const rows = change(current?.rows ?? store().rows);
  const draft: Draft = {
    rows,
    sortField: sort?.field ?? current?.sortField ?? "",
    sortDir: sort?.dir ?? current?.sortDir ?? "asc",
  };
  store().setDraft(selectedId, draft);
}

/** Move rows (by key) so they start at `toIndex` (an index in the current rows). */
export function moveRows(keys: string[], toIndex: number) {
  const moving = new Set(keys);
  updateDraft((rows) => {
    const picked = rows.filter((r) => moving.has(r.key));
    const before = rows.slice(0, toIndex).filter((r) => !moving.has(r.key)).length;
    const rest = rows.filter((r) => !moving.has(r.key));
    return [...rest.slice(0, before), ...picked, ...rest.slice(before)];
  });
}

export function removeRows(keys: string[]) {
  const removing = new Set(keys);
  updateDraft((rows) => rows.filter((r) => !removing.has(r.key)));
  store().setSelection([], null);
}

/** Insert library tracks into the open manual playlist's draft at `index`. */
export function insertTracks(trackIds: number[], index: number) {
  const { detail } = store();
  const byId = useLibraryStore.getState().byId;
  updateDraft((rows) => {
    const existing = rows.map((r) => r.path);
    const added: PlaylistRow[] = [];
    for (const id of trackIds) {
      const t = byId.get(id);
      if (!t) continue;
      if (detail && !detail.allowDuplicates && [...existing, ...added.map((a) => a.path)].some((p) => sameFile(p, t.path))) {
        continue;
      }
      added.push({ key: `r${rowCounter++}`, trackId: id, path: t.path });
    }
    return [...rows.slice(0, index), ...added, ...rows.slice(index)];
  });
}

/** Sort value of a row for a column (missing files sort by their file name as Title). */
function rowValue(field: string, row: PlaylistRow, byId: ReadonlyMap<number, TrackSummary>, tv: TagValues) {
  const t = row.trackId !== null ? byId.get(row.trackId) : undefined;
  if (!t) return field === "Title" ? fileStem(row.path) : field === "<Path>" ? row.path : null;
  return fieldValue(field, t, tv);
}

/** Rows sorted by a column: empty values last, numbers numerically. */
export async function sortRows(rows: PlaylistRow[], field: string, dir: SortDir): Promise<PlaylistRow[]> {
  const byId = useLibraryStore.getState().byId;
  const values0 = needsFetch(field) ? await getTagDisplayValues(field).catch(() => new Map()) : new Map();
  const tv: TagValues = new Map([[field, values0]]);
  const sign = dir === "asc" ? 1 : -1;
  const values = new Map(rows.map((r) => [r.key, rowValue(field, r, byId, tv)]));
  const empty = (v: unknown) => v === null || v === undefined || v === "";
  return rows.slice().sort((a, b) => {
    const va = values.get(a.key);
    const vb = values.get(b.key);
    if (empty(va) || empty(vb)) return empty(va) === empty(vb) ? 0 : empty(va) ? 1 : -1;
    const c =
      typeof va === "number" && typeof vb === "number"
        ? va - vb
        : collator.compare(String(va), String(vb));
    return sign * c;
  });
}

/**
 * Column header click. Manual playlists: sort the draft (Save keeps the new
 * order). Auto-playlists: sort the displayed result only.
 */
export async function sortPlaylistBy(field: string) {
  const { detail, selectedId, drafts, viewSort } = store();
  if (!detail || selectedId === null) return;
  if (detail.kind === "manual") {
    const draft = drafts.get(selectedId);
    const dir: SortDir = draft?.sortField === field && draft.sortDir === "asc" ? "desc" : "asc";
    const sorted = await sortRows(currentRows(), field, dir);
    updateDraft(() => sorted, { field, dir });
  } else {
    const dir: SortDir = viewSort?.field === field && viewSort.dir === "asc" ? "desc" : "asc";
    store().setViewSort({ field, dir });
  }
}

export async function saveDraft() {
  const { selectedId, drafts } = store();
  if (selectedId === null) return;
  const draft = drafts.get(selectedId);
  if (!draft) return;
  try {
    await api.playlists.saveEntries(
      selectedId,
      draft.rows.map((r) => ({ trackId: r.trackId, path: r.path })),
    );
    store().setDraft(selectedId, null);
    await reloadDetail();
    useUiStore.getState().showNotice("Playlist saved");
  } catch (e) {
    report(e);
  }
}

export function revertDraft() {
  const { selectedId } = store();
  if (selectedId !== null) store().setDraft(selectedId, null);
}

// ---------------------------------------------------------------------------
// Creating and organizing
// ---------------------------------------------------------------------------

/** Add library tracks to a manual playlist file (and its open draft). */
export async function addTracksToPlaylist(id: string, trackIds: number[]) {
  if (trackIds.length === 0) return;
  try {
    const added = await api.playlists.addTracks(id, trackIds);
    const name = playlistLabel(store().tree, id);
    useUiStore
      .getState()
      .showNotice(
        added === 0
          ? `Already in "${name}" (duplicates are off for this playlist)`
          : `Added ${formatCount(added)} ${added === 1 ? "track" : "tracks"} to "${name}"`,
      );
    // Keep an open draft in step with the file.
    if (store().selectedId === id && store().drafts.has(id) && added > 0) {
      insertTracks(trackIds, currentRows().length);
    } else if (store().selectedId === id) {
      await reloadDetail();
    }
  } catch (e) {
    report(e);
  }
}

export async function createManualPlaylist(
  folder: string,
  title: string,
  description: string,
  allowDuplicates: boolean,
  trackIds: number[],
) {
  const id = await api.playlists.createManual(folder, title, description, allowDuplicates, trackIds);
  await loadTree();
  if (folder) store().toggleCollapsed(folder, false);
  await selectPlaylist(id);
  return id;
}

export async function createFolder(parent: string, name: string) {
  const id = await api.playlists.createFolder(parent, name);
  await loadTree();
  if (parent) store().toggleCollapsed(parent, false);
  return id;
}

export async function renameNode(id: string, name: string) {
  const newId = await api.playlists.rename(id, name);
  store().renameKey(id, newId);
  await loadTree();
  if (store().selectedId === newId) await reloadDetail();
}

/** Copy a playlist under a new title and open the copy. */
export async function duplicatePlaylist(id: string, title: string) {
  const newId = await api.playlists.duplicate(id, title);
  await loadTree();
  await selectPlaylist(newId);
  return newId;
}

export async function moveNode(id: string, folder: string) {
  if (parentFolder(id) === folder || id === folder) return;
  try {
    const newId = await api.playlists.move(id, folder);
    store().renameKey(id, newId);
    if (folder) store().toggleCollapsed(folder, false);
    await loadTree();
  } catch (e) {
    report(e);
  }
}

export async function deleteNode(id: string) {
  await api.playlists.remove(id);
  const { selectedId, drafts } = store();
  for (const key of drafts.keys()) {
    if (key === id || key.startsWith(`${id}/`)) store().setDraft(key, null);
  }
  if (selectedId !== null && (selectedId === id || selectedId.startsWith(`${id}/`))) {
    store().setSelected(null);
    store().setDetail(null, []);
  }
  await loadTree();
}

export async function convertToManual(id: string) {
  const newId = await api.playlists.convertToManual(id);
  store().renameKey(id, newId);
  await loadTree();
  if (store().selectedId === newId) await reloadDetail();
}

export async function refreshAuto(id?: string) {
  try {
    await api.playlists.refresh(id);
  } catch (e) {
    report(e);
  }
}

// ---------------------------------------------------------------------------
// Playing
// ---------------------------------------------------------------------------

/** Replace the queue with these rows (missing files skipped), starting at `startKey`. */
export function playRows(rows: PlaylistRow[], startKey?: string) {
  const playable = rows.filter((r) => r.trackId !== null);
  if (playable.length === 0) return;
  const start = startKey ? Math.max(0, playable.findIndex((r) => r.key === startKey)) : 0;
  api.queue.replace(rowTrackIds(playable), start, true).catch(report);
}

/** Play or enqueue a whole playlist from the sidebar. */
export async function playPlaylist(id: string, how: "play" | "next" | "append") {
  try {
    const detail = await api.playlists.get(id);
    const ids = detail.entries.flatMap((e) => (e.trackId !== null ? [e.trackId] : []));
    if (ids.length === 0) return;
    if (how === "play") await api.queue.replace(ids, 0, true);
    else if (how === "next") await api.queue.insertNext(ids);
    else await api.queue.append(ids);
  } catch (e) {
    report(e);
  }
}

// ---------------------------------------------------------------------------
// "Add to playlist ▸" (track context menus)
// ---------------------------------------------------------------------------

function addToPlaylistItems(nodes: PlaylistNode[], trackIds: number[], exclude: string | null): ContextMenuItem[] {
  const items: ContextMenuItem[] = [];
  for (const n of nodes) {
    if (n.kind === "folder") {
      const inner = addToPlaylistItems(n.children, trackIds, exclude);
      if (inner.length > 0) items.push({ label: n.name, submenu: inner });
    } else if (n.kind === "manual" && n.id !== exclude) {
      items.push({ label: n.name, action: () => void addTracksToPlaylist(n.id, trackIds) });
    }
  }
  return items;
}

registerMenu("tracks", "playlists", ({ trackIds, source }) => {
  if (trackIds.length === 0) return [];
  const exclude = source.startsWith("playlist:") ? source.slice("playlist:".length) : null;
  const playlists = addToPlaylistItems(store().tree?.nodes ?? [], trackIds, exclude);
  return [
    {
      label: "Add to playlist",
      submenu: [
        {
          label: "New playlist…",
          action: () => store().openDialog({ kind: "manual-create", folder: "", trackIds }),
        },
        ...playlists.map((item, i) => (i === 0 ? { ...item, separator: true } : item)),
      ],
    },
  ];
});

// ---------------------------------------------------------------------------
// Bootstrap
// ---------------------------------------------------------------------------

/** Load the tree at startup and follow backend changes. */
export function usePlaylistsBootstrap() {
  useEffect(() => {
    void loadTree();
    return subscribeAll([
      on("playlists:changed", (tree) => store().setTree(tree)),
      on("playlists:content", (ids) => {
        const selected = store().selectedId;
        if (selected !== null && ids.includes(selected) && !store().drafts.has(selected)) {
          void reloadDetail();
        }
      }),
      // Paths resolve to tracks against the library: re-resolve after a scan.
      on("library:scan_finished", () => {
        const selected = store().selectedId;
        if (selected !== null && !store().drafts.has(selected)) void reloadDetail();
      }),
    ]);
  }, []);
}

/** Total duration and count of rows. */
export function useRowStats(rows: PlaylistRow[]) {
  const byId = useLibraryStore((s) => s.byId);
  return useMemo(() => {
    let ms = 0;
    let missing = 0;
    for (const r of rows) {
      const t = r.trackId !== null ? byId.get(r.trackId) : undefined;
      if (t) ms += t.durationMs ?? 0;
      else missing += 1;
    }
    return { count: rows.length, missing, ms };
  }, [rows, byId]);
}

/** Display title of a row (missing files: their file name). */
export function rowTitle(row: PlaylistRow, byId: ReadonlyMap<number, TrackSummary>): string {
  const t = row.trackId !== null ? byId.get(row.trackId) : undefined;
  return t ? displayTitle(t) : fileStem(row.path);
}
