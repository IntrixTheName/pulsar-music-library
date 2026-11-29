// The albums and their artwork: Pulsar's albums (`library.getAlbums`) with,
// per track, the embedded cover and the folder image (`library.getArtSources`),
// sorted into the sidebar's filters. Reloaded when tracks change.

import type { Album, ImageInfo, Pulsar } from "pulsar";
import { message } from "../../shared/dom";

export type FilterId = "all" | "missing" | "mixed" | "low" | "folder-only" | "embedded-only" | "selection";

export const FILTERS: { id: Exclude<FilterId, "selection">; label: string; help: string }[] = [
  { id: "all", label: "All albums", help: "Every album in the library." },
  { id: "missing", label: "Missing art", help: "No embedded picture in any track and no folder image." },
  { id: "mixed", label: "Mixed within album", help: "The tracks embed different covers, or only some embed one." },
  { id: "low", label: "Low resolution", help: "The cover's shorter side is below the size set in this module's settings." },
  { id: "folder-only", label: "Folder image only", help: "A folder image, but no track embeds a picture." },
  { id: "embedded-only", label: "Embedded only", help: "Tracks embed a cover, but there is no folder image." },
];

export interface AlbumArt {
  key: string;
  album: Album;
  /** Embedded cover per track (in album order); null = none. */
  embedded: (string | null)[];
  /** Distinct folder images of the album's folders. */
  folderImages: string[];
  /** What the album shows: the first track's embedded cover, else a folder image. */
  cover: ImageInfo | null;
  missing: boolean;
  mixed: boolean;
  low: boolean;
  folderOnly: boolean;
  embeddedOnly: boolean;
}

export class Model {
  albums: AlbumArt[] = [];
  images: Record<string, ImageInfo> = {};
  filter: FilterId = "all";
  query = "";
  /** Selected album keys. */
  selected = new Set<string>();
  /** Tracks sent with "Open in Artwork Manager" (the Selection filter). */
  selection: number[] | null = null;
  /** The grid scrolls the selection into view once (set when opened from a menu). */
  scrollPending = false;
  lowRes = 500;
  loading = false;
  loaded = false;
  error: string | null = null;
  private listeners = new Set<() => void>();
  private reloadTimer = 0;

  constructor(private pulsar: Pulsar) {}

  subscribe(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  notify() {
    this.listeners.forEach((fn) => fn());
  }

  async load() {
    this.loading = true;
    this.notify();
    try {
      const [albums, sources, low] = await Promise.all([
        this.pulsar.library.getAlbums(),
        this.pulsar.library.getArtSources(),
        this.pulsar.settings.get("low_res_px"),
      ]);
      this.lowRes = typeof low === "number" ? low : 500;
      this.images = sources.images;
      const byTrack = new Map(sources.tracks.map((t) => [t.trackId, t]));
      this.albums = albums.map((album) => {
        const embedded = album.trackIds.map((id) => byTrack.get(id)?.embedded ?? null);
        const folderImages = [...new Set(album.trackIds.map((id) => byTrack.get(id)?.folder).filter((f): f is string => !!f))];
        const first = byTrack.get(album.trackIds[0]);
        const coverName = first?.embedded ?? first?.folder ?? embedded.find((e) => e) ?? folderImages[0] ?? null;
        const cover = coverName ? (this.images[coverName] ?? null) : null;
        const anyEmbedded = embedded.some((e) => e);
        return {
          key: album.key,
          album,
          embedded,
          folderImages,
          cover,
          missing: !anyEmbedded && folderImages.length === 0,
          mixed: anyEmbedded && new Set(embedded).size > 1,
          low: !!cover && cover.width > 0 && Math.min(cover.width, cover.height) < this.lowRes,
          folderOnly: !anyEmbedded && folderImages.length > 0,
          embeddedOnly: anyEmbedded && folderImages.length === 0,
        };
      });
      const keys = new Set(this.albums.map((a) => a.key));
      for (const k of [...this.selected]) if (!keys.has(k)) this.selected.delete(k);
      if (this.selection) {
        const ids = new Set(this.albums.flatMap((a) => a.album.trackIds));
        this.selection = this.selection.filter((id) => ids.has(id));
      }
      this.error = null;
      this.loaded = true;
    } catch (e) {
      this.error = message(e);
    } finally {
      this.loading = false;
      this.notify();
    }
  }

  /** Reload soon (tracks changed); several changes in a row reload once. */
  reloadSoon() {
    clearTimeout(this.reloadTimer);
    this.reloadTimer = window.setTimeout(() => void this.load(), 400);
  }

  matches(a: AlbumArt, filter: FilterId): boolean {
    switch (filter) {
      case "all":
        return true;
      case "missing":
        return a.missing;
      case "mixed":
        return a.mixed;
      case "low":
        return a.low;
      case "folder-only":
        return a.folderOnly;
      case "embedded-only":
        return a.embeddedOnly;
      case "selection": {
        const sel = new Set(this.selection ?? []);
        return a.album.trackIds.some((id) => sel.has(id));
      }
    }
  }

  /** Albums of the current filter and search. */
  visible(): AlbumArt[] {
    const words = this.query.toLowerCase().split(/\s+/).filter(Boolean);
    return this.albums.filter((a) => {
      if (!this.matches(a, this.filter)) return false;
      if (!words.length) return true;
      const text = `${a.album.album ?? ""} ${a.album.artist} ${a.album.year ?? ""}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
  }

  count(filter: FilterId): number {
    return this.albums.reduce((n, a) => n + (this.matches(a, filter) ? 1 : 0), 0);
  }

  selectedAlbums(): AlbumArt[] {
    return this.albums.filter((a) => this.selected.has(a.key));
  }

  /** The tracks actions apply to: the selected albums' (only the sent ones under Selection). */
  targetTrackIds(): number[] {
    const ids = this.selectedAlbums().flatMap((a) => a.album.trackIds);
    if (this.filter !== "selection" || !this.selection) return ids;
    const sel = new Set(this.selection);
    return ids.filter((id) => sel.has(id));
  }

  /** Show the albums holding these tracks (the Selection filter) and select them. */
  openTracks(trackIds: number[]) {
    this.selection = trackIds;
    this.filter = "selection";
    this.query = "";
    const sel = new Set(trackIds);
    this.selected = new Set(this.albums.filter((a) => a.album.trackIds.some((id) => sel.has(id))).map((a) => a.key));
    this.scrollPending = true;
    this.notify();
  }

  /** Show and select the album holding these tracks. */
  openAlbum(trackIds: number[]) {
    const album = this.albums.find((a) => a.album.trackIds.includes(trackIds[0]));
    if (this.filter === "selection") this.filter = "all";
    this.query = "";
    this.selected = new Set(album ? [album.key] : []);
    this.scrollPending = true;
    this.notify();
  }
}

/** 1536000 → "1.5 MB". */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(n < 10 * 1024 ? 1 : 0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

/** "600 × 600 · JPEG · 84 KB". */
export function describeImage(info: ImageInfo): string {
  const kind = info.mime.replace("image/", "").toUpperCase();
  const size = info.width ? `${info.width} × ${info.height}` : "size unknown";
  return `${size} · ${kind} · ${formatBytes(info.bytes)}`;
}
