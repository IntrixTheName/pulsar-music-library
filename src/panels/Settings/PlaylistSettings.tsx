import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderIcon } from "../../components/Icons";
import { loadTree, refreshAuto } from "../../hooks/usePlaylists";
import { setPlaylistsConfig } from "../../hooks/useSettings";
import { api, errorMessage } from "../../ipc";
import { useSettingsStore } from "../../store/settingsStore";
import { HelpArea } from "./Help";

const HELP = {
  folder: {
    title: "Playlist folder",
    body: "Where playlist files are kept. Sub-folders appear as folders in the Playlists sidebar. Manual playlists are .m3u8 files (readable by most players) and auto-playlists are .toml files. The default is a \"playlists\" folder next to Pulsar's library database. Choosing another folder doesn't move existing playlists; move the files yourself if you want to keep them.",
  },
  startup: {
    title: "Refresh on startup",
    body: "Run every auto-playlist's query when Pulsar starts, so they reflect changes made while it was closed.",
  },
  scan: {
    title: "Refresh after scans",
    body: "Run every auto-playlist's query after each library scan, so new, changed and removed tracks show up. Without it, auto-playlists only change on startup (if enabled) or when you refresh them.",
  },
  refresh: {
    title: "Refresh all now",
    body: "Run every auto-playlist's query now. Single auto-playlists can also be refreshed from their right-click menu or the Refresh button above their track list.",
  },
};

/** Settings → Playlists: playlist folder and auto-playlist refresh behavior. */
export function PlaylistSettings() {
  const config = useSettingsStore((s) => s.config?.playlists);
  const [root, setRoot] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.playlists.getTree().then(
      (t) => setRoot(t.root),
      (e: unknown) => setError(errorMessage(e)),
    );
  }, [config?.folder]);

  const choose = async () => {
    const selected = await open({ directory: true, multiple: false, title: "Choose the playlist folder" });
    if (typeof selected === "string") {
      await setPlaylistsConfig({ folder: selected });
      await loadTree();
    }
  };

  if (!config) return null;
  return (
    <>
      <HelpArea topic={HELP.folder} className="settings-section">
        <h3>Playlist folder</h3>
        <ul className="folder-list">
          <li>
            <FolderIcon />
            <span className="folder-path" title={root ?? ""}>
              {root ?? "…"}
            </span>
            {config.folder && <span className="folder-badge">custom</span>}
          </li>
        </ul>
        <div className="settings-actions">
          <button className="button" onClick={() => void choose()}>
            Choose folder…
          </button>
          <button
            className="button"
            disabled={!config.folder}
            onClick={async () => {
              await setPlaylistsConfig({ folder: "" });
              await loadTree();
            }}
          >
            Use default folder
          </button>
        </div>
        {error && <p className="settings-error">{error}</p>}
      </HelpArea>

      <section className="settings-section">
        <h3>Auto-playlists</h3>
        <HelpArea topic={HELP.startup} className="settings-row">
          <span className="settings-label">Refresh</span>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={config.refresh_on_startup}
              onChange={(e) => void setPlaylistsConfig({ refresh_on_startup: e.currentTarget.checked })}
            />
            When Pulsar starts
          </label>
        </HelpArea>
        <HelpArea topic={HELP.scan} className="settings-row">
          <span className="settings-label" />
          <label className="settings-check">
            <input
              type="checkbox"
              checked={config.refresh_after_scan}
              onChange={(e) => void setPlaylistsConfig({ refresh_after_scan: e.currentTarget.checked })}
            />
            After every library scan
          </label>
        </HelpArea>
        <div className="settings-actions">
          <HelpArea topic={HELP.refresh}>
            <button className="button" onClick={() => void refreshAuto()}>
              Refresh all now
            </button>
          </HelpArea>
        </div>
      </section>
    </>
  );
}
