// Queue: the playing track in a large row at the top, then the upcoming
// tracks with artwork, in the order the playback mode will play them.
// Double-click a row to play it; right-click for the track menu.

import { h, replace } from "../../../shared/dom";
import { artwork, controls, progress, thumb, trackInfo } from "../controls";
import type { Entry, ViewContext } from "../player";
import type { ViewDef } from "./types";

export const queueView: ViewDef = {
  id: "queue",
  label: "Queue",
  mount(root, ctx) {
    const list = h("ol", { class: "pulsar-list np-q-list" });
    const count = h("span", { class: "pulsar-faint" });
    root.append(
      h(
        "div",
        { class: "np-q" },
        h(
          "div",
          { class: "np-q-now" },
          artwork(ctx, "np-art np-art--row"),
          h("div", { class: "np-q-now-info" }, trackInfo(ctx, "np-info np-info--left"), progress(ctx)),
          controls(ctx, "small"),
        ),
        h("div", { class: "np-q-head" }, h("span", null, "Up next"), count),
        h("div", { class: "np-q-scroll" }, list),
      ),
    );

    let gone = false;
    let generation = 0;
    const draw = async () => {
      const mine = ++generation;
      const n = Math.max(5, Math.min(500, Number(ctx.setting("queue_count") ?? 50)));
      const entries = await ctx.upcoming(n);
      if (gone || mine !== generation) return;
      count.textContent = entries.length ? `${entries.length} track${entries.length === 1 ? "" : "s"}` : "";
      if (entries.length === 0) {
        replace(list, h("li", { class: "is-dimmed" }, ctx.current() ? "Nothing up next." : "The queue is empty."));
        return;
      }
      replace(list, entries.map((e, i) => row(ctx, e, i + 1)));
    };
    ctx.onTrack(() => void draw());
    ctx.onQueue(() => void draw());
    ctx.onSetting((key) => {
      if (key === "queue_count") void draw();
    });
    void draw();
    return () => (gone = true);
  },
};

function row(ctx: ViewContext, e: Entry, n: number): HTMLElement {
  const t = e.track;
  return h(
    "li",
    {
      title: "Double-click to play; right-click for more",
      ondblclick: () => {
        if (e.index !== null) ctx.pulsar.queue.playAt(e.index, t.id).catch((err) => ctx.pulsar.ui.showNotice(String(err)));
      },
      oncontextmenu: (ev: Event) => {
        ev.preventDefault();
        ctx.pulsar.ui.showTrackMenu([t.id], ev as MouseEvent);
      },
    },
    h("span", { class: "np-row-num" }, n),
    thumb(e.art, "np-thumb np-thumb--large"),
    h(
      "span",
      { class: "np-row-title" },
      t.title,
      h("span", { class: "np-row-artist" }, [t.artist ?? t.albumArtist, t.album].filter(Boolean).join(" · ")),
    ),
    h("span", { class: "np-row-time" }, ctx.formatTime(t.durationMs)),
  );
}
