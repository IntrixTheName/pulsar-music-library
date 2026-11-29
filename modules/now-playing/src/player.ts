// The player state every Now Playing view shares: the playing track with its
// artwork, tags and lyrics, the playback state, an interpolated position,
// and what plays next. Views (built-in and custom) get it as their `ctx`
// (see ViewContext); it is created once when the module activates.

import type { Lyrics, PlaybackState, Pulsar, SettingValue, Track, TrackTags, Unsubscribe } from "pulsar";
import { formatTime, h, message } from "../../shared/dom";

/** The playing track and what Pulsar knows about it. */
export interface Current {
  track: Track;
  /** Artwork URL, null when the track has none. */
  art: string | null;
  tags: TrackTags | null;
  /** Synchronized versions first. */
  lyrics: Lyrics[];
}

/** A queue entry with its track and artwork. */
export interface Entry {
  /** Queue index (for `pulsar.queue.playAt`), null for history entries that left the queue. */
  index: number | null;
  track: Track;
  art: string | null;
}

/**
 * What a view's `mount(element, ctx)` receives. Custom views (views/<name>.js
 * in the module's data folder) get the same object.
 */
export interface ViewContext {
  /** The full module API. */
  pulsar: Pulsar;
  /** The playing track, null when nothing plays. */
  current(): Current | null;
  state(): PlaybackState | null;
  /** Position now (interpolated between position events while playing). */
  positionMs(): number;
  /** The playing track changed (called after its info has loaded). */
  onTrack(handler: (current: Current | null) => void): Unsubscribe;
  /** Play/pause/stop, volume, mode… */
  onState(handler: (state: PlaybackState) => void): Unsubscribe;
  /** Every animation frame while playing, and after seeks. */
  onTick(handler: (positionMs: number, durationMs: number | null) => void): Unsubscribe;
  /** The queue or the playback mode changed (what plays next may differ). */
  onQueue(handler: () => void): Unsubscribe;
  /** What plays next, in playback-mode order. */
  upcoming(count: number): Promise<Entry[]>;
  /** What played before the current track, most recent last. */
  recent(count: number): Promise<Entry[]>;
  /** The module's settings (current values). */
  setting<T = SettingValue>(key: string): T;
  /** A setting changed. */
  onSetting(handler: (key: string, value: SettingValue) => void): Unsubscribe;
  formatTime(ms: number | null | undefined): string;
  /** `h(tag, attrs, ...children)` element builder. */
  h: typeof h;
}


export class Player {
  readonly pulsar: Pulsar;
  private settings: Record<string, SettingValue> = {};
  private playback: PlaybackState | null = null;
  private now: Current | null = null;
  private loadingId: number | null = null;
  /** Tracks played this session (ids), most recent last; for the Jukebox. */
  private history: number[] = [];
  private trackHandlers: Set<(c: Current | null) => void> = new Set();
  private stateHandlers: Set<(s: PlaybackState) => void> = new Set();
  private tickHandlers: Set<(pos: number, dur: number | null) => void> = new Set();
  private queueHandlers: Set<() => void> = new Set();
  private settingHandlers: Set<(key: string, value: SettingValue) => void> = new Set();
  private frame = 0;
  private trackCache = new Map<number, Track>();
  private artCache = new Map<number, string | null>();
  private ready: Promise<void>;

  constructor(pulsar: Pulsar) {
    this.pulsar = pulsar;
    const { events } = pulsar;
    events.on("playback.state_changed", (s) => {
      const modeChanged = this.playback?.mode !== s.mode;
      this.playback = s;
      this.stateHandlers.forEach((fn) => fn(s));
      this.kick();
      if (modeChanged) this.queueHandlers.forEach((fn) => fn());
    });
    events.on("playback.position", (p) => {
      if (!this.playback || p.trackId !== this.playback.trackId) return;
      this.playback = { ...this.playback, ...p };
      this.kick();
    });
    events.on("playback.track_changed", (c) => {
      if (c.previousTrackId !== null) {
        this.history.push(c.previousTrackId);
        if (this.history.length > 50) this.history.shift();
      }
      if (this.playback) this.playback = { ...this.playback, trackId: c.trackId, queueIndex: c.queueIndex };
      void this.load(c.trackId);
    });
    events.on("queue.changed", () => this.queueHandlers.forEach((fn) => fn()));
    const refresh = ({ trackIds }: { trackIds: number[] }) => {
      for (const id of trackIds) {
        this.trackCache.delete(id);
        this.artCache.delete(id);
      }
      if (this.now && trackIds.includes(this.now.track.id)) void this.load(this.now.track.id);
    };
    events.on("library.tracks_changed", refresh);
    events.on("library.tracks_moved", refresh);
    events.on("library.reset", () => {
      this.trackCache.clear();
      this.artCache.clear();
      this.history = [];
    });
    pulsar.settings.onChange((key, value) => {
      this.settings[key] = value;
      this.settingHandlers.forEach((fn) => fn(key, value));
    });
    this.ready = (async () => {
      this.settings = await pulsar.settings.getAll();
      this.playback = await pulsar.playback.getState();
      await this.load(this.playback.trackId);
    })().catch((e) => pulsar.log.error("could not read the player state", e));
  }

  /** Resolves once settings and the first state are known. */
  whenReady() {
    return this.ready;
  }

  setting<T = SettingValue>(key: string): T {
    return this.settings[key] as T;
  }

  private async load(trackId: number | null) {
    this.loadingId = trackId;
    if (trackId === null) {
      this.now = null;
      this.trackHandlers.forEach((fn) => fn(null));
      return;
    }
    try {
      const { library } = this.pulsar;
      const [[track], [art], [tags], [lyrics]] = await Promise.all([
        library.getTracks([trackId]),
        library.getArtwork([trackId]),
        library.getTags([trackId]),
        library.getLyrics([trackId]),
      ]);
      if (this.loadingId !== trackId) return; // changed meanwhile
      this.now = track ? { track, art: art?.url ?? null, tags: tags ?? null, lyrics: lyrics?.lyrics ?? [] } : null;
    } catch (e) {
      this.pulsar.log.error("could not load the playing track", e);
      this.now = null;
    }
    this.trackHandlers.forEach((fn) => fn(this.now));
  }

  positionMs(): number {
    const s = this.playback;
    if (!s) return 0;
    const elapsed = s.status === "playing" ? Math.max(0, Date.now() - s.sampledAt) : 0;
    const pos = s.positionMs + elapsed;
    return s.durationMs ? Math.min(pos, s.durationMs) : pos;
  }

  /** Run the tick listeners now, and every frame while playing. */
  private kick() {
    if (this.frame || this.tickHandlers.size === 0) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      const pos = this.positionMs();
      const dur = this.playback?.durationMs ?? null;
      this.tickHandlers.forEach((fn) => fn(pos, dur));
      if (this.playback?.status === "playing") this.kick();
    });
  }

  /** Tracks and artwork by id, cached. */
  async entries(items: { index: number | null; trackId: number }[]): Promise<Entry[]> {
    const missing = [...new Set(items.map((i) => i.trackId).filter((id) => !this.trackCache.has(id)))];
    if (missing.length) {
      const [tracks, arts] = await Promise.all([
        this.pulsar.library.getTracks(missing),
        this.pulsar.library.getArtwork(missing),
      ]);
      tracks.forEach((t) => this.trackCache.set(t.id, t));
      arts.forEach((a) => this.artCache.set(a.trackId, a.url));
    }
    return items.flatMap((i) => {
      const track = this.trackCache.get(i.trackId);
      return track ? [{ index: i.index, track, art: this.artCache.get(i.trackId) ?? null }] : [];
    });
  }

  async upcoming(count: number): Promise<Entry[]> {
    return this.entries(await this.pulsar.queue.upcoming(count));
  }

  /**
   * What played before: in shuffle, this session's history; otherwise the
   * queue items before the current one (what Previous goes back through).
   */
  async recent(count: number): Promise<Entry[]> {
    if (count <= 0) return [];
    const state = this.playback;
    if (state?.mode !== "shuffle") {
      const q = await this.pulsar.queue.get();
      if (q.currentIndex !== null) {
        const items = [];
        for (let i = Math.max(0, q.currentIndex - count); i < q.currentIndex; i++) {
          items.push({ index: i, trackId: q.trackIds[i] });
        }
        return this.entries(items);
      }
    }
    return this.entries(this.history.slice(-count).map((trackId) => ({ index: null, trackId })));
  }

  /** The `ctx` handed to a view; its subscriptions end with `dispose`. */
  context(): { ctx: ViewContext; dispose: () => void } {
    const owned: (() => void)[] = [];
    const sub = <T>(set: Set<T>, fn: T): Unsubscribe => {
      set.add(fn);
      const off = () => {
        set.delete(fn);
      };
      owned.push(off);
      return off;
    };
    const ctx: ViewContext = {
      pulsar: this.pulsar,
      current: () => this.now,
      state: () => this.playback,
      positionMs: () => this.positionMs(),
      onTrack: (fn) => sub(this.trackHandlers, fn),
      onState: (fn) => sub(this.stateHandlers, fn),
      onTick: (fn) => {
        const off = sub(this.tickHandlers, fn);
        this.kick();
        return off;
      },
      onQueue: (fn) => sub(this.queueHandlers, fn),
      upcoming: (count) => this.upcoming(count),
      recent: (count) => this.recent(count),
      setting: (key) => this.setting(key),
      onSetting: (fn) => sub(this.settingHandlers, fn),
      formatTime,
      h,
    };
    return { ctx, dispose: () => owned.forEach((off) => off()) };
  }

  /** Report a failed action in the status bar. */
  notice(e: unknown) {
    this.pulsar.ui.showNotice(message(e));
  }
}
