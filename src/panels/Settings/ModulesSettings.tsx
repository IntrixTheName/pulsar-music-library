import { useState, type DragEvent } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { GripIcon } from "../../components/Icons";
import { api, errorMessage } from "../../ipc";
import { acknowledgeTrust, installStagedZip, reloadModules, revertToOfficial, setModulesConfig } from "../../modules/host";
import { useModuleStore, type ModuleRuntime } from "../../modules/store";
import { useSettingsStore } from "../../store/settingsStore";
import type { ModuleInfo, ZipPreview } from "../../types";
import { cx } from "../../utils/format";
import { HelpArea } from "./Help";

const HELP = {
  table: {
    title: "Installed modules",
    body: "Tick a module to turn it on; untick it to turn it off. Turning a module off removes its views and menu items at once but keeps its settings and data. Library and Playlists are part of Pulsar and always on. The order of this list is the order of the nav bar; drag a row or use the arrows to move it. A module that shows an error or needs a newer Pulsar can't be turned on.",
  },
  folder: {
    title: "Modules folder",
    body: "Modules you install live here, one folder each. Install from zip puts them here for you; you can also put a module's folder (the one holding module.toml) here yourself and choose Reload modules. To remove one, delete its folder.",
  },
  install: {
    title: "Install from zip",
    body: "Choose a module's .zip file. Pulsar checks it and shows what it holds before anything is installed. The module is installed turned off; tick it in the list to turn it on. A module that's already installed is replaced after you confirm, and its settings and data are kept. A zip of an official module replaces Pulsar's own copy until you choose Revert to bundled.",
  },
  revert: {
    title: "Revert to bundled",
    body: "This module's copy in your modules folder replaces the official module that ships with Pulsar, so it doesn't update with Pulsar. Revert to bundled moves your copy to the recycle bin and uses Pulsar's own copy again. Its settings and data are kept.",
  },
  reload: {
    title: "Reload modules",
    body: "Look for new, changed or removed modules and restart the ones that are on. Use it after installing or updating a module.",
  },
};

const BUILTINS: Record<string, string> = { library: "Library", playlists: "Playlists" };

/** `a` is a newer `major.minor.patch` than `b` (suffixes ignored; unreadable versions are never newer). */
function isNewer(a: string, b: string): boolean {
  const parse = (v: string) => {
    const parts = v.trim().split(/[-+]/)[0].split(".");
    const nums = [0, 1, 2].map((i) => (parts[i] === undefined ? 0 : Number(parts[i])));
    return parts[0] !== "" && nums.every((n) => Number.isInteger(n) && n >= 0) ? nums : null;
  };
  const x = parse(a);
  const y = parse(b);
  if (!x || !y) return false;
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}

interface Row {
  id: string;
  builtin: boolean;
  module: ModuleInfo | null;
}

function statusOf(row: Row, enabled: boolean, runtime: ModuleRuntime | undefined): { text: string; error?: string } {
  if (row.builtin) return { text: "Built in" };
  const m = row.module;
  if (!m) return { text: "Not installed" };
  if (m.status === "incompatible") {
    // The backend's reason reads as a clause ("it needs Pulsar 0.6.0 or newer, …"); shown alone it's a sentence.
    const reason = m.error ? `${m.error.charAt(0).toUpperCase()}${m.error.slice(1)}.` : `Written for module API ${m.api}.`;
    return { text: "Needs a newer Pulsar", error: reason };
  }
  if (m.status === "error") return { text: "Error", error: m.error ?? undefined };
  if (!enabled) return { text: "Off" };
  switch (runtime?.state) {
    case "active":
      return { text: "Loaded" };
    case "error":
      return { text: "Error", error: runtime.error ?? undefined };
    default:
      return { text: "Loading…" };
  }
}

/** Settings → General → Modules: enable modules and set the nav-bar order. */
export function ModulesSettings() {
  const list = useModuleStore((s) => s.list);
  const runtime = useModuleStore((s) => s.runtime);
  const config = useSettingsStore((s) => s.config?.modules);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<ModuleInfo | null>(null);
  const [revert, setRevert] = useState<ModuleInfo | null>(null);
  const [zip, setZip] = useState<ZipPreview | null>(null);
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);

  if (!list || !config) return <p className="settings-hint">Loading…</p>;

  // Built-ins and installed modules in nav order; uninstalled ids are skipped
  // (their place is kept in the config), new modules go last.
  const installed = new Map(list.modules.map((m) => [m.id, m]));
  const rows: Row[] = config.order
    .filter((id) => BUILTINS[id] || installed.has(id))
    .map((id) => ({ id, builtin: !!BUILTINS[id], module: installed.get(id) ?? null }));
  for (const m of list.modules) {
    if (!config.order.includes(m.id)) rows.push({ id: m.id, builtin: false, module: m });
  }

  const run = async (task: () => Promise<void>) => {
    setError(null);
    setBusy(true);
    try {
      await task();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  /** The full order: the visible rows, with hidden (uninstalled) ids kept at their positions. */
  const saveOrder = (next: Row[]) => {
    const visible = new Set(next.map((r) => r.id));
    const hidden = config.order.filter((id) => !visible.has(id));
    void run(() => setModulesConfig([...next.map((r) => r.id), ...hidden], config.enabled));
  };
  const move = (from: number, to: number) => {
    if (to < 0 || to >= rows.length || from === to) return;
    const next = rows.slice();
    const [row] = next.splice(from, 1);
    next.splice(to, 0, row);
    saveOrder(next);
  };
  const setEnabled = (m: ModuleInfo, on: boolean) => {
    if (on && !config.trust_acknowledged) {
      setConfirm(m);
      return;
    }
    const enabled = on ? [...config.enabled, m.id] : config.enabled.filter((id) => id !== m.id);
    const order = config.order.includes(m.id) ? config.order : [...config.order, m.id];
    void run(() => setModulesConfig(order, enabled));
  };

  const pickZip = () =>
    void run(async () => {
      const path = await open({
        multiple: false,
        directory: false,
        title: "Install a module from a zip file",
        filters: [{ name: "Module (.zip)", extensions: ["zip"] }],
      });
      if (typeof path === "string") setZip(await api.modules.stageZip(path));
    });
  const closeZip = (install: boolean) => {
    const preview = zip;
    setZip(null);
    if (!preview) return;
    const replace = !!preview.installed && !preview.installed.official;
    void run(() => (install ? installStagedZip(preview.token, replace) : api.modules.cancelZip(preview.token)));
  };

  const onDragOver = (e: DragEvent, index: number) => {
    if (dragIndex === null) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    setDropIndex(index);
  };
  const onDrop = (e: DragEvent, index: number) => {
    e.preventDefault();
    if (dragIndex !== null) move(dragIndex, index);
    setDragIndex(null);
    setDropIndex(null);
  };

  return (
    <>
      <HelpArea topic={HELP.table} className="settings-section">
        <table className="column-table modules-table">
          <thead>
            <tr>
              <th className="modules-table-grip" aria-label="Drag to reorder" />
              <th className="modules-table-enabled">On</th>
              <th>Name</th>
              <th>Version</th>
              <th>Author</th>
              <th>Status</th>
              <th className="column-table-actions" aria-label="Order" />
            </tr>
          </thead>
          <tbody>
            {rows.map((row, i) => {
              const m = row.module;
              const enabled = row.builtin || config.enabled.includes(row.id);
              const status = statusOf(row, enabled, runtime[row.id]);
              const name = row.builtin ? BUILTINS[row.id] : (m?.name ?? row.id);
              const canEnable = row.builtin || m?.status === "ok" || enabled;
              return (
                <tr
                  key={row.id}
                  draggable
                  className={cx(dragIndex === i && "is-dragging", dropIndex === i && dragIndex !== i && "is-drop-target")}
                  onDragStart={(e) => {
                    e.dataTransfer.effectAllowed = "move";
                    e.dataTransfer.setData("text/plain", row.id);
                    setDragIndex(i);
                  }}
                  onDragOver={(e) => onDragOver(e, i)}
                  onDragLeave={() => setDropIndex((d) => (d === i ? null : d))}
                  onDrop={(e) => onDrop(e, i)}
                  onDragEnd={() => {
                    setDragIndex(null);
                    setDropIndex(null);
                  }}
                >
                  <td className="modules-table-grip">
                    <GripIcon />
                  </td>
                  <td className="modules-table-enabled">
                    <input
                      type="checkbox"
                      checked={enabled}
                      disabled={row.builtin || busy || !canEnable}
                      aria-label={`${name} on`}
                      title={row.builtin ? "Part of Pulsar; always on" : undefined}
                      onChange={(e) => m && setEnabled(m, e.currentTarget.checked)}
                    />
                  </td>
                  <td>
                    <div className="modules-table-name">
                      {name}
                      {m?.official && (
                        <span className="modules-table-badge" title="Ships with Pulsar and updates with it">
                          Official
                        </span>
                      )}
                      {m?.overridesOfficial && (
                        <span
                          className="modules-table-badge modules-table-badge--override"
                          title="This copy in your modules folder replaces the official module of the same id"
                        >
                          Replaces official
                        </span>
                      )}
                    </div>
                    {m?.description && <div className="modules-table-detail">{m.description}</div>}
                    {status.error && <div className="modules-table-detail settings-error">{status.error}</div>}
                    {m?.overridesOfficial && (
                      <HelpArea topic={HELP.revert} className="modules-table-detail modules-table-revert">
                        {m.officialVersion && (
                          <span>
                            Pulsar includes {m.officialVersion}
                            {isNewer(m.officialVersion, m.version) && ", newer than this copy"}.
                          </span>
                        )}
                        <button className="button button--small" disabled={busy} onClick={() => setRevert(m)}>
                          Revert to bundled
                        </button>
                      </HelpArea>
                    )}
                  </td>
                  <td>{row.builtin ? "" : m?.version}</td>
                  <td>{row.builtin ? "Pulsar" : m?.author}</td>
                  <td className={cx("modules-table-status", status.error && "is-error")}>{status.text}</td>
                  <td className="column-table-actions">
                    <button
                      className="button button--small"
                      aria-label={`Move ${name} up`}
                      disabled={i === 0 || busy}
                      onClick={() => move(i, i - 1)}
                    >
                      ↑
                    </button>
                    <button
                      className="button button--small"
                      aria-label={`Move ${name} down`}
                      disabled={i === rows.length - 1 || busy}
                      onClick={() => move(i, i + 1)}
                    >
                      ↓
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {list.modules.length === 0 && (
          <p className="settings-hint">No modules are installed yet.</p>
        )}
        {error && <p className="settings-error">{error}</p>}
      </HelpArea>

      <HelpArea topic={HELP.folder} className="settings-section">
        <h3>Modules folder</h3>
        <p className="settings-hint folder-path" title={list.folder}>
          {list.folder}
        </p>
        <div className="settings-actions">
          <HelpArea topic={HELP.install}>
            <button className="button" disabled={busy} onClick={pickZip}>
              Install from zip…
            </button>
          </HelpArea>
          <button className="button" onClick={() => void run(() => api.modules.openFolder())}>
            Open modules folder
          </button>
          <HelpArea topic={HELP.reload}>
            <button className="button" disabled={busy} onClick={() => void run(reloadModules)}>
              Reload modules
            </button>
          </HelpArea>
        </div>
      </HelpArea>

      {zip && <ZipDialog preview={zip} onClose={closeZip} />}

      {revert && (
        <div className="modal-backdrop">
          <div className="modal modal--narrow" role="alertdialog" aria-modal="true" aria-labelledby="revert-title">
            <div className="modal-header">
              <h2 id="revert-title">Revert {revert.name} to the official module?</h2>
            </div>
            <div className="modal-body">
              <p>
                Your copy ({revert.version}) goes to the recycle bin, and the official {revert.name}
                {revert.officialVersion && <> {revert.officialVersion}</>} that ships with Pulsar is used again. It
                updates with Pulsar from then on.
              </p>
              <p>Its settings and data are kept.</p>
            </div>
            <div className="modal-footer">
              <button className="button" autoFocus onClick={() => setRevert(null)}>
                Cancel
              </button>
              <button
                className="button button--primary"
                onClick={() => {
                  const id = revert.id;
                  setRevert(null);
                  void run(() => revertToOfficial(id));
                }}
              >
                Revert to bundled
              </button>
            </div>
          </div>
        </div>
      )}

      {confirm && (
        <div className="modal-backdrop">
          <div className="modal modal--narrow" role="alertdialog" aria-modal="true" aria-labelledby="trust-title">
            <div className="modal-header">
              <h2 id="trust-title">Turn on {confirm.name}?</h2>
            </div>
            <div className="modal-body">
              <p>
                Only turn on modules from authors you trust. A module runs inside Pulsar with the same access
                as Pulsar itself: it can control playback, read your library, and write tags to your music
                files.
              </p>
              <p>This warning is shown once.</p>
            </div>
            <div className="modal-footer">
              <button className="button" onClick={() => setConfirm(null)}>
                Cancel
              </button>
              <button
                className="button button--primary"
                onClick={() => {
                  const m = confirm;
                  setConfirm(null);
                  void run(async () => {
                    await acknowledgeTrust();
                    const cfg = useSettingsStore.getState().config?.modules ?? config;
                    const order = cfg.order.includes(m.id) ? cfg.order : [...cfg.order, m.id];
                    await setModulesConfig(order, [...cfg.enabled, m.id]);
                  });
                }}
              >
                Turn on
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}

/** "Install from zip…" confirmation: what the zip holds and what it replaces. */
function ZipDialog({ preview, onClose }: { preview: ZipPreview; onClose: (install: boolean) => void }) {
  const m = preview.module;
  const old = preview.installed;
  const replacesOfficial = !!old?.official;
  const title = old ? `Replace ${old.name}?` : `Install ${m.name}?`;
  return (
    <div className="modal-backdrop">
      <div className="modal modal--narrow" role="alertdialog" aria-modal="true" aria-labelledby="zip-title">
        <div className="modal-header">
          <h2 id="zip-title">{title}</h2>
        </div>
        <div className="modal-body">
          <p>
            <strong>{m.name}</strong> {m.version}
            {m.author && <> by {m.author}</>}
          </p>
          {m.description && <p className="settings-hint">{m.description}</p>}
          {replacesOfficial ? (
            <p className="settings-error">
              {old.name} is an official module that ships with Pulsar ({old.version}). This copy replaces it and
              won't update with Pulsar any more. To go back to the official module, choose Revert to bundled in the
              list of modules.
            </p>
          ) : old ? (
            <p>
              Version {old.version} is installed. Installing moves it to the recycle bin and puts {m.version} in its
              place. Its settings and data are kept.
              {old.overridesOfficial && " (The installed copy already replaces the official module.)"}
            </p>
          ) : (
            <p>It's installed turned off. Tick it in the list when you want to use it.</p>
          )}
        </div>
        <div className="modal-footer">
          <button className="button" autoFocus onClick={() => onClose(false)}>
            Cancel
          </button>
          <button className="button button--primary" onClick={() => onClose(true)}>
            {replacesOfficial ? "Replace official module" : old ? "Replace" : "Install"}
          </button>
        </div>
      </div>
    </div>
  );
}
