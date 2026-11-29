// Drag-and-drop payload types (HTML5 DnD within the WebView).

import type { DragEvent } from "react";

/** JSON array of track ids dragged from the library. */
export const DND_TRACKS = "application/x-pulsar-tracks";
/** JSON array of queue indices being reordered. */
export const DND_QUEUE = "application/x-pulsar-queue";
/** JSON array of row keys being reordered within the open playlist. */
export const DND_PLAYLIST_ROWS = "application/x-pulsar-playlist-rows";
/** Id of a playlist or folder being moved in the Playlists sidebar. */
export const DND_PLAYLIST_NODE = "application/x-pulsar-playlist-node";

export function readIds(e: DragEvent, type: string): number[] | null {
  const raw = e.dataTransfer.getData(type);
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) && parsed.every((n) => typeof n === "number")
      ? (parsed as number[])
      : null;
  } catch {
    return null;
  }
}

export function hasType(e: DragEvent, type: string): boolean {
  return Array.from(e.dataTransfer.types).includes(type);
}
