// Interaction shared by every Library view: selection, play, context menu,
// drag to the queue and list keyboard navigation.

import { useEffect, useMemo, useRef, type DragEvent, type KeyboardEvent, type MouseEvent, type RefObject } from "react";
import {
  enqueueNext,
  enqueueTracks,
  playFromView,
  playTracks,
  selectTrack,
  selectedInOrder,
  type VisibleTracks,
} from "../../hooks/useLibrary";
import { favoriteMenuItems } from "../../hooks/useFavorites";
import { useLibraryStore } from "../../store/libraryStore";
import { useUiStore, type ContextMenuItem } from "../../store/uiStore";
import { DND_TRACKS } from "../../utils/dnd";
import { formatCount } from "../../utils/format";
import { menuContributions, type MenuContexts } from "../menuContributions";

/**
 * The standard track menu: play, queue, favorites, then what modules add.
 * `source` is "library", "playlist:<id>" or "module:<id>".
 */
export function trackMenuItems(
  ids: number[],
  source: string,
  album?: MenuContexts["album"],
): ContextMenuItem[] {
  const n = ids.length;
  const noun = n === 1 ? "track" : `${formatCount(n)} tracks`;
  return [
    { label: `Play ${noun}`, action: () => playTracks(ids) },
    { label: "Play next", action: () => enqueueNext(ids) },
    { label: "Add to queue", action: () => enqueueTracks(ids) },
    ...favoriteMenuItems(ids),
    ...menuContributions(
      ["tracks", { trackIds: ids, source }],
      ...(album ? [["album", album] as ["album", MenuContexts["album"]]] : []),
    ),
  ];
}

/** Scroll to the anchor track whenever `reveal` asks for it (and once on mount if it did). */
export function useRevealScroll(scrollTo: (id: number) => void) {
  const token = useLibraryStore((s) => s.revealToken);
  const handled = useRef(0);
  const latest = useRef(scrollTo);
  latest.current = scrollTo;
  useEffect(() => {
    if (token === handled.current) return;
    handled.current = token;
    const id = useLibraryStore.getState().anchorId;
    if (id !== null) latest.current(id);
  }, [token]);
}

export interface TrackHandlers {
  onTrackClick: (e: MouseEvent, id: number) => void;
  onTrackDoubleClick: (id: number) => void;
  onTrackContextMenu: (e: MouseEvent, id: number) => void;
  onTrackDragStart: (e: DragEvent, id: number) => void;
  /** A group of tracks (album header): click selects them all. */
  onGroupClick: (e: MouseEvent, ids: number[]) => void;
  onGroupDoubleClick: (ids: number[]) => void;
  onGroupContextMenu: (e: MouseEvent, ids: number[]) => void;
  onGroupDragStart: (e: DragEvent, ids: number[]) => void;
}

/**
 * Stable handlers for track rows and group headers. They read the latest view
 * through `viewRef`, so memoized rows don't re-render when the view changes.
 */
export function useTrackHandlers(viewRef: RefObject<VisibleTracks>): TrackHandlers {
  return useMemo<TrackHandlers>(() => {
    const view = () => viewRef.current as VisibleTracks;
    /** `album`: opened on an album or disc header, so album contributions apply too. */
    const openMenu = (e: MouseEvent, ids: number[], album = false) => {
      e.preventDefault();
      const first = useLibraryStore.getState().byId.get(ids[0]);
      const albumCtx = {
        trackIds: ids,
        album: first?.album ?? null,
        albumArtist: first?.albumArtist ?? first?.artist ?? null,
      };
      useUiStore.getState().openContextMenu({
        x: e.clientX,
        y: e.clientY,
        items: trackMenuItems(ids, "library", album ? albumCtx : undefined),
      });
    };
    const startDrag = (e: DragEvent, ids: number[]) => {
      e.dataTransfer.setData(DND_TRACKS, JSON.stringify(ids));
      e.dataTransfer.setData("text/plain", `${ids.length} track(s)`);
      e.dataTransfer.effectAllowed = "copy";
    };
    const selectIds = (ids: number[], add: boolean) => {
      const { selection, setSelection } = useLibraryStore.getState();
      setSelection(add ? [...selection, ...ids] : ids, ids[0] ?? null);
    };
    const ensureSelected = (id: number) => {
      if (!useLibraryStore.getState().selection.has(id)) {
        selectTrack(id, { shift: false, ctrl: false }, view());
      }
    };

    return {
      onTrackClick: (e, id) =>
        selectTrack(id, { shift: e.shiftKey, ctrl: e.ctrlKey || e.metaKey }, view()),
      onTrackDoubleClick: (id) => playFromView(view(), id),
      onTrackContextMenu: (e, id) => {
        ensureSelected(id);
        openMenu(e, selectedInOrder(view()));
      },
      onTrackDragStart: (e, id) => {
        ensureSelected(id);
        startDrag(e, selectedInOrder(view()));
      },
      onGroupClick: (e, ids) => selectIds(ids, e.ctrlKey || e.metaKey),
      onGroupDoubleClick: (ids) => {
        if (ids.length > 0) playTracks(ids);
      },
      onGroupContextMenu: (e, ids) => {
        selectIds(ids, false);
        openMenu(e, ids, true);
      },
      onGroupDragStart: (e, ids) => {
        selectIds(ids, false);
        startDrag(e, ids);
      },
    };
  }, [viewRef]);
}

/**
 * List keyboard handling: Enter plays the first selected track, Ctrl+A selects
 * everything, ↑/↓ (with Shift to extend) move through the display order.
 */
export function handleListKey(
  e: KeyboardEvent<HTMLElement>,
  v: VisibleTracks,
  scrollToTrack: (id: number) => void,
) {
  const { selection, anchorId, setSelection } = useLibraryStore.getState();
  if (e.key === "Enter") {
    const first = v.orderedIds.find((id) => selection.has(id));
    if (first !== undefined) playFromView(v, first);
    e.preventDefault();
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
    setSelection(v.orderedIds, v.orderedIds[0] ?? null);
    e.preventDefault();
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    if (v.orderedIds.length === 0) return;
    e.preventDefault();
    const current = anchorId !== null ? v.orderIndex.get(anchorId) : undefined;
    const delta = e.key === "ArrowDown" ? 1 : -1;
    const nextPos =
      current === undefined ? 0 : Math.min(v.orderedIds.length - 1, Math.max(0, current + delta));
    const nextId = v.orderedIds[nextPos];
    if (e.shiftKey && current !== undefined) {
      setSelection([...selection, nextId], nextId);
    } else {
      setSelection([nextId], nextId);
    }
    scrollToTrack(nextId);
  }
}
