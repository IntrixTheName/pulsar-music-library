// Detail: artwork, track, progress and buttons on the left; a scrolling column
// of cards on the right: Comment, Details, Album, and Up next while the queue
// sidebar is hidden.

import { h } from "../../../shared/dom";
import { playerColumn } from "../controls";
import { albumCard, commentCard, detailsCard, upNextCard } from "./cards";
import type { ViewDef } from "./types";

export const detailView: ViewDef = {
  id: "detail",
  label: "Detail",
  mount(root, ctx) {
    const cards = h("div", { class: "np-cards" });
    root.append(h("div", { class: "np-split" }, playerColumn(ctx), cards));

    let cleanups: (() => void)[] = [];
    const card = (title: string, fill: (body: HTMLElement) => void | (() => void)) => {
      const body = h("div", { class: "np-card-body" });
      cards.append(h("section", { class: "np-surface np-card" }, h("h3", { class: "np-card-title" }, title), body));
      const cleanup = fill(body);
      if (cleanup) cleanups.push(cleanup);
    };
    const draw = () => {
      cleanups.forEach((fn) => fn());
      cleanups = [];
      cards.replaceChildren();
      const current = ctx.current();
      if (current) {
        card("Comment", (body) => commentCard(body, current));
        card("Details", (body) => detailsCard(body, current));
        card("Album", (body) => albumCard(body, ctx, current));
      } else {
        cards.append(h("div", { class: "np-surface np-card pulsar-empty" }, "Nothing is playing."));
      }
      if (ctx.setting("show_queue") === false && ctx.setting("detail_up_next") !== false) {
        card("Up next", (body) => upNextCard(body, ctx));
      }
    };
    draw();
    ctx.onTrack(draw);
    ctx.onSetting((key) => {
      if (key === "show_queue" || key === "detail_up_next") draw();
    });
    return () => cleanups.forEach((fn) => fn());
  },
};
