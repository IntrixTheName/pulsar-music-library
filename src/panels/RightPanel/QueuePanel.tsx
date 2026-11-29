import { useEffect, useMemo, useRef, useState, type DragEvent, type KeyboardEvent, type MouseEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ClearListIcon, PlayIcon } from "../../components/Icons";
import { playback } from "../../hooks/usePlayback";
import { useLibraryStore } from "../../store/libraryStore";
import { usePlaybackStore } from "../../store/playbackStore";
import { useUiStore } from "../../store/uiStore";
import { DND_QUEUE, DND_TRACKS, hasType, readIds } from "../../utils/dnd";
import { cx, displayArtist, displayTitle, formatCount, formatDuration } from "../../utils/format";
import { menuContributions } from "../menuContributions";

const ROW_HEIGHT = 24;

/**
 * Right sidebar content for v0.1: the play queue. Supports multi-select,
 * drag reordering, dropping tracks from the library, and removal.
 */
export function QueuePanel() {
  const queue = usePlaybackStore((s) => s.queue);
  const current = usePlaybackStore((s) => s.queueCurrent);
  const byId = useLibraryStore((s) => s.byId);

  const [selected, setSelected] = useState<Set<number>>(() => new Set());
  const anchor = useRef<number | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);

  // Indices shift on every edit, so selection doesn't survive queue changes.
  useEffect(() => {
    setSelected(new Set());
    anchor.current = null;
  }, [queue]);

  const totalMs = useMemo(
    () => queue.reduce((sum, id) => sum + (byId.get(id)?.durationMs ?? 0), 0),
    [queue, byId],
  );

  const parentRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: queue.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });

  // Keep the now-playing item in view when it changes.
  useEffect(() => {
    if (current !== null && current < queue.length) {
      virtualizer.scrollToIndex(current, { align: "auto" });
    }
  }, [current, queue.length, virtualizer]);

  const sortedSelection = () => [...selected].sort((a, b) => a - b);

  const onRowClick = (e: MouseEvent, index: number) => {
    if (e.shiftKey && anchor.current !== null) {
      const [lo, hi] = anchor.current < index ? [anchor.current, index] : [index, anchor.current];
      const range = Array.from({ length: hi - lo + 1 }, (_, i) => lo + i);
      setSelected(new Set(e.ctrlKey || e.metaKey ? [...selected, ...range] : range));
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(selected);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      setSelected(next);
      anchor.current = index;
    } else {
      setSelected(new Set([index]));
      anchor.current = index;
    }
  };

  const onRowContextMenu = (e: MouseEvent, index: number) => {
    e.preventDefault();
    let indices = sortedSelection();
    if (!selected.has(index)) {
      indices = [index];
      setSelected(new Set(indices));
      anchor.current = index;
    }
    useUiStore.getState().openContextMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Play", action: () => playback.playQueueIndex(indices[0]) },
        {
          label: indices.length === 1 ? "Remove from queue" : `Remove ${indices.length} items`,
          action: () => playback.removeFromQueue(indices),
        },
        { label: "Clear queue", action: playback.clearQueue, separator: true },
        ...menuContributions(["queue", { indices, trackIds: indices.map((i) => queue[i]) }]),
      ],
    });
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Delete" || e.key === "Backspace") {
      if (selected.size > 0) {
        e.preventDefault();
        playback.removeFromQueue(sortedSelection());
      }
    } else if (e.key === "Enter" && selected.size > 0) {
      e.preventDefault();
      playback.playQueueIndex(sortedSelection()[0]);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      setSelected(new Set(queue.map((_, i) => i)));
    }
  };

  // ---- Drag & drop --------------------------------------------------------

  const onRowDragStart = (e: DragEvent, index: number) => {
    let indices = sortedSelection();
    if (!selected.has(index)) {
      indices = [index];
      setSelected(new Set(indices));
    }
    e.dataTransfer.setData(DND_QUEUE, JSON.stringify(indices));
    e.dataTransfer.effectAllowed = "move";
  };

  const dropIndexFor = (e: DragEvent): number => {
    const el = parentRef.current;
    if (!el) return queue.length;
    const rect = el.getBoundingClientRect();
    const y = e.clientY - rect.top + el.scrollTop;
    return Math.max(0, Math.min(queue.length, Math.round(y / ROW_HEIGHT)));
  };

  const onDragOver = (e: DragEvent<HTMLDivElement>) => {
    const isQueue = hasType(e, DND_QUEUE);
    if (!isQueue && !hasType(e, DND_TRACKS)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = isQueue ? "move" : "copy";
    setDropIndex(dropIndexFor(e));
  };

  const onDrop = (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    const at = dropIndexFor(e);
    setDropIndex(null);
    const queueIndices = readIds(e, DND_QUEUE);
    if (queueIndices) {
      playback.moveInQueue(queueIndices, at);
      return;
    }
    const trackIds = readIds(e, DND_TRACKS);
    if (trackIds && trackIds.length > 0) {
      playback.insertIntoQueue(trackIds, at);
    }
  };

  const onDragLeave = (e: DragEvent<HTMLDivElement>) => {
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropIndex(null);
  };

  return (
    <div className="queue-panel">
      <div className="panel-header">
        <span className="panel-title">Queue</span>
        <span className="panel-subtitle">
          {formatCount(queue.length)} {queue.length === 1 ? "track" : "tracks"}
          {totalMs > 0 && ` · ${formatDuration(totalMs)}`}
        </span>
        <button
          className="icon-button icon-button--small"
          title="Clear queue"
          aria-label="Clear queue"
          disabled={queue.length === 0}
          onClick={playback.clearQueue}
        >
          <ClearListIcon />
        </button>
      </div>

      <div
        ref={parentRef}
        className={cx("queue-list", dropIndex !== null && "is-drop-target")}
        tabIndex={0}
        role="listbox"
        aria-label="Play queue"
        aria-multiselectable
        onKeyDown={onKeyDown}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        {queue.length === 0 ? (
          <div className="empty-state empty-state--small">
            Queue is empty. Double-click a track, or drag tracks here.
          </div>
        ) : (
          <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
            {virtualizer.getVirtualItems().map((vi) => {
              const index = vi.index;
              const track = byId.get(queue[index]);
              const isCurrent = index === current;
              return (
                <div
                  key={vi.key}
                  role="option"
                  aria-selected={selected.has(index)}
                  className={cx(
                    "queue-row",
                    selected.has(index) && "is-selected",
                    isCurrent && "is-playing",
                  )}
                  style={{ height: vi.size, transform: `translateY(${vi.start}px)` }}
                  draggable
                  onClick={(e) => onRowClick(e, index)}
                  onDoubleClick={() => playback.playQueueIndex(index)}
                  onContextMenu={(e) => onRowContextMenu(e, index)}
                  onDragStart={(e) => onRowDragStart(e, index)}
                >
                  <span className="queue-index">
                    {isCurrent ? <PlayIcon className="playing-icon" /> : index + 1}
                  </span>
                  <span className="queue-text">
                    <span className="queue-title">{track ? displayTitle(track) : "Unknown track"}</span>
                    {track && displayArtist(track) && (
                      <span className="queue-artist"> — {displayArtist(track)}</span>
                    )}
                  </span>
                  <span className="queue-duration">{track ? formatDuration(track.durationMs) : ""}</span>
                </div>
              );
            })}
            {dropIndex !== null && (
              <div className="drop-indicator" style={{ transform: `translateY(${dropIndex * ROW_HEIGHT - 1}px)` }} />
            )}
          </div>
        )}
      </div>
    </div>
  );
}
