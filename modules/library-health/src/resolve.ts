// Quick Resolve: standardize a field across a finding's tracks on one of the
// values they already hold. Only the matching value of a multi-value field is
// replaced. Each run is kept in a small journal so it can be undone.

import type { Pulsar, TagChanges, WriteResult } from "pulsar";
import type { Finding } from "./checks";

const JOURNAL = "resolve-journal.json";
const KEEP = 20;
const MAX_OPTIONS = 10;

interface JournalRecord {
  at: number;
  label: string;
  tracks: { trackId: number; path: string; before: TagChanges }[];
}

const placeholders = (ids: number[]) => ids.join(",");

/** Each track's values of the field. */
async function valuesOf(pulsar: Pulsar, f: Finding): Promise<Map<number, string[]>> {
  const out = new Map<number, string[]>();
  for (let i = 0; i < f.trackIds.length; i += 900) {
    const part = f.trackIds.slice(i, i + 900);
    const r = await pulsar.library.query(
      `SELECT track_id, value FROM tag_values WHERE tag_name = ? AND track_id IN (${placeholders(part)}) ORDER BY track_id, tag_key, value_index`,
      [f.resolve!.field],
    );
    for (const [id, value] of r.rows) {
      if (value === null || !String(value).trim()) continue;
      const list = out.get(Number(id)) ?? [];
      list.push(String(value));
      out.set(Number(id), list);
    }
  }
  return out;
}

/** The values to offer, most common first, at most ten. */
export async function resolveOptions(pulsar: Pulsar, f: Finding): Promise<{ value: string; count: number }[]> {
  if (!f.resolve) return [];
  const only = f.resolve.values ? new Set(f.resolve.values) : null;
  const counts = new Map<string, number>();
  for (const values of (await valuesOf(pulsar, f)).values()) {
    for (const value of new Set(values.map((v) => v.trim()))) {
      if (!only || only.has(value)) counts.set(value, (counts.get(value) ?? 0) + 1);
    }
  }
  return [...counts]
    .map(([value, count]) => ({ value, count }))
    .sort((a, b) => b.count - a.count || a.value.localeCompare(b.value))
    .slice(0, MAX_OPTIONS);
}

/**
 * What a track's values become: the values being standardized are replaced by
 * `chosen`, others stay; duplicates that leaves are dropped. `replaced` null
 * means every value of the finding counts, and a track with none gets `chosen`.
 */
export function resolvedValues(values: string[], chosen: string, replaced: Set<string> | null): string[] {
  const next = values.map((v) => (!replaced || replaced.has(v.trim()) ? chosen : v));
  const unique = [...new Set(next)];
  return unique.length || replaced ? unique : [chosen];
}

export interface ResolvePlan {
  fieldId: string;
  entries: { trackId: number; changes: TagChanges; before: TagChanges }[];
}

/** The tracks that change when `chosen` is picked. */
export async function planResolve(pulsar: Pulsar, f: Finding, chosen: string): Promise<ResolvePlan> {
  const fields = await pulsar.library.getFields();
  const field = fields.find((x) => x.name === f.resolve!.field);
  if (!field) throw new Error(`The field “${f.resolve!.field}” is no longer in the library.`);
  const current = await valuesOf(pulsar, f);
  const replaced = f.resolve!.values ? new Set(f.resolve!.values) : null;
  const entries: ResolvePlan["entries"] = [];
  for (const trackId of f.trackIds) {
    const before = current.get(trackId) ?? [];
    const after = resolvedValues(before, chosen, replaced);
    if (after.length === before.length && after.every((v, i) => v === before[i])) continue;
    entries.push({ trackId, changes: { [field.id]: after }, before: { [field.id]: before } });
  }
  return { fieldId: field.id, entries };
}

async function readJournal(pulsar: Pulsar): Promise<JournalRecord[]> {
  return (await pulsar.data.readJson<JournalRecord[]>(JOURNAL).catch(() => null)) ?? [];
}

async function writeBatch(pulsar: Pulsar, entries: { trackId: number; changes: TagChanges }[], onProgress: (text: string) => void): Promise<WriteResult> {
  const job = await pulsar.library.writeTagsBatch(entries);
  const off = job.onProgress((info) => onProgress(`Writing ${info.done.toLocaleString()} of ${(info.total ?? entries.length).toLocaleString()}…`));
  try {
    return await job.done;
  } finally {
    off();
  }
}

/** Write the plan and record what changed. */
export async function applyResolve(pulsar: Pulsar, plan: ResolvePlan, label: string, onProgress: (text: string) => void): Promise<WriteResult> {
  const result = await writeBatch(pulsar, plan.entries.map(({ trackId, changes }) => ({ trackId, changes })), onProgress);
  const written = plan.entries.filter((e) => result.updated.includes(e.trackId));
  if (written.length) {
    const tracks = new Map((await pulsar.library.getTracks(written.map((e) => e.trackId))).map((t) => [t.id, t.path]));
    const journal = await readJournal(pulsar);
    journal.push({ at: Date.now(), label, tracks: written.map((e) => ({ trackId: e.trackId, path: tracks.get(e.trackId) ?? "", before: e.before })) });
    await pulsar.data.writeJson(JOURNAL, journal.slice(-KEEP));
  }
  return result;
}

export async function lastResolve(pulsar: Pulsar): Promise<string | null> {
  const journal = await readJournal(pulsar);
  return journal[journal.length - 1]?.label ?? null;
}

/** Write the previous values of the latest run back. Tracks are found by id, else by path. */
export async function undoResolve(pulsar: Pulsar, onProgress: (text: string) => void): Promise<WriteResult | null> {
  const journal = await readJournal(pulsar);
  const last = journal[journal.length - 1];
  if (!last) return null;
  const known = new Set((await pulsar.library.getTracks(last.tracks.map((t) => t.trackId))).map((t) => t.id));
  const entries: { trackId: number; changes: TagChanges }[] = [];
  const failed: WriteResult["failed"] = [];
  for (const t of last.tracks) {
    let id: number | null = known.has(t.trackId) ? t.trackId : null;
    if (id === null && t.path) {
      const found = (await pulsar.library.query("SELECT track_id FROM track_info WHERE path = ?", [t.path])).rows[0];
      id = found ? Number(found[0]) : null;
    }
    if (id === null) failed.push({ trackId: -1, reason: `${t.path} is no longer in the library` });
    else entries.push({ trackId: id, changes: t.before });
  }
  const result = entries.length ? await writeBatch(pulsar, entries, onProgress) : { updated: [], failed: [] };
  result.failed.push(...failed);
  if (!result.failed.length) await pulsar.data.writeJson(JOURNAL, journal.slice(0, -1));
  return result;
}
