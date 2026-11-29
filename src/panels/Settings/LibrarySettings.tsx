import { useEffect, useState } from "react";
import { FolderIcon } from "../../components/Icons";
import { refreshLibrary, rescanLibrary } from "../../hooks/useLibrary";
import { addFolderViaDialog, removeFolder, setArtwork } from "../../hooks/useSettings";
import { api, errorMessage } from "../../ipc";
import { useLibraryStore } from "../../store/libraryStore";
import { useSettingsStore } from "../../store/settingsStore";
import type { ArtSource, ScanLogEntry } from "../../types";
import { ForceRescanDialog } from "./ForceRescanDialog";
import { HelpArea } from "./Help";
import { ScanReportView } from "./ScanReportView";

const HELP = {
  folders: {
    title: "Watched folders",
    // Previous tip, kept until the new wording is approved:
    // body: "Pulsar scans these folders and all their subfolders for MP3, M4A/AAC, FLAC, OGG and OPUS files, and watches them for changes while it runs. Removing a folder removes its tracks from the library (the files themselves are not touched). Folders on a drive that is currently unplugged keep their tracks until the drive is back.",
    body: "The folders Pulsar scans for music, including all their subfolders. Removing a folder removes its tracks from the library; the files themselves are not touched.",
  },
  rescan: {
    title: "Rescan now",
    // Previous tip, kept until the new wording is approved:
    // body: "Checks the watched folders for new, changed and deleted files. Unchanged files (same size and modification time) are skipped, so this is quick. Pulsar also rescans on startup and a few seconds after it notices a change in a watched folder.",
    body: "Checks the watched folders for new, changed and deleted files. Unchanged files are skipped, so this is quick. Pulsar also rescans on startup and a few seconds after it notices a change in a watched folder.",
  },
  force: {
    title: "Force rescan",
    // Previous tip, kept until the new wording is approved:
    // body: "Clears the library database and the artwork cache and reads every file again, as on first launch. Custom tag names and Group/Sort choices in Settings → Library → Tags are reset, and the play queue is cleared. Your files, watched folders and other settings are kept. Useful after changing many tags in another program, or to test the tag scanner.",
    body: "Clears the library database and the artwork cache and reads every file again, as on first launch. Date Added becomes the date of this rescan, custom tag names and Group/Sort choices in Library › Tags are reset, and the play queue is cleared. Your files, watched folders and other settings are kept. Useful after changing many tags in another program, or to test the tag scanner.",
  },
  artSources: {
    title: "Artwork source",
    // Previous tip, kept until the new wording is approved:
    // body: "Where album artwork comes from: a picture embedded in the file's tags (the front cover if there are several), or an image file in the track's folder such as cover.jpg. When both exist, the first source listed wins; a source left out isn't used. Artwork is copied into Pulsar's own cache once per distinct image, so changing this applies immediately without rescanning.",
    body: "Where album artwork comes from: a picture embedded in the file, or an image in the track's folder such as cover.jpg. When both exist, the first source listed is used.",
  },
  artNames: {
    title: "Folder image names",
    body: "File names (without extension) that count as folder artwork, in order of preference, separated by commas, e.g. \"cover, folder, front\". Matching is case-insensitive, and JPG, PNG, WebP, GIF and BMP files are recognized. Changing the list starts a rescan.",
  },
  report: {
    title: "Last scan",
    body: "Files the most recent scan could not import (skipped), and files it imported with a problem (e.g. unreadable synced lyrics), with the reason for each. The session log lists every problem since Pulsar started.",
  },
};

const ART_SOURCE_OPTIONS: { label: string; sources: ArtSource[] }[] = [
  { label: "Embedded, then folder image", sources: ["embedded", "folder"] },
  { label: "Folder image, then embedded", sources: ["folder", "embedded"] },
  { label: "Embedded only", sources: ["embedded"] },
  { label: "Folder image only", sources: ["folder"] },
  { label: "No artwork", sources: [] },
];

const DEFAULT_ART_SOURCES: ArtSource[] = ["embedded", "folder"];

const sourcesKey = (sources: ArtSource[]) => sources.join(",");

function ArtworkSettings() {
  const sources = useSettingsStore((s) => s.config?.library.art_sources ?? DEFAULT_ART_SOURCES);
  const names = useSettingsStore((s) => s.config?.library.art_file_names ?? []);
  const [draft, setDraft] = useState(names.join(", "));
  useEffect(() => setDraft(names.join(", ")), [names]);

  const saveNames = () => {
    const list = draft
      .split(",")
      .map((n) => n.trim())
      .filter(Boolean);
    if (list.join(",") !== names.join(",")) void setArtwork(sources, list);
    else setDraft(names.join(", "));
  };

  return (
    <section className="settings-section">
      <h3>Artwork</h3>
      <HelpArea topic={HELP.artSources} className="settings-row">
        <span className="settings-label">Source</span>
        <select
          value={sourcesKey(sources)}
          onChange={async (e) => {
            const option = ART_SOURCE_OPTIONS.find((o) => sourcesKey(o.sources) === e.currentTarget.value);
            if (option && (await setArtwork(option.sources, names))) await refreshLibrary();
          }}
        >
          {ART_SOURCE_OPTIONS.map((o) => (
            <option key={o.label} value={sourcesKey(o.sources)}>
              {o.label}
            </option>
          ))}
        </select>
      </HelpArea>
      <HelpArea topic={HELP.artNames} className="settings-row">
        <span className="settings-label">Folder image names</span>
        <input
          type="text"
          className="settings-text"
          value={draft}
          spellCheck={false}
          disabled={!sources.includes("folder")}
          onChange={(e) => setDraft(e.currentTarget.value)}
          onBlur={saveNames}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") setDraft(names.join(", "));
          }}
        />
      </HelpArea>
    </section>
  );
}

/** Settings → Library: watched folders, scanning, artwork, scan report. */
export function LibrarySettings() {
  const folders = useSettingsStore((s) => s.config?.library.watched_folders ?? []);
  const scanning = useLibraryStore((s) => s.scanning);
  const [log, setLog] = useState<ScanLogEntry[] | null>(null);
  const [logError, setLogError] = useState<string | null>(null);
  const [confirmForce, setConfirmForce] = useState(false);

  const showLog = async () => {
    try {
      setLog(await api.library.getScanLog());
      setLogError(null);
    } catch (e) {
      setLogError(errorMessage(e));
    }
  };

  return (
    <>
      <HelpArea topic={HELP.folders} className="settings-section">
        <h3>Watched folders</h3>
        <p className="settings-hint">
          Music files on disk are the source of truth. To remove a track, delete or move the file
          (picked up on rescan), or remove its folder here.
        </p>
        <ul className="folder-list">
          {folders.length === 0 && <li className="folder-empty">No folders yet.</li>}
          {folders.map((folder) => (
            <li key={folder}>
              <FolderIcon />
              <span className="folder-path" title={folder}>
                {folder}
              </span>
              <button className="button button--small" onClick={() => void removeFolder(folder)}>
                Remove
              </button>
            </li>
          ))}
        </ul>
        <div className="settings-actions">
          <button className="button button--primary" onClick={() => void addFolderViaDialog()}>
            Add folder…
          </button>
        </div>
      </HelpArea>

      <section className="settings-section">
        <h3>Scanning</h3>
        <div className="settings-actions">
          <HelpArea topic={HELP.rescan}>
            <button
              className="button"
              disabled={scanning || folders.length === 0}
              onClick={() => void rescanLibrary()}
            >
              {scanning ? "Scanning…" : "Rescan now"}
            </button>
          </HelpArea>
          <HelpArea topic={HELP.force}>
            <button
              className="button button--danger"
              title="Clear the library database and tag settings, then scan everything again"
              disabled={scanning || folders.length === 0}
              onClick={() => setConfirmForce(true)}
            >
              Force rescan…
            </button>
          </HelpArea>
        </div>
      </section>

      <ArtworkSettings />

      <HelpArea topic={HELP.report} className="settings-section">
        <h3>Last scan</h3>
        <ScanReportView />
        <div className="settings-actions">
          <button className="button" onClick={() => void showLog()}>
            Show session log
          </button>
        </div>
        {logError && <p className="settings-error">{logError}</p>}
        {log && (
          <div className="scan-log">
            {log.length === 0 ? (
              <p className="settings-hint">No problems reported.</p>
            ) : (
              <ul>
                {log
                  .slice(-300)
                  .reverse()
                  .map((entry, i) => (
                    <li key={`${entry.timestamp}-${i}`}>
                      <span className="scan-log-path">{entry.path}</span>
                      <span className="scan-log-message">{entry.message}</span>
                    </li>
                  ))}
              </ul>
            )}
          </div>
        )}
      </HelpArea>

      {confirmForce && <ForceRescanDialog onClose={() => setConfirmForce(false)} />}
    </>
  );
}
