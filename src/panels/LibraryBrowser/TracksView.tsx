import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type DragEvent,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { FavoriteStar } from "../../components/FavoriteStar";
import { PlayIcon } from "../../components/Icons";
import { useTagValues } from "../../hooks/useLibrary";
import {
  DEFAULT_COLUMNS,
  isSortableField,
  moveColumn,
  resetColumns,
  resizeColumn,
  sortTracksBy,
  toggleColumn,
} from "../../hooks/useLibraryDisplay";
import { useLibraryStore } from "../../store/libraryStore";
import { usePlaybackStore } from "../../store/playbackStore";
import { useSettingsStore } from "../../store/settingsStore";
import { useUiStore, type ContextMenuItem } from "../../store/uiStore";
import type { ColumnConfig, SortDir, TagName, TrackSummary } from "../../types";
import {
  FAVORITE_FIELD,
  NON_TAG_FIELDS,
  SUMMARY_TAG_VALUES,
  fieldHeader,
  fieldLabel,
  fieldText,
  isRightAligned,
  isTagField,
  type TagValues,
} from "../../utils/fields";
import { cx } from "../../utils/format";
import { handleListKey, useRevealScroll, useTrackHandlers, type TrackHandlers } from "./trackActions";
import type { LibraryViewProps } from "./libraryViews";

export const ROW_HEIGHT = 24;
/** Horizontal padding of the header and rows (left + right). */
export const ROW_PADDING = 8;
/** Drag-and-drop type for reordering columns. */
const DND_COLUMN = "application/x-pulsar-column";

/** Offered as checkboxes in the header's context menu (tags only if the library has them). */
const MENU_FIELDS = [
  "Title",
  "Artist",
  "Album",
  "Album Artist",
  "Track Number",
  "Disc Number",
  "Year",
  "Genre",
  "Composer",
  "Grouping",
  ...NON_TAG_FIELDS,
];

const TrackRow = memo(function TrackRow({
  track,
  columns,
  tagValues,
  selected,
  playing,
  style,
  handlers,
}: {
  track: TrackSummary;
  columns: ColumnConfig[];
  tagValues: TagValues;
  selected: boolean;
  playing: boolean;
  style: CSSProperties;
  handlers: TrackHandlers;
}) {
  return (
    <div
      className={cx("track-row", selected && "is-selected", playing && "is-playing")}
      style={style}
      role="row"
      aria-selected={selected}
      draggable
      onClick={(e) => handlers.onTrackClick(e, track.id)}
      onDoubleClick={() => handlers.onTrackDoubleClick(track.id)}
      onContextMenu={(e) => handlers.onTrackContextMenu(e, track.id)}
      onDragStart={(e) => handlers.onTrackDragStart(e, track.id)}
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
          {c.field === FAVORITE_FIELD ? (
            <FavoriteStar track={track} />
          ) : (
            fieldText(c.field, track, tagValues)
          )}
        </span>
      ))}
    </div>
  );
});

function headerMenu(field: string, columns: ColumnConfig[], tagNames: TagName[]): ContextMenuItem[] {
  const shown = new Set(columns.map((c) => c.field));
  const inLibrary = (f: string) =>
    f in SUMMARY_TAG_VALUES || tagNames.some((t) => t.name === f && t.inLibrary);
  const fields = MENU_FIELDS.filter((f) => !isTagField(f) || inLibrary(f) || shown.has(f));
  // Columns added in the editor that the short list doesn't name.
  for (const c of columns) if (!fields.includes(c.field)) fields.push(c.field);
  const items: ContextMenuItem[] = [];
  if (columns.length > 1) {
    items.push({ label: `Hide "${fieldLabel(field)}"`, action: () => toggleColumn(field) });
  }
  fields.forEach((f, i) => {
    items.push({
      label: fieldLabel(f),
      checked: shown.has(f),
      // The last column can't be hidden.
      disabled: shown.has(f) && columns.length === 1,
      separator: i === 0 && items.length > 0,
      action: () => toggleColumn(f),
    });
  });
  items.push(
    {
      label: "Edit columns…",
      separator: true,
      action: () => useUiStore.getState().openSettings("library-views"),
    },
    { label: "Reset columns to default", action: resetColumns },
  );
  return items;
}

export interface HeaderRowProps {
  columns: ColumnConfig[];
  totalWidth: number;
  innerRef: RefObject<HTMLDivElement | null>;
  /** Column shown as sorted ("" = none). */
  sortField: string;
  sortDir: SortDir;
  onSort: (field: string) => void;
}

/**
 * Column header: click to sort, drag to reorder, drag the right edge to
 * resize, right-click for columns. Shared by the Tracks view and playlists
 * (both use the Tracks view's column settings).
 */
export function HeaderRow({ columns, totalWidth, innerRef, sortField, sortDir, onSort }: HeaderRowProps) {
  const tagNames = useLibraryStore((s) => s.tagNames);
  const [dropAt, setDropAt] = useState<number | null>(null);
  const resize = useRef<{ field: string; x: number; width: number } | null>(null);
  const justResized = useRef(false);

  const onResizeDown = (e: PointerEvent<HTMLSpanElement>, c: ColumnConfig) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    resize.current = { field: c.field, x: e.clientX, width: c.width };
    document.body.classList.add("is-resizing");
  };
  const onResizeMove = (e: PointerEvent<HTMLSpanElement>) => {
    const r = resize.current;
    if (r) resizeColumn(r.field, r.width + e.clientX - r.x);
  };
  const onResizeEnd = () => {
    if (!resize.current) return;
    resize.current = null;
    justResized.current = true;
    document.body.classList.remove("is-resizing");
    // The click that ends a resize must not also sort.
    window.setTimeout(() => (justResized.current = false), 0);
  };

  const dropIndex = (e: DragEvent<HTMLElement>, i: number) => {
    const rect = e.currentTarget.getBoundingClientRect();
    return e.clientX < rect.left + rect.width / 2 ? i : i + 1;
  };

  return (
    <div className="tracklist-header" ref={innerRef}>
      <div className="tracklist-header-inner" role="row" style={{ width: totalWidth }}>
        {columns.map((c, i) => {
          const sortable = isSortableField(c.field, tagNames);
          const sorted = sortField === c.field;
          return (
            <div
              key={c.field}
              role="columnheader"
              aria-sort={sorted ? (sortDir === "asc" ? "ascending" : "descending") : undefined}
              className={cx(
                "cell",
                "th",
                isRightAligned(c.field) && "cell--right",
                sorted && "is-sorted",
                sortable && "is-sortable",
                dropAt === i && "drop-before",
                dropAt === i + 1 && i === columns.length - 1 && "drop-after",
              )}
              title={
                sortable
                  ? `Sort by ${fieldLabel(c.field)}`
                  : `Sorting by ${fieldLabel(c.field)} is turned off in Settings › Library › Tags`
              }
              draggable
              onClick={() => {
                if (!justResized.current && sortable) onSort(c.field);
              }}
              onContextMenu={(e: MouseEvent) => {
                e.preventDefault();
                useUiStore.getState().openContextMenu({
                  x: e.clientX,
                  y: e.clientY,
                  items: headerMenu(c.field, columns, tagNames),
                });
              }}
              onDragStart={(e) => {
                e.dataTransfer.setData(DND_COLUMN, c.field);
                e.dataTransfer.effectAllowed = "move";
              }}
              onDragOver={(e) => {
                if (!e.dataTransfer.types.includes(DND_COLUMN)) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = "move";
                setDropAt(dropIndex(e, i));
              }}
              onDragLeave={() => setDropAt(null)}
              onDrop={(e) => {
                const field = e.dataTransfer.getData(DND_COLUMN);
                setDropAt(null);
                if (field) {
                  e.preventDefault();
                  moveColumn(field, dropIndex(e, i));
                }
              }}
              onDragEnd={() => setDropAt(null)}
            >
              <span className="th-label">{fieldHeader(c.field)}</span>
              {sorted && <span className="sort-arrow">{sortDir === "asc" ? "▲" : "▼"}</span>}
              <span
                className="th-resize"
                aria-hidden="true"
                onMouseDown={(e) => {
                  // Don't start a column drag from the resize handle.
                  e.preventDefault();
                  e.stopPropagation();
                }}
                onClick={(e) => e.stopPropagation()}
                onPointerDown={(e) => onResizeDown(e, c)}
                onPointerMove={onResizeMove}
                onPointerUp={onResizeEnd}
                onPointerCancel={onResizeEnd}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** Flat, spreadsheet-like track list with user-defined columns. */
export function TracksView({ view, empty }: LibraryViewProps) {
  const columns = useSettingsStore((s) => s.config?.ui.tracks_view.columns ?? DEFAULT_COLUMNS);
  const sortField = useSettingsStore((s) => s.config?.ui.tracks_view.sort_field ?? "");
  const sortDir = useSettingsStore((s) => s.config?.ui.tracks_view.sort_dir ?? "asc");
  const fields = useMemo(() => columns.map((c) => c.field), [columns]);
  const tagValues = useTagValues(fields);
  const selection = useLibraryStore((s) => s.selection);
  const nowPlayingId = usePlaybackStore((s) => s.snapshot.trackId);
  const { tracks } = view;

  const viewRef = useRef(view);
  viewRef.current = view;
  const handlers = useTrackHandlers(viewRef);

  const totalWidth = columns.reduce((sum, c) => sum + c.width, 0) + ROW_PADDING;
  const style = {
    "--track-columns": columns.map((c) => `${c.width}px`).join(" "),
  } as CSSProperties;

  const parentRef = useRef<HTMLDivElement>(null);
  const headerRef = useRef<HTMLDivElement>(null);
  const getItemKey = useCallback((i: number) => tracks[i]?.id ?? i, [tracks]);
  const virtualizer = useVirtualizer({
    count: tracks.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ROW_HEIGHT,
    getItemKey,
    overscan: 20,
  });

  // Keep the header aligned with the horizontally scrolled rows.
  const syncHeader = () => {
    if (headerRef.current && parentRef.current) {
      headerRef.current.scrollLeft = parentRef.current.scrollLeft;
    }
  };
  useEffect(syncHeader, [totalWidth]);

  const scrollToTrack = (id: number) => {
    const i = view.orderIndex.get(id);
    if (i !== undefined) virtualizer.scrollToIndex(i, { align: "auto" });
  };
  useRevealScroll((id) => {
    const i = view.orderIndex.get(id);
    if (i !== undefined) virtualizer.scrollToIndex(i, { align: "center" });
  });

  return (
    <div className="tracks-view" style={style}>
      <HeaderRow
        columns={columns}
        totalWidth={totalWidth}
        innerRef={headerRef}
        sortField={sortField}
        sortDir={sortDir}
        onSort={sortTracksBy}
      />
      {empty ?? (
        <div
          ref={parentRef}
          className="tracklist-body tracklist-body--hscroll"
          tabIndex={0}
          role="grid"
          aria-rowcount={tracks.length}
          onScroll={syncHeader}
          onKeyDown={(e) => handleListKey(e, viewRef.current, scrollToTrack)}
        >
          <div
            style={{ height: virtualizer.getTotalSize(), width: totalWidth, position: "relative" }}
          >
            {virtualizer.getVirtualItems().map((vi) => {
              const track = tracks[vi.index];
              return (
                <TrackRow
                  key={vi.key}
                  track={track}
                  columns={columns}
                  tagValues={tagValues}
                  selected={selection.has(track.id)}
                  playing={track.id === nowPlayingId}
                  style={{ height: vi.size, transform: `translateY(${vi.start}px)` }}
                  handlers={handlers}
                />
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
