// The track selection modules see (v0.4, `ui.getSelection` and the
// `library.selection_changed` event): the Playlists view's selection while it
// is shown, otherwise the Library's.

import type { Selection } from "../../examples/modules/pulsar";
import { PLAYLISTS_VIEW } from "../hooks/usePlaylists";
import { useLibraryStore } from "../store/libraryStore";
import { usePlaylistStore } from "../store/playlistStore";
import { SETTINGS_VIEW, useUiStore } from "../store/uiStore";
import { emitModuleEvent, hasListeners } from "./context";

/** Which view's selection counts: the active one, or the last of Library/Playlists. */
let lastSource: "library" | "playlist" = "library";

export function currentSelection(): Selection {
  const view = useUiStore.getState().activeView;
  if (view === PLAYLISTS_VIEW) lastSource = "playlist";
  else if (view === "library") lastSource = "library";
  else if (view !== SETTINGS_VIEW && !view.startsWith("module:")) lastSource = "library";
  if (lastSource === "playlist") {
    const p = usePlaylistStore.getState();
    const rows = (p.selectedId !== null ? p.drafts.get(p.selectedId)?.rows : undefined) ?? p.rows;
    const trackIds = rows.filter((r) => p.selection.has(r.key) && r.trackId !== null).map((r) => r.trackId as number);
    return { trackIds, source: p.selectedId !== null ? `playlist:${p.selectedId}` : "playlist" };
  }
  const lib = useLibraryStore.getState();
  // In library order (the order of the library's track list).
  const trackIds = lib.selection.size ? lib.tracks.filter((t) => lib.selection.has(t.id)).map((t) => t.id) : [];
  return { trackIds, source: "library" };
}

/** Emit `library.selection_changed` when the selection (or the view it comes from) changes. */
export function watchSelection(): () => void {
  let last = "";
  let timer = 0;
  const check = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (!hasListeners("library.selection_changed")) return;
      const sel = currentSelection();
      const key = `${sel.source}|${sel.trackIds.join(",")}`;
      if (key === last) return;
      last = key;
      emitModuleEvent("library.selection_changed", sel);
    }, 120);
  };
  const offs = [
    useLibraryStore.subscribe((s, prev) => {
      if (s.selection !== prev.selection) check();
    }),
    usePlaylistStore.subscribe((s, prev) => {
      if (s.selection !== prev.selection || s.selectedId !== prev.selectedId) check();
    }),
    useUiStore.subscribe((s, prev) => {
      if (s.activeView !== prev.activeView) check();
    }),
  ];
  return () => {
    window.clearTimeout(timer);
    offs.forEach((off) => off());
  };
}
