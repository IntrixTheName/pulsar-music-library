// Saving: one file through `writeTags`, several through the `writeTagsBatch`
// job (progress, cancel). Every save that changed files is added to a journal
// in the data folder with the previous values, so "Undo last save" can write
// them back.

import type { Pulsar, TagChanges, WriteResult } from "pulsar";

export interface SaveEntry {
  trackId: number;
  changes: TagChanges;
  /** The values before (same keys), for undo. */
  before: TagChanges;
}

interface JournalRecord {
  at: number;
  label: string;
  tracks: { trackId: number; path: string; before: TagChanges }[];
  /** Tracks this save starred (Convert); undo un-stars them. */
  starred?: number[];
}

const JOURNAL = "journal.json";
const KEEP = 20;

export interface SaveProgress {
  (done: number, total: number): void;
}

/** Write `entries`; record what changed for undo. Resolves to the combined result. */
export async function save(
  pulsar: Pulsar,
  entries: SaveEntry[],
  label: string,
  onProgress?: SaveProgress,
  onJob?: (cancel: () => void) => void,
  starred?: number[],
): Promise<WriteResult> {
  const work = entries.filter((e) => Object.keys(e.changes).length);
  if (!work.length) {
    if (starred?.length) await record(pulsar, [], label, starred);
    return { updated: [], failed: [] };
  }
  let result: WriteResult;
  if (work.length === 1) {
    result = await pulsar.library.writeTags(work[0].trackId, work[0].changes);
  } else {
    const job = await pulsar.library.writeTagsBatch(work.map((e) => ({ trackId: e.trackId, changes: e.changes })));
    onJob?.(() => void job.cancel());
    const off = job.onProgress((info) => onProgress?.(info.done, info.total ?? work.length));
    try {
      result = await job.done;
    } catch (e) {
      // Cancelled: what was written so far still counts (the journal below).
      if ((e as Error).name !== "AbortError") throw e;
      result = { updated: [], failed: [{ trackId: -1, reason: "Cancelled; tracks saved before that keep their new tags." }] };
      const info = job.info();
      if (info.result && typeof info.result === "object") result = info.result as WriteResult;
    } finally {
      off();
    }
  }
  if (result.updated.length || starred?.length) await record(pulsar, work.filter((e) => result.updated.includes(e.trackId)), label, starred);
  return result;
}

async function readJournal(pulsar: Pulsar): Promise<JournalRecord[]> {
  try {
    return (await pulsar.data.readJson<JournalRecord[]>(JOURNAL)) ?? [];
  } catch {
    return [];
  }
}

async function record(pulsar: Pulsar, entries: SaveEntry[], label: string, starred?: number[]) {
  const tracks = await pulsar.library.getTracks(entries.map((e) => e.trackId));
  const paths = new Map(tracks.map((t) => [t.id, t.path]));
  const journal = await readJournal(pulsar);
  journal.push({
    at: Date.now(),
    label,
    tracks: entries.map((e) => ({ trackId: e.trackId, path: paths.get(e.trackId) ?? "", before: e.before })),
    starred: starred?.length ? starred : undefined,
  });
  await pulsar.data.writeJson(JOURNAL, journal.slice(-KEEP));
}

/** The latest save, for the Undo button ("Undo: Artist on 12 tracks"). */
export async function lastSave(pulsar: Pulsar): Promise<{ label: string; count: number; at: number } | null> {
  const journal = await readJournal(pulsar);
  const last = journal[journal.length - 1];
  return last ? { label: last.label, count: last.tracks.length || (last.starred?.length ?? 0), at: last.at } : null;
}

/**
 * Write the previous values of the latest save back. Tracks are found by id,
 * else by path (ids change when files move). Resolves to the result; the
 * record is removed when everything was written back.
 */
export async function undoLast(pulsar: Pulsar, onProgress?: SaveProgress): Promise<WriteResult | null> {
  const journal = await readJournal(pulsar);
  const last = journal[journal.length - 1];
  if (!last) return null;
  const all = await pulsar.library.getTracks(last.tracks.map((t) => t.trackId));
  const byId = new Set(all.map((t) => t.id));
  const entries: SaveEntry[] = [];
  const missing: string[] = [];
  for (const t of last.tracks) {
    let id: number | null = byId.has(t.trackId) ? t.trackId : null;
    if (id === null && t.path) {
      const found = (await pulsar.library.query("SELECT track_id FROM track_info WHERE path = ?", [t.path])).rows[0];
      id = found ? Number(found[0]) : null;
    }
    if (id === null) missing.push(t.path);
    else entries.push({ trackId: id, changes: t.before, before: {} });
  }
  let result: WriteResult = { updated: [], failed: [] };
  if (entries.length === 1) result = await pulsar.library.writeTags(entries[0].trackId, entries[0].changes);
  else if (entries.length) {
    const job = await pulsar.library.writeTagsBatch(entries.map((e) => ({ trackId: e.trackId, changes: e.changes })));
    const off = job.onProgress((info) => onProgress?.(info.done, info.total ?? entries.length));
    try {
      result = await job.done;
    } finally {
      off();
    }
  }
  if (last.starred?.length) {
    const unstarred = await pulsar.library.setFavorite(last.starred, false);
    result = { updated: [...result.updated, ...unstarred.updated], failed: [...result.failed, ...unstarred.failed] };
  }
  for (const path of missing) result.failed.push({ trackId: -1, reason: `${path} is no longer in the library` });
  if (!result.failed.length) await pulsar.data.writeJson(JOURNAL, journal.slice(0, -1));
  return result;
}
