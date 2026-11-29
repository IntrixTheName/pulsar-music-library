import { create } from "zustand";

export interface ContextMenuItem {
  label: string;
  /** Not needed for items that open a submenu. */
  action?: () => void;
  disabled?: boolean;
  /** Draw a separator above this item. */
  separator?: boolean;
  /** Show a check box state (toggle items). */
  checked?: boolean;
  /** Destructive or irreversible action: drawn in red. */
  danger?: boolean;
  /** Opens a nested menu instead of running an action. */
  submenu?: ContextMenuItem[];
}

export interface ContextMenuState {
  x: number;
  y: number;
  items: ContextMenuItem[];
}

/**
 * Settings categories (left sidebar of the Settings view). Parents are named
 * after modules (General has none); children group related settings. Each
 * enabled module with settings adds a group `module:<id>`.
 */
export type SettingsCategory =
  | "general"
  | "playback"
  | "personalization"
  | "modules"
  | "updates"
  | "library"
  | "tags"
  | "library-views"
  | "playlists"
  | `module:${string}`;

/** What the Settings view's right panel describes. */
export interface HelpTopic {
  title: string;
  body: string;
}

/** Id of the Settings entry in the view registry (layout/views.tsx). */
export const SETTINGS_VIEW = "settings";

interface UiState {
  /** Id of the active top-level view (nav bar entry). */
  activeView: string;
  /** View to return to when Settings is closed with Escape. */
  previousView: string;
  settingsCategory: SettingsCategory;
  /** Parent categories whose children are folded away in the sidebar. */
  settingsCollapsed: ReadonlySet<SettingsCategory>;
  /** Setting under the mouse / keyboard focus; null = the category overview. */
  settingsHelp: HelpTopic | null;
  contextMenu: ContextMenuState | null;
  /** Incremented to ask the search box to take focus (Ctrl+F). */
  searchFocusToken: number;
  /** Short confirmation shown in the status bar (e.g. "Added 3 tracks to …"). */
  notice: string | null;

  setActiveView: (id: string) => void;
  openSettings: (category?: SettingsCategory) => void;
  closeSettings: () => void;
  setSettingsCategory: (category: SettingsCategory) => void;
  toggleSettingsCollapsed: (category: SettingsCategory, collapsed?: boolean) => void;
  setSettingsHelp: (topic: HelpTopic | null) => void;
  openContextMenu: (menu: ContextMenuState) => void;
  closeContextMenu: () => void;
  requestSearchFocus: () => void;
  showNotice: (notice: string) => void;
}

let noticeTimer: number | null = null;

export const useUiStore = create<UiState>()((set) => ({
  activeView: "library",
  previousView: "library",
  settingsCategory: "library",
  settingsCollapsed: new Set(),
  settingsHelp: null,
  contextMenu: null,
  searchFocusToken: 0,
  notice: null,

  setActiveView: (id) =>
    set((s) =>
      id === s.activeView
        ? {}
        : {
            activeView: id,
            previousView: s.activeView === SETTINGS_VIEW ? s.previousView : s.activeView,
          },
    ),
  openSettings: (category) =>
    set((s) => ({
      activeView: SETTINGS_VIEW,
      previousView: s.activeView === SETTINGS_VIEW ? s.previousView : s.activeView,
      ...(category ? { settingsCategory: category, settingsHelp: null } : {}),
    })),
  closeSettings: () =>
    set((s) => (s.activeView === SETTINGS_VIEW ? { activeView: s.previousView } : {})),
  setSettingsCategory: (settingsCategory) => set({ settingsCategory, settingsHelp: null }),
  toggleSettingsCollapsed: (category, collapsed) =>
    set((s) => {
      const next = new Set(s.settingsCollapsed);
      if (collapsed ?? !next.has(category)) next.add(category);
      else next.delete(category);
      return { settingsCollapsed: next };
    }),
  setSettingsHelp: (settingsHelp) => set({ settingsHelp }),
  openContextMenu: (contextMenu) => set({ contextMenu }),
  closeContextMenu: () => set({ contextMenu: null }),
  showNotice: (notice) => {
    if (noticeTimer !== null) window.clearTimeout(noticeTimer);
    noticeTimer = window.setTimeout(() => {
      noticeTimer = null;
      set({ notice: null });
    }, 4000);
    set({ notice });
  },
  // The search box lives in the Library view, so switch to it first.
  requestSearchFocus: () =>
    set((s) => ({
      searchFocusToken: s.searchFocusToken + 1,
      activeView: "library",
      previousView: s.activeView === SETTINGS_VIEW ? s.previousView : s.activeView,
    })),
}));
