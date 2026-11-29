// Turning a sync profile into a request for `export.plan` / `export.sync`:
// Select (playlists, SQL, exclusions) → Transform (ordered steps with
// optional conditions) → Place (path template with safe names). The backend
// does Reconcile: what to write, what to remove, what is in the way.

import type { CustomFormat, Pulsar, SyncRecipe, SyncRequest } from "pulsar";
import { compare, type CompareOp } from "../../shared/compare";
import { isSavedValue, savedFormatOf, type SavedFormat } from "../../shared/saved-formats";
import { aliasOf, fieldKey, placePath, safeName, tokenValue, type PathSource } from "../../shared/template";

export interface Condition {
  field: string;
  op: CompareOp;
  value: string;
}

/** When a step applies: all or any of its conditions. */
export interface When {
  match: "all" | "any";
  conditions: Condition[];
}

export type Step = { when?: When | null } & (
  | { kind: "set"; field: string; value: string }
  | { kind: "clear"; field: string }
  | { kind: "copy"; from: string; to: string }
  | { kind: "renumber" }
  | { kind: "format"; preset: string; custom?: CustomFormat }
  | { kind: "lyrics"; keep: boolean }
  | { kind: "artwork"; mode: "keep" | "strip" | "resize"; maxSize?: number; quality?: number }
);

export interface Profile {
  id: string;
  name: string;
  rootId: string | null;
  select: {
    /** Every track in the library (playlists and SQL below are then ignored). */
    all: boolean;
    playlists: string[];
    sql: string;
    excludePlaylists: string[];
    excludeSql: string;
  };
  steps: Step[];
  /** "{albumartist}/{album}/[{disc}-]{track} {title}" (see shared/template.ts); the extension is added. */
  template: string;
  /** Playlists written as .m3u8 (their tracks that are in the selection). */
  playlists: string[];
  /** Folder for the .m3u8 files ("" = the destination folder itself). */
  playlistFolder: string;
  /** Put before each playlist entry ("" = entries relative to the playlist). */
  playlistPrefix: string;
  /** With a prefix: folders left out from the front of each track's path. */
  playlistCut: number;
}

export const DEFAULT_TEMPLATE = "{albumartist}/{album}/[{disc}-]{track} {title}";

/** Operators as saved before the module shared them with auto-playlists. */
const OLD_OPS: Record<string, CompareOp> = { isNot: "is_not", notContains: "not_contains", empty: "is_empty", notEmpty: "is_not_empty" };

/** A profile as saved by any version: a single condition becomes a list. */
export function migrateProfile(profile: Profile): Profile {
  for (const step of profile.steps ?? []) {
    const old = step.when as unknown as (Condition & { conditions?: undefined }) | null | undefined;
    if (old && !Array.isArray((old as unknown as When).conditions)) {
      step.when = { match: "all", conditions: [{ field: old.field, op: OLD_OPS[old.op] ?? old.op, value: old.value ?? "" }] };
    }
  }
  profile.playlistPrefix ??= "";
  profile.playlistCut ??= 0;
  return profile;
}

/**
 * Keep format steps in step with the saved formats: a step using one holds a
 * copy of its settings, and a step whose format was deleted becomes Custom…
 * with the same settings. Returns whether anything changed.
 */
export function applySavedFormats(profiles: Profile[], saved: SavedFormat[]): boolean {
  let changed = false;
  for (const step of profiles.flatMap((p) => p.steps)) {
    if (step.kind !== "format" || !isSavedValue(step.preset)) continue;
    const format = savedFormatOf(step.preset, saved)?.format;
    if (!format) {
      step.preset = "custom";
      changed = true;
    } else if (JSON.stringify(step.custom) !== JSON.stringify(format)) {
      step.custom = { ...format };
      changed = true;
    }
  }
  return changed;
}

export function newProfile(name: string): Profile {
  return {
    id: `p${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`,
    name,
    rootId: null,
    select: { all: false, playlists: [], sql: "", excludePlaylists: [], excludeSql: "" },
    steps: [],
    template: DEFAULT_TEMPLATE,
    playlists: [],
    playlistFolder: "Playlists",
    playlistPrefix: "",
    playlistCut: 0,
  };
}

// ---- Select ----------------------------------------------------------------------------

async function sqlIds(pulsar: Pulsar, sql: string): Promise<number[]> {
  const r = await pulsar.library.query(sql);
  const col = Math.max(0, r.columns.findIndex((c) => c.toLowerCase() === "track_id"));
  return r.rows.map((row) => Number(row[col])).filter((n) => Number.isInteger(n));
}

/** The selected track ids, in playlist order, without duplicates. */
export async function selectTracks(pulsar: Pulsar, profile: Profile): Promise<number[]> {
  const s = profile.select;
  const out: number[] = [];
  const seen = new Set<number>();
  const add = (ids: number[]) => {
    for (const id of ids) if (!seen.has(id)) seen.add(id), out.push(id);
  };
  if (s.all) {
    add((await pulsar.library.getTracks()).map((t) => t.id));
  } else {
    for (const id of s.playlists) add(await pulsar.playlists.getTrackIds(id));
    if (s.sql.trim()) add(await sqlIds(pulsar, s.sql));
  }
  const excluded = new Set<number>();
  for (const id of s.excludePlaylists) (await pulsar.playlists.getTrackIds(id)).forEach((t) => excluded.add(t));
  if (s.excludeSql.trim()) (await sqlIds(pulsar, s.excludeSql)).forEach((t) => excluded.add(t));
  return out.filter((id) => !excluded.has(id));
}

// ---- Track data ------------------------------------------------------------------------

export interface TrackData extends PathSource {
  id: number;
  original: Map<string, string[]>;
  /** Display ids (first spelling seen) of the fields, for the changes. */
  ids: Map<string, string>;
  recipe: { format: string; custom?: CustomFormat; lyrics: boolean; artwork: NonNullable<SyncRecipe["artwork"]> };
  renumber: boolean;
}

export async function loadTracks(pulsar: Pulsar, ids: number[], onProgress?: (done: number) => void): Promise<TrackData[]> {
  const out: TrackData[] = [];
  for (let i = 0; i < ids.length; i += 400) {
    const chunk = ids.slice(i, i + 400);
    const [tracks, tags] = await Promise.all([pulsar.library.getTracks(chunk), pulsar.library.getTags(chunk)]);
    const tagsById = new Map(tags.map((t) => [t.trackId, t]));
    for (const t of tracks) {
      const values = new Map<string, string[]>();
      const ids = new Map<string, string>();
      const names = new Map<string, string>();
      for (const f of tagsById.get(t.id)?.fields ?? []) {
        const key = f.id.toLowerCase();
        if (!values.has(key)) {
          values.set(key, [...f.values]);
          ids.set(key, f.id);
          names.set(f.name.toLowerCase(), key);
        }
      }
      out.push({
        id: t.id,
        path: t.path,
        values,
        names,
        original: new Map([...values].map(([k, v]) => [k, [...v]])),
        ids,
        recipe: { format: "copy", lyrics: true, artwork: { mode: "keep" } },
        renumber: false,
      });
    }
    onProgress?.(Math.min(ids.length, i + chunk.length));
  }
  return out;
}

function get(t: TrackData, field: string): string[] {
  return t.values.get(fieldKey(field)) ?? [];
}

function put(t: TrackData, field: string, values: string[]) {
  const key = fieldKey(field);
  if (!t.ids.has(key)) t.ids.set(key, aliasOf(field) ?? field.trim());
  t.values.set(key, values);
}

// ---- Transform -------------------------------------------------------------------------

/** Whether a step applies; conditions see the values as changed by earlier steps. */
function matches(t: TrackData, when: When | null | undefined): boolean {
  const conditions = (when?.conditions ?? []).filter((c) => c.field.trim());
  if (!conditions.length) return true;
  const holds = (c: Condition) => compare(get(t, c.field), c.op, c.value);
  return when?.match === "any" ? conditions.some(holds) : conditions.every(holds);
}

/** "{album}" or "{album|Singles}" in a Set value; several values with ";". */
function expand(t: TrackData, text: string): string[] {
  const filled = text.replace(/\{([^{}]+)\}/g, (_, name: string) => tokenValue(t, name));
  return filled
    .split(";")
    .map((v) => v.trim())
    .filter(Boolean);
}

/** Run the steps on every track (in place). */
export function transform(tracks: TrackData[], steps: Step[]) {
  for (const t of tracks) {
    for (const step of steps) {
      if (!matches(t, step.when)) continue;
      switch (step.kind) {
        case "set":
          if (step.field.trim()) put(t, step.field, expand(t, step.value));
          break;
        case "clear":
          if (step.field.trim()) put(t, step.field, []);
          break;
        case "copy":
          if (step.from.trim() && step.to.trim()) put(t, step.to, [...get(t, step.from)]);
          break;
        case "renumber":
          t.renumber = true;
          break;
        case "format":
          // A saved format holds its settings in the step (`applySavedFormats`),
          // so to the backend it is a custom format like any other.
          t.recipe.format = isSavedValue(step.preset) ? "custom" : step.preset;
          t.recipe.custom = t.recipe.format === "custom" ? step.custom : undefined;
          break;
        case "lyrics":
          t.recipe.lyrics = step.keep;
          break;
        case "artwork":
          t.recipe.artwork =
            step.mode === "resize" ? { mode: "resize", maxSize: step.maxSize ?? 600, quality: step.quality ?? 85 } : { mode: step.mode };
          break;
      }
    }
  }
  renumber(tracks.filter((t) => t.renumber));
}

const num = (v: string | undefined) => {
  const n = parseInt(v ?? "", 10);
  return Number.isFinite(n) ? n : Number.MAX_SAFE_INTEGER;
};

/** Number tracks 1…n within each (transformed) album, in their original disc and track order. */
function renumber(tracks: TrackData[]) {
  const albums = new Map<string, TrackData[]>();
  for (const t of tracks) {
    const key = `${(get(t, "album_artist")[0] ?? get(t, "artist")[0] ?? "").toLowerCase()}\u0000${(get(t, "album")[0] ?? "").toLowerCase()}`;
    if (!albums.has(key)) albums.set(key, []);
    albums.get(key)!.push(t);
  }
  for (const list of albums.values()) {
    list.sort(
      (a, b) =>
        num(a.original.get("disc_number")?.[0]) - num(b.original.get("disc_number")?.[0]) ||
        num(a.original.get("track_number")?.[0]) - num(b.original.get("track_number")?.[0]) ||
        a.path.localeCompare(b.path),
    );
    list.forEach((t, i) => {
      put(t, "track_number", [String(i + 1)]);
      put(t, "track_total", [String(list.length)]);
      put(t, "disc_number", []);
      put(t, "disc_total", []);
    });
  }
}

/** Fields whose values the steps changed: what the copy gets written. */
export function changes(t: TrackData): Record<string, string[]> {
  // No prototype: a field can be named `__proto__`.
  const out: Record<string, string[]> = Object.create(null);
  for (const [key, values] of t.values) {
    const before = t.original.get(key) ?? [];
    const same = before.length === values.length && before.every((v, i) => v === values[i]);
    if (!same) out[t.ids.get(key) ?? key] = values;
  }
  return out;
}

// ---- The request -----------------------------------------------------------------------

export interface Built {
  request: SyncRequest;
  /** Tracks selected. */
  count: number;
  /** A few placed paths, for the editor's example. */
  examples: string[];
}

/** Folders cut from playlist entries: a whole number, and only with a prefix. */
export function cutOf(profile: Profile): number {
  const n = Math.floor(Number(profile.playlistCut));
  return profile.playlistPrefix.trim() && Number.isFinite(n) && n > 0 ? Math.min(n, 64) : 0;
}

export async function buildRequest(
  pulsar: Pulsar,
  profile: Profile,
  onStep?: (text: string) => void,
): Promise<Built> {
  if (!profile.rootId) throw new Error("Choose a destination folder first.");
  onStep?.("Selecting tracks…");
  const ids = await selectTracks(pulsar, profile);
  onStep?.(`Reading ${ids.length.toLocaleString()} tracks…`);
  const tracks = await loadTracks(pulsar, ids, (n) => onStep?.(`Reading tracks… ${n.toLocaleString()} of ${ids.length.toLocaleString()}`));
  transform(tracks, profile.steps);
  const items = tracks.map((t) => ({
    trackId: t.id,
    path: placePath(t, profile.template || DEFAULT_TEMPLATE),
    recipe: { format: t.recipe.format, custom: t.recipe.custom, tags: changes(t), lyrics: t.recipe.lyrics, artwork: t.recipe.artwork } satisfies SyncRecipe,
  }));
  const selected = new Set(ids);
  const all = await pulsar.playlists.list();
  const playlists = [];
  for (const id of profile.playlists) {
    const info = all.find((p) => p.id === id);
    if (!info) continue;
    const trackIds = (await pulsar.playlists.getTrackIds(id)).filter((t) => selected.has(t));
    const folder = profile.playlistFolder.split("/").map((p) => p.trim()).filter(Boolean).map(safeName);
    playlists.push({ path: [...folder, safeName(info.name)].join("/"), title: info.name, trackIds });
  }
  return {
    request: { rootId: profile.rootId, profileId: profile.id, items, playlists, playlistPrefix: profile.playlistPrefix.trim(), playlistCut: cutOf(profile) },
    count: ids.length,
    examples: items.slice(0, 3).map((i) => i.path),
  };
}
