// Playlists main panel: the open playlist as a track list. It uses the Tracks
// view's columns (Settings → Library → Library Views); the right panel is the
// play queue.
//
// Manual playlists can be reordered by dragging rows or clicking a column
// header, and rows can be removed; these changes collect in a draft until
// "Save" writes the file once ("Revert" drops them).

import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { FavoriteStar } from "../../components/FavoriteStar";
import { AutoPlaylistIcon, PlayIcon, PlaylistIcon, PlusIcon, RefreshIcon } from "../../components/Icons";
import { favoriteMenuItems } from "../../hooks/useFavorites";
import { enqueueNext, enqueueTracks, useTagValues } from "../../hooks/useLibrary";
import { DEFAULT_COLUMNS } from "../../hooks/useLibraryDisplay";
import {
  insertTracks,
  moveRows,
  playRows,
  refreshAuto,
  removeRows,
  revertDraft,
  rowTrackIds,
  saveDraft,
  sortPlaylistBy,
  sortRows,
  useRowStats,
} from "../../hooks/usePlaylists";
import { useLibraryStore } from "../../store/libraryStore";
import { usePlaybackStore } from "../../store/playbackStore";
import { usePlaylistStore, type PlaylistRow } from "../../store/playlistStore";
import { useSettingsStore } from "../../store/settingsStore";
import { useUiStore } from "../../store/uiStore";
import type { ColumnConfig, TrackSummary } from "../../types";
import { DND_PLAYLIST_ROWS, DND_TRACKS, hasType, readIds } from "../../utils/dnd";
import { FAVORITE_FIELD, fieldText, isRightAligned, type TagValues } from "../../utils/fields";
import { cx, fileStem, formatCount, formatDuration } from "../../utils/format";
import { HeaderRow, ROW_HEIGHT, ROW_PADDING } from "../LibraryBrowser/TracksView";
import { trackMenuContributions } from "../menuContributions";

/** Text of a cell; a missing file shows its file name as Title and its path as Path. */
function cellText(field: string, row: PlaylistRow, track: TrackSummary | undefined, tv: TagValues): string {
  if (track) return fieldText(field, track, tv);
  if (field === "Title") return fileStem(row.path);
  if (field === "<Path>") return row.path;
  if (field === "<File Name>") return row.path.split(/[\\/]/).pop() ?? row.path;
  return "";
}

const Row = memo(function Row({
  row,
  index,
  track,
  columns,
  tagValues,
  selected,
  playing,
  draggable,
  onClick,
  onDoubleClick,
  onContextMenu,
  onDragStart,
}: {
  row: PlaylistRow;
  index: number;
  track: TrackSummary | undefined;
  columns: ColumnConfig[];
  tagValues: TagValues;
  selected: boolean;
  playing: boolean;
  draggable: boolean;
  onClick: (e: MouseEvent, key: string) => void;
  onDoubleClick: (key: string) => void;
  onContextMenu: (e: MouseEvent, key: string) => void;
  onDragStart: (e: DragEvent, key: string) => void;
}) {
  const missing = !track;
  return (
    <div
      className={cx(
        "track-row",
        selected && "is-selected",
        playing && "is-playing",
        missing && "is-missing",
      )}
      style={{ height: ROW_HEIGHT, transform: `translateY(${index * ROW_HEIGHT}px)` }}
      role="row"
      aria-selected={selected}
      title={missing ? `Not in the library: ${row.path}` : undefined}
      draggable={draggable}
      onClick={(e) => onClick(e, row.key)}
      onDoubleClick={() => onDoubleClick(row.key)}
      onContextMenu={(e) => onContextMenu(e, row.key)}
      onDragStart={(e) => onDragStart(e, row.key)}
    >
      {columns.map((c) => (
        <span
          key={c.field}
          className={cx(
            "cell",
            c.field === "Title" ? "col-title" : "col-muted",
            isRightAligned(c.field) && "cell--right",
            c.field === "<Format>" && "col-format",
            c.field === FAVORITE_FIELD && "cell--star",
          )}
          role="gridcell"
        >
          {c.field === "Title" && playing && <PlayIcon className="playing-icon" />}
          {c.field === FAVORITE_FIELD && track ? (
            <FavoriteStar track={track} />
          ) : (
            cellText(c.field, row, track, tagValues)
          )}
        </span>
      ))}
    </div>
  );
});

function EmptyState() {
  const tree = usePlaylistStore((s) => s.tree);
  const openDialog = usePlaylistStore((s) => s.openDialog);
  const hasAny = (tree?.nodes.length ?? 0) > 0;
  return (
    <div className="empty-state">
      <p className="empty-title">{hasAny ? "Select a playlist" : "No playlists yet"}</p>
      <p>
        Manual playlists are lists you build yourself; auto-playlists fill themselves from rules or
        an SQL query.
      </p>
      <div className="empty-actions">
        <button
          className="button button--primary"
          onClick={() => openDialog({ kind: "manual-create", folder: "", trackIds: [] })}
        >
          <PlusIcon /> New playlist…
        </button>
        <button className="button" onClick={() => openDialog({ kind: "auto-create", folder: "" })}>
          <AutoPlaylistIcon /> New auto-playlist…
        </button>
      </div>
    </div>
  );
}

function formatRefreshed(unix: number | null): string {
  if (!unix) return "";
  return new Date(unix * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

/** Main panel of the Playlists module. */
export function PlaylistMain() {
  const selectedId = usePlaylistStore((s) => s.selectedId);
  const detail = usePlaylistStore((s) => s.detail);
  const loading = usePlaylistStore((s) => s.loading);
  const detailError = usePlaylistStore((s) => s.detailError);
  const savedRows = usePlaylistStore((s) => s.rows);
  const draft = usePlaylistStore((s) => (s.selectedId !== null ? s.drafts.get(s.selectedId) : undefined));
  const viewSort = usePlaylistStore((s) => s.viewSort);
  const selection = usePlaylistStore((s) => s.selection);
  const openDialog = usePlaylistStore((s) => s.openDialog);

  const columns = useSettingsStore((s) => s.config?.ui.tracks_view.columns ?? DEFAULT_COLUMNS);
  const fields = useMemo(() => columns.map((c) => c.field), [columns]);
  const tagValues = useTagValues(fields);
  const byId = useLibraryStore((s) => s.byId);
  const nowPlayingId = usePlaybackStore((s) => s.snapshot.trackId);

  const isManual = detail?.kind === "manual";
  const baseRows = draft?.rows ?? savedRows;

  // Auto-playlists: optional column sort of the displayed result.
  const [sortedView, setSortedView] = useState<PlaylistRow[] | null>(null);
  useEffect(() => {
    let cancelled = false;
    if (isManual || !viewSort) {
      setSortedView(null);
      return;
    }
    void sortRows(savedRows, viewSort.field, viewSort.dir).then((r) => {
      if (!cancelled) setSortedView(r);
    });
    return () => {
      cancelled = true;
    };
  }, [isManual, viewSort, savedRows]);
  const rows = sortedView ?? baseRows;
  const stats = useRowStats(rows);

  const rowsRef = useRef(rows);
  rowsRef.current = rows;
  const indexOf = useMemo(() => new Map(rows.map((r, i) => [r.key, i])), [rows]);
  const indexRef = useRef(indexOf);
  indexRef.current = indexOf;

  const totalWidth = columns.reduce((sum, c) => sum + c.width, 0) + ROW_PADDING;
  const style = { "--track-columns": columns.map((c) => `${c.width}px`).join(" ") } as CSSProperties;

  const parentRef = useRef<HTMLDivElement>(null);
  const headerRef = useRef<HTMLDivElement>(null);
  const getItemKey = useCallback((i: number) => rows[i]?.key ?? i, [rows]);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ROW_HEIGHT,
    getItemKey,
    overscan: 20,
  });
  const syncHeader = () => {
    if (headerRef.current && parentRef.current) headerRef.current.scrollLeft = parentRef.current.scrollLeft;
  };
  useEffect(syncHeader, [totalWidth]);

  // ---- Selection & actions ------------------------------------------------

  const selectedRows = () => {
    const sel = usePlaylistStore.getState().selection;
    return rowsRef.current.filter((r) => sel.has(r.key));
  };

  const onClick = useCallback((e: MouseEvent, key: string) => {
    const { selection, anchorKey, setSelection } = usePlaylistStore.getState();
    const pos = indexRef.current.get(key) ?? 0;
    const anchorPos = anchorKey !== null ? indexRef.current.get(anchorKey) : undefined;
    if (e.shiftKey && anchorPos !== undefined) {
      const [lo, hi] = anchorPos < pos ? [anchorPos, pos] : [pos, anchorPos];
      const range = rowsRef.current.slice(lo, hi + 1).map((r) => r.key);
      setSelection(e.ctrlKey || e.metaKey ? [...selection, ...range] : range, anchorKey);
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(selection);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      setSelection(next, key);
    } else {
      setSelection([key], key);
    }
  }, []);

  const onDoubleClick = useCallback((key: string) => playRows(rowsRef.current, key), []);

  const ensureSelected = (key: string) => {
    if (!usePlaylistStore.getState().selection.has(key)) {
      usePlaylistStore.getState().setSelection([key], key);
    }
  };

  const onContextMenu = useCallback(
    (e: MouseEvent, key: string) => {
      e.preventDefault();
      ensureSelected(key);
      const picked = selectedRows();
      const ids = rowTrackIds(picked);
      const n = picked.length;
      const noun = n === 1 ? "track" : `${formatCount(n)} tracks`;
      useUiStore.getState().openContextMenu({
        x: e.clientX,
        y: e.clientY,
        items: [
          { label: `Play ${noun}`, disabled: ids.length === 0, action: () => playRows(picked) },
          { label: "Play next", disabled: ids.length === 0, action: () => enqueueNext(ids) },
          { label: "Add to queue", disabled: ids.length === 0, action: () => enqueueTracks(ids) },
          ...favoriteMenuItems(ids),
          ...(isManual
            ? [
                {
                  label: n === 1 ? "Remove from playlist" : `Remove ${formatCount(n)} tracks from playlist`,
                  separator: true,
                  action: () => removeRows(picked.map((r) => r.key)),
                },
              ]
            : []),
          ...trackMenuContributions({ trackIds: ids, source: `playlist:${selectedId}` }),
        ],
      });
    },
    [isManual, selectedId],
  );

  const onDragStart = useCallback(
    (e: DragEvent, key: string) => {
      ensureSelected(key);
      const picked = selectedRows();
      e.dataTransfer.setData(DND_TRACKS, JSON.stringify(rowTrackIds(picked)));
      if (isManual && !sortedView) {
        e.dataTransfer.setData(DND_PLAYLIST_ROWS, JSON.stringify(picked.map((r) => r.key)));
      }
      e.dataTransfer.setData("text/plain", `${picked.length} track(s)`);
      e.dataTransfer.effectAllowed = "copyMove";
    },
    [isManual, sortedView],
  );

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const { selection, anchorKey, setSelection } = usePlaylistStore.getState();
    const list = rowsRef.current;
    if (e.key === "Enter") {
      const first = list.find((r) => selection.has(r.key));
      if (first) playRows(list, first.key);
      e.preventDefault();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      setSelection(
        list.map((r) => r.key),
        list[0]?.key ?? null,
      );
      e.preventDefault();
    } else if ((e.key === "Delete" || e.key === "Backspace") && isManual && selection.size > 0) {
      removeRows([...selection]);
      e.preventDefault();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s" && draft) {
      void saveDraft();
      e.preventDefault();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (list.length === 0) return;
      e.preventDefault();
      const current = anchorKey !== null ? indexRef.current.get(anchorKey) : undefined;
      const delta = e.key === "ArrowDown" ? 1 : -1;
      const next = current === undefined ? 0 : Math.min(list.length - 1, Math.max(0, current + delta));
      const key = list[next].key;
      setSelection(e.shiftKey && current !== undefined ? [...selection, key] : [key], key);
      virtualizer.scrollToIndex(next, { align: "auto" });
    }
  };

  // ---- Dropping (reorder / insert library tracks) --------------------------

  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const dropIndexFor = (e: DragEvent): number => {
    const el = parentRef.current;
    if (!el) return rows.length;
    const rect = el.getBoundingClientRect();
    const y = e.clientY - rect.top + el.scrollTop;
    return Math.max(0, Math.min(rows.length, Math.round(y / ROW_HEIGHT)));
  };
  const canDrop = (e: DragEvent) =>
    isManual && !sortedView && (hasType(e, DND_PLAYLIST_ROWS) || hasType(e, DND_TRACKS));
  const onDragOver = (e: DragEvent<HTMLDivElement>) => {
    if (!canDrop(e)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = hasType(e, DND_PLAYLIST_ROWS) ? "move" : "copy";
    setDropIndex(dropIndexFor(e));
  };
  const onDrop = (e: DragEvent<HTMLDivElement>) => {
    if (!canDrop(e)) return;
    e.preventDefault();
    const at = dropIndexFor(e);
    setDropIndex(null);
    const raw = e.dataTransfer.getData(DND_PLAYLIST_ROWS);
    if (raw) {
      try {
        const keys: unknown = JSON.parse(raw);
        if (Array.isArray(keys)) moveRows(keys.map(String), at);
      } catch {
        /* not ours */
      }
      return;
    }
    const ids = readIds(e, DND_TRACKS);
    if (ids) insertTracks(ids, at);
  };

  if (selectedId === null) return <EmptyState />;

  const kindIcon = detail?.kind === "auto" ? <AutoPlaylistIcon /> : <PlaylistIcon />;
  const sortField = isManual ? (draft?.sortField ?? "") : (viewSort?.field ?? "");
  const sortDir = isManual ? (draft?.sortDir ?? "asc") : (viewSort?.dir ?? "asc");

  return (
    <div className="playlist-view tracks-view" style={style}>
      <div className="playlist-header">
        <div className="playlist-heading">
          <span className="playlist-kind-icon" aria-hidden="true">
            {kindIcon}
          </span>
          <div className="playlist-titles">
            <h2 className="playlist-title" title={detail?.title}>
              {detail?.title ?? (loading ? "Loading…" : "")}
            </h2>
            <div className="playlist-meta">
              {detail?.kind === "auto" ? "Auto-playlist" : "Playlist"}
              {" · "}
              {formatCount(stats.count)} {stats.count === 1 ? "track" : "tracks"}
              {stats.ms > 0 && ` · ${formatDuration(stats.ms)}`}
              {stats.missing > 0 && ` · ${formatCount(stats.missing)} not in library`}
              {detail?.kind === "auto" && detail.refreshedAt && ` · refreshed ${formatRefreshed(detail.refreshedAt)}`}
            </div>
            {detail?.description && <p className="playlist-description">{detail.description}</p>}
          </div>
        </div>
        <div className="playlist-actions">
          <button
            className="button button--primary"
            disabled={rowTrackIds(rows).length === 0}
            onClick={() => playRows(rows)}
          >
            <PlayIcon /> Play
          </button>
          {detail?.kind === "manual" && (
            <button className="button" onClick={() => openDialog({ kind: "manual-edit", id: detail.id })}>
              Edit…
            </button>
          )}
          {detail?.kind === "auto" && (
            <>
              <button className="button" onClick={() => openDialog({ kind: "auto-edit", id: detail.id })}>
                Edit rules…
              </button>
              <button className="button" title="Run the query again" onClick={() => void refreshAuto(detail.id)}>
                <RefreshIcon /> Refresh
              </button>
            </>
          )}
        </div>
      </div>

      {draft && (
        <div className="playlist-draft-bar" role="status">
          <span>
            Unsaved changes to the order or contents of this playlist
            {draft.sortField && " (sorted by a column)"}.
          </span>
          <button className="button button--small" onClick={revertDraft}>
            Revert
          </button>
          <button className="button button--small button--primary" onClick={() => void saveDraft()}>
            Save
          </button>
        </div>
      )}
      {detail?.error && (
        <div className="playlist-error" role="alert">
          The query failed: {detail.error}
        </div>
      )}
      {detailError && (
        <div className="playlist-error" role="alert">
          {detailError}
        </div>
      )}

      <HeaderRow
        columns={columns}
        totalWidth={totalWidth}
        innerRef={headerRef}
        sortField={sortField}
        sortDir={sortDir}
        onSort={(f) => void sortPlaylistBy(f)}
      />
      {rows.length === 0 && !loading ? (
        <div
          className="empty-state"
          onDragOver={onDragOver}
          onDragLeave={() => setDropIndex(null)}
          onDrop={onDrop}
        >
          {detail?.kind === "auto"
            ? "No tracks match this auto-playlist."
            : "This playlist is empty. Add tracks from the Library: right-click → Add to playlist, or drag them onto the playlist in the sidebar or here."}
        </div>
      ) : (
        <div
          ref={parentRef}
          className={cx("tracklist-body tracklist-body--hscroll", dropIndex !== null && "is-drop-target")}
          tabIndex={0}
          role="grid"
          aria-rowcount={rows.length}
          onScroll={syncHeader}
          onKeyDown={onKeyDown}
          onDragOver={onDragOver}
          onDragLeave={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropIndex(null);
          }}
          onDrop={onDrop}
        >
          <div style={{ height: virtualizer.getTotalSize(), width: totalWidth, position: "relative" }}>
            {virtualizer.getVirtualItems().map((vi) => {
              const row = rows[vi.index];
              const track = row.trackId !== null ? byId.get(row.trackId) : undefined;
              return (
                <Row
                  key={vi.key}
                  row={row}
                  index={vi.index}
                  track={track}
                  columns={columns}
                  tagValues={tagValues}
                  selected={selection.has(row.key)}
                  playing={row.trackId !== null && row.trackId === nowPlayingId}
                  draggable
                  onClick={onClick}
                  onDoubleClick={onDoubleClick}
                  onContextMenu={onContextMenu}
                  onDragStart={onDragStart}
                />
              );
            })}
            {dropIndex !== null && (
              <div
                className="drop-indicator"
                style={{ transform: `translateY(${dropIndex * ROW_HEIGHT - 1}px)` }}
              />
            )}
          </div>
        </div>
      )}
    </div>
  );
}

