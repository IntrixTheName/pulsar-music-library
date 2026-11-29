// Display fields for the Library views (Tracks view columns, Albums view
// entries). A field is either a colloquial tag name ("Title", "Grouping", any
// custom name) or a non-tag field written in angle brackets ("<Time>").

import type { TrackSummary } from "../types";
import { displayTitle, formatDuration } from "./format";

/** Values of tags that aren't TrackSummary fields, keyed by tag name, then track id. */
export type TagValues = ReadonlyMap<string, ReadonlyMap<number, string>>;

type Value = string | number | null;

/**
 * `table[key]`, for a key that may be a field name. Field names come from
 * files, so one can be `__proto__` or `constructor`, which a plain lookup finds
 * on `Object.prototype` instead of missing.
 */
export function ownValue<T>(table: Readonly<Record<string, T>>, key: string): T | undefined {
  return Object.prototype.hasOwnProperty.call(table, key) ? table[key] : undefined;
}

/** Fields that come from the file rather than its tags, in picker order. */
export const NON_TAG_FIELDS = [
  "<Favorite>",
  "<Time>",
  "<Format>",
  "<Bitrate>",
  "<Date Added>",
  "<File Name>",
  "<Path>",
] as const;

/** The favorite star (clickable in the Tracks view and playlists). */
export const FAVORITE_FIELD = "<Favorite>";

const NON_TAG_VALUES: Record<string, (t: TrackSummary) => Value> = {
  // 1 or nothing, so ascending order lists favorites first.
  "<Favorite>": (t) => (t.favorite ? 1 : null),
  "<Time>": (t) => t.durationMs,
  "<Format>": (t) => t.format,
  "<Bitrate>": (t) => t.bitrate,
  "<Date Added>": (t) => t.dateAdded,
  "<File Name>": (t) => t.path.split(/[\\/]/).pop() ?? t.path,
  "<Path>": (t) => t.path,
};

/** Tags whose values are already in TrackSummary (no fetch needed). */
export const SUMMARY_TAG_VALUES: Record<string, (t: TrackSummary) => Value> = {
  Title: (t) => displayTitle(t),
  Artist: (t) => t.artist,
  Album: (t) => t.album,
  "Album Artist": (t) => t.albumArtist,
  Genre: (t) => t.genre,
  Year: (t) => t.year,
  // Numbers sort numerically; text such as "A1" sorts after them.
  "Track Number": (t) => t.trackNo ?? t.trackText,
  "Disc Number": (t) => t.discNo ?? t.discText,
};

export function isTagField(field: string): boolean {
  return !(field.startsWith("<") && field.endsWith(">"));
}

/** A tag whose per-track values must be fetched (see useLibrary `useTagValues`). */
export function needsFetch(field: string): boolean {
  return isTagField(field) && ownValue(SUMMARY_TAG_VALUES, field) === undefined;
}

/** "<Time>" → "Time"; tag names as-is. */
export function fieldLabel(field: string): string {
  return isTagField(field) ? field : field.slice(1, -1);
}

const SHORT_HEADERS: Record<string, string> = {
  "Track Number": "#",
  "Disc Number": "Disc",
};

/** Column header text (short forms for narrow numeric columns). */
export function fieldHeader(field: string): string {
  return ownValue(SHORT_HEADERS, field) ?? fieldLabel(field);
}

const RIGHT_ALIGNED = new Set(["Track Number", "Disc Number", "Year", "BPM", "<Time>", "<Bitrate>"]);

export function isRightAligned(field: string): boolean {
  return RIGHT_ALIGNED.has(field);
}

const NARROW = new Set(["Track Number", "Disc Number", "Year", "BPM", "<Time>", "<Format>", "<Bitrate>"]);

/** Width a newly added column starts with. */
export function defaultColumnWidth(field: string): number {
  if (field === FAVORITE_FIELD) return 32;
  if (NARROW.has(field)) return field === "<Bitrate>" ? 80 : 60;
  if (field === "<Path>") return 360;
  if (field === "<Date Added>") return 96;
  return 180;
}

/** Raw value for sorting; null = no value (sorts last). */
export function fieldValue(field: string, t: TrackSummary, tagValues: TagValues): Value {
  const get = ownValue(NON_TAG_VALUES, field) ?? ownValue(SUMMARY_TAG_VALUES, field);
  if (get) return get(t);
  return tagValues.get(field)?.get(t.id) ?? null;
}

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "short" });

/** Display text of a field (multi-value tags are already joined with "; "). */
export function fieldText(field: string, t: TrackSummary, tagValues: TagValues): string {
  const v = fieldValue(field, t, tagValues);
  if (v === null || v === "") return "";
  switch (field) {
    case "<Time>":
      return formatDuration(v as number);
    case "<Bitrate>":
      return `${v} kbps`;
    case "<Date Added>":
      return dateFormat.format(new Date((v as number) * 1000));
    case "<Format>":
      return String(v).toUpperCase();
    case "<Favorite>":
      return "★";
    default:
      return String(v);
  }
}
