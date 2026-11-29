import { create } from "zustand";
import type { PlaylistDetail, PlaylistTree, SortDir } from "../types";

/** One row of the open playlist. `key` tells duplicate tracks apart. */
export interface PlaylistRow {
  key: string;
  /** null = the file isn't in the library (shown greyed out, kept on save). */
  trackId: number | null;
  path: string;
}

/**
 * Unsaved changes to a manual playlist's order or contents. Drags, column
 * sorts and removals change the draft; "Save" writes the file once.
 */
export interface Draft {
  rows: PlaylistRow[];
  /** Last column sort applied to the draft ("" = none). */
  sortField: string;
  sortDir: SortDir;
}

export type PlaylistDialog =
  | { kind: "manual-create"; folder: string; trackIds: number[] }
  | { kind: "manual-edit"; id: string }
  | { kind: "auto-create"; folder: string }
  | { kind: "auto-edit"; id: string }
  | { kind: "folder-create"; parent: string }
  | { kind: "rename"; id: string; name: string; isFolder: boolean }
  | { kind: "duplicate"; id: string; name: string }
  | { kind: "delete"; id: string; name: string; isFolder: boolean }
  | { kind: "convert"; id: string; name: string };

interface PlaylistState {
  tree: PlaylistTree | null;
  treeError: string | null;
  /** Playlist shown in the main panel. */
  selectedId: string | null;
  detail: PlaylistDetail | null;
  /** Saved rows of `detail`. */
  rows: PlaylistRow[];
  loading: boolean;
  detailError: string | null;
  drafts: ReadonlyMap<string, Draft>;
  /** Folders folded in the sidebar. */
  collapsed: ReadonlySet<string>;
  /** Selected row keys in the main panel. */
  selection: ReadonlySet<string>;
  anchorKey: string | null;
  /** Auto-playlists: column sort of the displayed result (not saved). */
  viewSort: { field: string; dir: SortDir } | null;
  dialog: PlaylistDialog | null;

  setTree: (tree: PlaylistTree) => void;
  setTreeError: (error: string | null) => void;
  setSelected: (id: string | null) => void;
  setDetail: (detail: PlaylistDetail | null, rows: PlaylistRow[]) => void;
  setLoading: (loading: boolean, error?: string | null) => void;
  setDraft: (id: string, draft: Draft | null) => void;
  renameKey: (oldId: string, newId: string) => void;
  toggleCollapsed: (id: string, collapsed?: boolean) => void;
  setSelection: (keys: Iterable<string>, anchorKey: string | null) => void;
  setViewSort: (sort: { field: string; dir: SortDir } | null) => void;
  openDialog: (dialog: PlaylistDialog) => void;
  closeDialog: () => void;
}

export const usePlaylistStore = create<PlaylistState>()((set) => ({
  tree: null,
  treeError: null,
  selectedId: null,
  detail: null,
  rows: [],
  loading: false,
  detailError: null,
  drafts: new Map(),
  collapsed: new Set(),
  selection: new Set(),
  anchorKey: null,
  viewSort: null,
  dialog: null,

  setTree: (tree) => set({ tree, treeError: null }),
  setTreeError: (treeError) => set({ treeError }),
  setSelected: (selectedId) =>
    set((s) =>
      s.selectedId === selectedId
        ? {}
        : { selectedId, selection: new Set(), anchorKey: null, viewSort: null },
    ),
  setDetail: (detail, rows) => set({ detail, rows, loading: false, detailError: null }),
  setLoading: (loading, error = null) => set({ loading, detailError: error }),
  setDraft: (id, draft) =>
    set((s) => {
      const drafts = new Map(s.drafts);
      if (draft) drafts.set(id, draft);
      else drafts.delete(id);
      return { drafts };
    }),
  // A playlist or folder was renamed or moved: carry state over to its new id.
  renameKey: (oldId, newId) =>
    set((s) => {
      const moved = (id: string) =>
        id === oldId ? newId : id.startsWith(`${oldId}/`) ? newId + id.slice(oldId.length) : id;
      const drafts = new Map([...s.drafts].map(([id, d]) => [moved(id), d]));
      const collapsed = new Set([...s.collapsed].map(moved));
      return {
        drafts,
        collapsed,
        selectedId: s.selectedId !== null ? moved(s.selectedId) : null,
        detail: s.detail ? { ...s.detail, id: moved(s.detail.id) } : null,
      };
    }),
  toggleCollapsed: (id, collapsed) =>
    set((s) => {
      const next = new Set(s.collapsed);
      if (collapsed ?? !next.has(id)) next.add(id);
      else next.delete(id);
      return { collapsed: next };
    }),
  setSelection: (keys, anchorKey) => set({ selection: new Set(keys), anchorKey }),
  setViewSort: (viewSort) => set({ viewSort }),
  openDialog: (dialog) => set({ dialog }),
  closeDialog: () => set({ dialog: null }),
}));
