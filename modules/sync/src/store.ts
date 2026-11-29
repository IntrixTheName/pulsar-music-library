// Sync profiles (data folder: profiles.json) and the state of each
// profile's preview or sync.

import type { EncoderInfo, ExportRoot, FieldInfo, FormatPreset, Job, PlaylistInfo, Pulsar, SyncPlan, SyncResult } from "pulsar";
import { message } from "../../shared/dom";
import { loadSavedFormats, type SavedFormat } from "../../shared/saved-formats";
import { applySavedFormats, buildRequest, migrateProfile, newProfile, type Built, type Profile } from "./engine";

export interface Run {
  phase: "idle" | "working" | "preview" | "syncing" | "done";
  step: string;
  built: Built | null;
  plan: SyncPlan | null;
  /** The preview must be confirmed before syncing (first sync, many removals). */
  confirm: boolean;
  job: Job<SyncResult> | null;
  progress: { done: number; total: number | null; message: string | null } | null;
  result: SyncResult | null;
  error: string | null;
}

const idle = (): Run => ({ phase: "idle", step: "", built: null, plan: null, confirm: false, job: null, progress: null, result: null, error: null });

export class Store {
  profiles: Profile[] = [];
  selected: string | null = null;
  roots: ExportRoot[] = [];
  playlists: PlaylistInfo[] = [];
  fields: FieldInfo[] = [];
  presets: FormatPreset[] = [];
  encoders: EncoderInfo[] = [];
  /** ffmpeg encoders found; null until ffmpeg's path is set and works. */
  ffmpegEncoders: Record<string, boolean> | null = null;
  savedFormats: SavedFormat[] = [];
  runs = new Map<string, Run>();
  /** Bumped when the editor must be drawn again (not for progress or typing). */
  version = 0;
  private listeners = new Set<() => void>();
  private saveTimer = 0;

  constructor(private pulsar: Pulsar) {}

  subscribe(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  notify() {
    this.listeners.forEach((fn) => fn());
  }

  async load() {
    const saved = await this.pulsar.data.readJson<{ profiles?: Profile[] }>("profiles.json").catch(() => null);
    this.profiles = Array.isArray(saved?.profiles) ? saved!.profiles.map(migrateProfile) : [];
    this.selected = this.profiles[0]?.id ?? null;
    await this.refreshLists();
    await this.refreshSavedFormats();
  }

  /** The saved formats changed on the Settings page (and on load). */
  async refreshSavedFormats() {
    this.savedFormats = await loadSavedFormats(this.pulsar);
    if (applySavedFormats(this.profiles, this.savedFormats)) await this.save();
    // A preview's request holds the old settings.
    for (const [id, run] of this.runs) if (run.phase === "preview") this.runs.set(id, idle());
    this.version++;
    this.notify();
  }

  /** Roots, playlists, fields and presets (they change outside the module). */
  async refreshLists() {
    const [roots, playlists, fields, presets, encoders, ffmpegEncoders] = await Promise.all([
      this.pulsar.export.roots(),
      this.pulsar.playlists.list().catch(() => []),
      this.pulsar.library.getFields().catch(() => []),
      this.pulsar.export.presets(),
      this.pulsar.export.encoders(),
      this.setting("ffmpeg_path")
        .then((path) => (path ? this.pulsar.export.checkFfmpeg(String(path)) : null))
        .then((info) => info?.encoders ?? null)
        .catch(() => null),
    ]);
    Object.assign(this, { roots, playlists, fields, presets, encoders, ffmpegEncoders });
    this.version++;
    this.notify();
  }

  /**
   * Playlists were added, renamed or removed. Redraws only when the list
   * changed, so a field being typed in keeps its focus otherwise.
   */
  async refreshPlaylists() {
    const playlists = await this.pulsar.playlists.list().catch(() => null);
    if (!playlists || JSON.stringify(playlists) === JSON.stringify(this.playlists)) return;
    this.playlists = playlists;
    this.version++;
    this.notify();
  }

  profile(): Profile | null {
    return this.profiles.find((p) => p.id === this.selected) ?? null;
  }

  run(id: string): Run {
    if (!this.runs.has(id)) this.runs.set(id, idle());
    return this.runs.get(id)!;
  }

  /** Save soon; `redraw`: the editor's structure changed (else typing). */
  changed(redraw = false) {
    clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => void this.save(), 400);
    const r = this.selected ? this.runs.get(this.selected) : null;
    // A preview no longer matches the edited profile.
    if (r && r.phase === "preview") this.runs.set(this.selected!, idle());
    if (redraw) this.version++;
    this.notify();
  }

  select(id: string) {
    this.selected = id;
    this.version++;
    this.notify();
  }

  async save() {
    clearTimeout(this.saveTimer);
    await this.pulsar.data.writeJson("profiles.json", { version: 1, profiles: this.profiles });
  }

  add(): Profile {
    const p = newProfile(`Profile ${this.profiles.length + 1}`);
    this.profiles.push(p);
    this.selected = p.id;
    this.changed(true);
    return p;
  }

  async remove(id: string) {
    this.profiles = this.profiles.filter((p) => p.id !== id);
    this.runs.delete(id);
    if (this.selected === id) this.selected = this.profiles[0]?.id ?? null;
    await this.save();
    this.version++;
    this.notify();
  }

  private set(id: string, patch: Partial<Run>) {
    Object.assign(this.run(id), patch);
    this.notify();
  }

  private async setting(key: string): Promise<unknown> {
    return this.pulsar.settings.get(key);
  }

  /**
   * Build the request and plan it; `sync` continues into the sync unless it
   * must be confirmed. `force` (Full re-sync) writes everything selected again.
   */
  async preview(profile: Profile, sync: boolean, force = false) {
    const id = profile.id;
    if (this.run(id).phase === "working" || this.run(id).phase === "syncing") return;
    this.runs.set(id, { ...idle(), phase: "working", step: "Selecting tracks…" });
    this.notify();
    try {
      const built = await buildRequest(this.pulsar, profile, (step) => this.set(id, { step }));
      built.request.force = force;
      this.set(id, { step: "Comparing with the destination…", built });
      const plan = await this.pulsar.export.plan(built.request);
      const threshold = Number(await this.setting("removal_threshold")) || 0;
      // An empty selection is never synced right away: nothing would be
      // written, and every file of the profile would be deleted.
      const empty = built.count === 0;
      const confirm = force || (empty ? plan.remove.length > 0 : plan.firstSync || plan.remove.length > threshold);
      this.set(id, { phase: "preview", plan, confirm, step: "" });
      if (sync && !confirm && !empty) await this.sync(profile);
    } catch (e) {
      this.set(id, { phase: "idle", step: "", error: message(e) });
    }
  }

  /** Run the sync of the request the preview built. */
  async sync(profile: Profile, opts: { removeAll?: boolean } = {}) {
    const id = profile.id;
    const r = this.run(id);
    let request = r.built?.request;
    if (opts.removeAll) {
      if (!profile.rootId) return;
      request = { rootId: profile.rootId, profileId: id, items: [], playlists: [], force: false };
      // The last preview doesn't describe this run.
      this.set(id, { plan: null, built: null, confirm: false });
    }
    if (!request) return;
    try {
      const ffmpeg = String((await this.setting("ffmpeg_path")) ?? "");
      const threads = Number(await this.setting("threads")) || 0;
      const job = await this.pulsar.export.sync(request, { allowRemovals: true, ffmpeg, threads, name: profile.name });
      this.set(id, { phase: "syncing", job, step: "", progress: { done: 0, total: null, message: null }, error: null });
      const off = job.onProgress((info) => this.set(id, { progress: { done: info.done, total: info.total, message: info.message } }));
      try {
        const result = await job.done;
        this.set(id, { phase: "done", result, job: null });
      } catch (e) {
        const partial = job.info().result as SyncResult | null;
        if (e instanceof Error && e.name === "AbortError") this.set(id, { phase: "done", result: partial ? { ...partial, cancelled: true } : null, job: null, error: partial ? null : "Cancelled." });
        else this.set(id, { phase: "idle", job: null, error: message(e) });
      } finally {
        off();
      }
    } catch (e) {
      this.set(id, { phase: "idle", error: message(e) });
    }
    await this.refreshLists();
  }
}
