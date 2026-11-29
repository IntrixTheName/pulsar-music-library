// Per-module bookkeeping shared by the API facade (api.ts) and the loader
// (host.ts): everything a module registers is tracked on its context, so
// disabling or reloading it removes all of it at once.

import type { PulsarEvents, PulsarModule, SettingValue } from "../../examples/modules/pulsar";
import { errorMessage } from "../ipc";
import { useUiStore } from "../store/uiStore";
import type { ModuleInfo } from "../types";

type Handler = (payload: never) => void;

export class ModuleContext {
  readonly info: ModuleInfo;
  /** Set once the module is disabled or reloaded; later API use is refused. */
  disposed = false;
  exports: PulsarModule | null = null;
  private disposers = new Set<() => void>();
  readonly handlers = new Map<keyof PulsarEvents, Set<Handler>>();
  readonly settingsListeners = new Set<(key: string, value: SettingValue) => void>();

  constructor(info: ModuleInfo) {
    this.info = info;
  }

  get id() {
    return this.info.id;
  }

  /** Throws once the module is disabled (a late timer or promise using the API). */
  ensureActive() {
    if (this.disposed) throw new Error(`module "${this.id}" is disabled`);
  }

  /** Remember how to undo a registration; returns the undo for the module. */
  track(undo: () => void): () => void {
    this.ensureActive();
    this.disposers.add(undo);
    return () => {
      if (this.disposers.delete(undo)) undo();
    };
  }

  /** Remove everything the module registered. */
  dispose() {
    this.disposed = true;
    for (const undo of this.disposers) {
      try {
        undo();
      } catch (e) {
        console.error(`[module ${this.id}] cleanup failed`, e);
      }
    }
    this.disposers.clear();
    this.handlers.clear();
    this.settingsListeners.clear();
  }
}

/** Active modules by id. */
export const contexts = new Map<string, ModuleContext>();

const lastNotice = new Map<string, number>();
/** At most one status-bar notice per module per this many ms (position events fire 4×/s). */
const NOTICE_INTERVAL_MS = 10_000;

/**
 * Log an error thrown by module code and tell the user (rate-limited).
 * Returns the message.
 */
export function reportModuleError(moduleId: string, doing: string, e: unknown): string {
  const message = errorMessage(e);
  console.error(`[module ${moduleId}] error while ${doing}:`, e);
  const now = Date.now();
  if (now - (lastNotice.get(moduleId) ?? 0) > NOTICE_INTERVAL_MS) {
    lastNotice.set(moduleId, now);
    const name = contexts.get(moduleId)?.info.name ?? moduleId;
    useUiStore.getState().showNotice(`Module "${name}" failed while ${doing}: ${message}`);
  }
  return message;
}

/** Deliver an event to every active module that listens for it. */
export function emitModuleEvent<E extends keyof PulsarEvents>(event: E, payload: PulsarEvents[E]) {
  for (const ctx of contexts.values()) deliver(ctx, event, payload);
}

/** Deliver an event to one module (e.g. its own jobs). */
export function emitToModule<E extends keyof PulsarEvents>(moduleId: string, event: E, payload: PulsarEvents[E]) {
  const ctx = contexts.get(moduleId);
  if (ctx) deliver(ctx, event, payload);
}

function deliver<E extends keyof PulsarEvents>(ctx: ModuleContext, event: E, payload: PulsarEvents[E]) {
  const handlers = ctx.handlers.get(event);
  if (!handlers) return;
  for (const handler of handlers) {
    try {
      (handler as (p: PulsarEvents[E]) => void)(payload);
    } catch (e) {
      reportModuleError(ctx.id, `handling ${event}`, e);
    }
  }
}

/** Whether any active module listens for `event` (skip work nobody needs). */
export function hasListeners(event: keyof PulsarEvents): boolean {
  for (const ctx of contexts.values()) {
    if (ctx.handlers.get(event)?.size) return true;
  }
  return false;
}

/** Tell a module's `settings.onChange` listeners about a change. */
export function notifySettingChanged(moduleId: string, key: string, value: SettingValue) {
  const ctx = contexts.get(moduleId);
  if (!ctx) return;
  for (const listener of ctx.settingsListeners) {
    try {
      listener(key, value);
    } catch (e) {
      reportModuleError(moduleId, "handling a settings change", e);
    }
  }
  settingsSubscribers.forEach((s) => s(moduleId, key, value));
}

/** Pulsar's own listeners (the module's Settings page). */
const settingsSubscribers = new Set<(moduleId: string, key: string, value: SettingValue) => void>();

export function subscribeSettings(fn: (moduleId: string, key: string, value: SettingValue) => void) {
  settingsSubscribers.add(fn);
  return () => {
    settingsSubscribers.delete(fn);
  };
}

// ---- Shortcuts -------------------------------------------------------------------

/** Combinations Pulsar itself uses (useKeyboardShortcuts, lists, playlists). */
const CORE_SHORTCUTS = new Set([
  "Ctrl+,",
  "Ctrl+F",
  "Ctrl+M",
  "Ctrl+S",
  "Ctrl+A",
  "Ctrl+C",
  "Ctrl+V",
  "Ctrl+X",
  "Ctrl+Z",
  "Ctrl+Y",
  "Ctrl+ArrowLeft",
  "Ctrl+ArrowRight",
  "Ctrl+ArrowUp",
  "Ctrl+ArrowDown",
  "Alt+F4",
]);

const KEY_ALIASES: Record<string, string> = {
  left: "ArrowLeft",
  right: "ArrowRight",
  up: "ArrowUp",
  down: "ArrowDown",
  esc: "Escape",
  space: " ",
};

/** "ctrl+shift+l" → "Ctrl+Shift+L" (modifiers in a fixed order). */
export function normalizeShortcut(keys: string): string {
  const parts = keys.split("+").map((p) => p.trim()).filter(Boolean);
  if (keys.trim().endsWith("++")) parts.push("+");
  const mods = new Set<string>();
  let key = "";
  for (const part of parts) {
    const lower = part.toLowerCase();
    if (lower === "ctrl" || lower === "control" || lower === "cmd" || lower === "meta") mods.add("Ctrl");
    else if (lower === "alt" || lower === "option") mods.add("Alt");
    else if (lower === "shift") mods.add("Shift");
    else key = KEY_ALIASES[lower] ?? (part.length === 1 ? part.toUpperCase() : part[0].toUpperCase() + part.slice(1));
  }
  return [...["Ctrl", "Alt", "Shift"].filter((m) => mods.has(m)), key].join("+");
}

/** The normalized combination of a key event. */
export function shortcutOf(e: KeyboardEvent): string {
  const key = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  const mods = [e.ctrlKey || e.metaKey ? "Ctrl" : "", e.altKey ? "Alt" : "", e.shiftKey ? "Shift" : ""];
  return [...mods.filter(Boolean), key].join("+");
}

export const shortcuts = new Map<string, { moduleId: string; run: () => void }>();

/** Throws when the combination is unusable or taken. */
export function claimShortcut(moduleId: string, keys: string, run: () => void): () => void {
  const combo = normalizeShortcut(keys);
  const key = combo.split("+").pop() ?? "";
  const fKey = /^F([1-9]|1[0-2])$/.test(key);
  if (!key || ["Ctrl", "Alt", "Shift"].includes(key)) throw new Error(`"${keys}" has no key`);
  if (!fKey && !combo.includes("Ctrl+") && !combo.startsWith("Alt+")) {
    throw new Error(`"${keys}" needs Ctrl or Alt (or use F1–F12), so it doesn't fire while typing`);
  }
  if (CORE_SHORTCUTS.has(combo)) throw new Error(`${combo} is used by Pulsar`);
  const taken = shortcuts.get(combo);
  if (taken) throw new Error(`${combo} is already used by module "${taken.moduleId}"`);
  const entry = { moduleId, run };
  shortcuts.set(combo, entry);
  return () => {
    if (shortcuts.get(combo) === entry) shortcuts.delete(combo);
  };
}
