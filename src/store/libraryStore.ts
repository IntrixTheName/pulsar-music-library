import { create } from "zustand";
import type { DbProblem, ScanProgress, TagName, TagValuePair, TrackSummary } from "../types";

/** "Sort by" entry that orders album blocks newest first (not a tag). */
export const DATE_ADDED_SORT = "<Date Added>";
/** Group by / Sort by fallback when the chosen tag is no longer available. */
export const FALLBACK_TAG = "Album";

/** Sidebar entry for tracks without a value for the group-by tag. */
export const UNKNOWN_GROUP = "\u0000unknown";

interface LibraryState {
  tracks: TrackSummary[];
  byId: Map<number, TrackSummary>;
  indexById: Map<number, number>;
  loaded: boolean;

  dbProblem: DbProblem | null;
  scanning: boolean;
  progress: ScanProgress | null;
  scanError: string | null;

  tagNames: TagName[];
  groupBy: string;
  tagPairs: TagValuePair[];
  /** null = "All". */
  selectedGroup: string | null;

  search: string;
  /** Album-block order in the Albums view: a colloquial tag name or DATE_ADDED_SORT. */
  albumSort: string;
  /**
   * Per-track display values of tags that aren't TrackSummary fields, loaded on
   * demand by the views that show or sort by them (see `useTagValues`).
   */
  tagValues: ReadonlyMap<string, ReadonlyMap<number, string>>;

  selection: Set<number>;
  anchorId: number | null;
  /** Bumped by `reveal`: the Library views scroll to the anchor. */
  revealToken: number;

  setTracks: (tracks: TrackSummary[]) => void;
  upsertTracks: (batch: TrackSummary[]) => void;
  setScanState: (s: Partial<Pick<LibraryState, "dbProblem" | "scanning" | "progress" | "scanError">>) => void;
  setTagNames: (names: TagName[]) => void;
  setGroupBy: (name: string) => void;
  setTagPairs: (pairs: TagValuePair[]) => void;
  setSelectedGroup: (group: string | null) => void;
  setSearch: (search: string) => void;
  setAlbumSort: (name: string) => void;
  setTagValues: (name: string, values: ReadonlyMap<number, string>) => void;
  clearTagValues: () => void;
  setSelection: (ids: Iterable<number>, anchorId: number | null) => void;
  /** Select tracks and show them: filters and search are cleared, the view scrolls to the first. */
  reveal: (ids: number[]) => void;
}

function indexTracks(tracks: TrackSummary[]) {
  const byId = new Map<number, TrackSummary>();
  const indexById = new Map<number, number>();
  tracks.forEach((t, i) => {
    byId.set(t.id, t);
    indexById.set(t.id, i);
  });
  return { byId, indexById };
}

export const useLibraryStore = create<LibraryState>()((set) => ({
  tracks: [],
  byId: new Map(),
  indexById: new Map(),
  loaded: false,

  dbProblem: null,
  scanning: false,
  progress: null,
  scanError: null,

  tagNames: [],
  groupBy: "Artist",
  tagPairs: [],
  selectedGroup: null,

  search: "",
  albumSort: "Album Artist",
  tagValues: new Map(),

  selection: new Set(),
  anchorId: null,
  revealToken: 0,

  setTracks: (tracks) =>
    set((state) => {
      const { byId, indexById } = indexTracks(tracks);
      // Drop selected ids that no longer exist.
      const selection = new Set([...state.selection].filter((id) => byId.has(id)));
      return { tracks, byId, indexById, loaded: true, selection };
    }),

  upsertTracks: (batch) =>
    set((state) => {
      const tracks = state.tracks.slice();
      const byId = new Map(state.byId);
      const indexById = new Map(state.indexById);
      for (const t of batch) {
        const i = indexById.get(t.id);
        if (i !== undefined) {
          tracks[i] = t;
        } else {
          indexById.set(t.id, tracks.length);
          tracks.push(t);
        }
        byId.set(t.id, t);
      }
      return { tracks, byId, indexById, loaded: true };
    }),

  setScanState: (s) => set(s),
  setTagNames: (tagNames) => set({ tagNames }),
  setGroupBy: (groupBy) => set({ groupBy, selectedGroup: null, tagPairs: [] }),
  setTagPairs: (tagPairs) => set({ tagPairs }),
  setSelectedGroup: (selectedGroup) => set({ selectedGroup }),
  setSearch: (search) => set({ search }),
  setAlbumSort: (albumSort) => set({ albumSort }),
  setTagValues: (name, values) =>
    set((state) => ({ tagValues: new Map(state.tagValues).set(name, values) })),
  clearTagValues: () => set({ tagValues: new Map() }),
  setSelection: (ids, anchorId) => set({ selection: new Set(ids), anchorId }),
  reveal: (ids) =>
    set((state) => {
      const known = ids.filter((id) => state.byId.has(id));
      return {
        search: "",
        selectedGroup: null,
        selection: new Set(known),
        anchorId: known[0] ?? null,
        revealToken: state.revealToken + 1,
      };
    }),
}));
