// What the checks look at, per track: the summary fields plus the tag values
// a check needs, read with read-only SQL over the public views. The model is
// filled once (Run checks) and then updated only for tracks that change
// (`library.tracks_changed` / `tracks_removed`), so re-checking after a tag
// edit or a scan doesn't re-read the whole library.

import type { Album, Lyrics, Pulsar, Track } from "pulsar";

export interface Rec {
  track: Track;
  /** Folder of the file. */
  folder: string;
  /** Artwork URL (the same picture gives the same URL); null without artwork. */
  art: string | null;
  /** Values of the compared and required fields, by display name. */
  values: Map<string, string[]>;
  /** Display names of fields with leading/trailing spaces. */
  whitespace: Set<string>;
  /** Display names of fields that are present but empty. */
  empty: Set<string>;
  hasTrackGain: boolean;
  hasAlbumGain: boolean;
  /** Track Total as written, when present. */
  trackTotal: string | null;
  /** Lyrics versions that hold their lines twice, described. */
  doubledLyrics: string[];
}

export interface ModelOptions {
  /** Display names whose values are read (compared + required fields). */
  names: string[];
  /** Read lyrics, for the doubled lyrics check. */
  lyrics: boolean;
}

/** Whether lyrics hold their lines twice; a description when they do. */
export function doubled(l: Lyrics): string | null {
  const name = [l.synced ? "Synced" : "Unsynced", l.language || null, l.description || null, l.key].filter(Boolean).join(" · ");
  if (l.lines) {
    // Timed lines: the same text at the same time, more than now and then.
    const lines = l.lines.filter((x) => x.text.trim());
    const unique = new Set(lines.map((x) => `${x.timeMs}|${x.text.trim()}`)).size;
    return lines.length >= 4 && lines.length - unique >= lines.length * 0.3 ? `${name}: ${lines.length} lines, ${unique} different` : null;
  }
  // Plain text: the second half repeats the first, line for line.
  const lines = l.text.split(/\r?\n/).map((x) => x.trim()).filter(Boolean);
  const half = lines.length >> 1;
  if (half < 2) return null;
  const same = lines.slice(0, half).every((x, i) => x === lines[lines.length - half + i]);
  return same ? `${name}: ${lines.length} lines, the same ${half} twice` : null;
}

/** Fields whose long text is not checked for spaces or emptiness. */
const LONG_TEXT = ["lyrics", "synced_lyrics", "comment", "description"];

export class Model {
  recs = new Map<number, Rec>();
  albums: Album[] = [];
  private keys: { longText: string[]; lyrics: string[]; trackGain: string[]; albumGain: string[]; trackTotal: string[] } | null = null;

  constructor(private pulsar: Pulsar) {}

  /** Native keys of the fields the checks look for (from the fields in the library). */
  private async fieldKeys() {
    const fields = await this.pulsar.library.getFields();
    const keysOf = (...ids: string[]) => fields.filter((f) => ids.includes(f.id)).flatMap((f) => f.keys);
    this.keys = {
      longText: keysOf(...LONG_TEXT),
      lyrics: keysOf("lyrics", "synced_lyrics"),
      trackGain: keysOf("replaygain_track_gain", "r128_track_gain"),
      albumGain: keysOf("replaygain_album_gain", "r128_album_gain"),
      trackTotal: keysOf("track_total"),
    };
    return this.keys;
  }

  /** Read everything (ids null) or only the given tracks. */
  async load(options: ModelOptions, ids: number[] | null, onStep?: (step: string) => void) {
    const { library } = this.pulsar;
    onStep?.("Reading tracks");
    const keys = await this.fieldKeys();
    const tracks = await library.getTracks(ids ?? undefined);
    if (ids === null) this.recs.clear();
    else for (const id of ids) this.recs.delete(id);
    for (const track of tracks) this.recs.set(track.id, emptyRec(track));
    onStep?.("Reading artwork");
    for (const a of await library.getArtwork(tracks.map((t) => t.id))) {
      const rec = this.recs.get(a.trackId);
      if (rec) rec.art = a.url;
    }
    if (tracks.length === 0 && ids !== null) {
      this.albums = await library.getAlbums();
      return;
    }

    // Track filter for incremental reads (ids are numbers, inlined).
    const chunks = ids === null ? [""] : chunk(tracks.map((t) => t.id), 900).map((c) => ` AND track_id IN (${c.join(",")})`);
    const list = (values: string[]) => (values.length ? values.map(() => "?").join(",") : "NULL");

    onStep?.("Reading tag values");
    for (const filter of chunks) {
      if (options.names.length) {
        const r = await library.query(
          `SELECT track_id, tag_name, value FROM tag_values WHERE tag_name IN (${list(options.names)})${filter}
           ORDER BY track_id, tag_key, value_index`,
          options.names,
        );
        for (const [id, name, value] of r.rows) {
          const rec = this.recs.get(id as number);
          if (!rec || value === null) continue;
          const values = rec.values.get(name as string) ?? [];
          values.push(String(value));
          rec.values.set(name as string, values);
        }
      }

      const flagKeys = [...keys.trackGain, ...keys.albumGain, ...keys.trackTotal];
      if (flagKeys.length) {
        const r = await library.query(
          `SELECT track_id, tag_key, value FROM tag_values WHERE tag_key IN (${list(flagKeys)})${filter}`,
          flagKeys,
        );
        for (const [id, key, value] of r.rows) {
          const rec = this.recs.get(id as number);
          if (!rec) continue;
          const text = value === null ? "" : String(value).trim();
          if (!text) continue;
          if (keys.trackGain.includes(key as string)) rec.hasTrackGain = true;
          if (keys.albumGain.includes(key as string)) rec.hasAlbumGain = true;
          if (keys.trackTotal.includes(key as string)) rec.trackTotal = text;
        }
      }

      onStep?.("Looking for extra spaces and empty values");
      const r = await library.query(
        `SELECT track_id, tag_name,
                CASE WHEN value IS NULL OR trim(value, ' ' || char(9, 10, 13)) = '' THEN 1 ELSE 0 END AS is_empty
         FROM tag_values
         WHERE (value IS NULL OR value <> trim(value, ' ' || char(9, 10, 13)) OR trim(value) = '')
           AND tag_key NOT IN (${list(keys.longText)})${filter}`,
        keys.longText,
      );
      for (const [id, name, isEmpty] of r.rows) {
        const rec = this.recs.get(id as number);
        if (!rec) continue;
        (isEmpty ? rec.empty : rec.whitespace).add(name as string);
      }
    }

    if (options.lyrics && keys.lyrics.length) {
      onStep?.("Reading lyrics");
      for (const filter of chunks) {
        const r = await library.query(`SELECT DISTINCT track_id FROM tag_values WHERE tag_key IN (${list(keys.lyrics)})${filter}`, keys.lyrics);
        for (const part of chunk(r.rows.map(([id]) => Number(id)), 400)) {
          for (const { trackId, lyrics } of await library.getLyrics(part)) {
            const rec = this.recs.get(trackId);
            if (rec) rec.doubledLyrics = lyrics.flatMap((l) => doubled(l) ?? []);
          }
        }
      }
    }

    onStep?.("Grouping albums");
    this.albums = await library.getAlbums();
  }

  remove(ids: number[]) {
    for (const id of ids) this.recs.delete(id);
  }
}

function emptyRec(track: Track): Rec {
  const i = Math.max(track.path.lastIndexOf("/"), track.path.lastIndexOf("\\"));
  return {
    track,
    folder: i < 0 ? "" : track.path.slice(0, i),
    art: null,
    values: new Map(),
    whitespace: new Set(),
    empty: new Set(),
    hasTrackGain: false,
    hasAlbumGain: false,
    trackTotal: null,
    doubledLyrics: [],
  };
}

function chunk<T>(list: T[], size: number): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < list.length; i += size) out.push(list.slice(i, i + size));
  return out;
}

/** "Artist, Album Artist" → ["Artist", "Album Artist"]. */
export function fieldList(text: unknown): string[] {
  return String(text ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}
