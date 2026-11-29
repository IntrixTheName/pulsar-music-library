// Registry of top-level views shown in the nav bar.
//
// Each view supplies the content for the left sidebar and the main area, and
// optionally the right sidebar (default: the play queue); the shell and the
// bottom transport bar are shared. Module views (`pulsar.ui.registerView`)
// join the built-ins; Settings › General › Modules sets the order, and
// Settings stays pinned to the bottom.

import { useMemo, type ComponentType, type ReactNode } from "react";
import { useModuleStore } from "../modules/store";
import { useSettingsStore } from "../store/settingsStore";
import { LibraryIcon, PlaylistIcon, SettingsIcon } from "../components/Icons";
import { PLAYLISTS_VIEW } from "../hooks/usePlaylists";
import { FilterPanes } from "../panels/LibraryBrowser/FilterPanes";
import { TrackList } from "../panels/LibraryBrowser/TrackList";
import { PlaylistSidebar } from "../panels/Playlists/PlaylistSidebar";
import { PlaylistMain } from "../panels/Playlists/PlaylistView";
import { SettingsHelpPanel, SettingsMain, SettingsSidebar } from "../panels/Settings/SettingsView";
import { SETTINGS_VIEW } from "../store/uiStore";

export interface ViewDefinition {
  id: string;
  label: string;
  icon: ReactNode;
  /** Left sidebar content; null gives its space to the main area. */
  Sidebar: ComponentType | null;
  Main: ComponentType;
  /** Right sidebar content; the play queue when omitted, none when null. */
  Right?: ComponentType | null;
  /** Nav bar position: with the views at the top (default) or pinned to the bottom. */
  placement?: "top" | "bottom";
  /** Shown in the nav bar tooltip. */
  shortcut?: string;
}

/** Built-in views; the order here is the default nav-bar order. */
export const VIEWS: ViewDefinition[] = [
  {
    id: "library",
    label: "Library",
    icon: <LibraryIcon />,
    Sidebar: FilterPanes,
    Main: TrackList,
  },
  {
    id: PLAYLISTS_VIEW,
    label: "Playlists",
    icon: <PlaylistIcon />,
    Sidebar: PlaylistSidebar,
    Main: PlaylistMain,
  },
  {
    id: SETTINGS_VIEW,
    label: "Settings",
    icon: <SettingsIcon />,
    Sidebar: SettingsSidebar,
    Main: SettingsMain,
    Right: SettingsHelpPanel,
    placement: "bottom",
    shortcut: "Ctrl+,",
  },
];

/** Every view in nav-bar order: built-ins and module views by `modules.order`, then Settings. */
export function useViews(): ViewDefinition[] {
  const order = useSettingsStore((s) => s.config?.modules.order);
  const moduleViews = useModuleStore((s) => s.views);
  return useMemo(() => {
    const top = VIEWS.filter((v) => v.placement !== "bottom");
    const bottom = VIEWS.filter((v) => v.placement === "bottom");
    const ids = order ?? top.map((v) => v.id);
    const viewsOf = (id: string): ViewDefinition[] => {
      const builtin = top.find((v) => v.id === id);
      return builtin ? [builtin] : moduleViews.filter((m) => m.moduleId === id).map((m) => m.view);
    };
    const ordered = ids.flatMap(viewsOf);
    // Built-ins or modules missing from the order (e.g. a hand-edited config) go last.
    const placed = new Set(ordered);
    const rest = [...top, ...moduleViews.map((m) => m.view)].filter((v) => !placed.has(v));
    return [...ordered, ...rest, ...bottom];
  }, [order, moduleViews]);
}
