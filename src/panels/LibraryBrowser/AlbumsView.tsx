import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type DragEvent,
  type MouseEvent,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArtImage } from "../../components/ArtImage";
import { FavoriteStar } from "../../components/FavoriteStar";
import { PlayIcon } from "../../components/Icons";
import { useFavoritesOn } from "../../hooks/useFavorites";
import { useTagValues, type AlbumBlock, type DiscHeader } from "../../hooks/useLibrary";
import { DEFAULT_ALBUMS_VIEW } from "../../hooks/useLibraryDisplay";
import { useLibraryStore } from "../../store/libraryStore";
import { usePlaybackStore } from "../../store/playbackStore";
import { useSettingsStore } from "../../store/settingsStore";
import type { AlbumsViewConfig, TrackSummary } from "../../types";
import { fieldText, type TagValues } from "../../utils/fields";
import { cx, formatDuration, trackLabel } from "../../utils/format";
import { handleListKey, useRevealScroll, useTrackHandlers, type TrackHandlers } from "./trackActions";
import type { LibraryViewProps } from "./libraryViews";

// Block geometry in px. Heights are computed exactly (not measured) so the
// virtualizer can place 10k+ album blocks without rendering them.
const ART_SIZE = 120;
const PAD_X = 12;
const PAD_Y = 12;
const ART_GAP = 16;
const HEADER_HEIGHT = 44;
const ENTRY_HEIGHT = 22;
const COLUMN_GAP = 16;
/** A track column narrower than this is not worth splitting into. */
const MIN_COLUMN_WIDTH = 220;

interface Layout {
  columns: number;
  showArt: boolean;
}

function computeLayout(width: number, maxColumns: number): Layout {
  const inner = width - 2 * PAD_X;
  const showArt = inner - ART_SIZE - ART_GAP >= MIN_COLUMN_WIDTH;
  const avail = showArt ? inner - ART_SIZE - ART_GAP : inner;
  const fit = Math.floor((avail + COLUMN_GAP) / (MIN_COLUMN_WIDTH + COLUMN_GAP));
  return { columns: Math.max(1, Math.min(maxColumns, fit)), showArt };
}

/** One cell of a block's track grid: a track entry, a disc header, or a gap. */
type Cell = { track: TrackSummary } | { disc: DiscHeader } | null;

/** A block's track grid: cells in column order (top to bottom, then the next column). */
interface Grid {
  cells: Cell[];
  rows: number;
}

/**
 * Lay out a block's entries in `columns` newspaper columns. Multi-disc albums
 * get a header row above each disc; a header never ends a column (a gap moves
 * it to the top of the next one).
 */
function gridOf(block: AlbumBlock, columns: number): Grid {
  const n = block.tracks.length;
  if (!block.discs) {
    return { cells: block.tracks.map((track) => ({ track })), rows: Math.max(1, Math.ceil(n / columns)) };
  }
  const discs = block.discs;
  let rows = Math.ceil((n + discs.length) / columns);
  for (;;) {
    const cells: Cell[] = [];
    for (const disc of discs) {
      if (cells.length % rows === rows - 1 && rows > 1) cells.push(null);
      cells.push({ disc });
      for (let i = disc.start; i < disc.end; i++) cells.push({ track: block.tracks[i] });
    }
    if (cells.length <= rows * columns) return { cells, rows };
    rows += 1;
  }
}

function blockHeight(grid: Grid, layout: Layout): number {
  const content = HEADER_HEIGHT + grid.rows * ENTRY_HEIGHT;
  return 2 * PAD_Y + Math.max(layout.showArt ? ART_SIZE : 0, content);
}

function joinFields(fields: string[], t: TrackSummary, tagValues: TagValues): string {
  return fields
    .map((f) => fieldText(f, t, tagValues))
    .filter(Boolean)
    .join(" · ");
}

const Entry = memo(function Entry({
  track,
  wideNumbers,
  format,
  showStars,
  tagValues,
  selected,
  playing,
  handlers,
}: {
  track: TrackSummary;
  wideNumbers: boolean;
  format: AlbumsViewConfig;
  showStars: boolean;
  tagValues: TagValues;
  selected: boolean;
  playing: boolean;
  handlers: TrackHandlers;
}) {
  const main = joinFields(format.main_fields, track, tagValues);
  const secondary = joinFields(format.secondary_fields, track, tagValues);
  const right = joinFields(format.right_fields, track, tagValues);
  return (
    <div
      className={cx("album-entry", selected && "is-selected", playing && "is-playing")}
      role="row"
      aria-selected={selected}
      title={[main, secondary].filter(Boolean).join(" — ")}
      draggable
      onClick={(e) => handlers.onTrackClick(e, track.id)}
      onDoubleClick={() => handlers.onTrackDoubleClick(track.id)}
      onContextMenu={(e) => handlers.onTrackContextMenu(e, track.id)}
      onDragStart={(e) => handlers.onTrackDragStart(e, track.id)}
    >
      {showStars && <FavoriteStar track={track} />}
      {format.show_track_number && (
        <span className={cx("entry-num", wideNumbers && "entry-num--wide")}>{trackLabel(track)}</span>
      )}
      <span className="entry-text">
        {playing && <PlayIcon className="playing-icon" />}
        <span className="entry-main">{main}</span>
        {secondary && <span className="entry-secondary">{secondary}</span>}
      </span>
      {right && <span className="entry-right">{right}</span>}
    </div>
  );
});

/** A disc's header row: clicking selects the disc's tracks, double-click plays them. */
function DiscRow({ block, disc, handlers }: { block: AlbumBlock; disc: DiscHeader; handlers: TrackHandlers }) {
  const ids = useMemo(
    () => block.tracks.slice(disc.start, disc.end).map((t) => t.id),
    [block, disc],
  );
  return (
    <div
      className="album-disc"
      role="row"
      title={disc.label}
      draggable
      onClick={(e) => handlers.onGroupClick(e, ids)}
      onDoubleClick={() => handlers.onGroupDoubleClick(ids)}
      onContextMenu={(e) => handlers.onGroupContextMenu(e, ids)}
      onDragStart={(e) => handlers.onGroupDragStart(e, ids)}
    >
      {disc.label}
    </div>
  );
}

const Block = memo(function Block({
  block,
  grid,
  layout,
  format,
  showStars,
  tagValues,
  selection,
  nowPlayingId,
  style,
  handlers,
}: {
  block: AlbumBlock;
  grid: Grid;
  layout: Layout;
  format: AlbumsViewConfig;
  showStars: boolean;
  tagValues: TagValues;
  selection: Set<number>;
  nowPlayingId: number | null;
  style: CSSProperties;
  handlers: TrackHandlers;
}) {
  const ids = useMemo(() => block.tracks.map((t) => t.id), [block]);
  const n = block.tracks.length;
  const headerProps = {
    draggable: true,
    onClick: (e: MouseEvent) => handlers.onGroupClick(e, ids),
    onDoubleClick: () => handlers.onGroupDoubleClick(ids),
    onContextMenu: (e: MouseEvent) => handlers.onGroupContextMenu(e, ids),
    onDragStart: (e: DragEvent) => handlers.onGroupDragStart(e, ids),
  };
  return (
    <div className="album-block" style={style} role="rowgroup">
      {layout.showArt && (
        // The album's artwork is its first track's (disc/track order).
        <div className="album-art-slot" {...headerProps}>
          <ArtImage name={block.tracks[0]?.art} className="album-art" />
        </div>
      )}
      <div className="album-content">
        <div className="album-header" title={`${block.album} — ${block.artist}`} {...headerProps}>
          <span className="album-title">{block.album}</span>
          <span className="album-meta">
            {block.artist}
            {block.year && ` · ${block.year}`}
            {` · ${n} ${n === 1 ? "track" : "tracks"}`}
            {block.durationMs > 0 && ` · ${formatDuration(block.durationMs)}`}
          </span>
        </div>
        <div
          className="album-tracks"
          style={{
            gridTemplateColumns: `repeat(${layout.columns}, minmax(0, 1fr))`,
            gridTemplateRows: `repeat(${grid.rows}, ${ENTRY_HEIGHT}px)`,
          }}
        >
          {grid.cells.map((cell, i) =>
            cell === null ? (
              <div key={`gap-${i}`} aria-hidden="true" />
            ) : "disc" in cell ? (
              <DiscRow key={`disc-${cell.disc.start}`} block={block} disc={cell.disc} handlers={handlers} />
            ) : (
              <Entry
                key={cell.track.id}
                track={cell.track}
                wideNumbers={block.wideNumbers}
                format={format}
                showStars={showStars}
                tagValues={tagValues}
                selected={selection.has(cell.track.id)}
                playing={cell.track.id === nowPlayingId}
                handlers={handlers}
              />
            ),
          )}
        </div>
      </div>
    </div>
  );
});

/**
 * Albums view: one block per album (artwork slot, header, tracks flowing into
 * as many columns as the panel width allows, up to the configured maximum).
 */
export function AlbumsView({ view, empty }: LibraryViewProps) {
  const format = useSettingsStore((s) => s.config?.ui.albums_view ?? DEFAULT_ALBUMS_VIEW);
  const fields = useMemo(
    () => [...format.main_fields, ...format.secondary_fields, ...format.right_fields],
    [format],
  );
  const tagValues = useTagValues(fields);
  const showStars = useFavoritesOn() && format.show_favorites;
  const selection = useLibraryStore((s) => s.selection);
  const nowPlayingId = usePlaybackStore((s) => s.snapshot.trackId);
  const albums = useMemo(() => view.albums ?? [], [view]);

  const viewRef = useRef(view);
  viewRef.current = view;
  const handlers = useTrackHandlers(viewRef);

  const parentRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = parentRef.current;
    if (!el) return;
    setWidth(el.clientWidth);
    const observer = new ResizeObserver(() => setWidth(el.clientWidth));
    observer.observe(el);
    return () => observer.disconnect();
  }, [empty === null]);

  const layout = useMemo(
    () => computeLayout(width, format.max_columns),
    [width, format.max_columns],
  );
  const grids = useMemo(() => albums.map((b) => gridOf(b, layout.columns)), [albums, layout.columns]);
  const heights = useMemo(() => grids.map((g) => blockHeight(g, layout)), [grids, layout]);
  const starts = useMemo(() => {
    const out: number[] = [];
    let y = 0;
    for (const h of heights) {
      out.push(y);
      y += h;
    }
    return out;
  }, [heights]);
  /** Track id → [block index, cell index within the block's grid]. */
  const positions = useMemo(() => {
    const map = new Map<number, [number, number]>();
    grids.forEach((g, bi) =>
      g.cells.forEach((c, i) => {
        if (c && "track" in c) map.set(c.track.id, [bi, i]);
      }),
    );
    return map;
  }, [grids]);

  const getItemKey = useCallback((i: number) => albums[i]?.key ?? i, [albums]);
  const estimateSize = useCallback((i: number) => heights[i] ?? ENTRY_HEIGHT, [heights]);
  const virtualizer = useVirtualizer({
    count: albums.length,
    getScrollElement: () => parentRef.current,
    estimateSize,
    getItemKey,
    overscan: 4,
  });
  useEffect(() => {
    virtualizer.measure();
  }, [heights, virtualizer]);

  /** Scroll just enough to show a track's entry (keyboard navigation). */
  const scrollToTrack = (id: number) => {
    const el = parentRef.current;
    const pos = positions.get(id);
    if (!el || !pos) return;
    const [bi, i] = pos;
    const rows = grids[bi].rows;
    const top = starts[bi] + PAD_Y + HEADER_HEIGHT + (i % rows) * ENTRY_HEIGHT;
    // Reaching the top of a column brings the album header into view as well.
    const upper = i % rows === 0 ? starts[bi] : top - PAD_Y;
    if (upper < el.scrollTop) el.scrollTop = upper;
    else if (top + ENTRY_HEIGHT > el.scrollTop + el.clientHeight) {
      el.scrollTop = top + ENTRY_HEIGHT - el.clientHeight + PAD_Y;
    }
  };
  useRevealScroll(scrollToTrack);

  if (empty) return <div className="albums-view">{empty}</div>;

  return (
    <div className="albums-view">
      <div
        ref={parentRef}
        className="tracklist-body"
        tabIndex={0}
        role="grid"
        aria-rowcount={view.orderedIds.length}
        onKeyDown={(e) => handleListKey(e, viewRef.current, scrollToTrack)}
      >
        <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
          {width > 0 &&
            virtualizer.getVirtualItems().map((vi) => (
              <Block
                key={vi.key}
                block={albums[vi.index]}
                grid={grids[vi.index]}
                layout={layout}
                format={format}
                showStars={showStars}
                tagValues={tagValues}
                selection={selection}
                nowPlayingId={nowPlayingId}
                style={{ height: vi.size, transform: `translateY(${vi.start}px)` }}
                handlers={handlers}
              />
            ))}
        </div>
      </div>
    </div>
  );
}
