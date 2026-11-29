// Album Art: the artwork centered and as large as it fits, with a compact bar
// of the track, progress and buttons under it.

import { h } from "../../../shared/dom";
import { artwork, controls, progress, trackInfo } from "../controls";
import type { ViewDef } from "./types";

export const albumArtView: ViewDef = {
  id: "album-art",
  label: "Album Art",
  mount(root, ctx) {
    const bar = h("div", { class: "np-surface np-aa-bar" }, trackInfo(ctx, "np-info np-info--left"), progress(ctx), controls(ctx, "small"));
    root.append(h("div", { class: "np-aa" }, h("div", { class: "np-aa-art" }, artwork(ctx)), bar));
    const showBar = () => {
      bar.hidden = ctx.setting("album_art_info") === false;
    };
    showBar();
    ctx.onSetting((key) => {
      if (key === "album_art_info") showBar();
    });
  },
};
