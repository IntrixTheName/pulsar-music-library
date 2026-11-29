// Playlists sidebar: the playlist folder as a tree. Folders here are folders on
// disk; creating, renaming, moving (drag onto a folder) and deleting do the
// same to the files. Dropping library tracks on a manual playlist adds them.

import { useState, type CSSProperties, type DragEvent, type MouseEvent } from "react";
import {
  AutoPlaylistIcon,
  ChevronIcon,
  FolderIcon,
  PlaylistIcon,
  PlusIcon,
  RefreshIcon,
} from "../../components/Icons";
import {
  addTracksToPlaylist,
  moveNode,
  parentFolder,
  playPlaylist,
  refreshAuto,
  reloadFromDisk,
  selectPlaylist,
} from "../../hooks/usePlaylists";
import { usePlaylistStore } from "../../store/playlistStore";
import { useUiStore, type ContextMenuItem } from "../../store/uiStore";
import type { PlaylistNode } from "../../types";
import { DND_PLAYLIST_NODE, DND_TRACKS, hasType, readIds } from "../../utils/dnd";
import { cx } from "../../utils/format";
import { menuContributions } from "../menuContributions";

const open = () => usePlaylistStore.getState().openDialog;

/** Indent per folder level (matches the Settings category tree). */
const INDENT = 16;
/** Row padding before the fold arrow. */
const ROW_PAD = 6;
/** Width of the fold arrow slot (`.playlist-node-fold`). */
const FOLD_WIDTH = 14;

function createItems(folder: string): ContextMenuItem[] {
  return [
    { label: "New playlist…", action: () => open()({ kind: "manual-create", folder, trackIds: [] }) },
    { label: "New auto-playlist…", action: () => open()({ kind: "auto-create", folder }) },
    { label: "New folder…", action: () => open()({ kind: "folder-create", parent: folder }) },
  ];
}

function nodeMenu(node: PlaylistNode): ContextMenuItem[] {
  const rename: ContextMenuItem = {
    label: "Rename…",
    separator: true,
    action: () => open()({ kind: "rename", id: node.id, name: node.name, isFolder: node.kind === "folder" }),
  };
  const remove: ContextMenuItem = {
    label: node.kind === "folder" ? "Delete folder…" : "Delete…",
    action: () => open()({ kind: "delete", id: node.id, name: node.name, isFolder: node.kind === "folder" }),
  };
  if (node.kind === "folder") return [...createItems(node.id), rename, remove];
  const play: ContextMenuItem[] = [
    { label: "Play", action: () => void playPlaylist(node.id, "play") },
    { label: "Play next", action: () => void playPlaylist(node.id, "next") },
    { label: "Add to queue", action: () => void playPlaylist(node.id, "append") },
  ];
  const duplicate: ContextMenuItem = {
    label: "Duplicate…",
    action: () => open()({ kind: "duplicate", id: node.id, name: node.name }),
  };
  if (node.kind === "manual") {
    return [
      ...play,
      { label: "Edit…", separator: true, action: () => open()({ kind: "manual-edit", id: node.id }) },
      { ...rename, separator: false },
      duplicate,
      remove,
    ];
  }
  return [
    ...play,
    { label: "Edit rules…", separator: true, action: () => open()({ kind: "auto-edit", id: node.id }) },
    { label: "Refresh", action: () => void refreshAuto(node.id) },
    { ...rename, separator: false },
    duplicate,
    remove,
    {
      label: "Convert to manual playlist…",
      separator: true,
      danger: true,
      action: () => open()({ kind: "convert", id: node.id, name: node.name }),
    },
  ];
}

function NodeRow({
  node,
  depth,
  dropTarget,
  setDropTarget,
}: {
  node: PlaylistNode;
  depth: number;
  dropTarget: string | null;
  setDropTarget: (id: string | null) => void;
}) {
  const selectedId = usePlaylistStore((s) => s.selectedId);
  const collapsed = usePlaylistStore((s) => s.collapsed.has(node.id));
  const dirty = usePlaylistStore((s) => s.drafts.has(node.id));
  const toggle = usePlaylistStore((s) => s.toggleCollapsed);
  const isFolder = node.kind === "folder";

  const accepts = (e: DragEvent) =>
    (isFolder && hasType(e, DND_PLAYLIST_NODE)) || (node.kind === "manual" && hasType(e, DND_TRACKS));

  const onContextMenu = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    useUiStore.getState().openContextMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        ...nodeMenu(node),
        ...menuContributions(["playlist", { playlistId: node.id, kind: node.kind, name: node.name }]),
      ],
    });
  };

  return (
    <>
      <div
        className={cx(
          "playlist-node",
          selectedId === node.id && "is-selected",
          dropTarget === node.id && "is-drop-target",
        )}
        style={{ paddingLeft: ROW_PAD + depth * INDENT }}
        role="treeitem"
        aria-selected={selectedId === node.id}
        aria-expanded={isFolder ? !collapsed : undefined}
        title={node.name}
        draggable
        onClick={() => (isFolder ? toggle(node.id) : void selectPlaylist(node.id))}
        onContextMenu={onContextMenu}
        onDragStart={(e) => {
          e.dataTransfer.setData(DND_PLAYLIST_NODE, node.id);
          e.dataTransfer.effectAllowed = "move";
        }}
        onDragOver={(e) => {
          if (!accepts(e)) return;
          e.preventDefault();
          e.stopPropagation();
          e.dataTransfer.dropEffect = hasType(e, DND_TRACKS) ? "copy" : "move";
          setDropTarget(node.id);
        }}
        onDragLeave={() => setDropTarget(null)}
        onDrop={(e) => {
          if (!accepts(e)) return;
          e.preventDefault();
          e.stopPropagation();
          setDropTarget(null);
          const moving = e.dataTransfer.getData(DND_PLAYLIST_NODE);
          if (moving && isFolder) {
            void moveNode(moving, node.id);
            return;
          }
          const ids = readIds(e, DND_TRACKS);
          if (ids) void addTracksToPlaylist(node.id, ids);
        }}
      >
        {isFolder ? (
          <span className={cx("playlist-node-fold", !collapsed && "is-open")} aria-hidden="true">
            <ChevronIcon />
          </span>
        ) : (
          <span className="playlist-node-fold" />
        )}
        <span className="playlist-node-icon" aria-hidden="true">
          {isFolder ? <FolderIcon /> : node.kind === "auto" ? <AutoPlaylistIcon /> : <PlaylistIcon />}
        </span>
        <span className="playlist-node-name">{node.name}</span>
        {dirty && (
          <span className="playlist-node-dirty" title="Unsaved changes">
            •
          </span>
        )}
      </div>
      {isFolder && !collapsed && node.children.length > 0 && (
        // The group draws a guide line under this folder's arrow; nested
        // folders draw their own, one level further in.
        <div
          className="playlist-node-group"
          role="group"
          style={{ "--guide-x": `${ROW_PAD + depth * INDENT + FOLD_WIDTH / 2}px` } as CSSProperties}
        >
          {node.children.map((child) => (
            <NodeRow
              key={child.id}
              node={child}
              depth={depth + 1}
              dropTarget={dropTarget}
              setDropTarget={setDropTarget}
            />
          ))}
        </div>
      )}
    </>
  );
}

/** Left sidebar of the Playlists module. */
export function PlaylistSidebar() {
  const tree = usePlaylistStore((s) => s.tree);
  const treeError = usePlaylistStore((s) => s.treeError);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const ROOT = "\u0000root";

  const openNewMenu = (e: MouseEvent) => {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    useUiStore.getState().openContextMenu({ x: rect.left, y: rect.bottom + 2, items: createItems("") });
  };

  return (
    <div className="playlist-sidebar">
      <div className="filter-pane-header playlist-sidebar-header">
        <span>Playlists</span>
        <span className="playlist-sidebar-buttons">
          <button className="icon-button icon-button--small" title="New…" aria-label="New playlist, auto-playlist or folder" onClick={openNewMenu}>
            <PlusIcon />
          </button>
          <button
            className="icon-button icon-button--small"
            title="Reload from disk and refresh auto-playlists"
            aria-label="Reload playlists"
            onClick={() => void reloadFromDisk()}
          >
            <RefreshIcon />
          </button>
        </span>
      </div>
      <div
        className={cx("playlist-tree", dropTarget === ROOT && "is-drop-target")}
        role="tree"
        onContextMenu={(e) => {
          e.preventDefault();
          useUiStore.getState().openContextMenu({
            x: e.clientX,
            y: e.clientY,
            items: [
              ...createItems(""),
              { label: "Reload from disk", separator: true, action: () => void reloadFromDisk() },
            ],
          });
        }}
        onDragOver={(e) => {
          if (!hasType(e, DND_PLAYLIST_NODE)) return;
          e.preventDefault();
          setDropTarget(ROOT);
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropTarget(null);
        }}
        onDrop={(e) => {
          const moving = e.dataTransfer.getData(DND_PLAYLIST_NODE);
          setDropTarget(null);
          if (moving && parentFolder(moving) !== "") {
            e.preventDefault();
            void moveNode(moving, "");
          }
        }}
      >
        {treeError && <p className="playlist-tree-error">{treeError}</p>}
        {tree?.nodes.map((node) => (
          <NodeRow
            key={node.id}
            node={node}
            depth={0}
            dropTarget={dropTarget}
            setDropTarget={setDropTarget}
          />
        ))}
        {tree && tree.nodes.length === 0 && (
          <p className="playlist-tree-empty">No playlists yet. Use + to create one.</p>
        )}
      </div>
    </div>
  );
}
