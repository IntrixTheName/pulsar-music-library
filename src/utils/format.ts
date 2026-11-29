import type { TrackSummary } from "../types";

/** 225000 → "3:45", 3725000 → "1:02:05". */
export function formatDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms < 0) return "";
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = s.toString().padStart(2, "0");
  return h > 0 ? `${h}:${m.toString().padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function formatCount(n: number): string {
  return n.toLocaleString();
}

/** File name without directory or extension. */
export function fileStem(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

export function displayTitle(t: TrackSummary): string {
  return t.title ?? fileStem(t.path);
}

export function displayArtist(t: TrackSummary): string {
  return t.artist ?? t.albumArtist ?? "";
}

export const UNKNOWN_ARTIST = "Unknown Artist";
export const UNKNOWN_ALBUM = "Unknown Album";
export const VARIOUS_ARTISTS = "Various Artists";

/** Album-level artist of one track: the album artist, else the track artist. */
export function albumArtistOf(t: TrackSummary): string {
  return t.albumArtist ?? t.artist ?? UNKNOWN_ARTIST;
}

/** The folder a track's file is in. */
export function folderOf(path: string): string {
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i < 0 ? "" : path.slice(0, i);
}

/**
 * Album identity: album artist + album title, so two albums that share a title
 * stay separate. Without an album artist, the album title + the track's folder:
 * a compilation whose tracks only carry their own artists stays one album.
 */
export function albumKey(t: TrackSummary): string {
  return t.albumArtist !== null
    ? `a:${t.albumArtist}\u0000${t.album ?? ""}`
    : `f:${folderOf(t.path)}\u0000${t.album ?? ""}`;
}

/**
 * The artist shown for an album's tracks: their album artist, else the one
 * artist they share, else "Various Artists".
 */
export function albumArtistOfTracks(tracks: readonly TrackSummary[]): string {
  const first = tracks[0];
  if (!first) return UNKNOWN_ARTIST;
  if (first.albumArtist !== null) return first.albumArtist;
  const artist = albumArtistOf(first);
  return tracks.every((t) => albumArtistOf(t) === artist) ? artist : VARIOUS_ARTISTS;
}

/** Disc header text: "Disc 2", or the disc tag as written ("Disc A", "Live"). */
export function discLabel(t: TrackSummary): string {
  if (t.discNo !== null) return `Disc ${t.discNo}`;
  return t.discText ?? "No disc";
}

/** Entry number text: the track number, or the track tag as written ("A1"). */
export function trackLabel(t: TrackSummary): string {
  return t.trackNo !== null ? String(t.trackNo) : (t.trackText ?? "");
}

/** Shared collator: case/accent-insensitive, numeric-aware ("2" < "10"). */
export const collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });

export function cx(...classes: (string | false | null | undefined)[]): string {
  return classes.filter(Boolean).join(" ");
}
