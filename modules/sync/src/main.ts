// Sync (official module): one-way copies of the library, or parts
// of it, in other folders. Sync profiles are listed in the left sidebar; each
// runs Select → Transform → Place in the module (engine.ts) and Reconcile in
// Pulsar's backend (`export.plan` / `export.sync`), which writes only under
// the destination folder the user picked and only deletes files it wrote.

import type { Pulsar } from "pulsar";
import { h, replace, style } from "../../shared/dom";
import { SAVED_FORMATS_CSS, SAVED_FORMATS_KEY, mountSavedFormats } from "../../shared/saved-formats";
import { mountEditor } from "./editor";
import { Store } from "./store";
import { CSS } from "./style";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 1-15.5 6.2L3 16"/><path d="M3 21v-5h5"/><path d="M3 12a9 9 0 0 1 15.5-6.2L21 8"/><path d="M21 3v5h-5"/></svg>';

export async function activate(pulsar: Pulsar) {
  const store = new Store(pulsar);
  await store.load();
  // Playlists and fields change outside the module.
  pulsar.events.on("scan.finished", () => void store.refreshLists());
  pulsar.events.on("playlists.changed", () => void store.refreshPlaylists());
  pulsar.settings.onChange((key) => {
    if (key === SAVED_FORMATS_KEY) void store.refreshSavedFormats();
  });
  pulsar.ui.registerSettingsPage((root) => {
    root.append(style(SAVED_FORMATS_CSS));
    return mountSavedFormats(pulsar, root, { deleteNote: "Convert steps using it become Custom… with the same settings." });
  });

  pulsar.ui.registerView({
    id: "profiles",
    label: "Sync",
    icon: ICON,
    right: false,
    sidebar: (root) => mountSidebar(store, root),
    main: (root) => {
      root.append(style(CSS));
      void store.refreshLists();
      return mountEditor(pulsar, store, root);
    },
  });
}

function mountSidebar(store: Store, root: HTMLElement): () => void {
  const list = h("div", { class: "pulsar-scroll" });
  root.append(
    style(CSS),
    h(
      "div",
      { class: "pulsar-panel pulsar-panel--sidebar" },
      h("div", { class: "pulsar-toolbar" }, "Sync", h("span", { class: "pulsar-spacer" }), h("button", { class: "pulsar-button pulsar-button--small", onclick: () => store.add() }, "New profile")),
      list,
    ),
  );
  const draw = () => {
    replace(
      list,
      store.profiles.length
        ? h(
            "ul",
            { class: "pulsar-list" },
            store.profiles.map((p) => {
              const r = store.runs.get(p.id);
              const rootInfo = store.roots.find((x) => x.id === p.rootId);
              const state = r?.phase === "working" ? "checking…" : !rootInfo ? "no folder" : !rootInfo.available ? "not connected" : "";
              const progress = r?.phase === "syncing" ? r.progress : null;
              const pct = progress?.total ? Math.round((progress.done / progress.total) * 100) : 0;
              return h(
                "li",
                { class: store.selected === p.id ? "is-selected" : null, onclick: () => store.select(p.id), title: rootInfo?.path ?? "" },
                h("span", { class: "sy-profile-name" }, p.name || "Untitled"),
                progress
                  ? h(
                      "span",
                      { class: "sy-side-state pulsar-muted", title: progress.message ?? "" },
                      progress.total ? `${progress.done.toLocaleString()} of ${progress.total.toLocaleString()}` : "starting…",
                      h("span", { class: "sy-progress" }, h("span", { class: "sy-progress-bar", style: `display:block;width:${pct}%` })),
                    )
                  : state
                    ? h("span", { class: "pulsar-faint" }, state)
                    : null,
              );
            }),
          )
        : h("div", { class: "pulsar-empty" }, "No profiles yet."),
    );
  };
  draw();
  return store.subscribe(draw);
}
