// Transport buttons and a seekable progress bar, used by the built-in views.
//
// The play/pause icon is redrawn only when the playback status changes. (The
// first version redrew it on every position event, about 4 times a second,
// so the button under the cursor was replaced mid-click and the click lost.)

import type { PlaybackStatus } from "pulsar";
import { h, svg } from "../../shared/dom";
import { ICONS } from "./icons";
import type { ViewContext } from "./player";

export function controls(ctx: ViewContext, size: "large" | "small" = "large"): HTMLElement {
  const { playback } = ctx.pulsar;
  const fail = (e: unknown) => ctx.pulsar.ui.showNotice(String(e));
  const toggle = h("button", { class: "np-btn np-btn--main", title: "Play/Pause", onclick: () => playback.toggle().catch(fail) });
  const el = h(
    "div",
    { class: `np-controls np-controls--${size}` },
    h("button", { class: "np-btn", title: "Previous", onclick: () => playback.previous().catch(fail) }, svg(ICONS.prev)),
    toggle,
    h("button", { class: "np-btn", title: "Next", onclick: () => playback.next().catch(fail) }, svg(ICONS.next)),
  );
  let shown: PlaybackStatus | null = null;
  const draw = (status: PlaybackStatus) => {
    if (status === shown) return;
    shown = status;
    toggle.replaceChildren(svg(status === "playing" ? ICONS.pause : ICONS.play));
  };
  draw(ctx.state()?.status ?? "stopped");
  ctx.onState((s) => draw(s.status));
  return el;
}

/** A progress bar with elapsed/total times; click or drag to seek. */
export function progress(ctx: ViewContext): HTMLElement {
  const fill = h("div", { class: "np-fill" });
  const bar = h("div", { class: "np-bar" }, fill);
  const pos = h("span");
  const dur = h("span");
  const area = h("div", { class: "np-progress", title: "Seek" }, bar);
  const el = h("div", { class: "np-progress-wrap" }, area, h("div", { class: "np-times" }, pos, dur));

  let dragging = false;
  const fraction = (e: PointerEvent) => {
    const rect = bar.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
  };
  area.addEventListener("pointerdown", (e) => {
    const duration = ctx.state()?.durationMs;
    if (!duration) return;
    dragging = true;
    area.setPointerCapture(e.pointerId);
    fill.style.width = `${fraction(e) * 100}%`;
  });
  area.addEventListener("pointermove", (e) => {
    if (dragging) fill.style.width = `${fraction(e) * 100}%`;
  });
  area.addEventListener("pointerup", (e) => {
    if (!dragging) return;
    dragging = false;
    const duration = ctx.state()?.durationMs;
    if (duration) ctx.pulsar.playback.seek(fraction(e) * duration).catch((err) => ctx.pulsar.ui.showNotice(String(err)));
  });

  const draw = (p: number, d: number | null) => {
    if (!dragging) fill.style.width = d ? `${(p / d) * 100}%` : "0";
    pos.textContent = ctx.formatTime(p) || "0:00";
    dur.textContent = d ? ctx.formatTime(d) : "";
  };
  draw(ctx.positionMs(), ctx.state()?.durationMs ?? null);
  ctx.onTick(draw);
  ctx.onTrack(() => draw(ctx.positionMs(), ctx.state()?.durationMs ?? null));
  return el;
}

/** Title, artist and album lines for the playing track. */
export function trackInfo(ctx: ViewContext, className = "np-info"): HTMLElement {
  const title = h("div", { class: "np-title" });
  const artist = h("div", { class: "np-artist" });
  const album = h("div", { class: "np-album" });
  const el = h("div", { class: className }, title, artist, album);
  const draw = () => {
    const t = ctx.current()?.track;
    title.textContent = t?.title ?? "Not playing";
    artist.textContent = t?.artist ?? t?.albumArtist ?? "";
    album.textContent = t ? [t.album, t.year].filter(Boolean).join(" · ") : "";
  };
  draw();
  ctx.onTrack(draw);
  return el;
}

/** Large artwork of the playing track (a note when there is none). */
export function artwork(ctx: ViewContext, className = "np-art"): HTMLElement {
  const img = h("img", { alt: "", draggable: "false" });
  const empty = h("div", { class: "np-art-empty" }, "♪");
  const el = h("div", { class: className }, img, empty);
  const draw = () => {
    const url = ctx.current()?.art ?? null;
    img.hidden = !url;
    empty.hidden = !!url;
    if (url) img.src = url;
    else img.removeAttribute("src");
  };
  draw();
  ctx.onTrack(draw);
  return el;
}

/** Artwork with the track, progress and buttons below it on a surface (Karaoke, Detail). */
export function playerColumn(ctx: ViewContext): HTMLElement {
  return h(
    "div",
    { class: "np-split-left" },
    artwork(ctx),
    h("div", { class: "np-surface np-now-box" }, trackInfo(ctx), progress(ctx), controls(ctx)),
  );
}

/** A small cover for list rows. */
export function thumb(url: string | null, className = "np-thumb"): HTMLElement {
  return url ? h("img", { class: className, src: url, alt: "", draggable: "false", loading: "lazy" }) : h("div", { class: `${className} np-thumb--empty` }, "♪");
}
