// Now Playing (official module): a large player view in the nav bar with a
// View menu at the top: Album Art, Karaoke, Detail, Jukebox and Queue, then any custom views
// the user put in the module's data folder (views/<name>.js).
//
// The view has no left sidebar (the player takes the space); the queue stays
// on the right unless "Queue on the right" is off. Everything is built on the
// public module API only.

import type { Pulsar, SettingValue, Unsubscribe } from "pulsar";
import { h, message, replace, style } from "../../shared/dom";
import { ICONS } from "./icons";
import { Player } from "./player";
import { CSS } from "./style";
import { albumArtView } from "./views/albumArt";
import { detailView } from "./views/detail";
import { jukeboxView } from "./views/jukebox";
import { karaokeView } from "./views/karaoke";
import { queueView } from "./views/queue";
import type { ViewDef } from "./views/types";

const BUILT_IN: ViewDef[] = [albumArtView, karaokeView, detailView, jukeboxView, queueView];
const VIEWS_FOLDER = "views";
/** Remembered choice from the View menu (not a declared setting). */
const LAST_VIEW = "last_view";

const EXAMPLE_VIEW = `// A custom Now Playing view. Save as views/<name>.js in the Now Playing data
// folder, then pick it from the View menu (Reload views if it isn't listed).
// ctx: see docs/modules/now-playing.md (ctx.pulsar is the full module API).

export const label = "Big clock";

export function mount(element, ctx) {
  const { h } = ctx;
  const title = h("div", { style: "font-size: 32px; font-weight: 600" });
  const time = h("div", { style: "font-size: 96px; font-variant-numeric: tabular-nums" });
  element.append(h("div", { style: "display: grid; place-content: center; height: 100%; text-align: center" }, title, time));
  const showTrack = (current) => (title.textContent = current ? current.track.title : "Not playing");
  showTrack(ctx.current());
  ctx.onTrack(showTrack);
  ctx.onTick((pos) => (time.textContent = ctx.formatTime(pos) || "0:00"));
  // Return a function here if you start timers or listeners of your own.
}
`;

/** A setting a custom view declares with `export const settings = [...]`. */
interface ViewSetting {
  key: string;
  type: "boolean" | "number" | "text" | "choice";
  label: string;
  help?: string;
  default?: SettingValue;
  min?: number;
  max?: number;
  step?: number;
  options?: { value: string; label: string }[];
}

/** Where a custom view's setting is stored: views have their own key space. */
function viewSettingKey(file: string, key: string): string {
  return `view.${file.replace(/\.m?js$/i, "")}.${key}`;
}

let player: Player;

export async function activate(pulsar: Pulsar) {
  player = new Player(pulsar);
  await player.whenReady();

  let unregister: Unsubscribe | null = null;
  const register = () => {
    unregister?.();
    unregister = pulsar.ui.registerView({
      id: "main",
      label: "Now Playing",
      icon: ICONS.view,
      main: (element) => mountPlayer(pulsar, element),
      sidebar: false,
      right: player.setting("show_queue") === false ? false : undefined,
    });
  };
  register();
  pulsar.settings.onChange((key) => {
    if (key === "show_queue") register();
    // A new default view replaces the one last picked from the View menu.
    if (key === "default_view") pulsar.settings.set(LAST_VIEW, null).catch(() => {});
  });

  pulsar.ui.registerMenu("queue", ({ indices, trackIds }) =>
    indices.length === 1
      ? [
          {
            label: "Play in Now Playing",
            action: async () => {
              await pulsar.queue.playAt(indices[0], trackIds[0]);
              pulsar.ui.openView("main");
            },
          },
        ]
      : [],
  );
  pulsar.ui.registerShortcut("Ctrl+Shift+N", () => pulsar.ui.openView("main"));
  pulsar.ui.registerSettingsPage((element) => settingsPage(pulsar, element));
}

// ---- The player view ------------------------------------------------------------

/** Custom views found in the data folder. */
async function customViews(pulsar: Pulsar): Promise<{ file: string; modified: number | null }[]> {
  try {
    const entries = await pulsar.data.list(VIEWS_FOLDER);
    return entries
      .filter((e) => !e.isFolder && /\.m?js$/i.test(e.name))
      .map((e) => ({ file: e.name, modified: e.modified }));
  } catch {
    return [];
  }
}

/** Import a custom view file (a fresh copy after it changed). */
async function loadCustom(pulsar: Pulsar, file: string, modified: number | null): Promise<ViewDef & { settings: ViewSetting[] }> {
  const url = `${pulsar.data.fileUrl(`${VIEWS_FOLDER}/${file}`)}?v=${modified ?? Date.now()}`;
  const mod = (await import(/* @vite-ignore */ url)) as { mount?: ViewDef["mount"]; label?: string; settings?: ViewSetting[] };
  if (typeof mod.mount !== "function") throw new Error(`${file} doesn't export a mount(element, ctx) function`);
  const settings = Array.isArray(mod.settings) ? mod.settings.filter((s) => s && typeof s.key === "string" && s.key) : [];
  const mount: ViewDef["mount"] = (element, ctx) => {
    // `ctx.setting` reads the view's own settings first, then Now Playing's.
    const own = new Map(settings.map((s) => [s.key, s]));
    return mod.mount!(element, {
      ...ctx,
      setting: <T = SettingValue>(key: string) => {
        const declared = own.get(key);
        if (!declared) return ctx.setting<T>(key);
        const stored = ctx.setting<T>(viewSettingKey(file, key));
        return stored === undefined || stored === null ? (declared.default as T) : stored;
      },
    });
  };
  return { id: `custom:${file}`, label: String(mod.label ?? file.replace(/\.m?js$/i, "")), mount, settings };
}

function mountPlayer(pulsar: Pulsar, root: HTMLElement): () => void {
  const backdrop = h("div", { class: "np-backdrop" });
  const select = h("select", { class: "pulsar-select np-view-select", title: "View" });
  const reload = h("button", { class: "pulsar-button pulsar-button--small", title: "Look for new or changed custom views" }, "Reload views");
  const stage = h("div", { class: "np-stage" });
  const frame = h(
    "div",
    { class: "np" },
    backdrop,
    h("div", { class: "np-header" }, h("label", { class: "np-view-label" }, "View", select), h("span", { class: "pulsar-spacer" }), reload),
    stage,
  );
  root.append(style(CSS), frame);

  let disposeView: (() => void) | null = null;
  let viewId = "";
  let custom: { file: string; modified: number | null }[] = [];
  let gone = false;
  const own = player.context();

  const fillSelect = (chosen: string) => {
    replace(
      select,
      BUILT_IN.map((v) => h("option", { value: v.id, selected: v.id === chosen }, v.label)),
      custom.length
        ? h(
            "optgroup",
            { label: "Custom views" },
            custom.map((c) => h("option", { value: `custom:${c.file}`, selected: `custom:${c.file}` === chosen }, c.file.replace(/\.m?js$/i, ""))),
          )
        : null,
    );
  };

  const show = async (id: string) => {
    disposeView?.();
    disposeView = null;
    viewId = id;
    drawBackdrop();
    stage.replaceChildren();
    const container = h("div", { class: "np-view" });
    stage.append(container);
    let def: ViewDef | undefined = BUILT_IN.find((v) => v.id === id);
    try {
      if (!def && id.startsWith("custom:")) {
        const entry = custom.find((c) => `custom:${c.file}` === id);
        if (!entry) throw new Error(`${id.slice(7)} is no longer in the views folder`);
        def = await loadCustom(pulsar, entry.file, entry.modified);
      }
      if (gone) return;
      def ??= albumArtView;
      const { ctx, dispose } = player.context();
      let cleanup: void | (() => void);
      try {
        cleanup = def.mount(container, ctx);
      } catch (e) {
        dispose();
        throw e;
      }
      disposeView = () => {
        try {
          if (typeof cleanup === "function") cleanup();
        } finally {
          dispose();
        }
      };
    } catch (e) {
      // A failing custom view shows its error in place; the rest keeps working.
      pulsar.log.error(`view ${id} failed`, e);
      replace(
        container,
        h("div", { class: "np-view-error" }, h("strong", null, "This view stopped working."), h("pre", null, message(e))),
      );
    }
  };

  const choose = (id: string) => {
    pulsar.settings.set(LAST_VIEW, id).catch(() => {});
    void show(id);
  };
  select.addEventListener("change", () => choose(select.value));

  const refresh = async (keep: string) => {
    custom = await customViews(pulsar);
    if (gone) return;
    fillSelect(keep);
  };
  reload.addEventListener("click", async () => {
    const id = select.value;
    await refresh(id);
    void show(id);
  });

  const drawBackdrop = () => {
    const url = own.ctx.current()?.art;
    const wanted = viewId === queueView.id ? player.setting("queue_backdrop") === true : player.setting("backdrop") !== false;
    backdrop.style.backgroundImage = url && wanted ? `url("${url}")` : "none";
    // With nothing behind them, surfaces and the Jukebox disc blend into the background.
    frame.classList.toggle("np--plain", !(url && wanted));
  };
  own.ctx.onTrack(drawBackdrop);
  own.ctx.onSetting((key) => {
    if (key === "backdrop" || key === "queue_backdrop") drawBackdrop();
  });
  drawBackdrop();

  (async () => {
    const last = player.setting<string>(LAST_VIEW);
    const start = typeof last === "string" && last ? last : (player.setting<string>("default_view") ?? "album-art");
    await refresh(start);
    if (gone) return;
    const known = BUILT_IN.some((v) => v.id === start) || custom.some((c) => `custom:${c.file}` === start);
    const id = known ? start : "album-art";
    fillSelect(id);
    await show(id);
  })().catch((e) => pulsar.log.error(e));

  return () => {
    gone = true;
    disposeView?.();
    own.dispose();
  };
}

// ---- Settings page ----------------------------------------------------------------

/** A custom view's name and the settings it exports. */
async function customViewRow(pulsar: Pulsar, file: string, modified: number | null): Promise<HTMLElement> {
  try {
    const view = await loadCustom(pulsar, file, modified);
    const stored = await pulsar.settings.getAll();
    return h(
      "div",
      { class: "np-custom-view" },
      h("strong", null, view.label),
      h("span", { class: "pulsar-faint" }, ` ${file}`),
      view.settings.map((s) => viewSettingRow(pulsar, viewSettingKey(file, s.key), s, stored)),
    );
  } catch (e) {
    return h("div", { class: "np-custom-view" }, h("strong", null, file), h("div", { class: "pulsar-error" }, message(e)));
  }
}

function viewSettingRow(pulsar: Pulsar, key: string, s: ViewSetting, stored: Record<string, SettingValue>): HTMLElement {
  const value = stored[key] ?? s.default ?? null;
  const save = (v: SettingValue) => pulsar.settings.set(key, v).catch((e) => pulsar.ui.showNotice(message(e)));
  const title = s.help ?? null;
  if (s.type === "boolean") {
    const box = h("input", { type: "checkbox" });
    box.checked = value === true;
    box.addEventListener("change", () => void save(box.checked));
    return h("label", { class: "pulsar-checkbox np-custom-setting", title }, box, s.label);
  }
  let control: HTMLInputElement | HTMLSelectElement;
  if (s.type === "choice") {
    control = h("select", { class: "pulsar-select" }, (s.options ?? []).map((o) => h("option", { value: o.value, selected: o.value === value }, o.label)));
  } else {
    control = h("input", { class: "pulsar-input", type: s.type === "number" ? "number" : "text", min: s.min, max: s.max, step: s.step });
    control.value = value === null ? "" : String(value);
  }
  control.addEventListener("change", () => void save(s.type === "number" ? Number(control.value) : control.value));
  return h("label", { class: "np-custom-setting", title }, h("span", { class: "pulsar-muted" }, s.label), control);
}

function settingsPage(pulsar: Pulsar, root: HTMLElement) {
  const folder = h("code", { class: "np-path" });
  const list = h("div", { class: "np-custom-list" });
  const status = h("span", { class: "pulsar-muted" });
  const create = h("button", { class: "pulsar-button pulsar-button--small" }, "Create an example view");
  root.append(
    style(CSS),
    h(
      "div",
      { class: "np-settings" },
      h("h3", null, "Custom views"),
      h(
        "p",
        { class: "pulsar-muted" },
        "Add your own layouts: a JavaScript file in the views folder below appears in the player's View menu. ",
        "The documentation (Modules › Now Playing) describes what a view receives. Settings a view exports are listed under its name here.",
      ),
      h("p", null, folder),
      list,
      h("p", null, create, " ", status),
    ),
  );
  const draw = async () => {
    folder.textContent = `${await pulsar.data.folder()}${navigator.userAgent.includes("Windows") ? "\\" : "/"}${VIEWS_FOLDER}`;
    const found = await customViews(pulsar);
    if (!found.length) return replace(list, h("p", { class: "pulsar-faint" }, "No custom views yet."));
    replace(list, await Promise.all(found.map((c) => customViewRow(pulsar, c.file, c.modified))));
  };
  create.addEventListener("click", async () => {
    try {
      const existing = await pulsar.data.readText(`${VIEWS_FOLDER}/big-clock.js`);
      if (existing !== null) {
        status.textContent = "views/big-clock.js already exists.";
        return;
      }
      await pulsar.data.writeText(`${VIEWS_FOLDER}/big-clock.js`, EXAMPLE_VIEW);
      status.textContent = "Created views/big-clock.js. Pick “big-clock” from the player's View menu.";
      await draw();
    } catch (e) {
      status.textContent = message(e);
    }
  });
  void draw();
}

