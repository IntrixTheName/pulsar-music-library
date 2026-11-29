import { useEffect, useRef, type ReactNode } from "react";
import { CloseIcon, FolderIcon, SearchIcon } from "../../components/Icons";
import { rescanLibrary, useVisibleTracks, type VisibleTracks } from "../../hooks/useLibrary";
import { changeLibraryView } from "../../hooks/useLibraryDisplay";
import { addFolderViaDialog } from "../../hooks/useSettings";
import { useLibraryStore } from "../../store/libraryStore";
import { useSettingsStore } from "../../store/settingsStore";
import { useUiStore } from "../../store/uiStore";
import { formatCount } from "../../utils/format";
import { LIBRARY_VIEWS } from "./libraryViews";

// ---------------------------------------------------------------------------
// Empty states
// ---------------------------------------------------------------------------

function EmptyState({ children }: { children: ReactNode }) {
  return <div className="empty-state">{children}</div>;
}

function LibraryEmptyState({ view }: { view: VisibleTracks }) {
  const dbProblem = useLibraryStore((s) => s.dbProblem);
  const loaded = useLibraryStore((s) => s.loaded);
  const scanning = useLibraryStore((s) => s.scanning);
  const total = useLibraryStore((s) => s.tracks.length);
  const folderCount = useSettingsStore((s) => s.config?.library.watched_folders.length ?? 0);

  if (dbProblem) {
    return <EmptyState>The library database is unavailable.</EmptyState>;
  }
  if (folderCount === 0) {
    return (
      <EmptyState>
        <p className="empty-title">Add your music folder to get started</p>
        <p>Pulsar scans the folder (and its subfolders) for MP3, M4A/AAC, FLAC, OGG and OPUS files.</p>
        <button className="button button--primary" onClick={() => void addFolderViaDialog()}>
          <FolderIcon /> Add music folder…
        </button>
      </EmptyState>
    );
  }
  if (!loaded) return <EmptyState>Loading library…</EmptyState>;
  if (total === 0) {
    return scanning ? (
      <EmptyState>Scanning your library…</EmptyState>
    ) : (
      <EmptyState>
        <p>No supported audio files were found in your watched folders.</p>
        <button className="button" onClick={() => void rescanLibrary()}>
          Rescan
        </button>
      </EmptyState>
    );
  }
  if (view.tracks.length === 0) return <EmptyState>No tracks match the current filter.</EmptyState>;
  return null;
}

// ---------------------------------------------------------------------------
// Main panel
// ---------------------------------------------------------------------------

/** Library main panel: search box, View picker, and the active view's list. */
export function TrackList() {
  const view = useVisibleTracks();
  const libraryView = useSettingsStore((s) => s.config?.ui.library_view ?? "albums");
  const active = LIBRARY_VIEWS.find((v) => v.id === libraryView) ?? LIBRARY_VIEWS[0];
  const { Toolbar, Body } = active;

  const search = useLibraryStore((s) => s.search);
  const setSearch = useLibraryStore((s) => s.setSearch);
  const selectionSize = useLibraryStore((s) => s.selection.size);
  const searchFocusToken = useUiStore((s) => s.searchFocusToken);

  // Focus on Ctrl+F requests made after this panel mounted.
  const searchRef = useRef<HTMLInputElement>(null);
  const handledToken = useRef(searchFocusToken);
  useEffect(() => {
    if (searchFocusToken !== handledToken.current) {
      handledToken.current = searchFocusToken;
      searchRef.current?.focus();
      searchRef.current?.select();
    }
  }, [searchFocusToken]);

  const empty = view.tracks.length === 0 ? <LibraryEmptyState view={view} /> : null;

  return (
    <div className="tracklist">
      <div className="toolbar">
        <div className="search-box">
          <SearchIcon />
          <input
            ref={searchRef}
            type="search"
            value={search}
            placeholder="Search title, artist, album (Ctrl+F)"
            spellCheck={false}
            onChange={(e) => setSearch(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                setSearch("");
                e.currentTarget.blur();
              }
            }}
          />
          {search && (
            <button className="search-clear" aria-label="Clear search" onClick={() => setSearch("")}>
              <CloseIcon />
            </button>
          )}
        </div>

        <label className="toolbar-select">
          <span>View</span>
          <select value={active.id} onChange={(e) => void changeLibraryView(e.currentTarget.value)}>
            {LIBRARY_VIEWS.map((v) => (
              <option key={v.id} value={v.id}>
                {v.label}
              </option>
            ))}
          </select>
        </label>

        {Toolbar && <Toolbar />}

        <span className="toolbar-count">
          {formatCount(view.orderedIds.length)} tracks
          {selectionSize > 1 && ` · ${formatCount(selectionSize)} selected`}
        </span>
      </div>

      <Body view={view} empty={empty} />
    </div>
  );
}
