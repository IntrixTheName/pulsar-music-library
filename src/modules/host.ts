// Loads, activates and deactivates modules, and bridges Pulsar's backend
// events to the module API's events.
//
// A module's entry point is imported from the `module://` URI scheme (served
// by the backend from the module's folder only) and its `activate(pulsar)` is
// called. Everything it registers is tracked on its context (context.ts), so
// disabling or reloading removes it all without a restart; its settings and
// data stay on disk.

import { useEffect } from "react";
import { getVersion } from "@tauri-apps/api/app";
import type { PulsarEvents, PulsarModule } from "../../examples/modules/pulsar";
import { api, errorMessage, on, subscribeAll } from "../ipc";
import { useLibraryStore } from "../store/libraryStore";
import { useSettingsStore } from "../store/settingsStore";
import { useUiStore } from "../store/uiStore";
import type { ModuleList, ModulesConfig, PlaybackSnapshot } from "../types";
import { createApi } from "./api";
import {
  contexts,
  emitModuleEvent,
  hasListeners,
  ModuleContext,
  reportModuleError,
  shortcutOf,
  shortcuts,
} from "./context";
import { onJobEvent } from "./jobs";
import { watchSelection } from "./selection";
import { useModuleStore } from "./store";
import { moduleFileUrl } from "./urls";

export { moduleFileUrl };

let pulsarVersion = "";
/** Bumped by "Reload modules" so the WebView fetches changed files again. */
let generation = 0;

function setRuntime(id: string, state: "inactive" | "loading" | "active" | "error", error: string | null = null) {
  useModuleStore.getState().setRuntime(id, { state, error });
}

async function activate(id: string) {
  if (contexts.has(id)) return;
  const info = useModuleStore.getState().list?.modules.find((m) => m.id === id);
  if (!info) {
    setRuntime(id, "error", "not installed");
    return;
  }
  if (info.status !== "ok") {
    setRuntime(id, "error", info.error ?? "needs a newer Pulsar");
    return;
  }
  setRuntime(id, "loading");
  const ctx = new ModuleContext(info);
  contexts.set(id, ctx);
  try {
    const url = `${moduleFileUrl(id, info.main)}?v=${generation}`;
    const mod = (await import(/* @vite-ignore */ url)) as Partial<PulsarModule>;
    if (typeof mod.activate !== "function") {
      throw new Error(`${info.main} doesn't export an activate(pulsar) function`);
    }
    ctx.exports = mod as PulsarModule;
    await mod.activate(createApi(ctx, pulsarVersion));
    if (ctx.disposed) return; // disabled while activating
    setRuntime(id, "active");
    console.info(`[module ${id}] activated (${info.name} ${info.version})`);
  } catch (e) {
    const message = errorMessage(e);
    console.error(`[module ${id}] could not be activated:`, e);
    ctx.dispose();
    contexts.delete(id);
    setRuntime(id, "error", message);
    useUiStore.getState().showNotice(`Module "${info.name}" could not be loaded: ${message}`);
  }
}

async function deactivate(id: string) {
  const ctx = contexts.get(id);
  if (!ctx) return;
  contexts.delete(id);
  try {
    await ctx.exports?.deactivate?.();
  } catch (e) {
    reportModuleError(id, "deactivating", e);
  }
  ctx.dispose();
  setRuntime(id, "inactive");
}

/** Bring the running modules in line with the config's `enabled` list. */
async function sync(config: ModulesConfig) {
  for (const id of [...contexts.keys()]) {
    if (!config.enabled.includes(id)) await deactivate(id);
  }
  // Activate in nav-bar order, so views register in a predictable order.
  const order = [...config.enabled].sort(
    (a, b) => indexOrEnd(config.order, a) - indexOrEnd(config.order, b),
  );
  for (const id of order) await activate(id);
}

function indexOrEnd(list: string[], id: string) {
  const i = list.indexOf(id);
  return i < 0 ? Number.MAX_SAFE_INTEGER : i;
}

function applyList(list: ModuleList) {
  useModuleStore.getState().setList(list);
  const settings = useSettingsStore.getState();
  if (settings.config) settings.setConfig({ ...settings.config, modules: list.config });
}

/** Save the nav order and enabled modules, then (de)activate to match. */
export async function setModulesConfig(order: string[], enabled: string[]) {
  const stored = await api.modules.setConfig(order, enabled);
  const list = useModuleStore.getState().list;
  if (list) applyList({ ...list, config: stored });
  await sync(stored);
}

/** "Reload modules": stop all, re-read the folder, start the enabled ones. */
export async function reloadModules() {
  for (const id of [...contexts.keys()]) await deactivate(id);
  generation++;
  const list = await api.modules.reload();
  useModuleStore.setState({ runtime: {} });
  applyList(list);
  await sync(list.config);
}

/**
 * "Install from zip…" confirmed: move the staged module into place, then
 * reload so a module that was on restarts with the new files. A new module
 * stays off until the user turns it on.
 */
export async function installStagedZip(token: string, replace: boolean) {
  await api.modules.installZip(token, replace);
  await reloadModules();
}

/** "Revert to bundled": remove the user's copy and load the official module again. */
export async function revertToOfficial(id: string) {
  await api.modules.revertToOfficial(id);
  await reloadModules();
}

export async function acknowledgeTrust() {
  await api.modules.acknowledgeTrust();
  const settings = useSettingsStore.getState();
  if (settings.config) {
    settings.setConfig({
      ...settings.config,
      modules: { ...settings.config.modules, trust_acknowledged: true },
    });
  }
}

// ---- Events ----------------------------------------------------------------------

function stateEvent(s: PlaybackSnapshot): PulsarEvents["playback.state_changed"] {
  return {
    status: s.status,
    trackId: s.trackId,
    queueIndex: s.queueIndex,
    positionMs: s.positionMs,
    durationMs: s.durationMs,
    sampledAt: s.sampledAt,
    volume: s.volume,
    muted: s.muted,
    mode: s.mode,
  };
}

/** Load modules and connect them to Pulsar's events (once, at startup). */
export function useModulesBootstrap() {
  useEffect(() => {
    let lastTrackId: number | null = null;
    let knownFavorites: Map<number, boolean> | null = null;

    const unsubscribe = subscribeAll([
      on("playback:state", (s) => {
        if (s.trackId !== lastTrackId) {
          const previousTrackId = lastTrackId;
          lastTrackId = s.trackId;
          emitModuleEvent("playback.track_changed", {
            trackId: s.trackId,
            previousTrackId,
            queueIndex: s.queueIndex,
          });
        }
        emitModuleEvent("playback.state_changed", stateEvent(s));
      }),
      on("playback:position", (p) =>
        emitModuleEvent("playback.position", {
          trackId: p.trackId,
          positionMs: p.positionMs,
          durationMs: p.durationMs,
          sampledAt: p.sampledAt,
        }),
      ),
      on("playback:track_finished", (f) => emitModuleEvent("playback.track_finished", { ...f })),
      on("queue:changed", (q) =>
        emitModuleEvent("queue.changed", { trackIds: q.trackIds, currentIndex: q.currentIndex }),
      ),
      on("library:tracks_upserted", (batch) =>
        emitModuleEvent("library.tracks_changed", { trackIds: batch.map((t) => t.id) }),
      ),
      on("library:tracks_removed", (ids) => emitModuleEvent("library.tracks_removed", { trackIds: ids })),
      on("library:tracks_moved", (moves) =>
        emitModuleEvent("library.tracks_moved", {
          trackIds: moves.map((m) => m.id),
          moves: moves.map((m) => ({ trackId: m.id, oldPath: m.oldPath, newPath: m.newPath })),
        }),
      ),
      on("library:reset", () => {
        // Old ids are gone; favorites of the rescanned tracks count as added.
        knownFavorites = new Map();
        emitModuleEvent("library.reset", {});
      }),
      on("library:scan_started", () => emitModuleEvent("scan.started", {})),
      on("playlists:changed", () => emitModuleEvent("playlists.changed", {})),
      on("module:job", onJobEvent),
      on("library:scan_finished", (p) =>
        emitModuleEvent("scan.finished", {
          added: p.added,
          updated: p.updated,
          removed: p.removed,
          moved: p.moved,
          skipped: p.skipped,
          warnings: p.warnings,
        }),
      ),
    ]);

    // favorites.changed: compare the library's favorite flags whenever its
    // tracks change (stars, tag writes, scans, a new favorites setting).
    const unsubscribeFavorites = useLibraryStore.subscribe((state, prev) => {
      if (state.tracks === prev.tracks || !state.loaded) return;
      const listening = hasListeners("favorites.changed");
      if (!listening) {
        knownFavorites = null;
        return;
      }
      const known = knownFavorites ?? new Map(prev.tracks.map((t) => [t.id, t.favorite]));
      const current = new Map(state.tracks.map((t) => [t.id, t.favorite]));
      const added: number[] = [];
      const removed: number[] = [];
      for (const [id, fav] of current) {
        const before = known.get(id) ?? false;
        if (fav && !before) added.push(id);
        else if (!fav && before) removed.push(id);
      }
      if (added.length || removed.length) emitModuleEvent("favorites.changed", { added, removed });
      knownFavorites = current;
    });

    // Module shortcuts (core shortcuts can't be claimed, see context.ts).
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable)) {
        return;
      }
      const entry = shortcuts.get(shortcutOf(e));
      if (entry) {
        e.preventDefault();
        entry.run();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    const unwatchSelection = watchSelection();

    let cancelled = false;
    (async () => {
      try {
        pulsarVersion = await getVersion();
        const list = await api.modules.list();
        if (cancelled) return;
        applyList(list);
        await sync(list.config);
      } catch (e) {
        console.error("modules could not be loaded:", e);
      }
    })();

    return () => {
      cancelled = true;
      unsubscribe();
      unsubscribeFavorites();
      unwatchSelection();
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);
}
