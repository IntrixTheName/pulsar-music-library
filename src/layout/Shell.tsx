import { useRef, useState, type ComponentType, type CSSProperties } from "react";
import { ErrorBoundary } from "../components/ErrorBoundary";
import { PanelDivider } from "./PanelDivider";
import { TransportBar } from "./TransportBar";
import { StatusBar } from "./StatusBar";
import { useViews, type ViewDefinition } from "./views";
import { NavBar } from "../panels/NavBar/NavBar";
import { RightSidebar } from "../panels/RightPanel/RightSidebar";
import { persistPanels } from "../hooks/useSettings";
import { useSettingsStore } from "../store/settingsStore";
import { useUiStore } from "../store/uiStore";
import { cx } from "../utils/format";

const NAV_WIDTH = 48;
const DIVIDER = 4;
const MIN_MAIN = 320;

/** Panel size limits in px. Dividers snap to these; panels never collapse to zero. */
const LIMITS = {
  left: { min: 160, max: 520 },
  right: { min: 180, max: 600 },
  bottom: { min: 64, max: 160 },
} as const;

interface Sizes {
  left: number;
  right: number;
  bottom: number;
}

const clamp = (v: number, min: number, max: number) => Math.min(max, Math.max(min, v));

/**
 * Renders one region for every view visited so far, showing only the active
 * view's. Keeping visited views mounted preserves their state (scroll
 * position, selection) when switching, e.g. to Settings and back.
 */
function Panes({ panes }: { panes: { key: string; Component: ComponentType; visible: boolean }[] }) {
  return (
    <>
      {panes.map(({ key, Component, visible }) => (
        <div key={key} className={cx("shell-pane", !visible && "is-hidden")} aria-hidden={!visible}>
          <ErrorBoundary>
            <Component />
          </ErrorBoundary>
        </div>
      ))}
    </>
  );
}

/**
 * Five persistent regions:
 *   nav bar | left sidebar | main content | right sidebar
 *   bottom transport bar (always visible) + status strip
 */
export function Shell() {
  const ui = useSettingsStore((s) => s.config?.ui);
  const activeView = useUiStore((s) => s.activeView);
  const views = useViews();
  // A module view whose module was just disabled falls back to the first view.
  const view = views.find((v) => v.id === activeView) ?? views[0];

  // Views are mounted on first visit and then kept (hidden when inactive).
  const visited = useRef(new Set<string>());
  visited.current.add(view.id);
  const mounted: ViewDefinition[] = views.filter((v) => visited.current.has(v.id));
  const panesOf = (pick: (v: ViewDefinition) => ComponentType | null | undefined) =>
    mounted.flatMap((v) => {
      const Component = pick(v);
      return Component ? [{ key: v.id, Component, visible: v.id === view.id }] : [];
    });
  // Views without their own right panel share one queue panel (with module
  // panels as tabs); `Right: null` hides the right sidebar.
  const rightPanes = [
    ...(mounted.some((v) => v.Right === undefined)
      ? [{ key: "queue", Component: RightSidebar, visible: view.Right === undefined }]
      : []),
    ...panesOf((v) => v.Right),
  ];
  const noLeft = view.Sidebar === null;
  const noRight = view.Right === null;

  const [sizes, setSizes] = useState<Sizes>(() => ({
    left: ui?.panel_left_width ?? 220,
    right: ui?.panel_right_width ?? 280,
    bottom: ui?.panel_bottom_height ?? 80,
  }));
  const latest = useRef(sizes);
  latest.current = sizes;
  const dragBase = useRef(sizes);

  /** Max width a side panel may take while leaving room for the main area. */
  const sideMax = (side: "left" | "right", other: number) => {
    const room = window.innerWidth - NAV_WIDTH - 2 * DIVIDER - other - MIN_MAIN;
    return Math.max(LIMITS[side].min, Math.min(LIMITS[side].max, room));
  };

  const startDrag = () => {
    dragBase.current = latest.current;
  };
  const endDrag = () => {
    const s = latest.current;
    persistPanels(s.left, s.right, s.bottom);
  };

  const style = {
    "--nav-width": `${NAV_WIDTH}px`,
    "--divider": `${DIVIDER}px`,
    "--left": `${sizes.left}px`,
    "--right": `${sizes.right}px`,
    "--bottom": `${sizes.bottom}px`,
  } as CSSProperties;

  return (
    <div className={cx("shell", noLeft && "shell--no-left", noRight && "shell--no-right")} style={style}>
      <nav className="shell-nav">
        <NavBar />
      </nav>

      <aside className="shell-left">
        <Panes panes={panesOf((v) => v.Sidebar)} />
      </aside>

      <PanelDivider
        orientation="vertical"
        className="shell-divider-left"
        onDragStart={startDrag}
        onDrag={(dx) => {
          const base = dragBase.current;
          setSizes({
            ...base,
            left: clamp(base.left + dx, LIMITS.left.min, sideMax("left", base.right)),
          });
        }}
        onDragEnd={endDrag}
      />

      <main className="shell-main">
        <Panes panes={panesOf((v) => v.Main)} />
      </main>

      <PanelDivider
        orientation="vertical"
        className="shell-divider-right"
        onDragStart={startDrag}
        onDrag={(dx) => {
          const base = dragBase.current;
          setSizes({
            ...base,
            right: clamp(base.right - dx, LIMITS.right.min, sideMax("right", base.left)),
          });
        }}
        onDragEnd={endDrag}
      />

      <aside className="shell-right">
        <Panes panes={rightPanes} />
      </aside>

      <PanelDivider
        orientation="horizontal"
        className="shell-divider-bottom"
        onDragStart={startDrag}
        onDrag={(dy) => {
          const base = dragBase.current;
          setSizes({
            ...base,
            bottom: clamp(base.bottom - dy, LIMITS.bottom.min, LIMITS.bottom.max),
          });
        }}
        onDragEnd={endDrag}
      />

      <footer className="shell-bottom">
        <ErrorBoundary>
          <TransportBar />
        </ErrorBoundary>
      </footer>

      <div className="shell-status">
        <ErrorBoundary>
          <StatusBar />
        </ErrorBoundary>
      </div>
    </div>
  );
}
