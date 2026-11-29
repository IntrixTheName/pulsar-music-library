import { useMemo, useRef, type KeyboardEvent } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { TagSelect } from "../../components/TagSelect";
import { changeGroupBy, groupByOptions, useGroups } from "../../hooks/useLibrary";
import { UNKNOWN_GROUP, useLibraryStore } from "../../store/libraryStore";
import { cx, formatCount } from "../../utils/format";

const ROW_HEIGHT = 22;

interface GroupItem {
  key: string;
  label: string;
  count: number;
  /** null = All, UNKNOWN_GROUP = tracks without this tag. */
  value: string | null;
}

/**
 * Library sidebar: pick any tag to group by (including custom tags), then pick
 * a value to narrow the main track list. "All" shows the unfiltered library.
 */
export function FilterPanes() {
  const groupBy = useLibraryStore((s) => s.groupBy);
  const tagNames = useLibraryStore((s) => s.tagNames);
  const selectedGroup = useLibraryStore((s) => s.selectedGroup);
  const setSelectedGroup = useLibraryStore((s) => s.setSelectedGroup);
  const totalCount = useLibraryStore((s) => s.tracks.length);
  const groups = useGroups();

  // Tags allowed for grouping (Settings → Library → Tags): common ones first, then A–Z.
  const options = useMemo(() => groupByOptions(tagNames), [tagNames]);

  const items = useMemo<GroupItem[]>(() => {
    const list: GroupItem[] = [{ key: "all", label: "All", count: totalCount, value: null }];
    for (const e of groups.entries) {
      list.push({ key: `v:${e.value}`, label: e.value, count: e.count, value: e.value });
    }
    if (groups.unknownIds.length > 0) {
      list.push({
        key: "unknown",
        label: `(No ${groupBy})`,
        count: groups.unknownIds.length,
        value: UNKNOWN_GROUP,
      });
    }
    return list;
  }, [groups, totalCount, groupBy]);

  const parentRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });

  const selectedIndex = Math.max(
    0,
    items.findIndex((i) => i.value === selectedGroup),
  );

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    let next: number | null = null;
    if (e.key === "ArrowDown") next = Math.min(items.length - 1, selectedIndex + 1);
    else if (e.key === "ArrowUp") next = Math.max(0, selectedIndex - 1);
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = items.length - 1;
    if (next !== null) {
      e.preventDefault();
      setSelectedGroup(items[next].value);
      virtualizer.scrollToIndex(next, { align: "auto" });
    }
  };

  return (
    <div className="filter-pane">
      <label className="filter-pane-header">
        <span>Group by</span>
        <TagSelect value={groupBy} options={options} onChange={(name) => void changeGroupBy(name)} />
      </label>

      <div
        ref={parentRef}
        className="group-list"
        tabIndex={0}
        role="listbox"
        aria-label={`Group by ${groupBy}`}
        onKeyDown={onKeyDown}
      >
        <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
          {virtualizer.getVirtualItems().map((vi) => {
            const item = items[vi.index];
            const selected = item.value === selectedGroup;
            return (
              <div
                key={item.key}
                role="option"
                aria-selected={selected}
                className={cx(
                  "group-row",
                  selected && "is-selected",
                  item.value === null && "group-row--all",
                  item.value === UNKNOWN_GROUP && "group-row--unknown",
                )}
                style={{ height: vi.size, transform: `translateY(${vi.start}px)` }}
                title={item.label}
                onClick={() => setSelectedGroup(item.value)}
              >
                <span className="group-label">{item.label}</span>
                <span className="group-count">{formatCount(item.count)}</span>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
