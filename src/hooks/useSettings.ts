import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorMessage } from "../ipc";
import { useSettingsStore } from "../store/settingsStore";
import { usePlaybackStore } from "../store/playbackStore";
import type { ArtSource, PlaylistsConfig, ReplayGainConfig, Theme } from "../types";

export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
}

/** Accent presets (Settings → General → Personalization); Purple is the default. */
export const ACCENT_PRESETS = [
  { name: "Purple", color: "#8b5cf6" },
  { name: "Seafoam", color: "#2ec4a6" },
  { name: "Orange", color: "#f08a24" },
  { name: "Blue", color: "#5b8cff" },
] as const;

export const DEFAULT_ACCENT = ACCENT_PRESETS[0].color;

/** WCAG relative luminance of "#rrggbb". */
function luminance(hex: string): number {
  const channel = (i: number) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

/**
 * Text color for content drawn on the accent (buttons, badges): white while it
 * keeps at least 3:1 contrast (bold UI text), otherwise near-black.
 */
export function textOnAccent(hex: string): string {
  const whiteContrast = 1.05 / (luminance(hex) + 0.05);
  return whiteContrast >= 3 ? "#ffffff" : "#16171b";
}

/**
 * Set the accent on the root element. The themes derive --accent-hover,
 * --accent-soft, --accent-text, selection and "playing" colors from it.
 */
export function applyAccent(color: string) {
  const hex = /^#[0-9a-f]{6}$/i.test(color) ? color : DEFAULT_ACCENT;
  const root = document.documentElement.style;
  root.setProperty("--accent", hex);
  root.setProperty("--text-on-accent", textOnAccent(hex));
}

/** Load the config once at startup. Returns an error message if that failed. */
export function useSettingsBootstrap(): string | null {
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.settings.get().then(
      (config) => {
        applyTheme(config.ui.theme);
        applyAccent(config.ui.accent);
        useSettingsStore.getState().setConfig(config);
      },
      (e) => setError(errorMessage(e)),
    );
  }, []);
  return error;
}

function report(e: unknown) {
  usePlaybackStore.getState().setError({ trackId: null, message: errorMessage(e) });
}

export async function setTheme(theme: Theme) {
  applyTheme(theme);
  useSettingsStore.getState().patchUi({ theme });
  await api.settings.setTheme(theme).catch(report);
}

/** Open a native folder picker and add the chosen folder to the library. */
export async function addFolderViaDialog() {
  try {
    const selected = await open({ directory: true, multiple: false, title: "Add music folder" });
    if (typeof selected === "string") {
      useSettingsStore.getState().setConfig(await api.settings.addFolder(selected));
    }
  } catch (e) {
    report(e);
  }
}

export async function removeFolder(path: string) {
  try {
    useSettingsStore.getState().setConfig(await api.settings.removeFolder(path));
  } catch (e) {
    report(e);
  }
}

let panelTimer: number | null = null;

/** Update panel sizes locally now; persist after the drag settles. */
export function persistPanels(left: number, right: number, bottom: number) {
  useSettingsStore.getState().patchUi({
    panel_left_width: left,
    panel_right_width: right,
    panel_bottom_height: bottom,
  });
  if (panelTimer !== null) window.clearTimeout(panelTimer);
  panelTimer = window.setTimeout(() => {
    panelTimer = null;
    api.settings.setPanels(left, right, bottom).catch(report);
  }, 300);
}

export async function loadDevices() {
  try {
    useSettingsStore.getState().setDevices(await api.playback.listDevices());
  } catch (e) {
    report(e);
  }
}

/** `""` = system default. */
export async function setOutputDevice(name: string) {
  useSettingsStore.getState().patchPlayback({ output_device: name });
  await api.playback.setDevice(name === "" ? null : name).catch(report);
}

let accentTimer: number | null = null;

/** Apply now; save after the color picker settles. */
export function setAccent(color: string) {
  applyAccent(color);
  useSettingsStore.getState().patchUi({ accent: color });
  if (accentTimer !== null) window.clearTimeout(accentTimer);
  accentTimer = window.setTimeout(() => {
    accentTimer = null;
    api.settings.setAccent(color).catch(report);
  }, 250);
}

let replayGainTimer: number | null = null;

/** Update the ReplayGain settings; sliders are debounced before they reach the engine. */
export function setReplayGain(patch: Partial<ReplayGainConfig>) {
  const current = useSettingsStore.getState().config?.playback.replaygain;
  if (!current) return;
  const next = { ...current, ...patch };
  useSettingsStore.getState().patchPlayback({ replaygain: next });
  if (replayGainTimer !== null) window.clearTimeout(replayGainTimer);
  replayGainTimer = window.setTimeout(() => {
    replayGainTimer = null;
    api.settings
      .setReplayGain(useSettingsStore.getState().config?.playback.replaygain ?? next)
      .catch(report);
  }, 250);
}

/** Artwork sources and folder-art file names. Returns true when saved. */
export async function setArtwork(sources: ArtSource[], fileNames: string[]): Promise<boolean> {
  try {
    useSettingsStore.getState().setConfig(await api.settings.setArtwork(sources, fileNames));
    return true;
  } catch (e) {
    report(e);
    return false;
  }
}

export async function setPlaylistsConfig(patch: Partial<PlaylistsConfig>) {
  const current = useSettingsStore.getState().config?.playlists;
  if (!current) return;
  const next = { ...current, ...patch };
  useSettingsStore.getState().patchPlaylists(next);
  try {
    useSettingsStore.getState().patchPlaylists(await api.settings.setPlaylists(next));
  } catch (e) {
    useSettingsStore.getState().patchPlaylists(current);
    report(e);
  }
}
