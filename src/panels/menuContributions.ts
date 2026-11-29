// Context menu contributions: how modules add actions to menus they don't own.
//
// Each menu shows its own items first, then, below a divider, the items
// registered here for its kind, e.g. the Playlists module's "Add to playlist ▸"
// in every track menu. User-installed modules register through the module
// API (`pulsar.ui.registerMenu`, src/modules/api.ts), built-ins directly.

import type { ContextMenuItem } from "../store/uiStore";

export interface MenuContexts {
  /** Track menus (Library views, playlists). `source` is "library" or "playlist:<id>". */
  tracks: { trackIds: number[]; source: string };
  /** An album or disc header in the Albums view (shown with the track items). */
  album: { trackIds: number[]; album: string | null; albumArtist: string | null };
  /** Queue items in the right sidebar. */
  queue: { indices: number[]; trackIds: number[] };
  /** A playlist or folder in the Playlists sidebar. */
  playlist: { playlistId: string; kind: "manual" | "auto" | "folder"; name: string };
}

export type MenuKind = keyof MenuContexts;

/** Returns the items to add (may be empty). */
export type MenuContribution<K extends MenuKind> = (ctx: MenuContexts[K]) => ContextMenuItem[];

type Registry = { [K in MenuKind]: { id: string; contribute: MenuContribution<K> }[] };

const registry: Registry = { tracks: [], album: [], queue: [], playlist: [] };

/** Register (or replace) a contribution; returns a function that removes it. */
export function registerMenu<K extends MenuKind>(kind: K, id: string, contribute: MenuContribution<K>): () => void {
  const list = registry[kind] as { id: string; contribute: MenuContribution<K> }[];
  const existing = list.findIndex((c) => c.id === id);
  const entry = { id, contribute };
  if (existing >= 0) list[existing] = entry;
  else list.push(entry);
  return () => {
    const i = list.indexOf(entry);
    if (i >= 0) list.splice(i, 1);
  };
}

/** Contributed items for one or more menu kinds; the first carries the divider. */
export function menuContributions(...menus: { [K in MenuKind]: [K, MenuContexts[K]] }[MenuKind][]): ContextMenuItem[] {
  const items = menus.flatMap(([kind, ctx]) =>
    (registry[kind] as { contribute: (c: typeof ctx) => ContextMenuItem[] }[]).flatMap((c) => c.contribute(ctx)),
  );
  return items.map((item, i) => (i === 0 ? { ...item, separator: true } : item));
}

/** Track menus (kept for the built-in modules' call sites). */
export function trackMenuContributions(ctx: MenuContexts["tracks"]): ContextMenuItem[] {
  return menuContributions(["tracks", ctx]);
}
