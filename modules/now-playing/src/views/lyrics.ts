// The lyrics panel of the Karaoke view: which lyrics to show, and timed lines
// that highlight and follow the song. Section breaks show as blank space and
// a timed gap as a blank line, nothing is drawn in their place.

import type { LyricLine, Lyrics } from "pulsar";
import { h } from "../../../shared/dom";
import type { Current, ViewContext } from "../player";

type LyricsMode = "synced-fallback" | "synced" | "unsynced";

const LYRICS_MODES: [LyricsMode, string][] = [
  ["synced-fallback", "Synced, else unsynced"],
  ["synced", "Synced only"],
  ["unsynced", "Unsynced only"],
];

/** After the user scrolls the lyrics, wait this long before following the song again. */
const MANUAL_SCROLL_MS = 4000;

/** The lyrics to show in a mode: timed lines, or plain text, or nothing. */
function pick(lyrics: Lyrics[], mode: LyricsMode): { lines: LyricLine[] } | { text: string } | null {
  const synced = lyrics.find((l) => l.synced && l.lines?.length);
  const plain = lyrics.find((l) => !l.synced);
  if (mode !== "unsynced" && synced?.lines) return { lines: synced.lines };
  if (mode === "synced") return null;
  if (plain) return { text: plain.text };
  // Unsynced only, but the track has synced lyrics alone: their text, without timing.
  if (synced?.lines) return { text: synced.lines.map((l) => (l.breakAfter ? `${l.text}\n` : l.text)).join("\n") };
  return null;
}

export function lyricsPanel(body: HTMLElement, ctx: ViewContext, current: Current): () => void {
  let mode = (ctx.setting<LyricsMode>("lyrics_mode") as LyricsMode) ?? "synced-fallback";
  const select = h(
    "select",
    { class: "pulsar-select", title: "Which lyrics to show" },
    LYRICS_MODES.map(([value, label]) => h("option", { value, selected: value === mode }, label)),
  );
  // Several versions (e.g. the original and a romanization): pick one, or let the mode decide.
  const versions = distinctVersions(current.lyrics);
  let version = -1;
  const versionSelect = h(
    "select",
    { class: "pulsar-select", title: "Lyrics version", hidden: versions.length < 2 },
    h("option", { value: "-1" }, "Automatic"),
    versions.map((l, i) => h("option", { value: String(i) }, versionLabel(l))),
  );
  const content = h("div", { class: "np-lyrics-body" });
  body.append(h("div", { class: "np-lyrics-bar" }, versionSelect, select), content);
  let stop: (() => void) | null = null;

  const draw = () => {
    stop?.();
    stop = null;
    content.replaceChildren();
    select.disabled = version >= 0;
    const chosen = version >= 0 ? pick([versions[version]], versions[version].lines ? "synced" : "unsynced") : pick(current.lyrics, mode);
    if (!chosen) {
      const none = mode === "synced" ? "No synced lyrics for this track." : "No lyrics for this track.";
      content.append(h("div", { class: "pulsar-empty" }, none));
    } else if ("text" in chosen) {
      content.append(h("div", { class: "np-text" }, chosen.text));
    } else {
      stop = syncedLines(content, ctx, chosen.lines);
    }
  };
  select.addEventListener("change", () => {
    mode = select.value as LyricsMode;
    ctx.pulsar.settings.set("lyrics_mode", mode).catch(() => {});
    draw();
  });
  versionSelect.addEventListener("change", () => {
    version = Number(versionSelect.value);
    draw();
  });
  draw();
  return () => stop?.();
}

/** Versions with different content (copies of the same lyrics in several frames count once). */
function distinctVersions(lyrics: Lyrics[]): Lyrics[] {
  const seen = new Set<string>();
  return lyrics.filter((l) => {
    const k = JSON.stringify(l.lines ? l.lines : l.text.trim());
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

/** "Synced · eng · Romaji". */
function versionLabel(l: Lyrics): string {
  return [l.lines ? "Synced" : "Unsynced", l.language || null, l.description || null].filter(Boolean).join(" · ");
}

/** Timed lines: the current one is highlighted and kept in view; click a line to seek. */
function syncedLines(container: HTMLElement, ctx: ViewContext, lines: LyricLine[]): () => void {
  const list = h("div", { class: "np-synced" });
  const rows = lines.map((line) =>
    h(
      "div",
      {
        class: line.breakAfter ? "np-line has-break" : "np-line",
        title: ctx.formatTime(line.timeMs),
        onclick: () => ctx.pulsar.playback.seek(line.timeMs).catch((e) => ctx.pulsar.ui.showNotice(String(e))),
      },
      line.text,
    ),
  );
  list.append(...rows);
  container.append(list);

  let active = -1;
  let manualUntil = 0;
  container.addEventListener("wheel", () => (manualUntil = Date.now() + MANUAL_SCROLL_MS), { passive: true });
  const update = (pos: number) => {
    // The last line that has started.
    let i = -1;
    let lo = 0;
    let hi = lines.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (lines[mid].timeMs <= pos) {
        i = mid;
        lo = mid + 1;
      } else hi = mid - 1;
    }
    if (i === active) return;
    rows[active]?.classList.remove("is-active");
    active = i;
    const row = rows[active];
    if (!row) return;
    row.classList.add("is-active");
    // Scroll only the panel (scrollIntoView would also scroll the player itself).
    const scroller = container.closest(".np-panel-body");
    if (scroller && Date.now() > manualUntil) {
      scroller.scrollTo({ top: row.offsetTop - scroller.clientHeight / 2 + row.offsetHeight / 2, behavior: "smooth" });
    }
  };
  update(ctx.positionMs());
  return ctx.onTick((pos) => update(pos));
}
