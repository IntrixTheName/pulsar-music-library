// The fields the editor offers: Pulsar's writable standard fields plus the
// custom fields in the library, the editor layout (groups of fields), and how
// text in an input becomes tag values.

import type { Pulsar, Track } from "pulsar";

export interface FieldDef {
  /** Neutral id ("artist") or a custom field's name ("LOVE RATING"). */
  id: string;
  name: string;
  multi: boolean;
  custom: boolean;
  /** Tag families it can be stored in (custom fields: all). */
  formats: string[];
}

export interface LayoutField {
  id: string;
  /** Half-width fields sit two to a row. */
  width: "full" | "half";
  multiline?: boolean;
}

export interface LayoutGroup {
  name: string;
  fields: LayoutField[];
}

const half = (id: string): LayoutField => ({ id, width: "half" });
const full = (id: string, multiline = false): LayoutField => ({ id, width: "full", multiline });

export const DEFAULT_LAYOUT: LayoutGroup[] = [
  {
    name: "Main",
    fields: [
      full("title"),
      full("artist"),
      full("album"),
      full("album_artist"),
      half("year"),
      half("genre"),
      half("track_number"),
      half("track_total"),
      half("disc_number"),
      half("disc_total"),
    ],
  },
  { name: "People", fields: [full("composer"), half("conductor"), half("lyricist"), half("remixer"), full("artists")] },
  { name: "Details", fields: [full("comment", true), half("grouping"), half("subtitle"), half("bpm"), half("initial_key"), half("mood"), half("language"), half("compilation"), half("disc_subtitle")] },
  {
    name: "Sorting",
    fields: [half("title_sort_order"), half("artist_sort_order"), half("album_sort_order"), half("album_artist_sort_order"), half("composer_sort_order")],
  },
  { name: "Release", fields: [half("label"), half("publisher"), half("catalog_number"), half("barcode"), half("isrc"), half("copyright"), half("original_release_date"), half("media_type")] },
];

/** Default Batch columns. */
export const DEFAULT_COLUMNS = ["title", "artist", "album", "album_artist", "year", "track_number", "disc_number", "genre"];

/** The tag family a file's extension uses (for which fields it can hold). */
export function familyOf(track: Track): string {
  const ext = track.path.split(".").pop()?.toLowerCase() ?? "";
  if (["mp3", "aac", "wav", "aif", "aiff"].includes(ext)) return "id3";
  if (["flac", "ogg", "oga", "opus", "spx"].includes(ext)) return "vorbis";
  if (["m4a", "m4b", "mp4", "alac"].includes(ext)) return "mp4";
  if (["ape", "wv", "mpc"].includes(ext)) return "ape";
  return "other";
}

/** Whether a field can be stored in files of this family (ID3: in v2.4 tags at least). */
export function storable(def: FieldDef, family: string): boolean {
  if (def.custom) return family !== "other";
  if (family === "id3") return def.formats.includes("id3v24");
  return def.formats.includes(family);
}

/** Every editable field: standard ones first (in table order), then custom fields in the library. */
export async function loadFields(pulsar: Pulsar): Promise<FieldDef[]> {
  const [editable, inLibrary] = await Promise.all([pulsar.library.getEditableFields(), pulsar.library.getFields()]);
  const defs: FieldDef[] = editable.map((f) => ({ id: f.id, name: f.name, multi: f.multiValue, custom: false, formats: f.formats }));
  for (const f of inLibrary) {
    if (f.custom && f.writable && f.id !== "favorite" && !defs.some((d) => d.id === f.id)) {
      defs.push({ id: f.id, name: f.name, multi: false, custom: true, formats: [] });
    }
  }
  return defs;
}

const collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });

/** A–Z by name, as core's field pickers sort them. */
export function byName(defs: FieldDef[]): FieldDef[] {
  return [...defs].sort((a, b) => collator.compare(a.name, b.name) || a.name.localeCompare(b.name));
}

/** The Batch grid's File column, in the saved widths. */
export const FILE_COLUMN = "<File>";
const MIN_COLUMN_WIDTH = 40;
const MAX_COLUMN_WIDTH = 1200;
const COLUMN_WIDTHS: Record<string, number> = {
  [FILE_COLUMN]: 180,
  title: 260,
  artist: 200,
  album: 220,
  album_artist: 200,
  genre: 130,
  year: 72,
  track_number: 72,
  track_total: 72,
  disc_number: 72,
  disc_total: 72,
  bpm: 72,
};

/** A Batch column's width: saved, or a default that suits what it usually holds. */
export function columnWidth(id: string, saved: Record<string, number>): number {
  const width = saved[id];
  if (typeof width === "number" && Number.isFinite(width)) return clampColumnWidth(width);
  return Object.hasOwn(COLUMN_WIDTHS, id) ? COLUMN_WIDTHS[id] : 150;
}

export function clampColumnWidth(width: number): number {
  return Math.round(Math.min(MAX_COLUMN_WIDTH, Math.max(MIN_COLUMN_WIDTH, width)));
}

/** Input text → values: multi-value fields split on ";", others are one value. Empty → none. */
export function toValues(def: FieldDef | undefined, text: string): string[] {
  const t = text.trim();
  if (!t) return [];
  if (!def?.multi) return [t];
  return t
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean);
}

/** Values → input text. */
export function toText(values: string[]): string {
  return values.join("; ");
}

/** The saved layout (setting "layout"), or the default. */
export async function loadLayout(pulsar: Pulsar): Promise<LayoutGroup[]> {
  const saved = await pulsar.settings.get<LayoutGroup[] | null>("layout");
  return Array.isArray(saved) && saved.every((g) => Array.isArray(g?.fields)) ? saved : DEFAULT_LAYOUT;
}

export async function loadColumnWidths(pulsar: Pulsar): Promise<Record<string, number>> {
  const saved = await pulsar.settings.get<Record<string, number> | null>("batch_column_widths");
  return saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {};
}

export async function loadColumns(pulsar: Pulsar): Promise<string[]> {
  const saved = await pulsar.settings.get<string[] | null>("batch_columns");
  return Array.isArray(saved) && saved.length ? saved.map(String) : DEFAULT_COLUMNS;
}
