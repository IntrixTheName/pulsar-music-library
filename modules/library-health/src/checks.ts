// The checks: pure functions from the model to findings. Each finding has a
// stable key, so a dismissal ("these two spellings are intentional") keeps
// applying after the checks run again.

import type { Album, LeftoverFiles, ScanIssues } from "pulsar";
import type { Model, Rec } from "./model";

export type CategoryId = "values" | "albums" | "artwork" | "playback" | "files";

export interface CheckDef {
  id: string;
  category: CategoryId;
  label: string;
  /** The setting that turns it on. */
  setting: string;
}

export const CATEGORIES: { id: CategoryId; label: string }[] = [
  { id: "values", label: "Values" },
  { id: "albums", label: "Albums" },
  { id: "artwork", label: "Artwork" },
  { id: "playback", label: "Playback" },
  { id: "files", label: "Files" },
];

export const CHECKS: CheckDef[] = [
  { id: "variants", category: "values", label: "Spelling variants", setting: "check_variants" },
  { id: "whitespace", category: "values", label: "Extra spaces", setting: "check_whitespace" },
  { id: "empty", category: "values", label: "Empty values", setting: "check_empty" },
  { id: "required", category: "values", label: "Missing required fields", setting: "check_required" },
  { id: "lyrics-dup", category: "values", label: "Doubled lyrics", setting: "check_lyrics_dup" },
  { id: "album-mixed", category: "albums", label: "Mixed album tags", setting: "check_album_mixed" },
  { id: "album-split", category: "albums", label: "Split albums", setting: "check_album_split" },
  { id: "track-numbers", category: "albums", label: "Track number gaps", setting: "check_track_numbers" },
  { id: "track-total", category: "albums", label: "Track total mismatch", setting: "check_track_total" },
  { id: "art-missing", category: "artwork", label: "No artwork", setting: "check_art_missing" },
  { id: "art-mixed", category: "artwork", label: "Different artwork", setting: "check_art_mixed" },
  { id: "replaygain", category: "playback", label: "No ReplayGain", setting: "check_replaygain" },
  { id: "album-gain", category: "playback", label: "Partial album gain", setting: "check_album_gain" },
  { id: "duplicates", category: "files", label: "Likely duplicates", setting: "check_duplicates" },
  { id: "bitrate", category: "files", label: "Low bitrate", setting: "check_bitrate" },
  { id: "scan", category: "files", label: "Scan problems", setting: "check_scan" },
  { id: "leftovers", category: "files", label: "Leftover temporary files", setting: "check_leftovers" },
];

export interface Finding {
  /** Stable across runs (dismissals refer to it). */
  key: string;
  check: string;
  title: string;
  detail: string;
  trackIds: number[];
  /** Files that aren't tracks (skipped files, leftovers). */
  paths: string[];
  /**
   * A finding about one field can be resolved by picking one value. `values`:
   * the values to replace; without it, whatever the tracks hold.
   */
  resolve?: { field: string; values?: string[] };
}

export interface CheckInput {
  model: Model;
  settings: Record<string, unknown>;
  variantFields: string[];
  requiredFields: string[];
  mixedFields: string[];
  scan: ScanIssues | null;
  leftovers: LeftoverFiles | null;
}

const on = (settings: Record<string, unknown>, key: string) => settings[key] !== false;

export function runChecks(input: CheckInput): Finding[] {
  const { model, settings } = input;
  const recs = [...model.recs.values()];
  const albums = model.albums.map((a) => ({ album: a, recs: a.trackIds.flatMap((id) => model.recs.get(id) ?? []) }));
  const out: Finding[] = [];
  const add = (f: Omit<Finding, "paths"> & { paths?: string[] }) => out.push({ paths: [], ...f });

  if (on(settings, "check_variants")) variants(recs, input.variantFields, settings.ignore_accents === true, add);
  if (on(settings, "check_whitespace")) perField(recs, "whitespace", (r) => r.whitespace, "Extra spaces in", add);
  if (on(settings, "check_empty")) perField(recs, "empty", (r) => r.empty, "Empty", add);
  if (on(settings, "check_required")) required(recs, input.requiredFields, add);
  if (on(settings, "check_lyrics_dup")) doubledLyrics(recs, add);
  if (on(settings, "check_album_mixed")) albumMixed(recs, albums, input.mixedFields, add);
  if (on(settings, "check_album_split")) albumSplit(albums, add);
  if (on(settings, "check_track_numbers")) trackNumbers(albums, add);
  if (on(settings, "check_track_total")) trackTotals(albums, add);
  if (on(settings, "check_art_missing") || on(settings, "check_art_mixed")) artwork(albums, settings, add);
  if (on(settings, "check_replaygain") || on(settings, "check_album_gain")) replayGain(albums, settings, add);
  if (on(settings, "check_duplicates")) duplicates(recs, Number(settings.duplicate_seconds ?? 2) * 1000, add);
  if (on(settings, "check_bitrate")) bitrate(albums, Number(settings.min_bitrate ?? 128), add);
  if (on(settings, "check_scan") && input.scan) scanIssues(input.scan, add);
  if (on(settings, "check_leftovers") && input.leftovers) leftovers(input.leftovers, add);
  return out;
}

type Add = (f: Omit<Finding, "paths"> & { paths?: string[] }) => void;
type AlbumRecs = { album: Album; recs: Rec[] };

/** The album's name for titles: "Album — Artist". */
function albumName(a: Album): string {
  return `${a.album ?? "Unknown album"} — ${a.artist}`;
}

function quote(s: string): string {
  return `“${s}”`;
}

// ---- Values ----------------------------------------------------------------------

/** Lower case, no spaces or punctuation (and optionally no accents). */
export function normalize(value: string, ignoreAccents: boolean): string {
  let s = value.toLowerCase();
  if (ignoreAccents) s = s.normalize("NFD").replace(/\p{M}/gu, "");
  return s.replace(/[\s\p{P}\p{S}]+/gu, "");
}

function variants(recs: Rec[], fields: string[], ignoreAccents: boolean, add: Add) {
  for (const field of fields) {
    // normalized → spelling → track ids
    const groups = new Map<string, Map<string, number[]>>();
    for (const rec of recs) {
      for (const value of rec.values.get(field) ?? []) {
        const trimmed = value.trim();
        const norm = normalize(trimmed, ignoreAccents);
        if (!norm) continue;
        let spellings = groups.get(norm);
        if (!spellings) groups.set(norm, (spellings = new Map()));
        const ids = spellings.get(trimmed) ?? [];
        ids.push(rec.track.id);
        spellings.set(trimmed, ids);
      }
    }
    for (const [norm, spellings] of groups) {
      if (spellings.size < 2) continue;
      const sorted = [...spellings.entries()].sort((a, b) => b[1].length - a[1].length);
      add({
        key: `variants:${field}:${norm}`,
        check: "variants",
        title: `${field}: ${sorted.map(([s]) => quote(s)).join(" / ")}`,
        detail: sorted.map(([s, ids]) => `${quote(s)} on ${count(ids.length, "track")}`).join(", "),
        trackIds: [...new Set(sorted.flatMap(([, ids]) => ids))],
        resolve: { field, values: sorted.map(([s]) => s) },
      });
    }
  }
}

function perField(recs: Rec[], check: string, pick: (r: Rec) => Set<string>, prefix: string, add: Add) {
  const byField = new Map<string, number[]>();
  for (const rec of recs) {
    for (const field of pick(rec)) {
      const ids = byField.get(field) ?? [];
      ids.push(rec.track.id);
      byField.set(field, ids);
    }
  }
  for (const [field, ids] of [...byField].sort((a, b) => a[0].localeCompare(b[0]))) {
    add({ key: `${check}:${field}`, check, title: `${prefix} ${field}`, detail: count(ids.length, "track"), trackIds: ids });
  }
}

function required(recs: Rec[], fields: string[], add: Add) {
  for (const field of fields) {
    const ids = recs.filter((r) => !(r.values.get(field) ?? []).some((v) => v.trim())).map((r) => r.track.id);
    if (ids.length) {
      add({ key: `required:${field}`, check: "required", title: `No ${field}`, detail: count(ids.length, "track"), trackIds: ids });
    }
  }
}

function doubledLyrics(recs: Rec[], add: Add) {
  for (const rec of recs) {
    if (!rec.doubledLyrics.length) continue;
    const t = rec.track;
    add({
      key: `lyrics-dup:${t.path}`,
      check: "lyrics-dup",
      title: `${t.title} — ${t.artist ?? t.albumArtist ?? "Unknown artist"}`,
      detail: `${rec.doubledLyrics.join("\n")}\nThe tag itself holds the lines twice. Fix it in the file, for example with Lyrics or your tagger.`,
      trackIds: [t.id],
    });
  }
}

// ---- Albums ------------------------------------------------------------------------

function distinct(values: (string | null)[]): string[] {
  return [...new Set(values.map((v) => v ?? ""))];
}

function albumMixed(recs: Rec[], albums: AlbumRecs[], fields: string[], add: Add) {
  for (const field of fields) {
    // Year and Genre read the track summary, and keep their keys so earlier dismissals still apply.
    const lower = field.toLowerCase();
    const known = lower === "year" ? "years" : lower === "genre" ? "genres" : null;
    const pick = (r: Rec) =>
      lower === "year" ? r.track.year : lower === "genre" ? r.track.genre : [...(r.values.get(field) ?? [])].sort().join("; ") || null;
    for (const { album, recs: tracks } of albums) {
      if (tracks.length < 2) continue;
      const values = distinct(tracks.map(pick));
      if (values.length < 2) continue;
      add({
        key: `album-mixed:${known ?? field}:${album.key}`,
        check: "album-mixed",
        title: `Mixed ${known ?? field}: ${albumName(album)}`,
        detail: values.map((v) => (v ? quote(v) : "none")).join(", "),
        trackIds: album.trackIds,
        resolve: { field },
      });
    }
  }
  // Album artist: tracks of one album title in one folder that disagree
  // (Pulsar then shows them as separate albums).
  const byFolder = new Map<string, Rec[]>();
  for (const rec of recs) {
    if (!rec.track.album) continue;
    const key = `${rec.folder}\u0000${rec.track.album}`;
    const list = byFolder.get(key) ?? [];
    list.push(rec);
    byFolder.set(key, list);
  }
  for (const [key, tracks] of byFolder) {
    const values = distinct(tracks.map((r) => r.track.albumArtist));
    if (tracks.length < 2 || values.length < 2) continue;
    add({
      key: `album-mixed:album-artist:${key}`,
      check: "album-mixed",
      title: `Mixed album artists: ${tracks[0].track.album}`,
      detail: `${values.map((v) => (v ? quote(v) : "none")).join(", ")} in ${tracks[0].folder}`,
      trackIds: tracks.map((r) => r.track.id),
      resolve: { field: "Album Artist" },
    });
  }
}

function albumSplit(albums: AlbumRecs[], add: Add) {
  for (const { album, recs } of albums) {
    const folders = distinct(recs.map((r) => r.folder));
    if (album.albumArtist !== null && folders.length > 1) {
      add({
        key: `album-split:folders:${album.key}`,
        check: "album-split",
        title: `In ${folders.length} folders: ${albumName(album)}`,
        detail: folders.join("\n"),
        trackIds: album.trackIds,
      });
    }
  }
  // The same title as several albums in one folder (different album artists).
  const byFolderTitle = new Map<string, Album[]>();
  for (const { album } of albums) {
    if (!album.album) continue;
    const key = `${album.folder}\u0000${album.album.toLowerCase()}`;
    const list = byFolderTitle.get(key) ?? [];
    list.push(album);
    byFolderTitle.set(key, list);
  }
  for (const [key, list] of byFolderTitle) {
    if (list.length < 2) continue;
    add({
      key: `album-split:artists:${key}`,
      check: "album-split",
      title: `Shown as ${list.length} albums: ${list[0].album}`,
      detail: list.map((a) => quote(a.artist)).join(", "),
      trackIds: list.flatMap((a) => a.trackIds),
    });
  }
}

function discsOf(recs: Rec[]): Map<string, Rec[]> {
  const discs = new Map<string, Rec[]>();
  for (const rec of recs) {
    const disc = rec.track.discNumber === null ? "" : String(rec.track.discNumber);
    const list = discs.get(disc) ?? [];
    list.push(rec);
    discs.set(disc, list);
  }
  return discs;
}

function trackNumbers(albums: AlbumRecs[], add: Add) {
  for (const { album, recs } of albums) {
    if (recs.length < 2) continue;
    for (const [disc, tracks] of discsOf(recs)) {
      const numbers = tracks.map((r) => r.track.trackNumber).filter((n): n is number => typeof n === "number" && n > 0);
      if (numbers.length < 2) continue;
      const seen = new Map<number, number>();
      numbers.forEach((n) => seen.set(n, (seen.get(n) ?? 0) + 1));
      const repeated = [...seen].filter(([, c]) => c > 1).map(([n]) => n);
      const max = Math.max(...numbers);
      const missing: number[] = [];
      for (let n = 1; n <= max && missing.length <= 50; n++) if (!seen.has(n)) missing.push(n);
      if (!repeated.length && !missing.length) continue;
      const parts = [
        missing.length ? `missing ${ranges(missing)}` : "",
        repeated.length ? `repeated ${repeated.join(", ")}` : "",
      ].filter(Boolean);
      add({
        key: `track-numbers:${album.key}:${disc}`,
        check: "track-numbers",
        title: `${albumName(album)}${disc ? ` (disc ${disc})` : ""}`,
        detail: `Track numbers ${parts.join("; ")}`,
        trackIds: tracks.map((r) => r.track.id),
      });
    }
  }
}

/** [1,2,3,5] → "1–3, 5". */
function ranges(numbers: number[]): string {
  const out: string[] = [];
  for (let i = 0; i < numbers.length; i++) {
    let j = i;
    while (j + 1 < numbers.length && numbers[j + 1] === numbers[j] + 1) j++;
    out.push(j > i ? `${numbers[i]}–${numbers[j]}` : `${numbers[i]}`);
    i = j;
  }
  return out.join(", ");
}

function trackTotals(albums: AlbumRecs[], add: Add) {
  for (const { album, recs } of albums) {
    for (const [disc, tracks] of discsOf(recs)) {
      const totals = distinct(tracks.map((r) => r.trackTotal).filter((t) => t !== null));
      if (totals.length === 0) continue;
      const expected = totals.map(Number).filter((n) => Number.isFinite(n));
      if (totals.length === 1 && expected[0] === tracks.length) continue;
      add({
        key: `track-total:${album.key}:${disc}`,
        check: "track-total",
        title: `${albumName(album)}${disc ? ` (disc ${disc})` : ""}`,
        detail: `Track Total ${totals.join(" / ")}, ${count(tracks.length, "track")} in the library`,
        trackIds: tracks.map((r) => r.track.id),
      });
    }
  }
}

// ---- Artwork and playback ------------------------------------------------------------

function artwork(albums: AlbumRecs[], settings: Record<string, unknown>, add: Add) {
  for (const { album, recs } of albums) {
    const arts = distinct(recs.map((r) => r.art));
    const withArt = arts.filter(Boolean);
    if (on(settings, "check_art_missing") && withArt.length === 0) {
      add({ key: `art-missing:${album.key}`, check: "art-missing", title: albumName(album), detail: count(recs.length, "track"), trackIds: album.trackIds });
    } else if (on(settings, "check_art_mixed") && (withArt.length > 1 || (withArt.length === 1 && arts.length > 1))) {
      const missing = recs.filter((r) => !r.art).length;
      add({
        key: `art-mixed:${album.key}`,
        check: "art-mixed",
        title: albumName(album),
        detail: `${count(withArt.length, "different picture")}${missing ? `, ${count(missing, "track")} without` : ""}`,
        trackIds: album.trackIds,
      });
    }
  }
}

function replayGain(albums: AlbumRecs[], settings: Record<string, unknown>, add: Add) {
  for (const { album, recs } of albums) {
    const without = recs.filter((r) => !r.hasTrackGain);
    if (on(settings, "check_replaygain") && without.length) {
      add({
        key: `replaygain:${album.key}`,
        check: "replaygain",
        title: albumName(album),
        detail: without.length === recs.length ? "No track has ReplayGain" : `${count(without.length, "track")} of ${recs.length} without ReplayGain`,
        trackIds: without.map((r) => r.track.id),
      });
    }
    const withAlbum = recs.filter((r) => r.hasAlbumGain).length;
    if (on(settings, "check_album_gain") && withAlbum > 0 && withAlbum < recs.length) {
      add({
        key: `album-gain:${album.key}`,
        check: "album-gain",
        title: albumName(album),
        detail: `Album gain on ${withAlbum} of ${count(recs.length, "track")}`,
        trackIds: album.trackIds,
      });
    }
  }
}

// ---- Files ------------------------------------------------------------------------------

function duplicates(recs: Rec[], toleranceMs: number, add: Add) {
  const groups = new Map<string, Rec[]>();
  for (const rec of recs) {
    const t = rec.track;
    const key = `${normalize(t.title, true)}\u0000${normalize(t.artist ?? t.albumArtist ?? "", true)}`;
    const list = groups.get(key) ?? [];
    list.push(rec);
    groups.set(key, list);
  }
  for (const [key, list] of groups) {
    if (list.length < 2) continue;
    // Clusters of lengths within the tolerance of their neighbor.
    const sorted = [...list].sort((a, b) => (a.track.durationMs ?? 0) - (b.track.durationMs ?? 0));
    let cluster: Rec[] = [sorted[0]];
    const flush = () => {
      if (cluster.length < 2) return;
      const t = cluster[0].track;
      add({
        key: `duplicates:${key}:${Math.round((t.durationMs ?? 0) / 10000)}`,
        check: "duplicates",
        title: `${t.title} — ${t.artist ?? t.albumArtist ?? "Unknown artist"}`,
        detail: `${count(cluster.length, "copy", "copies")}: ${distinct(cluster.map((r) => r.track.album)).map((a) => a || "no album").join(", ")}`,
        trackIds: cluster.map((r) => r.track.id),
      });
    };
    for (let i = 1; i < sorted.length; i++) {
      const gap = Math.abs((sorted[i].track.durationMs ?? 0) - (sorted[i - 1].track.durationMs ?? 0));
      if (gap <= toleranceMs) cluster.push(sorted[i]);
      else {
        flush();
        cluster = [sorted[i]];
      }
    }
    flush();
  }
}

function bitrate(albums: AlbumRecs[], min: number, add: Add) {
  for (const { album, recs } of albums) {
    const low = recs.filter((r) => r.track.bitrate !== null && r.track.bitrate < min);
    if (!low.length) continue;
    const rates = distinct(low.map((r) => `${r.track.bitrate}`)).sort((a, b) => Number(a) - Number(b));
    add({
      key: `bitrate:${album.key}`,
      check: "bitrate",
      title: albumName(album),
      detail: `${count(low.length, "track")} at ${rates.join(", ")} kbit/s`,
      trackIds: low.map((r) => r.track.id),
    });
  }
}

function scanIssues(scan: ScanIssues, add: Add) {
  for (const issue of scan.issues) {
    add({
      key: `scan:${issue.kind}:${issue.path}`,
      check: "scan",
      title: `${issue.kind === "skipped" ? "Skipped" : "Warning"}: ${fileName(issue.path)}`,
      detail: issue.message,
      trackIds: issue.trackId !== null ? [issue.trackId] : [],
      paths: [issue.path],
    });
  }
}

function leftovers(found: LeftoverFiles, add: Add) {
  for (const file of found.files) {
    add({
      key: `leftovers:${file.path}`,
      check: "leftovers",
      title: fileName(file.path),
      detail: `${file.kind === "backup" ? "Backup" : "Temporary"} copy${file.modified ? ` from ${new Date(file.modified).toLocaleString()}` : ""}. Pulsar doesn't remove it; check it and delete it yourself if you don't need it.`,
      trackIds: [],
      paths: [file.path],
    });
  }
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export function count(n: number, singular: string, plural = `${singular}s`): string {
  return `${n.toLocaleString()} ${n === 1 ? singular : plural}`;
}
