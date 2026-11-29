// Tag Editor (official module): edit tags of the selected tracks
// (Track: a "Tags" panel beside the queue and a full view) or of many tracks
// in a grid (Batch: "Edit tags…" in the track, album and playlist menus), and
// move values from one tag key to another (Convert). Detail is a read-only list
// of every tag in the selected track's file.
// Writes go through `library.writeTags` / `writeTagsBatch` (Pulsar's
// safe-write protocol); each save is journaled for "Undo last save".

import type { Pulsar, Unsubscribe } from "pulsar";
import { h, replace, style } from "../../shared/dom";
import { BatchModel, mountBatch } from "./batch";
import { mountConvert } from "./convert";
import { mountDetail } from "./detail";
import { mountSettingsPage } from "./settingsPage";
import { CSS } from "./style";
import { mountTrackEditor } from "./trackEditor";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8z"/><circle cx="7.5" cy="7.5" r="1.5"/></svg>';

type Mode = "track" | "batch" | "convert" | "detail";

export async function activate(pulsar: Pulsar) {
  const batch = new BatchModel();
  let mode: Mode = "track";
  const modeListeners = new Set<() => void>();
  const setMode = (m: Mode) => {
    mode = m;
    modeListeners.forEach((fn) => fn());
  };

  const editTags = (trackIds: number[]) => {
    if (!trackIds.length) return;
    batch.open(trackIds);
    setMode("batch");
    pulsar.ui.openView("editor");
  };

  pulsar.ui.registerView({
    id: "editor",
    label: "Tag Editor",
    icon: ICON,
    sidebar: false,
    main: (root) => {
      const select = h("select", { class: "pulsar-select" }, h("option", { value: "track" }, "Track"), h("option", { value: "batch" }, "Batch"), h("option", { value: "convert" }, "Convert"), h("option", { value: "detail" }, "Detail"));
      const stage = h("div", { class: "te-stage" });
      root.append(style(CSS), h("div", { class: "te-view" }, h("div", { class: "pulsar-toolbar" }, h("label", { class: "te-view-label" }, "View", select)), stage));
      let cleanup: (() => void) | null = null;
      const show = () => {
        select.value = mode;
        cleanup?.();
        replace(stage);
        const el = h("div", { class: "te-stage-inner" });
        stage.append(el);
        cleanup =
          mode === "track"
            ? mountTrackEditor(pulsar, el, { compact: false })
            : mode === "batch"
              ? mountBatch(pulsar, el, batch)
              : mode === "convert"
                ? mountConvert(pulsar, el, batch)
                : mountDetail(pulsar, el);
      };
      let shown: Mode | null = null;
      const onMode = () => {
        if (mode !== shown) {
          shown = mode;
          show();
        }
      };
      select.addEventListener("change", () => setMode(select.value as Mode));
      modeListeners.add(onMode);
      onMode();
      return () => {
        modeListeners.delete(onMode);
        cleanup?.();
      };
    },
  });

  let panel: Unsubscribe | null = null;
  const syncPanel = async () => {
    const on = (await pulsar.settings.get("track_panel")) !== false;
    if (on && !panel) {
      panel = pulsar.ui.registerPanel({
        id: "tags",
        label: "Tags",
        mount: (root) => {
          root.append(style(CSS));
          const el = h("div", { class: "te-stage-inner" });
          root.append(el);
          return mountTrackEditor(pulsar, el, { compact: true });
        },
      });
    } else if (!on && panel) {
      panel();
      panel = null;
    }
  };
  await syncPanel();
  pulsar.settings.onChange((key) => {
    if (key === "track_panel") void syncPanel();
  });

  pulsar.ui.registerMenu("tracks", ({ trackIds }) => [{ label: "Edit tags…", action: () => editTags(trackIds) }]);
  pulsar.ui.registerMenu("album", ({ trackIds }) => [{ label: "Edit album tags…", action: () => editTags(trackIds) }]);
  pulsar.ui.registerMenu("playlist", ({ playlistId, kind }) =>
    kind === "folder"
      ? []
      : [
          {
            label: "Edit tags…",
            action: async () => editTags(await pulsar.playlists.getTrackIds(playlistId)),
          },
        ],
  );
  pulsar.ui.registerSettingsPage((root) => {
    root.append(style(CSS));
    return mountSettingsPage(pulsar, root);
  });
}
