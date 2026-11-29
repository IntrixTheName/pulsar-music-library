import { useState, type MouseEvent } from "react";
import { setFavorite, useFavoritesOn } from "../hooks/useFavorites";
import { useLibraryStore } from "../store/libraryStore";
import type { TrackSummary } from "../types";
import { cx } from "../utils/format";
import { StarIcon } from "./Icons";

const stop = (e: MouseEvent) => e.stopPropagation();

/**
 * A track's favorite star: filled (accent color) for favorites; for other
 * tracks an outline that shows when the row is hovered. Clicking toggles the
 * favorite without changing the selection or starting playback. Renders
 * nothing while favorites are off.
 */
export function FavoriteStar({ track }: { track: TrackSummary }) {
  const enabled = useFavoritesOn();
  const scanning = useLibraryStore((s) => s.scanning);
  const [busy, setBusy] = useState(false);
  if (!enabled) return null;
  const on = track.favorite;
  const label = on ? "Remove from favorites" : "Add to favorites";
  return (
    <button
      type="button"
      className={cx("fav-star", on && "is-on", busy && "is-busy")}
      aria-pressed={on}
      aria-label={label}
      title={scanning ? "Favorites can't be changed while the library is scanning" : label}
      disabled={scanning || busy}
      draggable={false}
      onMouseDown={stop}
      onDoubleClick={stop}
      onClick={async (e) => {
        e.stopPropagation();
        setBusy(true);
        await setFavorite([track.id], !on);
        setBusy(false);
      }}
    >
      <StarIcon filled={on} />
    </button>
  );
}
