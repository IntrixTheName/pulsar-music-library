// Settings as a top-level view: categories in the left sidebar, the selected
// category in the main area, and a description of the setting under the mouse
// (or keyboard focus) in the right sidebar. Built into the core app.
//
// Categories form a two-level tree. Parents are modules (Library, Playlists;
// General covers the core app) and hold settings for the whole module;
// children hold one group of functionality and fold under their parent.
// Enabled user-installed modules with settings get a parent of their own,
// after the built-ins (useSettingsTree).

import { useEffect, useMemo, type ComponentType } from "react";
import { ChevronIcon } from "../../components/Icons";
import { moduleSettingsCategory } from "../../modules/api";
import { useModuleStore } from "../../modules/store";
import { useSettingsStore } from "../../store/settingsStore";
import { useUiStore, type HelpTopic, type SettingsCategory } from "../../store/uiStore";
import { cx } from "../../utils/format";
import { DisplaySettings } from "./DisplaySettings";
import { LibrarySettings } from "./LibrarySettings";
import { moduleSettingsPage } from "./ModuleSettingsPage";
import { ModulesSettings } from "./ModulesSettings";
import { PersonalizationSettings } from "./PersonalizationSettings";
import { PlaybackSettings } from "./PlaybackSettings";
import { PlaylistSettings } from "./PlaylistSettings";
import { TagsTab } from "./TagsTab";
import { UpdatesSettings } from "./UpdatesSettings";

export interface CategoryDefinition {
  id: SettingsCategory;
  label: string;
  /** Shown in the right panel when no particular setting is hovered. */
  overview: HelpTopic;
  /** A parent without a page selects its first child when clicked. */
  Page?: ComponentType;
  children?: CategoryDefinition[];
}

export const SETTINGS_TREE: CategoryDefinition[] = [
  {
    id: "general",
    label: "General",
    overview: {
      title: "General",
      body: "Settings for the core app that don't belong to one module: audio playback, how Pulsar looks, which modules are installed, and updates.",
    },
    children: [
      {
        id: "playback",
        label: "Playback",
        overview: {
          title: "Playback",
          body: "Audio output and ReplayGain volume leveling. Volume, mute and the playback mode (sequential, repeat, shuffle) are set from the transport bar at the bottom and remembered between sessions.",
        },
        Page: PlaybackSettings,
      },
      {
        id: "personalization",
        label: "Personalization",
        overview: {
          title: "Personalization",
          body: "How Pulsar looks: dark or light theme and the accent color used for highlights, selection and buttons.",
        },
        Page: PersonalizationSettings,
      },
      {
        id: "modules",
        label: "Modules",
        overview: {
          title: "Modules",
          body: "Add-ons that extend Pulsar, such as extra views or tools. Turn installed modules on or off here and choose the order of the nav bar. A module with settings gets its own group at the bottom of this list.",
        },
        Page: ModulesSettings,
      },
      {
        id: "updates",
        label: "Updates",
        overview: {
          title: "Updates",
          body: "Which version of Pulsar this is, and whether a newer one has been released. Pulsar doesn't update itself: new versions are installed from the Releases page. Checking is off unless you turn it on.",
        },
        Page: UpdatesSettings,
      },
    ],
  },
  {
    id: "library",
    label: "Library",
    overview: {
      title: "Library",
      body: "Where your music is, and how Pulsar keeps its library in step with the files on disk. The files are the source of truth: Pulsar reads their tags and only writes to them when you star a track with favorites turned on (Library › Tags).",
    },
    Page: LibrarySettings,
    children: [
      {
        id: "tags",
        label: "Tags",
        overview: {
          title: "Tags",
          body: "Every tag key found in your files and the name Pulsar shows it under. Keys with the same name are treated as one tag (e.g. ID3 TPE1 and Vorbis ARTIST are both \"Artist\"). The Group and Sort boxes choose which tags the Library offers for grouping and sorting. Favorites chooses the tag that marks favorite tracks.",
        },
        Page: TagsTab,
      },
      {
        id: "library-views",
        label: "Library Views",
        overview: {
          title: "Library Views",
          body: "The Library's main panel has several layouts, chosen with the View dropdown above the list: Albums shows album blocks with artwork, Tracks shows a flat, sortable table. These settings control what each layout shows. The group selected in the sidebar and the search box apply to every view.",
        },
        Page: DisplaySettings,
      },
    ],
  },
  {
    id: "playlists",
    label: "Playlists",
    overview: {
      title: "Playlists",
      body: "Where playlist files are kept and when auto-playlists refresh. Playlists themselves are managed in the Playlists module (nav bar).",
    },
    Page: PlaylistSettings,
  },
];

/** The built-in categories plus a group per enabled module that has settings. */
export function useSettingsTree(): CategoryDefinition[] {
  const list = useModuleStore((s) => s.list);
  const runtime = useModuleStore((s) => s.runtime);
  const pages = useModuleStore((s) => s.settingsPages);
  const enabled = useSettingsStore((s) => s.config?.modules.enabled);
  const order = useSettingsStore((s) => s.config?.modules.order);
  return useMemo(() => {
    const modules = (list?.modules ?? [])
      .filter((m) => enabled?.includes(m.id) && runtime[m.id]?.state === "active")
      .filter((m) => m.settings.length > 0 || pages[m.id])
      .sort((a, b) => (order?.indexOf(a.id) ?? 0) - (order?.indexOf(b.id) ?? 0));
    return [
      ...SETTINGS_TREE,
      ...modules.map((m) => ({
        id: moduleSettingsCategory(m.id),
        label: m.name,
        overview: { title: m.name, body: m.description || `Settings of the ${m.name} module.` },
        Page: moduleSettingsPage(m.id),
      })),
    ];
  }, [list, runtime, pages, enabled, order]);
}

interface Located {
  node: CategoryDefinition;
  parent: CategoryDefinition | null;
}

function locate(tree: CategoryDefinition[], id: SettingsCategory): Located {
  for (const node of tree) {
    if (node.id === id) return { node, parent: null };
    const child = node.children?.find((c) => c.id === id);
    if (child) return { node: child, parent: node };
  }
  return { node: tree[0], parent: null };
}

/** The category whose page is shown for `id` (a page-less parent shows its first child). */
function pageOf(tree: CategoryDefinition[], id: SettingsCategory): Located {
  const found = locate(tree, id);
  if (!found.node.Page && found.node.children?.length) {
    return { node: found.node.children[0], parent: found.node };
  }
  return found;
}

function NavItem({
  node,
  depth,
  current,
}: {
  node: CategoryDefinition;
  depth: 0 | 1;
  current: SettingsCategory;
}) {
  const setCategory = useUiStore((s) => s.setSettingsCategory);
  const collapsed = useUiStore((s) => s.settingsCollapsed.has(node.id));
  const toggle = useUiStore((s) => s.toggleSettingsCollapsed);
  const hasChildren = !!node.children?.length;
  const selected = current === node.id;

  return (
    <>
      <div className={cx("settings-nav-row", depth === 1 && "settings-nav-row--child")}>
        {hasChildren ? (
          <button
            className={cx("settings-nav-fold", !collapsed && "is-open")}
            aria-label={collapsed ? `Expand ${node.label}` : `Collapse ${node.label}`}
            aria-expanded={!collapsed}
            onClick={() => toggle(node.id)}
          >
            <ChevronIcon />
          </button>
        ) : (
          depth === 0 && <span className="settings-nav-fold-spacer" />
        )}
        <button
          role="tab"
          id={`settings-tab-${node.id}`}
          aria-selected={selected}
          aria-controls="settings-page"
          className={cx(
            "settings-nav-item",
            depth === 0 && "settings-nav-item--parent",
            selected && "is-selected",
          )}
          onClick={() => {
            if (hasChildren) toggle(node.id, false);
            setCategory(node.Page || !node.children?.length ? node.id : node.children[0].id);
          }}
        >
          {node.label}
        </button>
      </div>
      {hasChildren &&
        !collapsed &&
        node.children!.map((child) => (
          <NavItem key={child.id} node={child} depth={1} current={current} />
        ))}
    </>
  );
}

/** Left sidebar: the category tree. */
export function SettingsSidebar() {
  const current = useUiStore((s) => s.settingsCategory);
  const toggle = useUiStore((s) => s.toggleSettingsCollapsed);
  const tree = useSettingsTree();

  // Opening a child (e.g. from a link elsewhere in the app) unfolds its parent.
  useEffect(() => {
    const { parent } = locate(tree, current);
    if (parent) toggle(parent.id, false);
  }, [tree, current, toggle]);

  return (
    <div className="settings-nav">
      <div className="filter-pane-header settings-nav-header">Settings</div>
      <div className="settings-nav-list" role="tablist" aria-orientation="vertical">
        {tree.map((node) => (
          <NavItem key={node.id} node={node} depth={0} current={current} />
        ))}
      </div>
    </div>
  );
}

/** Main area: the selected category. Escape returns to the previous view. */
export function SettingsMain() {
  const id = useUiStore((s) => s.settingsCategory);
  const active = useUiStore((s) => s.activeView === "settings");
  const tree = useSettingsTree();
  const { node, parent } = pageOf(tree, id);
  const Page = node.Page;

  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "SELECT" || t.tagName === "TEXTAREA")) return;
      if (useUiStore.getState().contextMenu) return;
      useUiStore.getState().closeSettings();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  return (
    <div className="settings-page">
      <div className="toolbar settings-page-header">
        <h2>
          {parent && <span className="settings-page-parent">{parent.label} › </span>}
          {node.label}
        </h2>
      </div>
      <div
        className="settings-page-body"
        role="tabpanel"
        id="settings-page"
        aria-labelledby={`settings-tab-${node.id}`}
      >
        {Page && <Page />}
      </div>
    </div>
  );
}

/** Right sidebar: describes the hovered/focused setting, else the category. */
export function SettingsHelpPanel() {
  const help = useUiStore((s) => s.settingsHelp);
  const id = useUiStore((s) => s.settingsCategory);
  const tree = useSettingsTree();
  const topic = help ?? pageOf(tree, id).node.overview;
  return (
    <div className="settings-help">
      <div className="filter-pane-header">About this setting</div>
      <div className="settings-help-body" aria-live="polite">
        <h3>{topic.title}</h3>
        <p>{topic.body}</p>
        {!help && <p className="settings-hint">Point at a setting to see what it does.</p>}
      </div>
    </div>
  );
}
