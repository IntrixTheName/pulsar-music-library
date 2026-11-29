// The opt-in update check (Settings → General → Updates). Off by default:
// Pulsar only contacts GitHub when the user turned the check on or chooses
// "Check now". A newer release shows a notice in the status bar that leads to
// the Updates page; nothing is downloaded.

import { useEffect } from "react";
import { create } from "zustand";
import { api, errorMessage } from "../ipc";
import { useSettingsStore } from "../store/settingsStore";
import type { UpdateCheck, UpdatesConfig } from "../types";

/** Wait after startup so the check doesn't compete with loading the library. */
const STARTUP_DELAY_MS = 5000;

interface UpdateState {
  result: UpdateCheck | null;
  checking: boolean;
  error: string | null;
  /** The status bar notice was closed for this session. */
  noticeHidden: boolean;
}

export const useUpdateStore = create<UpdateState>()(() => ({
  result: null,
  checking: false,
  error: null,
  noticeHidden: false,
}));

function storeUpdates(updates: UpdatesConfig) {
  const settings = useSettingsStore.getState();
  if (settings.config) settings.setConfig({ ...settings.config, updates });
}

/** Ask GitHub for the latest release. Errors are kept for the Updates page. */
export async function checkForUpdates() {
  if (useUpdateStore.getState().checking) return;
  useUpdateStore.setState({ checking: true, error: null });
  try {
    const result = await api.updates.check();
    useUpdateStore.setState({ result, checking: false });
  } catch (e) {
    useUpdateStore.setState({ error: errorMessage(e), checking: false });
  }
}

export async function setCheckOnStartup(enabled: boolean) {
  storeUpdates(await api.updates.setCheckOnStartup(enabled));
}

/** "Skip this version" ("" to show skipped versions again). */
export async function skipVersion(version: string) {
  storeUpdates(await api.updates.skipVersion(version));
}

/** The release page (or the Releases page) in the browser. */
export function openRelease(url?: string) {
  void api.updates.openRelease(url ?? null).catch((e) => useUpdateStore.setState({ error: errorMessage(e) }));
}

/** The newer release the status bar should mention, if any. */
export function useAvailableUpdate(): UpdateCheck | null {
  const result = useUpdateStore((s) => s.result);
  const hidden = useUpdateStore((s) => s.noticeHidden);
  const skipped = useSettingsStore((s) => s.config?.updates.skipped_version ?? "");
  if (!result?.newer || hidden || result.latest === skipped) return null;
  return result;
}

/** Check once at startup when the user turned that on. */
export function useUpdateCheckBootstrap() {
  useEffect(() => {
    if (!useSettingsStore.getState().config?.updates.check_on_startup) return;
    const timer = window.setTimeout(() => void checkForUpdates(), STARTUP_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, []);
}
