// What both views share, and the rules that are easier to test on their own.

import type { MoveResult, Pulsar, TrackField } from "pulsar";
import type { PathSource } from "../../shared/template";

export const DEFAULT_TEMPLATE = "{albumartist}/{album}/[{disc}-]{track} {title}";
/** The last Organize run, for Undo. */
export const MOVE_JOURNAL = "last-move.json";
/** Track ids of the last import, for Organize's "Last import" scope. */
export const LAST_IMPORT = "last-import.json";
/** Rows drawn in a preview. */
export const MAX_PREVIEW_ROWS = 500;

/** A template source from a track's or an Inbox file's fields. */
export function sourceOf(path: string, fields: TrackField[]): PathSource {
  const values = new Map<string, string[]>();
  const names = new Map<string, string>();
  for (const f of fields) {
    const key = f.id.toLowerCase();
    if (!values.has(key)) {
      values.set(key, [...f.values]);
      names.set(f.name.toLowerCase(), key);
    }
  }
  return { path, values, names };
}

/** "a, b;c" → ["a", "b", "c"]. */
export function parseKeys(text: string): string[] {
  return [
    ...new Set(
      text
        .split(/[,;\n]/)
        .map((k) => k.trim())
        .filter(Boolean),
    ),
  ];
}

const LOSSLESS_EXTENSIONS = new Set(["flac", "wav", "aif", "aiff", "ape", "wv"]);

/** M4A holds either AAC or ALAC, and only the bitrate tells them apart. */
const ALAC_MIN_BITRATE = 400;

export function isLossySource(format: string, bitrate: number | null): boolean {
  const ext = format.toLowerCase();
  if (LOSSLESS_EXTENSIONS.has(ext)) return false;
  if (ext === "m4a" || ext === "mp4") return !(bitrate !== null && bitrate >= ALAC_MIN_BITRATE);
  return true;
}

/** Converting between lossy formats loses quality; it is allowed, with a warning. */
export function lossyConversion(format: string, bitrate: number | null, preset: string): boolean {
  return preset !== "copy" && isLossySource(format, bitrate);
}

/** "a/b/song.mp3" → "a/b/song": the core adds the extension back. */
export function withoutExtension(rel: string): string {
  const slash = rel.lastIndexOf("/");
  const dot = rel.lastIndexOf(".");
  return dot > slash + 1 ? rel.slice(0, dot) : rel;
}

/**
 * Whether a file is in a watched folder. Windows ignores letter case. A path
 * starting with `/` is from Linux, where /srv/Music and /srv/music are two folders.
 */
export function inFolder(path: string, folder: string): boolean {
  const fold = (s: string) => (folder.startsWith("/") ? s : s.toLowerCase());
  const prefix = fold(folder).replace(/[\\/]+$/, "");
  return fold(path).startsWith(prefix) && /[\\/]/.test(path[prefix.length] ?? "");
}

/** The calls that undo a run: every file back to where it came from. */
export function undoItems(moved: MoveResult["moved"]): { trackId: number; path: string }[] {
  return moved.map((m) => ({ trackId: m.trackId, path: withoutExtension(m.fromRel) }));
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

/** Read a JSON file from the module's data folder; null when it is absent or unreadable. */
export async function readJson<T>(pulsar: Pulsar, name: string): Promise<T | null> {
  try {
    const text = await pulsar.data.readText(name);
    return text === null ? null : (JSON.parse(text) as T);
  } catch {
    return null;
  }
}

export function plural(n: number, word: string): string {
  return `${n.toLocaleString()} ${word}${n === 1 ? "" : "s"}`;
}
