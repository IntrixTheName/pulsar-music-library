// Artwork Manager (official module): albums by artwork state in the
// sidebar (missing, mixed within an album, low resolution, folder image only,
// embedded only), a grid of covers, and a detail pane with every picture of
// the selected albums' tracks and the actions (embed, replace, remove, set
// the type, resize, save or extract folder images). "Open in Artwork
// Manager" in the track and album menus jumps here with those tracks.

import type { Pulsar } from "pulsar";
import { h, message, replace, style } from "../../shared/dom";
import { IMAGE_DRAG_TYPE, mountDetail } from "./detail";
import { describeImage, FILTERS, Model, type AlbumArt, type FilterId } from "./model";
import { CSS } from "./style";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/></svg>';

export async function activate(pulsar: Pulsar) {
  const model = new Model(pulsar);
  let viewShown = false;

  const reload = () => {
    if (viewShown || model.loaded) model.reloadSoon();
  };
  pulsar.events.on("library.tracks_changed", reload);
  pulsar.events.on("library.tracks_removed", reload);
  pulsar.events.on("library.reset", reload);
  pulsar.events.on("scan.finished", reload);
  pulsar.settings.onChange((key) => {
    if (key === "low_res_px") reload();
  });

  const open = async (trackIds: number[], album: boolean) => {
    if (!trackIds.length) return;
    pulsar.ui.openView("albums");
    if (!model.loaded) await model.load();
    if (album) model.openAlbum(trackIds);
    else model.openTracks(trackIds);
  };

  pulsar.ui.registerView({
    id: "albums",
    label: "Artwork Manager",
    icon: ICON,
    right: false,
    sidebar: (root) => mountSidebar(model, root),
    main: (root) => {
      viewShown = true;
      if (!model.loaded && !model.loading) void model.load();
      const off = mountMain(pulsar, model, root);
      return () => {
        viewShown = false;
        off();
      };
    },
  });

  pulsar.ui.registerMenu("tracks", ({ trackIds }) => [
    { label: "Open in Artwork Manager", action: () => void open(trackIds, false) },
  ]);
  pulsar.ui.registerMenu("album", ({ trackIds }) => [
    { label: "Open in Artwork Manager", action: () => void open(trackIds, true) },
  ]);
}

// ---- Sidebar: filters ---------------------------------------------------------------

function mountSidebar(model: Model, root: HTMLElement): () => void {
  const list = h("div", { class: "pulsar-scroll" });
  const foot = h("div", { class: "am-side-foot pulsar-faint" });
  root.append(
    style(CSS),
    h("div", { class: "pulsar-panel pulsar-panel--sidebar" }, h("div", { class: "pulsar-toolbar" }, "Artwork Manager"), list, foot),
  );
  const draw = () => {
    const row = (id: FilterId, label: string, help: string) =>
      h(
        "li",
        {
          class: model.filter === id ? "is-selected" : null,
          title: help,
          onclick: () => {
            model.filter = id;
            model.notify();
          },
        },
        h("span", { class: "am-filter-label" }, label),
        model.loaded ? h("span", { class: id === "all" ? "pulsar-faint" : "pulsar-badge" }, model.count(id).toLocaleString()) : null,
      );
    replace(
      list,
      h(
        "ul",
        { class: "pulsar-list" },
        FILTERS.map((f) => row(f.id, f.id === "low" ? `${f.label} (< ${model.lowRes} px)` : f.label, f.help)),
        model.selection ? row("selection", "Opened tracks", "The albums of the tracks you opened in the Artwork Manager") : null,
      ),
    );
    foot.textContent = model.loading ? "Reading the library…" : "";
  };
  draw();
  return model.subscribe(draw);
}

// ---- Main: the grid and the detail pane --------------------------------------------------

function mountMain(pulsar: Pulsar, model: Model, root: HTMLElement): () => void {
  const search = h("input", { class: "pulsar-input am-search", type: "search", placeholder: "Filter albums" });
  const count = h("span", { class: "pulsar-faint" });
  const grid = h("div", { class: "am-grid", tabindex: "0" });
  const gridWrap = h("div", { class: "pulsar-scroll am-grid-wrap" }, grid);
  const detail = h("div", { class: "am-detail-wrap" });
  const notice = h("div", { class: "am-notice" });
  root.append(
    style(CSS),
    h(
      "div",
      { class: "am-view" },
      h("div", { class: "pulsar-toolbar" }, search, count, h("span", { class: "pulsar-spacer" }),
        h("button", { class: "pulsar-button pulsar-button--small", title: "Read the library's artwork again", onclick: () => void model.load() }, "Refresh")),
      notice,
      h("div", { class: "am-split" }, gridWrap, detail),
    ),
  );
  const offDetail = mountDetail(pulsar, model, detail);

  search.addEventListener("input", () => {
    model.query = search.value;
    model.notify();
  });

  /** The visible albums in grid order (for Shift+click ranges). */
  let shown: AlbumArt[] = [];
  let anchor: string | null = null;

  const select = (a: AlbumArt, e: MouseEvent) => {
    if (e.shiftKey && anchor) {
      const from = shown.findIndex((x) => x.key === anchor);
      const to = shown.findIndex((x) => x.key === a.key);
      if (from >= 0 && to >= 0) {
        const [lo, hi] = from < to ? [from, to] : [to, from];
        if (!e.ctrlKey && !e.metaKey) model.selected.clear();
        for (let i = lo; i <= hi; i++) model.selected.add(shown[i].key);
      }
    } else if (e.ctrlKey || e.metaKey) {
      if (model.selected.has(a.key)) model.selected.delete(a.key);
      else model.selected.add(a.key);
      anchor = a.key;
    } else {
      model.selected = new Set([a.key]);
      anchor = a.key;
    }
    model.notify();
  };

  grid.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      model.selected = new Set(shown.map((a) => a.key));
      model.notify();
    } else if (e.key === "Escape") {
      model.selected.clear();
      model.notify();
    }
  });

  const tiles = new Map<string, HTMLElement>();
  const tile = (a: AlbumArt): HTMLElement => {
    const badges: [string, string, string][] = [];
    if (a.missing) badges.push(["Missing", "No artwork", "am-badge--danger"]);
    if (a.mixed) badges.push(["Mixed", "The tracks embed different covers, or only some do", "am-badge--warn"]);
    if (a.low && a.cover) badges.push([`${a.cover.width}×${a.cover.height}`, "Low resolution", "am-badge--warn"]);
    if (a.folderOnly) badges.push(["Folder", "Folder image only", ""]);
    if (a.embeddedOnly) badges.push(["Embedded", "Embedded only, no folder image", ""]);
    const cover = a.cover
      ? h("img", { src: a.cover.url, alt: "", loading: "lazy", draggable: "true", title: describeImage(a.cover) })
      : h("div", { class: "am-tile-empty" }, "♪");
    if (a.cover) {
      const name = a.cover.image;
      cover.addEventListener("dragstart", (e) => {
        (e as DragEvent).dataTransfer?.setData(IMAGE_DRAG_TYPE, name);
        (e as DragEvent).dataTransfer!.effectAllowed = "copy";
      });
    }
    const el = h(
      "div",
      { class: "am-tile" },
      h("div", { class: "am-tile-art" }, cover, h("div", { class: "am-badges" }, badges.map(([t, tip, cls]) => h("span", { class: `am-badge ${cls}`, title: tip }, t)))),
      h("div", { class: "am-tile-title", title: a.album.album ?? "" }, a.album.album ?? "Unknown album"),
      h("div", { class: "am-tile-sub pulsar-faint" }, [a.album.artist, a.album.year].filter(Boolean).join(" · ")),
    );
    el.addEventListener("click", (e) => select(a, e));
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      if (!model.selected.has(a.key)) select(a, e);
      pulsar.ui.showTrackMenu(model.selectedAlbums().flatMap((x) => x.album.trackIds), e);
    });
    return el;
  };

  const draw = () => {
    if (search.value !== model.query) search.value = model.query;
    replace(
      notice,
      model.error ? h("div", { class: "pulsar-error" }, `The artwork can't be read: ${model.error}`) : null,
      model.loading && !model.loaded ? h("div", { class: "pulsar-muted" }, "Reading the library…") : null,
    );
    const visible = model.visible();
    // Rebuild the tiles only when the albums changed; selection is a class.
    if (!tiles.size || visible.length !== shown.length || visible.some((a, i) => a !== shown[i])) {
      shown = visible;
      tiles.clear();
      const els = visible.map((a) => {
        const el = tile(a);
        tiles.set(a.key, el);
        return el;
      });
      replace(
        grid,
        els.length ? els : model.loaded ? h("div", { class: "pulsar-empty" }, model.filter === "all" && !model.query ? "No albums in the library." : "No albums match.") : null,
      );
    }
    for (const [key, el] of tiles) el.classList.toggle("is-selected", model.selected.has(key));
    const n = visible.length;
    const sel = model.selected.size;
    count.textContent = model.loaded ? `${n.toLocaleString()} album${n === 1 ? "" : "s"}${sel ? ` · ${sel.toLocaleString()} selected` : ""}` : "";
    // Bring a selection made from a menu into view.
    const first = shown.find((a) => model.selected.has(a.key));
    if (first && model.scrollPending) {
      model.scrollPending = false;
      tiles.get(first.key)?.scrollIntoView({ block: "nearest" });
    }
  };
  const off = model.subscribe(() => {
    try {
      draw();
    } catch (e) {
      replace(notice, h("div", { class: "pulsar-error" }, message(e)));
    }
  });
  draw();
  return () => {
    off();
    offDetail();
  };
}
