import { create } from "zustand";
import type { Config, UiConfig } from "../types";

interface SettingsState {
  /** null until loaded from the backend at startup. */
  config: Config | null;
  devices: string[];

  setConfig: (config: Config) => void;
  patchUi: (patch: Partial<UiConfig>) => void;
  patchPlayback: (patch: Partial<Config["playback"]>) => void;
  patchPlaylists: (patch: Partial<Config["playlists"]>) => void;
  patchLibrary: (patch: Partial<Config["library"]>) => void;
  setDevices: (devices: string[]) => void;
}

export const useSettingsStore = create<SettingsState>()((set) => ({
  config: null,
  devices: [],

  setConfig: (config) => set({ config }),
  patchUi: (patch) =>
    set((state) =>
      state.config ? { config: { ...state.config, ui: { ...state.config.ui, ...patch } } } : state,
    ),
  patchPlayback: (patch) =>
    set((state) =>
      state.config
        ? { config: { ...state.config, playback: { ...state.config.playback, ...patch } } }
        : state,
    ),
  patchPlaylists: (patch) =>
    set((state) =>
      state.config
        ? { config: { ...state.config, playlists: { ...state.config.playlists, ...patch } } }
        : state,
    ),
  patchLibrary: (patch) =>
    set((state) =>
      state.config
        ? { config: { ...state.config, library: { ...state.config.library, ...patch } } }
        : state,
    ),
  setDevices: (devices) => set({ devices }),
}));
