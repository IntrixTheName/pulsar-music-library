// The tracks being edited in the Track editor and the unsaved changes: per
// field, the text typed (or nothing = keep). With several tracks, a field
// whose values differ shows "‹keep›" and is written only if changed.

import type { Pulsar, Track, TrackTags } from "pulsar";
import { toText, toValues, type FieldDef } from "./fields";
import type { SaveEntry } from "./save";

/** Draft value of a field cleared in every track (an empty mixed field means "keep"). */
export const CLEAR = "\u0000clear";

export class EditSet {
  trackIds: number[] = [];
  tracks: Track[] = [];
  private tags = new Map<number, TrackTags>();
  /** Field id → text typed. A field missing here keeps its values. */
  draft = new Map<string, string>();
  art: string | null = null;

  constructor(private pulsar: Pulsar) {}

  async load(trackIds: number[]) {
    const ids = trackIds.slice(0, 5000);
    const [tracks, tags, art] = await Promise.all([
      this.pulsar.library.getTracks(ids),
      this.pulsar.library.getTags(ids),
      ids.length ? this.pulsar.library.getArtwork(ids.slice(0, 1)) : Promise.resolve([]),
    ]);
    this.trackIds = tracks.map((t) => t.id);
    this.tracks = tracks;
    this.tags = new Map(tags.map((t) => [t.trackId, t]));
    this.art = art[0]?.url ?? null;
    this.draft.clear();
  }

  valuesOf(trackId: number, id: string): string[] {
    return this.tags.get(trackId)?.fields.find((f) => f.id === id)?.values ?? [];
  }

  /** The current text of a field, or `mixed` when the tracks disagree. */
  original(id: string): { text: string; mixed: boolean } {
    let text: string | null = null;
    for (const t of this.trackIds) {
      const v = toText(this.valuesOf(t, id));
      if (text === null) text = v;
      else if (v !== text) return { text: "", mixed: true };
    }
    return { text: text ?? "", mixed: false };
  }

  /** Custom fields any of the tracks has. */
  customIds(): string[] {
    const ids = new Set<string>();
    for (const t of this.tags.values()) for (const f of t.fields) ids.add(f.id);
    return [...ids];
  }

  get dirty(): boolean {
    return [...this.draft.keys()].some((id) => this.changed(id));
  }

  changed(id: string): boolean {
    const d = this.draft.get(id);
    if (d === undefined) return false;
    const o = this.original(id);
    return o.mixed || (d === CLEAR ? "" : d) !== o.text;
  }

  /** What to write, per track: only fields whose values change for that track. */
  entries(defs: FieldDef[]): SaveEntry[] {
    const out: SaveEntry[] = [];
    for (const trackId of this.trackIds) {
      // No prototype: a field can be named `__proto__`.
      const changes: Record<string, string[]> = Object.create(null);
      const before: Record<string, string[]> = Object.create(null);
      for (const [id, text] of this.draft) {
        if (!this.changed(id)) continue;
        const values = text === CLEAR ? [] : toValues(defs.find((d) => d.id === id), text);
        const current = this.valuesOf(trackId, id);
        if (JSON.stringify(values) === JSON.stringify(current)) continue;
        changes[id] = values;
        before[id] = current;
      }
      if (Object.keys(changes).length) out.push({ trackId, changes, before });
    }
    return out;
  }
}
