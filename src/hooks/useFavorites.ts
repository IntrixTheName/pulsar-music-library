// Favorite tracks: the stars in the Library and playlists and the "Add to /
// Remove from favorites" menu items. Starring writes the favorites tag
// (Settings → Library → Tags) into the music file through the backend's safe
// write protocol (src-tauri/src/library/tag_writer.rs); un-starring removes it.

import { api, errorMessage } from "../ipc";
import { useLibraryStore } from "../store/libraryStore";
import { useSettingsStore } from "../store/settingsStore";
import type { ContextMenuItem } from "../store/uiStore";
import type { FavoritesConfig } from "../types";
import { displayTitle, formatCount } from "../utils/format";
import { clearTagValueCache, loadTracks } from "./useLibrary";

/** Whether favorites are on (a favorites tag is chosen). */
export function useFavoritesOn(): boolean {
  return useSettingsStore((s) => (s.config?.library.favorites.mode ?? "off") !== "off");
}

function favoritesOn(): boolean {
  return (useSettingsStore.getState().config?.library.favorites.mode ?? "off") !== "off";
}

function report(message: string) {
  console.error("favorites:", message);
  useLibraryStore.getState().setScanState({ scanError: message });
}

/**
 * Star (or un-star) tracks. Each file is written separately; files that
 * can't be written are left unchanged and reported in the status bar.
 */
export async function setFavorite(ids: number[], favorite: boolean) {
  if (ids.length === 0) return;
  const verb = favorite ? "star" : "unstar";
  try {
    const { updated, failed } = await api.library.setFavorite(ids, favorite);
    if (updated.length > 0) {
      useLibraryStore.getState().upsertTracks(updated);
      // A column or entry field showing the favorites tag itself is stale now.
      clearTagValueCache();
    }
    if (failed.length === 1) {
      const track = useLibraryStore.getState().byId.get(failed[0][0]);
      const name = track ? `"${displayTitle(track)}"` : "a track";
      report(`Couldn't ${verb} ${name}: ${failed[0][1]}`);
    } else if (failed.length > 1) {
      const n = formatCount(failed.length);
      report(`Couldn't ${verb} ${n} tracks (files left unchanged): ${failed[0][1]}`);
    }
  } catch (e) {
    report(`Couldn't ${verb}: ${errorMessage(e)}`);
  }
}

/** Track menu items for the selection (none while favorites are off). */
export function favoriteMenuItems(ids: number[]): ContextMenuItem[] {
  if (!favoritesOn() || ids.length === 0) return [];
  const { byId, scanning } = useLibraryStore.getState();
  const unique = [...new Set(ids)];
  const starred = unique.filter((id) => byId.get(id)?.favorite);
  const unstarred = unique.filter((id) => !byId.get(id)?.favorite);
  const items: ContextMenuItem[] = [];
  if (unstarred.length > 0) {
    items.push({
      label: "Add to favorites",
      disabled: scanning,
      action: () => void setFavorite(unstarred, true),
    });
  }
  if (starred.length > 0) {
    items.push({
      label: "Remove from favorites",
      disabled: scanning,
      action: () => void setFavorite(starred, false),
    });
  }
  return items;
}

/**
 * Choose the favorites tag (Settings → Library → Tags). Returns an error
 * message, or null when saved; the library reloads to show the new stars.
 */
export async function saveFavoritesConfig(next: FavoritesConfig): Promise<string | null> {
  try {
    const stored = await api.settings.setFavorites(next);
    useSettingsStore.getState().patchLibrary({ favorites: stored });
    await loadTracks();
    return null;
  } catch (e) {
    return errorMessage(e);
  }
}
