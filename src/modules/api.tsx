// The `pulsar` object handed to a module's `activate()` (module API 1; types
// in examples/modules/pulsar.d.ts, reference in docs/modules/api-reference.md).
//
// One facade per module, carrying its id: backend calls go through
// `module_call` (logged with the module id), UI registrations are tracked on
// the module's context so disabling the module removes them. Module code is
// wrapped wherever Pulsar calls it (menus, shortcuts, mounts, events), so a
// failing module reports an error instead of breaking the app.

import type {
  ArtSources,
  DataApi,
  EventsApi,
  ExportApi,
  FilesApi,
  FolderImageResult,
  ImageInfo,
  ImagesApi,
  ImportResult,
  JobInfo,
  JobsApi,
  LeftoverFiles,
  LibraryApi,
  LoudnessResult,
  MenuItem,
  PlaylistsApi,
  PlaybackApi,
  MoveResult,
  PictureWriteResult,
  Pulsar,
  QueueApi,
  SettingsApi,
  SettingValue,
  SyncResult,
  TrackPictures,
  UiApi,
  WriteResult,
} from "../../examples/modules/pulsar";
import { artUrl } from "../components/ArtImage";
import { ModuleIcon } from "../components/Icons";
import { api } from "../ipc";
import { trackMenuItems } from "../panels/LibraryBrowser/trackActions";
import { registerMenu as registerCoreMenu, type MenuKind } from "../panels/menuContributions";
import { useLibraryStore } from "../store/libraryStore";
import { useUiStore, type ContextMenuItem } from "../store/uiStore";
import { claimShortcut, notifySettingChanged, reportModuleError, type ModuleContext } from "./context";
import { jobHandle } from "./jobs";
import { currentSelection } from "./selection";
import { labelSidebar, mountComponent } from "./ModuleMount";
import { moduleFileUrl } from "./urls";
import { useModuleStore } from "./store";

/** Nav-bar id of a module view. */
export function moduleViewId(moduleId: string, viewId: string) {
  return `module:${moduleId}/${viewId}`;
}

/** Settings category of a module's group. */
export function moduleSettingsCategory(moduleId: string) {
  return `module:${moduleId}` as const;
}

/** An image as the backend describes it, with its URL added. */
function withUrl<T extends { image: string }>(info: T): T & { url: string } {
  return { ...info, url: artUrl(info.image) };
}

/** Bytes as base64 (what `images.import` sends). */
function toBase64(data: Blob | ArrayBuffer | Uint8Array): Promise<string> {
  const blob = data instanceof Blob ? data : new Blob([data as BlobPart]);
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ""));
    reader.onerror = () => reject(reader.error ?? new Error("could not read the image"));
    reader.readAsDataURL(blob);
  });
}

function svgIcon(svg: string) {
  return <span className="module-icon" aria-hidden="true" dangerouslySetInnerHTML={{ __html: svg }} />;
}

export function createApi(ctx: ModuleContext, pulsarVersion: string): Pulsar {
  const id = ctx.id;
  const call = <T,>(method: string, args: Record<string, unknown> = {}) => {
    ctx.ensureActive();
    return api.modules.call<T>(id, method, args);
  };
  const voidCall = (method: string, args: Record<string, unknown> = {}) =>
    call<null>(method, args).then(() => undefined);
  const cancelJob = (jobId: number) => call<boolean>("jobs.cancel", { jobId });
  /** A call that starts a backend job: returns its handle. */
  const jobCall = async <T,>(method: string, args: Record<string, unknown> = {}) =>
    jobHandle<T>(ctx, await call<JobInfo>(method, args), cancelJob);

  /** A job the user can decline in Pulsar's confirmation: null when they do. */
  const confirmedJobCall = async <T,>(method: string, args: Record<string, unknown>) => {
    const info = await call<JobInfo | null>(method, args);
    return info ? jobHandle<T>(ctx, info, cancelJob) : null;
  };

  const library: LibraryApi = {
    getTracks: (trackIds) => call("library.getTracks", { trackIds: trackIds ?? null }),
    getTags: (trackIds) => call("library.getTags", { trackIds }),
    getFields: () => call("library.getFields"),
    getArtwork: async (trackIds) => {
      const rows = await call<{ trackId: number; art: string | null }[]>("library.getArtwork", { trackIds });
      return rows.map((r) => ({ trackId: r.trackId, url: r.art ? artUrl(r.art) : null }));
    },
    search: (query, options) => call("library.search", { query, limit: options?.limit ?? null }),
    rescan: () => voidCall("library.rescan"),
    setFavorite: (trackIds, favorite) => call<WriteResult>("library.setFavorite", { trackIds, favorite }),
    setTag: (trackId, key, values) => call<WriteResult>("library.setTag", { trackId, key, values }),
    removeTag: (trackId, key, index) =>
      call<WriteResult>("library.removeTag", { trackId, key, index: index ?? null }),
    getLyrics: (trackIds) => call("library.getLyrics", { trackIds }),
    getAlbums: (trackIds) => call("library.getAlbums", { trackIds: trackIds ?? null }),
    query: (sql, params) => call("library.query", { sql, params: params ?? [] }),
    getScanIssues: () => call("library.getScanIssues"),
    findLeftoverFiles: () => jobCall<LeftoverFiles>("library.findLeftoverFiles"),
    setLyrics: (trackId, lyrics) => call<WriteResult>("library.setLyrics", { trackId, lyrics }),
    writeTags: (trackId, changes) => call<WriteResult>("library.writeTags", { trackId, changes }),
    writeTagsBatch: (entries) => jobCall<WriteResult>("library.writeTagsBatch", { entries }),
    measureLoudness: (groups, options) => jobCall<LoudnessResult>("library.measureLoudness", { groups, threads: options?.threads ?? 0 }),
    getEditableFields: () => call("library.getEditableFields"),
    getFileTags: (trackId) => call("library.getFileTags", { trackId }),
    getFolders: () => call("library.getFolders"),
    planMoves: (items) => call("library.planMoves", { items }),
    moveFiles: (items) => confirmedJobCall<MoveResult>("library.moveFiles", { items }),
    checkRemovable: (keys) => call("library.checkRemovable", { keys }),
    listInbox: (rootId) => jobCall("library.listInbox", { rootId }),
    planImport: (request) => call("library.planImport", { ...request }),
    importFiles: (request, options) => confirmedJobCall<ImportResult>("library.importFiles", { ...request, options: options ?? {} }),
    getPictures: async (trackIds) => {
      const rows = await call<TrackPictures[]>("library.getPictures", { trackIds });
      return rows.map((r) => ({
        ...r,
        pictures: r.pictures.map(withUrl),
        folderImage: r.folderImage ? withUrl(r.folderImage) : null,
      }));
    },
    getArtSources: async (trackIds) => {
      const r = await call<ArtSources>("library.getArtSources", { trackIds: trackIds ?? null });
      const images: ArtSources["images"] = {};
      for (const [name, info] of Object.entries(r.images)) images[name] = withUrl(info);
      return { tracks: r.tracks, images };
    },
    writePictures: (trackIds, action) => jobCall<PictureWriteResult>("library.writePictures", { trackIds, action }),
    saveFolderImage: (trackIds, image, options) =>
      call<FolderImageResult>("library.saveFolderImage", { trackIds, image, replace: !!options?.replace }),
  };

  const images: ImagesApi = {
    import: async (data) => withUrl(await call<ImageInfo>("images.import", { data: await toBase64(data) })),
    get: async (image) => {
      const info = await call<ImageInfo | null>("images.get", { image });
      return info ? withUrl(info) : null;
    },
    resize: async (image, options) =>
      withUrl(await call<ImageInfo>("images.resize", { image, maxSize: options.maxSize, quality: options.quality ?? 90 })),
  };

  const playlists: PlaylistsApi = {
    getTrackIds: (playlistId) => call("playlists.getTrackIds", { playlistId }),
    list: () => call("playlists.list"),
  };

  const exportApi: ExportApi = {
    pickRoot: (options) => call("export.pickRoot", { title: options?.title ?? null }),
    roots: () => call("export.roots"),
    forgetRoot: (rootId) => call("export.forgetRoot", { rootId }),
    presets: () => call("export.presets"),
    encoders: () => call("export.encoders"),
    formatInfo: (format) => call("export.formatInfo", { ...format }),
    checkFfmpeg: (path) => call("export.checkFfmpeg", { path }),
    plan: (request) => call("export.plan", { ...request }),
    sync: (request, options) =>
      jobCall<SyncResult>("export.sync", { ...request, options: options ?? {}, name: options?.name ?? null }),
  };

  const files: FilesApi = {
    openText: (options) => call("files.openText", { title: options?.title ?? null, filters: options?.filters ?? [] }),
    saveText: (text, options) =>
      call("files.saveText", {
        text,
        title: options?.title ?? null,
        defaultName: options?.defaultName ?? null,
        filters: options?.filters ?? [],
      }),
    openImage: async (options) => {
      const info = await call<(ImageInfo & { name: string }) | null>("files.openImage", { title: options?.title ?? null });
      return info ? withUrl(info) : null;
    },
  };

  const playback: PlaybackApi = {
    getState: () => call("playback.getState"),
    getPosition: () => call("playback.getPosition"),
    play: () => voidCall("playback.play"),
    pause: () => voidCall("playback.pause"),
    toggle: () => voidCall("playback.toggle"),
    stop: () => voidCall("playback.stop"),
    next: () => voidCall("playback.next"),
    previous: () => voidCall("playback.previous"),
    seek: (positionMs) => voidCall("playback.seek", { positionMs }),
  };

  const queue: QueueApi = {
    get: () => call("queue.get"),
    insert: (trackIds, at) => voidCall("queue.insert", { trackIds, at }),
    remove: (items) => voidCall("queue.remove", { items }),
    move: (index, trackId, to) => voidCall("queue.move", { index, trackId, to }),
    playAt: (index, trackId) => voidCall("queue.playAt", { index, trackId }),
    clear: () => voidCall("queue.clear"),
    upcoming: (count) => call("queue.upcoming", { count: count ?? null }),
  };

  const jobs: JobsApi = {
    list: () => call("jobs.list"),
    get: async (jobId) => jobHandle(ctx, await call<JobInfo>("jobs.get", { jobId }), cancelJob),
  };

  const settings: SettingsApi = {
    get: (key) => call("settings.get", { key }),
    getAll: () => call("settings.getAll"),
    set: async (key, value) => {
      const stored = await call<SettingValue>("settings.set", { key, value });
      notifySettingChanged(id, key, stored);
      return stored;
    },
    onChange: (handler) => {
      ctx.settingsListeners.add(handler);
      return ctx.track(() => ctx.settingsListeners.delete(handler));
    },
  };

  const data: DataApi = {
    folder: () => call("data.folder"),
    readText: (path) => call("data.readText", { path }),
    writeText: (path, text) => voidCall("data.writeText", { path, text }),
    appendText: (path, text) => voidCall("data.appendText", { path, text }),
    readJson: async (path) => {
      const text = await call<string | null>("data.readText", { path });
      return text === null ? null : JSON.parse(text);
    },
    writeJson: (path, value) => voidCall("data.writeText", { path, text: JSON.stringify(value, null, 2) }),
    list: (path) => call("data.list", { path: path ?? "" }),
    remove: (path) => call("data.remove", { path }),
    fileUrl: (path) => moduleFileUrl(id, `@data/${path}`),
  };

  const events: EventsApi = {
    on: (event, handler) => {
      let set = ctx.handlers.get(event);
      if (!set) {
        set = new Set();
        ctx.handlers.set(event, set);
      }
      const h = handler as (payload: never) => void;
      set.add(h);
      return ctx.track(() => ctx.handlers.get(event)?.delete(h));
    },
  };

  /** Module menu items → Pulsar's, with actions guarded. */
  const toCoreItems = (items: MenuItem[]): ContextMenuItem[] =>
    items.map((item) => ({
      label: String(item.label),
      disabled: !!item.disabled,
      checked: item.checked,
      danger: !!item.danger,
      separator: !!item.separator,
      submenu: item.submenu ? toCoreItems(item.submenu) : undefined,
      action: item.action
        ? () => {
            try {
              Promise.resolve(item.action?.()).catch((e) => reportModuleError(id, `running "${item.label}"`, e));
            } catch (e) {
              reportModuleError(id, `running "${item.label}"`, e);
            }
          }
        : undefined,
    }));

  let menuCount = 0;
  const ui: UiApi = {
    registerView: (view) => {
      ctx.ensureActive();
      const entry = {
        moduleId: id,
        view: {
          id: moduleViewId(id, view.id),
          label: String(view.label),
          icon: view.icon ? svgIcon(view.icon) : <ModuleIcon />,
          Main: mountComponent(id, view.main, "module-mount module-mount--main"),
          Sidebar:
            view.sidebar === false
              ? null
              : view.sidebar
                ? mountComponent(id, view.sidebar)
                : labelSidebar(String(view.label)),
          Right: view.right === false ? null : view.right ? mountComponent(id, view.right) : undefined,
        },
      };
      useModuleStore.getState().addView(entry);
      return ctx.track(() => useModuleStore.getState().removeView(entry));
    },
    registerPanel: (panel) => {
      ctx.ensureActive();
      const entry = {
        key: `${id}/${panel.id}`,
        moduleId: id,
        label: String(panel.label),
        Component: mountComponent(id, panel.mount),
      };
      useModuleStore.getState().addPanel(entry);
      return ctx.track(() => useModuleStore.getState().removePanel(entry));
    },
    registerMenu: (menu, contribute) => {
      ctx.ensureActive();
      if (!["tracks", "album", "queue", "playlist"].includes(menu)) {
        throw new Error(`"${menu}" is not a menu (tracks, album, queue, playlist)`);
      }
      const remove = registerCoreMenu(menu as MenuKind, `module:${id}:${menuCount++}`, (context) => {
        try {
          const items = (contribute as (c: typeof context) => MenuItem[])(context);
          return Array.isArray(items) ? toCoreItems(items) : [];
        } catch (e) {
          reportModuleError(id, "building a menu", e);
          return [];
        }
      });
      return ctx.track(remove);
    },
    registerSettingsPage: (mount) => {
      ctx.ensureActive();
      useModuleStore.getState().setSettingsPage(id, mountComponent(id, mount, "module-mount module-settings-page"));
      return ctx.track(() => useModuleStore.getState().setSettingsPage(id, null));
    },
    registerShortcut: (keys, run) => {
      ctx.ensureActive();
      const guarded = () => {
        try {
          run();
        } catch (e) {
          reportModuleError(id, `running the shortcut ${keys}`, e);
        }
      };
      return ctx.track(claimShortcut(id, keys, guarded));
    },
    showNotice: (text) => {
      ctx.ensureActive();
      useUiStore.getState().showNotice(String(text));
    },
    openView: (viewId) => {
      ctx.ensureActive();
      useUiStore.getState().setActiveView(moduleViewId(id, viewId));
    },
    openSettings: () => {
      ctx.ensureActive();
      useUiStore.getState().openSettings(moduleSettingsCategory(id));
    },
    showMenu: (items, at) => {
      ctx.ensureActive();
      if (items.length === 0) return;
      useUiStore.getState().openContextMenu({ x: at.clientX, y: at.clientY, items: toCoreItems(items) });
    },
    showTrackMenu: (trackIds, at, extra) => {
      ctx.ensureActive();
      const ids = trackIds.filter((t) => useLibraryStore.getState().byId.has(t));
      const first = toCoreItems(extra ?? []);
      if (ids.length === 0 && first.length === 0) return;
      const tracks = ids.length ? trackMenuItems(ids, `module:${id}`) : [];
      useUiStore.getState().openContextMenu({
        x: at.clientX,
        y: at.clientY,
        items: [...first, ...tracks.map((item, i) => (i === 0 && first.length ? { ...item, separator: true } : item))],
      });
    },
    revealTracks: (trackIds) => {
      ctx.ensureActive();
      useLibraryStore.getState().reveal(trackIds);
      useUiStore.getState().setActiveView("library");
    },
    getSelection: () => {
      ctx.ensureActive();
      return currentSelection();
    },
  };

  const prefix = `[module ${id}]`;
  return Object.freeze({
    apiVersion: 1 as const,
    pulsarVersion,
    module: Object.freeze({ id, name: ctx.info.name, version: ctx.info.version, folder: ctx.info.folder }),
    library: Object.freeze(library),
    playback: Object.freeze(playback),
    queue: Object.freeze(queue),
    settings: Object.freeze(settings),
    data: Object.freeze(data),
    events: Object.freeze(events),
    ui: Object.freeze(ui),
    jobs: Object.freeze(jobs),
    files: Object.freeze(files),
    playlists: Object.freeze(playlists),
    images: Object.freeze(images),
    export: Object.freeze(exportApi),
    log: Object.freeze({
      info: (...args: unknown[]) => console.info(prefix, ...args),
      warn: (...args: unknown[]) => console.warn(prefix, ...args),
      error: (...args: unknown[]) => console.error(prefix, ...args),
    }),
  });
}
