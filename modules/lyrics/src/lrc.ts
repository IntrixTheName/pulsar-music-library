// LRC text <-> lines. Line-level only (no word-level stamps).

export interface Line {
  /** ms; null = not stamped yet. */
  time: number | null;
  text: string;
}

const STAMP = /^\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/;
const META = /^\[([a-zA-Z]+):(.*)\]$/;

function stampMs(m: RegExpMatchArray): number {
  const frac = m[3] ?? "";
  const ms = frac.length === 0 ? 0 : frac.length === 1 ? Number(frac) * 100 : frac.length === 2 ? Number(frac) * 10 : Number(frac);
  return Number(m[1]) * 60_000 + Number(m[2]) * 1000 + ms;
}

/** A blank line with no time: a section break, unless it gets stamped. */
export function isBlank(l: Line): boolean {
  return l.time === null && !l.text.trim();
}

/**
 * Parse LRC (or plain) text. Stamped lines keep their time; lines without a
 * stamp are kept unstamped, so plain lyrics pasted here become lines to sync.
 * Several stamps on one line give one line per stamp; `[offset:±ms]` is
 * applied; other metadata tags (`[ar:…]`) are returned separately. A run of
 * blank lines becomes one blank `Line` (none at the start or end).
 */
export function parseLrc(text: string): { lines: Line[]; meta: Record<string, string> } {
  const lines: (Line & { sectionEnd?: boolean })[] = [];
  const meta: Record<string, string> = {};
  let offset = 0;
  // Index in `lines` where the last line read starts; -1 after metadata or a bare stamp.
  let lastFrom = -1;
  for (const raw of text.replace(/\r\n?/g, "\n").split("\n")) {
    let rest = raw.trim();
    if (!rest) {
      if (lastFrom >= 0) for (let i = lastFrom; i < lines.length; i++) lines[i].sectionEnd = true;
      continue;
    }
    const tag = rest.match(META);
    if (tag && !STAMP.test(rest)) {
      const key = tag[1].toLowerCase();
      if (key === "offset") offset = Number(tag[2].trim().replace(/^\+/, "")) || 0;
      else meta[key] = tag[2].trim();
      lastFrom = -1;
      continue;
    }
    const stamps: number[] = [];
    let m: RegExpMatchArray | null;
    while ((m = rest.match(STAMP))) {
      stamps.push(stampMs(m));
      rest = rest.slice(m[0].length).trimStart();
    }
    lastFrom = rest ? lines.length : -1;
    if (stamps.length === 0) lines.push({ time: null, text: rest });
    else for (const t of stamps) lines.push({ time: t, text: rest });
  }
  // A positive offset shows the lyrics sooner.
  if (offset) for (const l of lines) if (l.time !== null) l.time = Math.max(0, l.time - offset);
  // Fully stamped lyrics play in time order ("[00:12][01:30]Chorus" appears
  // twice); with unstamped lines the file order is all there is.
  if (lines.every((l) => l.time !== null)) lines.sort((a, b) => (a.time as number) - (b.time as number));
  const out: Line[] = [];
  lines.forEach((l, i) => {
    out.push({ time: l.time, text: l.text });
    if (l.sectionEnd && i < lines.length - 1) out.push({ time: null, text: "" });
  });
  return { lines: out, meta };
}

/** 61234 → "[01:01.23]" (thousandths when needed). */
export function stamp(ms: number): string {
  const min = Math.floor(ms / 60_000);
  const sec = Math.floor(ms / 1000) % 60;
  const frac = Math.round(ms) % 1000;
  const f = frac % 10 === 0 ? String(frac / 10).padStart(2, "0") : String(frac).padStart(3, "0");
  return `[${String(min).padStart(2, "0")}:${String(sec).padStart(2, "0")}.${f}]`;
}

/** Lines → LRC text, with optional metadata tags first. Unstamped lines are written without a stamp. */
export function toLrc(lines: Line[], meta: Record<string, string> = {}): string {
  const head = Object.entries(meta)
    .filter(([, v]) => v)
    .map(([k, v]) => `[${k}:${v}]`);
  return [...head, ...lines.map((l) => (l.time === null ? l.text : `${stamp(l.time)}${l.text}`))].join("\n");
}

/** "1:01.23" for list display. */
export function shortTime(ms: number | null): string {
  if (ms === null) return "--:--.--";
  const min = Math.floor(ms / 60_000);
  const sec = Math.floor(ms / 1000) % 60;
  const cs = Math.floor((ms % 1000) / 10);
  return `${min}:${String(sec).padStart(2, "0")}.${String(cs).padStart(2, "0")}`;
}
