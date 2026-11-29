// Jukebox: a turntable. A large disc with its center to the right of the
// playing cover; the queue's covers sit on its left rim, tilted along the
// radial, the playing one at 9 o'clock, what played before above it and what
// plays next below it. The track's details are inside the disc. Covers are
// keyed by queue position, so when the song changes they glide to their new
// places. Everything is sized from the panel, so it fits with the queue open.

import { h, replace } from "../../../shared/dom";
import { trackInfo } from "../controls";
import type { Entry, ViewContext } from "../player";
import type { ViewDef } from "./types";

/** How far along the rim the outermost cover may sit, from 9 o'clock. */
const RIM_REACH = (100 * Math.PI) / 180;

interface Slot {
  /** Offset from the playing track (negative: played before). */
  offset: number;
  entry: Entry;
  /** Tracks this cover stands for ("one cover per album run"). */
  count: number;
}

export const jukeboxView: ViewDef = {
  id: "jukebox",
  label: "Jukebox",
  mount(root, ctx) {
    const disc = h("div", { class: "np-jb-disc" });
    const info = trackInfo(ctx, "np-info np-info--left np-jb-info");
    const wheel = h("div", { class: "np-jb" }, disc, info);
    root.append(wheel);

    let gone = false;
    let generation = 0;
    /** Cover elements by a key that survives a song change (track id + run), for the glide. */
    let covers = new Map<string, HTMLElement>();

    const draw = async () => {
      const mine = ++generation;
      const perSide = Math.max(1, Math.min(8, Number(ctx.setting("jukebox_side") ?? 4)));
      const runs = ctx.setting("jukebox_album_runs") === true;
      // With album runs, fetch more so a long run still leaves covers to show.
      const fetch = runs ? perSide * 6 : perSide;
      const [before, after] = await Promise.all([ctx.recent(fetch), ctx.upcoming(fetch)]);
      if (gone || mine !== generation) return;
      const current = ctx.current();
      const slots = layout(before, current ? { index: ctx.state()?.queueIndex ?? null, track: current.track, art: current.art } : null, after, perSide, runs);
      place(slots);
    };

    const place = (slots: Slot[]) => {
      const height = wheel.clientHeight || 600;
      const width = wheel.clientWidth || 600;
      // The rim's covers overhang the disc to the left, so the disc's radius
      // comes from whichever of the height and width runs out first.
      const radius = Math.max(120, Math.min((height - 16) / 2, (width - 32) / 2.18));
      const ring = radius * 0.82;
      const big = radius * 0.72;
      const small = big * 0.46;
      // Center the disc and its overhang together in the panel.
      const cx = Math.max(ring + big / 2 + 8, (width - (ring + big / 2 + radius)) / 2 + ring + big / 2);
      const cy = height / 2;
      disc.style.width = disc.style.height = `${radius * 2}px`;
      disc.style.transform = `translate(${cx - radius}px, ${cy - radius}px)`;
      // Inside the disc, to the right of the playing cover.
      const infoLeft = cx - ring + big / 2 + radius * 0.08;
      info.style.left = `${infoLeft}px`;
      info.style.width = `${Math.max(80, cx + radius * 0.9 - infoLeft)}px`;
      info.style.top = `${cy}px`;
      info.style.setProperty("--np-jb-title", `${Math.max(16, radius * 0.085)}px`);

      const perSide = Math.max(1, ...slots.map((s) => Math.abs(s.offset)));
      // The first neighbor clears the playing cover; the rest fan out with a
      // little overlap, up to just past 12 and 6 o'clock when there are many.
      const first = Math.asin(Math.min(0.95, (big / 2 + small * 0.42) / ring));
      const natural = (small * 0.82) / ring;
      const step = perSide > 1 ? Math.min(natural, (RIM_REACH - first) / (perSide - 1)) : natural;
      const next = new Map<string, HTMLElement>();
      const seen = new Map<string, number>();
      for (const slot of slots) {
        // Key by track id (+ occurrence), so the same cover moves instead of being replaced.
        const base = `${slot.entry.track.id}`;
        const n = seen.get(base) ?? 0;
        seen.set(base, n + 1);
        const key = `${base}#${n}`;
        let cover = covers.get(key);
        if (!cover) {
          cover = h("div", { class: "np-jb-cover" });
          wheel.append(cover);
        }
        covers.delete(key);
        next.set(key, cover);
        fill(cover, slot, ctx);
        const away = Math.abs(slot.offset);
        // Measured from 9 o'clock: positive goes down the rim (what plays next).
        const angle = Math.sign(slot.offset) * (away === 0 ? 0 : first + (away - 1) * step);
        const size = away === 0 ? big : small * Math.max(0.5, 1 - (away - 1) * 0.1);
        const x = cx - ring * Math.cos(angle) - size / 2;
        const y = cy + ring * Math.sin(angle) - size / 2;
        cover.style.width = `${size}px`;
        cover.style.height = `${size}px`;
        // Tilted along the radial: its outer edge faces away from the center.
        cover.style.transform = `translate(${x}px, ${y}px) rotate(${-angle}rad)`;
        cover.style.zIndex = String(100 - Math.abs(slot.offset));
        cover.classList.toggle("is-current", slot.offset === 0);
      }
      // Covers that left the wheel.
      covers.forEach((c) => c.remove());
      covers = next;
    };

    const observer = new ResizeObserver(() => void draw());
    observer.observe(wheel);
    ctx.onTrack(() => void draw());
    ctx.onQueue(() => void draw());
    ctx.onSetting((key) => {
      if (key.startsWith("jukebox_")) void draw();
    });
    void draw();
    return () => {
      gone = true;
      observer.disconnect();
    };
  },
};

/** The covers around the playing track, optionally merging album runs. */
function layout(before: Entry[], current: Entry | null, after: Entry[], side: number, runs: boolean): Slot[] {
  const albumOf = (e: Entry) => `${e.track.albumArtist ?? ""}\u0000${e.track.album ?? ""}`;
  const merge = (list: Entry[], anchor: Entry | null): { entry: Entry; count: number }[] => {
    const out: { entry: Entry; count: number }[] = [];
    let last = anchor && runs && anchor.track.album ? albumOf(anchor) : null;
    for (const entry of list) {
      const key = runs && entry.track.album ? albumOf(entry) : null;
      if (key !== null && key === last) {
        // Same album as its neighbor (or the playing track): one cover.
        if (out.length) out[out.length - 1].count++;
        continue;
      }
      out.push({ entry, count: 1 });
      last = key;
    }
    return out;
  };
  const prev = merge([...before].reverse(), current).slice(0, side);
  const next = merge(after, current).slice(0, side);
  const slots: Slot[] = [];
  prev.forEach((p, i) => slots.push({ offset: -(i + 1), ...p }));
  if (current) slots.push({ offset: 0, entry: current, count: 1 });
  next.forEach((n, i) => slots.push({ offset: i + 1, ...n }));
  return slots;
}

function fill(cover: HTMLElement, slot: Slot, ctx: ViewContext) {
  const { entry } = slot;
  const key = `${entry.art ?? ""}|${entry.track.id}|${slot.count}`;
  if (cover.dataset.key === key) return;
  cover.dataset.key = key;
  replace(
    cover,
    entry.art ? h("img", { src: entry.art, alt: "", draggable: "false" }) : h("div", { class: "np-art-empty" }, "♪"),
    slot.count > 1 && h("span", { class: "np-jb-count", title: `${slot.count} tracks from this album` }, `×${slot.count}`),
  );
  cover.title = [entry.track.title, entry.track.artist].filter(Boolean).join(" — ");
  cover.ondblclick = () => {
    if (entry.index !== null && slot.offset !== 0) {
      ctx.pulsar.queue.playAt(entry.index, entry.track.id).catch((e) => ctx.pulsar.ui.showNotice(String(e)));
    }
  };
}
