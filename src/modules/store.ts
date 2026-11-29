// What installed modules contribute to the UI, as React state: nav-bar views,
// right-sidebar panels and settings pages. Menus, shortcuts and event handlers
// don't render anything and live in src/modules/host.ts instead.

import type { ComponentType } from "react";
import { create } from "zustand";
import type { ViewDefinition } from "../layout/views";
import type { ModuleList } from "../types";

/** Runtime state of a module in this session. */
export type RuntimeState = "inactive" | "loading" | "active" | "error";

export interface ModuleRuntime {
  state: RuntimeState;
  /** Why activation failed (state "error"). */
  error: string | null;
}

export interface ModuleViewEntry {
  moduleId: string;
  view: ViewDefinition;
}

export interface ModulePanelEntry {
  key: string;
  moduleId: string;
  label: string;
  Component: ComponentType;
}

interface ModuleState {
  /** Installed modules and the `[modules]` config; null until loaded. */
  list: ModuleList | null;
  runtime: Record<string, ModuleRuntime>;
  views: ModuleViewEntry[];
  panels: ModulePanelEntry[];
  /** Module id → its registered settings page. */
  settingsPages: Record<string, ComponentType>;

  setList: (list: ModuleList) => void;
  setRuntime: (id: string, runtime: ModuleRuntime) => void;
  addView: (entry: ModuleViewEntry) => void;
  removeView: (entry: ModuleViewEntry) => void;
  addPanel: (entry: ModulePanelEntry) => void;
  removePanel: (entry: ModulePanelEntry) => void;
  setSettingsPage: (moduleId: string, page: ComponentType | null) => void;
}

export const useModuleStore = create<ModuleState>()((set) => ({
  list: null,
  runtime: {},
  views: [],
  panels: [],
  settingsPages: {},

  setList: (list) => set({ list }),
  setRuntime: (id, runtime) => set((s) => ({ runtime: { ...s.runtime, [id]: runtime } })),
  addView: (entry) =>
    set((s) => ({ views: [...s.views.filter((v) => v.view.id !== entry.view.id), entry] })),
  removeView: (entry) => set((s) => ({ views: s.views.filter((v) => v !== entry) })),
  addPanel: (entry) =>
    set((s) => ({ panels: [...s.panels.filter((p) => p.key !== entry.key), entry] })),
  removePanel: (entry) => set((s) => ({ panels: s.panels.filter((p) => p !== entry) })),
  setSettingsPage: (moduleId, page) =>
    set((s) => {
      const settingsPages = { ...s.settingsPages };
      if (page) settingsPages[moduleId] = page;
      else delete settingsPages[moduleId];
      return { settingsPages };
    }),
}));
