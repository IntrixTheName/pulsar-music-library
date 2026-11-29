// The lyrics being edited: one track's versions, the selection, unsaved
// changes, and saving through `library.setLyrics`. Shared by the sidebar
// (versions) and the main panel (editor).

import type { LyricLine, Lyrics, LyricsInput, Pulsar, Track } from "pulsar";
import { message } from "../../shared/dom";
import { isBlank, parseLrc, toLrc, type Line } from "./lrc";

export interface Version {
  /** Stable within the session (selection, list keys). */
  uid: number;
  synced: boolean;
  language: string;
  description: string;
  /** Unsynchronized text. */
  text: string;
  /** Synchronized lines (some may not be stamped yet). */
  lines: Line[];
}

export type Tab = "sync" | "text" | "preview";

let nextUid = 1;

function fromLyrics(l: Lyrics): Version {
  const lines: Line[] = [];
  for (const x of l.lines ?? []) {
    lines.push({ time: x.timeMs, text: x.text });
    if (x.breakAfter) lines.push({ time: null, text: "" });
  }
  return {
    uid: nextUid++,
    synced: !!l.lines,
    language: l.language ?? "",
    description: l.description ?? "",
    text: l.lines ? "" : l.text,
    lines,
  };
}

/** What a version saves as, for comparisons. */
function key(v: Version): string {
  return JSON.stringify([v.synced, v.language.toLowerCase(), v.description, v.synced ? v.lines : v.text.trim()]);
}

export class Editor {
  track: Track | null = null;
  art: string | null = null;
  versions: Version[] = [];
  /** The track's file can hold several versions (ID3v2). */
  multiple = true;
  selected: number | null = null;
  tab: Tab = "sync";
  /** Follow the playing track (unless pinned by "Edit lyrics…" or by unsaved changes). */
  follow = true;
  saving = false;
  status = "";
  error = "";
  /** Index of the line the next stamp goes to (Sync tab). */
  cursor = 0;
  /** The Sync tab's cursor passes over blank lines that have no time. */
  skipBlanks = true;
  private loaded = "";
  private listeners = new Set<() => void>();
  private loading = 0;

  constructor(private pulsar: Pulsar) {}

  subscribe(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  notify() {
    this.listeners.forEach((fn) => fn());
  }

  get dirty(): boolean {
    return this.snapshot() !== this.loaded;
  }

  private snapshot(): string {
    return JSON.stringify(this.versions.map(key));
  }

  current(): Version | null {
    return this.versions.find((v) => v.uid === this.selected) ?? null;
  }

  defaultLanguage(): Promise<string> {
    return this.pulsar.settings.get<string>("default_language").then((l) => (l ?? "eng").trim().toLowerCase());
  }

  /** Load a track's lyrics (unsaved changes are dropped; callers ask first). */
  async open(trackId: number | null) {
    const mine = ++this.loading;
    this.error = "";
    this.status = "";
    if (trackId === null) {
      this.track = null;
      this.versions = [];
      this.loaded = this.snapshot();
      this.selected = null;
      this.notify();
      return;
    }
    try {
      const { library } = this.pulsar;
      const [[track], [art], [lyrics]] = await Promise.all([
        library.getTracks([trackId]),
        library.getArtwork([trackId]),
        library.getLyrics([trackId]),
      ]);
      if (mine !== this.loading) return;
      this.track = track ?? null;
      this.art = art?.url ?? null;
      this.multiple = lyrics?.multipleVersions ?? true;
      // The same lyrics often sit in several frames (SYLT plus an LRC copy in
      // USLT or TXXX:LYRICS): show them once.
      // A copy without language/description (TXXX:LYRICS) matches by content.
      const all = (lyrics?.lyrics ?? []).map((l) => ({ v: fromLyrics(l), bare: l.language === null }));
      const content = (v: Version) => JSON.stringify([v.synced, v.synced ? v.lines : v.text.trim()]);
      const framed = new Set(all.filter((x) => !x.bare).map((x) => content(x.v)));
      const seen = new Set<string>();
      this.versions = all
        .filter((x) => !(x.bare && this.multiple && framed.has(content(x.v))))
        .map((x) => x.v)
        .filter((v) => {
          const k = key(v);
          if (seen.has(k)) return false;
          seen.add(k);
          return true;
        });
      this.loaded = this.snapshot();
      const keep = this.versions.find((v) => v.uid === this.selected);
      this.selected = keep?.uid ?? this.versions[0]?.uid ?? null;
      this.cursor = this.firstUnstamped();
      this.tab = this.current()?.synced ? "sync" : "text";
    } catch (e) {
      this.error = message(e);
    }
    this.notify();
  }

  async reload() {
    await this.open(this.track?.id ?? null);
  }

  select(uid: number) {
    this.selected = uid;
    const v = this.current();
    if (v && !v.synced && this.tab !== "text") this.tab = "text";
    if (v?.synced && this.tab === "text" && !v.lines.length) this.tab = "sync";
    this.cursor = this.firstUnstamped();
    this.notify();
  }

  firstUnstamped(): number {
    const v = this.current();
    if (!v?.synced) return 0;
    const i = v.lines.findIndex((l) => l.time === null && !(this.skipBlanks && isBlank(l)));
    return i < 0 ? 0 : i;
  }

  /** The line after (or before) `from` that the cursor stops on, else `from`. */
  nextCursor(from: number, dir: 1 | -1): number {
    const lines = this.current()?.lines ?? [];
    for (let i = from + dir; i >= 0 && i < lines.length; i += dir) {
      if (!(this.skipBlanks && isBlank(lines[i]))) return i;
    }
    return from;
  }

  async add(synced: boolean, from?: Version) {
    const language = from?.language || (await this.defaultLanguage());
    const lines = from ? (from.synced ? from.lines.map((l) => ({ ...l })) : linesOf(from.text)) : [];
    const v: Version = {
      uid: nextUid++,
      synced,
      language,
      description: from && from.synced === synced ? `${from.description} (copy)`.trim() : (from?.description ?? ""),
      text: !synced && from ? (from.synced ? from.lines.map((l) => l.text).join("\n") : from.text) : "",
      lines: synced ? lines : [],
    };
    this.versions.push(v);
    this.selected = v.uid;
    this.tab = synced ? "sync" : "text";
    this.cursor = 0;
    this.notify();
  }

  remove(uid: number) {
    this.versions = this.versions.filter((v) => v.uid !== uid);
    if (this.selected === uid) this.selected = this.versions[0]?.uid ?? null;
    this.notify();
  }

  /** Replace a synced version's lines from LRC (or plain) text. */
  setLrc(v: Version, text: string) {
    v.lines = parseLrc(text).lines;
    this.cursor = Math.min(this.cursor, Math.max(0, v.lines.length - 1));
    this.notify();
  }

  /** What `setLyrics` gets. Throws a readable message when something can't be saved. */
  private async input(): Promise<LyricsInput[]> {
    const out: LyricsInput[] = [];
    for (const v of this.versions) {
      const name = describe(v);
      if (v.synced) {
        const missing = v.lines.findIndex((l) => l.time === null && l.text.trim());
        if (missing >= 0) throw new Error(`${name}: line ${missing + 1} has no time yet. Stamp it or delete it.`);
        // A blank line that was stamped stays a timed gap; one without a time is a section break.
        const lines: LyricLine[] = [];
        for (const l of v.lines) {
          if (l.time !== null) lines.push({ timeMs: Math.round(l.time), text: l.text });
          else if (lines.length && lines[lines.length - 1].text.trim()) lines[lines.length - 1].breakAfter = true;
        }
        if (!lines.some((l) => l.text.trim())) throw new Error(`${name} has no lines yet.`);
        out.push({ synced: true, language: v.language, description: v.description, lines });
      } else {
        if (!v.text.trim()) throw new Error(`${name} is empty. Write the lyrics or delete the version.`);
        out.push({ synced: false, language: v.language, description: v.description, text: v.text });
      }
    }
    if (!this.multiple && out.length > 1) {
      throw new Error("This file can hold only one lyrics text. Delete the other versions first.");
    }
    // Option: also save synced lyrics as LRC text in an unsynchronized frame,
    // for players that only read those (ID3v2, unless that slot is taken).
    if (this.multiple && (await this.pulsar.settings.get("mirror_lrc")) === true) {
      for (const v of this.versions.filter((x) => x.synced)) {
        const taken = out.some(
          (o) => !o.synced && (o.language ?? "").toLowerCase() === v.language.toLowerCase() && o.description === v.description,
        );
        if (!taken) out.push({ synced: false, language: v.language, description: v.description, text: toLrc(v.lines) });
      }
    }
    return out;
  }

  async save(): Promise<boolean> {
    if (!this.track || this.saving) return false;
    this.error = "";
    let lyrics: LyricsInput[];
    try {
      lyrics = await this.input();
    } catch (e) {
      this.error = message(e);
      this.notify();
      return false;
    }
    this.saving = true;
    this.status = "Saving…";
    this.notify();
    try {
      const result = await this.pulsar.library.setLyrics(this.track.id, lyrics);
      if (result.failed.length) {
        this.error = result.failed[0].reason;
        this.status = "";
      } else {
        this.status = result.updated.length ? "Saved." : "Nothing to save.";
        await this.reload();
        this.status = result.updated.length ? "Saved." : "Nothing changed.";
      }
    } catch (e) {
      this.error = message(e);
      this.status = "";
    } finally {
      this.saving = false;
      this.notify();
    }
    return !this.error;
  }
}

/** Plain text → unstamped lines; a run of blank lines becomes one blank line. */
export function linesOf(text: string): Line[] {
  const lines: Line[] = [];
  for (const raw of text.replace(/\r\n?/g, "\n").split("\n")) {
    const t = raw.trim();
    if (t || (lines.length && lines[lines.length - 1].text)) lines.push({ time: null, text: t });
  }
  while (lines.length && !lines[lines.length - 1].text) lines.pop();
  return lines;
}

/** "Synced · eng · Romaji". */
export function describe(v: Version): string {
  return [v.synced ? "Synced" : "Unsynced", v.language || null, v.description || null].filter(Boolean).join(" · ");
}
