// First-run welcome: pick a music folder and which official modules to turn
// on. Shown once, only to someone without a library (no watched folder and
// the welcome not finished or skipped before). Every choice can be changed
// later in Settings, so the welcome only does what Settings would.
//
// Modules still only turn on by the user's choice: nothing is selected until
// a set is picked. The trust warning that Settings → Modules shows before the
// first module is turned on is part of the modules step instead, and
// finishing with modules counts as confirming it.

import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { setCheckOnStartup } from "../hooks/useUpdates";
import { api, errorMessage } from "../ipc";
import { acknowledgeTrust, setModulesConfig } from "../modules/host";
import { useModuleStore } from "../modules/store";
import { useSettingsStore } from "../store/settingsStore";
import { cx } from "../utils/format";

/** The "Simple" set: a player that works out of the box. */
const SIMPLE_SET = ["now-playing"];

type ModuleSet = "simple" | "full" | "custom" | "none";

const SETS: { id: ModuleSet; label: string; detail: string }[] = [
  { id: "simple", label: "Simple", detail: "Now Playing: a large player view with album art and lyrics." },
  { id: "full", label: "Full", detail: "Every official module: tag editing, artwork, library health, ReplayGain, Sync and more." },
  { id: "custom", label: "Choose myself", detail: "Pick from the list." },
  { id: "none", label: "None for now", detail: "Just the library and playlists. Turn modules on any time in Settings." },
];

/** Whether the welcome should show: no library yet and not done before. */
export function useNeedsSetup(): boolean {
  return useSettingsStore((s) => !!s.config && !s.config.ui.setup_complete && s.config.library.watched_folders.length === 0);
}

export function FirstRunSetup() {
  const [step, setStep] = useState<"folder" | "modules">("folder");
  const [folder, setFolder] = useState<string | null>(null);
  const [suggested, setSuggested] = useState<string | null>(null);
  const [set, setSet] = useState<ModuleSet | null>(null);
  const [custom, setCustom] = useState<Set<string>>(new Set());
  const [checkUpdates, setCheckUpdates] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const list = useModuleStore((s) => s.list);

  useEffect(() => {
    void api.settings
      .defaultMusicFolder()
      .then((path) => {
        setSuggested(path);
        setFolder((f) => f ?? path);
      })
      .catch(() => {});
  }, []);

  const official = useMemo(
    () => (list?.modules ?? []).filter((m) => m.official && m.status === "ok"),
    [list],
  );
  const chosen: string[] = useMemo(() => {
    const available = new Set(official.map((m) => m.id));
    switch (set) {
      case "simple":
        return SIMPLE_SET.filter((id) => available.has(id));
      case "full":
        return official.map((m) => m.id);
      case "custom":
        return official.map((m) => m.id).filter((id) => custom.has(id));
      default:
        return [];
    }
  }, [set, custom, official]);

  const chooseFolder = async () => {
    setError(null);
    try {
      const picked = await open({ directory: true, multiple: false, title: "Choose your music folder" });
      if (typeof picked === "string") setFolder(picked);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const finish = async (skip: boolean) => {
    setBusy(true);
    setError(null);
    try {
      if (!skip) {
        if (folder) useSettingsStore.getState().setConfig(await api.settings.addFolder(folder));
        if (chosen.length > 0) {
          await acknowledgeTrust();
          const cfg = useSettingsStore.getState().config?.modules;
          if (cfg) {
            const order = [...cfg.order, ...chosen.filter((id) => !cfg.order.includes(id))];
            await setModulesConfig(order, [...new Set([...cfg.enabled, ...chosen])]);
          }
        }
        if (checkUpdates) await setCheckOnStartup(true);
      }
      useSettingsStore.getState().setConfig(await api.settings.completeSetup());
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop">
      <div className="modal first-run" role="dialog" aria-modal="true" aria-labelledby="first-run-title">
        <div className="modal-header">
          <h2 id="first-run-title">{step === "folder" ? "Welcome to Pulsar" : "Choose your modules"}</h2>
          <span className="settings-hint">Step {step === "folder" ? 1 : 2} of 2</span>
        </div>

        {step === "folder" ? (
          <div className="modal-body">
            <p>
              Pulsar plays and manages the music files on your computer. Choose the folder that holds your music; Pulsar
              reads it and keeps watching it for changes. Your files aren't moved or changed.
            </p>
            <div className="first-run-folder">
              <span className={cx("folder-path", !folder && "settings-hint")} title={folder ?? undefined}>
                {folder ?? "No folder chosen"}
              </span>
              <button className="button" onClick={() => void chooseFolder()}>
                {folder ? "Choose another…" : "Choose folder…"}
              </button>
            </div>
            {folder && folder === suggested && <p className="settings-hint">This is your system's Music folder.</p>}
            <p className="settings-hint">You can add more folders later in Settings → Library.</p>
          </div>
        ) : (
          <div className="modal-body">
            <p>
              Modules add views and tools to Pulsar. The official ones below ship with Pulsar and update with it. Pick a
              set to start with; you can turn modules on or off any time in Settings → General → Modules.
            </p>
            <div className="first-run-sets" role="radiogroup" aria-label="Modules to turn on">
              {SETS.map((s) => (
                <label key={s.id} className={cx("first-run-set", set === s.id && "is-selected")}>
                  <input type="radio" name="first-run-set" checked={set === s.id} onChange={() => setSet(s.id)} />
                  <span>
                    <strong>{s.label}</strong>
                    <span className="settings-hint"> {s.detail}</span>
                  </span>
                </label>
              ))}
            </div>
            {set === "custom" && (
              <div className="first-run-modules">
                {official.map((m) => (
                  <label key={m.id} className="settings-check first-run-module" title={m.description}>
                    <input
                      type="checkbox"
                      checked={custom.has(m.id)}
                      onChange={(e) => {
                        const next = new Set(custom);
                        if (e.currentTarget.checked) next.add(m.id);
                        else next.delete(m.id);
                        setCustom(next);
                      }}
                    />
                    <span>
                      {m.name}
                      <span className="settings-hint"> {m.description}</span>
                    </span>
                  </label>
                ))}
                {official.length === 0 && <p className="settings-hint">No official modules were found.</p>}
              </div>
            )}
            {chosen.length > 0 && (
              <p className="first-run-trust">
                Only turn on modules from authors you trust. A module runs inside Pulsar with the same access as Pulsar
                itself: it can control playback, read your library, and write tags to your music files. Turning these
                on confirms this, so Settings won't ask again.
              </p>
            )}
            <label className="settings-check">
              <input type="checkbox" checked={checkUpdates} onChange={(e) => setCheckUpdates(e.currentTarget.checked)} />
              Check for a new version when Pulsar starts
            </label>
            <p className="settings-hint">
              Asks GitHub for the latest release once per start; nothing is downloaded. Off unless you tick it.
            </p>
          </div>
        )}

        {error && <p className="settings-error first-run-error">{error}</p>}
        <div className="modal-footer">
          <button className="button first-run-skip" disabled={busy} onClick={() => void finish(true)}>
            Skip setup
          </button>
          {step === "modules" && (
            <button className="button" disabled={busy} onClick={() => setStep("folder")}>
              Back
            </button>
          )}
          {step === "folder" ? (
            <button className="button button--primary" onClick={() => setStep("modules")}>
              Next
            </button>
          ) : (
            <button className="button button--primary" disabled={busy || set === null} onClick={() => void finish(false)}>
              {chosen.length > 0
                ? `Turn on ${chosen.length === 1 ? "1 module" : `${chosen.length} modules`} and finish`
                : "Finish"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
