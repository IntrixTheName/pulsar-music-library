// Karaoke: artwork, track, progress and buttons on the left; the lyrics on the
// right, with the choice of synced or unsynced and of the version.

import { h } from "../../../shared/dom";
import { playerColumn } from "../controls";
import { lyricsPanel } from "./lyrics";
import type { ViewDef } from "./types";

export const karaokeView: ViewDef = {
  id: "karaoke",
  label: "Karaoke",
  mount(root, ctx) {
    const body = h("div", { class: "np-panel-body" });
    root.append(h("div", { class: "np-split" }, playerColumn(ctx), h("div", { class: "np-surface np-panel" }, body)));

    let cleanup: (() => void) | null = null;
    const draw = () => {
      cleanup?.();
      cleanup = null;
      body.replaceChildren();
      const current = ctx.current();
      if (current) cleanup = lyricsPanel(body, ctx, current);
      else body.append(h("div", { class: "pulsar-empty" }, "Nothing is playing."));
    };
    draw();
    ctx.onTrack(draw);
    return () => cleanup?.();
  },
};
