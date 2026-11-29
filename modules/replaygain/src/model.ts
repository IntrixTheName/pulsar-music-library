// What to measure and what to write. Pure functions, tested by
// scripts/test-modules.mjs. The core measures loudness; everything about
// ReplayGain itself (the reference level, the tag values) is worked out here.

import type { Album, GroupLoudness, TagChanges, TrackLoudness } from "pulsar";

/** ReplayGain 2.0's reference level. */
export const REFERENCE_LUFS = -18;
/** The reference of Opus `R128_*` tags (RFC 7845). */
export const R128_REFERENCE_LUFS = -23;

export const MAX_ROWS = 500;

/** Gains closer than this count as the same: the tag only keeps two decimals. */
const SAME_GAIN_DB = 0.005;
const SAME_PEAK = 0.00001;

/** The gain tags a track has now, as stored. */
export interface Existing {
  trackGain: string | null;
  trackPeak: string | null;
  albumGain: string | null;
  albumPeak: string | null;
  r128Track: string | null;
  r128Album: string | null;
}

export const NO_TAGS: Existing = { trackGain: null, trackPeak: null, albumGain: null, albumPeak: null, r128Track: null, r128Album: null };

const KEYS: Record<string, keyof Existing> = {
  REPLAYGAIN_TRACK_GAIN: "trackGain",
  REPLAYGAIN_TRACK_PEAK: "trackPeak",
  REPLAYGAIN_ALBUM_GAIN: "albumGain",
  REPLAYGAIN_ALBUM_PEAK: "albumPeak",
  R128_TRACK_GAIN: "r128Track",
  R128_ALBUM_GAIN: "r128Album",
};

/** Every gain tag in the library, for `existingFromRows`. */
export const EXISTING_SQL =
  "SELECT track_id, tag_key, value FROM tag_values WHERE UPPER(tag_key) LIKE '%REPLAYGAIN\\_%' ESCAPE '\\' OR UPPER(tag_key) IN ('R128_TRACK_GAIN', 'R128_ALBUM_GAIN')";

/** Rows of `EXISTING_SQL` → tags per track. MP4 freeform keys count by their last part. */
export function existingFromRows(rows: (string | number | null)[][]): Map<number, Existing> {
  const out = new Map<number, Existing>();
  for (const [id, key, value] of rows) {
    const field = KEYS[String(key).split(":").pop()!.toUpperCase()];
    if (!field || value === null) continue;
    let e = out.get(Number(id));
    if (!e) out.set(Number(id), (e = { ...NO_TAGS }));
    e[field] ??= String(value);
  }
  return out;
}

export function hasTrackGain(e: Existing): boolean {
  return e.trackGain !== null || e.r128Track !== null;
}

export function hasAlbumGain(e: Existing): boolean {
  return e.albumGain !== null || e.r128Album !== null;
}

// ---- Numbers and tag values ---------------------------------------------------------

/** "+2.00 dB": two decimals with a sign, as ReplayGain taggers write it. */
export function formatGain(db: number): string {
  return `${db >= 0 ? "+" : ""}${db.toFixed(2)} dB`;
}

export function formatPeak(peak: number): string {
  return peak.toFixed(6);
}

export function gainFor(lufs: number): number {
  return REFERENCE_LUFS - lufs;
}

/** An `R128_*` value: Q7.8 dB against -23 LUFS, in a 16-bit range. */
export function r128For(lufs: number): string {
  const q = Math.round((R128_REFERENCE_LUFS - lufs) * 256);
  return String(Math.max(-32768, Math.min(32767, q)));
}

/** "-6.54 dB" → -6.54; null when it isn't a gain. */
export function parseGain(text: string | null): number | null {
  const n = parseFloat(text ?? "");
  return Number.isFinite(n) ? n : null;
}

/** An `R128_*` value as ReplayGain dB, the way playback reads it. */
export function r128ToGain(text: string | null): number | null {
  const q = parseInt(text ?? "", 10);
  return Number.isFinite(q) ? q / 256 + (REFERENCE_LUFS - R128_REFERENCE_LUFS) : null;
}

// ---- What to measure ----------------------------------------------------------------

export type Scope = "selected" | "albums" | "library";

export interface ScopeOptions {
  /** Only tracks without a gain. */
  missingOnly: boolean;
  /** Measure album gain too, across each whole album. */
  albumGain: boolean;
}

/** One album's work. Album gain needs every track of the album, even if only some get written. */
export interface Group {
  key: string;
  album: string | null;
  /** Track ids handed to `measureLoudness`, as one group. */
  measure: number[];
  /** The tracks that get tags. */
  targets: number[];
  /** Whether album gain applies: a track without an album tag has none. */
  albumGain: boolean;
}

export function planGroups(albums: Album[], scope: Scope, selected: Set<number>, existing: Map<number, Existing>, options: ScopeOptions): Group[] {
  const groups: Group[] = [];
  for (const album of albums) {
    const albumGain = options.albumGain && !!album.album?.trim();
    const needed = (id: number) => {
      const e = existing.get(id) ?? NO_TAGS;
      return !hasTrackGain(e) || (albumGain && !hasAlbumGain(e));
    };
    const targets = album.trackIds.filter((id) => (scope !== "selected" || selected.has(id)) && (!options.missingOnly || needed(id)));
    if (!targets.length) continue;
    groups.push({ key: album.key, album: album.album, measure: albumGain ? album.trackIds : targets, targets, albumGain });
  }
  return groups;
}

// ---- What to write ------------------------------------------------------------------

/** The tag values a measurement gives one track; only those that apply are set. */
export type Values = Partial<Record<keyof Existing, string>>;

export interface GainRow {
  trackId: number;
  album: string | null;
  opus: boolean;
  loudness: number | null;
  peak: number | null;
  error: string | null;
  old: Existing;
  next: Values;
  /** Why this track gets no album gain, when it could have had one. */
  albumNote: string | null;
}

export function valuesFor(track: TrackLoudness, group: GroupLoudness, albumGain: boolean): Values {
  const next: Values = {};
  if (track.loudness !== null) {
    if (track.opus) next.r128Track = r128For(track.loudness);
    else {
      next.trackGain = formatGain(gainFor(track.loudness));
      if (track.peak !== null) next.trackPeak = formatPeak(track.peak);
    }
  }
  if (albumGain && group.complete && group.loudness !== null) {
    if (track.opus) next.r128Album = r128For(group.loudness);
    else {
      next.albumGain = formatGain(gainFor(group.loudness));
      if (group.peak !== null) next.albumPeak = formatPeak(group.peak);
    }
  }
  return next;
}

/** One row per target track of the groups that finished; a cancelled job leaves gaps. */
export function buildRows(groups: Group[], results: GroupLoudness[], existing: Map<number, Existing>): GainRow[] {
  const rows: GainRow[] = [];
  const byIndex = new Map(results.map((r) => [r.index, r]));
  groups.forEach((group, i) => {
    const result = byIndex.get(i);
    if (!result) return;
    const byId = new Map(result.tracks.map((t) => [t.trackId, t]));
    for (const id of group.targets) {
      const track = byId.get(id);
      if (!track) continue;
      rows.push({
        trackId: id,
        album: group.album,
        opus: track.opus,
        loudness: track.loudness,
        peak: track.peak,
        error: track.error,
        old: existing.get(id) ?? NO_TAGS,
        next: valuesFor(track, result, group.albumGain),
        albumNote: !group.albumGain ? null : result.complete ? (result.loudness === null ? "The album is silent" : null) : "A track of this album couldn't be measured, so album gain isn't written",
      });
    }
  });
  return rows;
}

/** What writing a row does. */
export interface RowPlan {
  changes: TagChanges;
  /** Tags whose different value gets replaced (overwriting only). */
  replaced: number;
  /** Tags whose different value stays (not overwriting). */
  kept: number;
}

const isSameGain = (a: number | null, b: number | null) => a !== null && b !== null && Math.abs(a - b) < SAME_GAIN_DB;
const isSamePeak = (a: string | null, b: string) => {
  const n = parseFloat(a ?? "");
  return Number.isFinite(n) && Math.abs(n - parseFloat(b)) < SAME_PEAK;
};

/** A gain and its peak, written or kept together. */
function planGain(
  plan: RowPlan,
  overwrite: boolean,
  opts: {
    next: string | undefined;
    nextDb: number | null;
    /** What playback uses now: a ReplayGain tag if there is one, else R128. */
    oldDb: number | null;
    oldText: string | null;
    field: string;
    peak: { next: string | undefined; old: string | null; field: string };
    /** Older tags to remove when R128 replaces them on an Opus file. */
    clear: { old: string | null; field: string }[];
  },
) {
  const { next, nextDb, oldDb, oldText, field, peak, clear } = opts;
  if (next !== undefined) {
    if (oldText === null) {
      plan.changes[field] = [next];
    } else if (!isSameGain(oldDb, nextDb)) {
      if (overwrite) {
        plan.changes[field] = [next];
        for (const c of clear) if (c.old !== null) plan.changes[c.field] = [];
        plan.replaced++;
      } else {
        plan.kept++;
      }
    }
  }
  if (peak.next !== undefined) {
    if (peak.old === null) plan.changes[peak.field] = [peak.next];
    else if (!isSamePeak(peak.old, peak.next)) {
      if (overwrite) {
        plan.changes[peak.field] = [peak.next];
        plan.replaced++;
      } else {
        plan.kept++;
      }
    }
  }
}

export function planRow(row: GainRow, overwrite: boolean): RowPlan {
  const plan: RowPlan = { changes: {}, replaced: 0, kept: 0 };
  const { old, next } = row;
  const oldTrack = parseGain(old.trackGain) ?? r128ToGain(old.r128Track);
  const oldAlbum = parseGain(old.albumGain) ?? r128ToGain(old.r128Album);
  if (row.opus) {
    const noPeak = (field: string) => ({ next: undefined, old: null, field });
    planGain(plan, overwrite, {
      next: next.r128Track,
      nextDb: r128ToGain(next.r128Track ?? null),
      oldDb: oldTrack,
      oldText: old.trackGain ?? old.r128Track,
      field: "r128_track_gain",
      peak: noPeak("replaygain_track_peak"),
      clear: [{ old: old.trackGain, field: "replaygain_track_gain" }, { old: old.trackPeak, field: "replaygain_track_peak" }],
    });
    planGain(plan, overwrite, {
      next: next.r128Album,
      nextDb: r128ToGain(next.r128Album ?? null),
      oldDb: oldAlbum,
      oldText: old.albumGain ?? old.r128Album,
      field: "r128_album_gain",
      peak: noPeak("replaygain_album_peak"),
      clear: [{ old: old.albumGain, field: "replaygain_album_gain" }, { old: old.albumPeak, field: "replaygain_album_peak" }],
    });
    return plan;
  }
  planGain(plan, overwrite, {
    next: next.trackGain,
    nextDb: parseGain(next.trackGain ?? null),
    oldDb: oldTrack,
    oldText: old.trackGain ?? old.r128Track,
    field: "replaygain_track_gain",
    peak: { next: next.trackPeak, old: old.trackPeak, field: "replaygain_track_peak" },
    clear: [],
  });
  planGain(plan, overwrite, {
    next: next.albumGain,
    nextDb: parseGain(next.albumGain ?? null),
    oldDb: oldAlbum,
    oldText: old.albumGain ?? old.r128Album,
    field: "replaygain_album_gain",
    peak: { next: next.albumPeak, old: old.albumPeak, field: "replaygain_album_peak" },
    clear: [],
  });
  return plan;
}

/** A gain as the preview shows it. */
export function showOld(gain: string | null, r128: string | null): string {
  if (gain !== null) return gain;
  if (r128 !== null) return `R128 ${r128}`;
  return "none";
}

export function showNext(gain: string | undefined, r128: string | undefined): string | null {
  if (gain !== undefined) return gain;
  if (r128 !== undefined) return `R128 ${r128}`;
  return null;
}

export function plural(n: number, word: string): string {
  return `${n.toLocaleString()} ${word}${n === 1 ? "" : "s"}`;
}

/** A job's result; a cancelled job still reports what it did. */
export async function jobResult<T>(job: { done: Promise<T>; info(): { result: unknown } }): Promise<T> {
  try {
    return await job.done;
  } catch (e) {
    if (e instanceof Error && e.name === "AbortError") return job.info().result as T;
    throw e;
  }
}
