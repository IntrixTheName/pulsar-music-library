// The Convert view: move or copy values from one tag key to another, optionally
// mapping values on the way (MusicBee's LOVE RATING "L" → Pulsar's favorite).
// Keys are native ("TIT1", "GRP1"), since one field can be held in several.
// A preview lists every change; writing is a job with the same undo as a save.

import type { Pulsar, Track } from "pulsar";
import { h, message, replace } from "../../shared/dom";
import type { BatchModel } from "./batch";
import { lastSave, save, undoLast, type SaveEntry } from "./save";

type Conflict = "skip" | "overwrite" | "append";

/** Writing to this target stars the track through Pulsar's favorites call. */
const FAVORITE = "favorite";
const MAX_PREVIEW_ROWS = 500;

interface Change {
  track: Track;
  source: string[];
  targetBefore: string[];
  /** What the target will hold; for favorites, whether the track gets starred. */
  targetAfter: string[];
  /** Why nothing is written for this track. */
  skip: string | null;
}

/** "L = 1" lines → map; "=" splits, the text is trimmed. */
export function parseValueMap(text: string): Map<string, string> {
  const map = new Map<string, string>();
  for (const line of text.split(/\r?\n/)) {
    const i = line.indexOf("=");
    if (i > 0) map.set(line.slice(0, i).trim(), line.slice(i + 1).trim());
  }
  return map;
}

/** The change for one track, as a pure function so the rules are easy to read. */
export function planChange(source: string[], targetBefore: string[], conflict: Conflict, map: Map<string, string>): { after: string[]; skip: string | null } {
  const mapped = source.map((v) => map.get(v.trim()) ?? v).filter((v) => v.trim());
  if (!mapped.length) return { after: targetBefore, skip: "the value maps to nothing" };
  if (!targetBefore.length) return { after: mapped, skip: null };
  if (conflict === "skip") return { after: targetBefore, skip: "the target already has a value" };
  if (conflict === "overwrite") return { after: mapped, skip: null };
  return { after: [...new Set([...targetBefore, ...mapped])], skip: null };
}

const placeholders = (n: number) => Array(n).fill("?").join(",");

export function mountConvert(pulsar: Pulsar, root: HTMLElement, batch: BatchModel): () => void {
  const source = h("select", { class: "pulsar-select" });
  const target = h("input", { class: "pulsar-input", list: "te-convert-keys", placeholder: "Target key, e.g. GRP1" });
  const keys = h("datalist", { id: "te-convert-keys" });
  const action = h("select", { class: "pulsar-select" }, h("option", { value: "move" }, "Move"), h("option", { value: "copy" }, "Copy"));
  const conflict = h(
    "select",
    { class: "pulsar-select", title: "When the target already has a value" },
    h("option", { value: "skip" }, "Skip the track"),
    h("option", { value: "overwrite" }, "Overwrite it"),
    h("option", { value: "append" }, "Add to it"),
  );
  const scope = h("select", { class: "pulsar-select" });
  const map = h("textarea", { class: "pulsar-textarea te-convert-map", rows: "3", placeholder: "Optional, one per line: L = 1", spellcheck: "false" });
  const previewBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Preview");
  const writeBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small", disabled: true }, "Write");
  const cancelBtn = h("button", { class: "pulsar-button pulsar-button--small", hidden: true }, "Cancel");
  const undoBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Undo last save");
  const status = h("div", { class: "te-status" });
  const body = h("div", { class: "pulsar-scroll te-convert-preview" });
  const row = (label: string, ...children: (HTMLElement | string)[]) => h("label", { class: "te-convert-row" }, h("span", { class: "pulsar-muted" }, label), ...children);
  root.append(
    keys,
    h(
      "div",
      { class: "pulsar-panel te-convert" },
      h(
        "div",
        { class: "te-convert-form" },
        row("From key", source),
        row("To key", target),
        row("Action", action),
        row("If the target has a value", conflict),
        row("Tracks", scope),
        row("Change values", map),
        h("div", { class: "pulsar-faint te-convert-help" }, "Keys are as stored in the file. Set the target to “favorite” to star tracks: a value that maps to 0 or nothing doesn't star."),
      ),
      h("div", { class: "pulsar-toolbar te-batch-bar" }, previewBtn, writeBtn, cancelBtn, h("span", { class: "pulsar-spacer" }), undoBtn),
      status,
      body,
    ),
  );

  let gone = false;
  let changes: Change[] = [];
  let shown = "";
  let cancel: (() => void) | null = null;
  const settings = () => JSON.stringify([source.value, target.value, action.value, conflict.value, scope.value, map.value]);

  const loadKeys = async () => {
    const [found, fields] = await Promise.all([
      pulsar.library.query("SELECT tag_key, tag_name, COUNT(DISTINCT track_id) FROM tag_values GROUP BY tag_key ORDER BY tag_name, tag_key"),
      pulsar.library.getFields(),
    ]);
    if (gone) return;
    const keep = source.value;
    replace(
      source,
      h("option", { value: "" }, "Choose a key…"),
      found.rows.map(([key, name, n]) => h("option", { value: String(key) }, `${key}${name && name !== key ? ` (${name})` : ""}: ${Number(n).toLocaleString()}`)),
    );
    source.value = keep;
    const all = new Set<string>(["favorite", ...found.rows.map(([key]) => String(key)), ...fields.flatMap((f) => f.keys)]);
    replace(keys, [...all].sort().map((k) => h("option", { value: k })));
    const chosen = batch.trackIds.length;
    const pick = scope.value;
    replace(
      scope,
      h("option", { value: "all" }, "All tracks with this key"),
      chosen ? h("option", { value: "batch" }, `Only the ${chosen.toLocaleString()} tracks opened in Batch`) : null,
    );
    if (pick === "batch" && chosen) scope.value = "batch";
  };

  const drawUndo = async () => {
    const last = await lastSave(pulsar);
    if (gone) return;
    undoBtn.disabled = !last;
    undoBtn.title = last ? `Undo: ${last.label} on ${last.count} track${last.count === 1 ? "" : "s"}` : "Nothing to undo";
  };

  /** Values per track of these keys. */
  const valuesOf = async (keyList: string[], scopeIds: number[] | null): Promise<Map<number, string[]>> => {
    const out = new Map<number, string[]>();
    const read = async (filter: string) => {
      const r = await pulsar.library.query(
        `SELECT track_id, value FROM tag_values WHERE tag_key IN (${placeholders(keyList.length)})${filter} ORDER BY track_id, tag_key, value_index`,
        keyList,
      );
      for (const [id, value] of r.rows) {
        if (value === null || !String(value).trim()) continue;
        const list = out.get(Number(id)) ?? [];
        list.push(String(value));
        out.set(Number(id), list);
      }
    };
    if (scopeIds === null) await read("");
    else for (let i = 0; i < scopeIds.length; i += 900) await read(` AND track_id IN (${scopeIds.slice(i, i + 900).join(",")})`);
    return out;
  };

  /** The target as the user wrote it: a key, a field's id or its name. */
  const targetKeys = async (text: string): Promise<{ key: string; read: string[] }> => {
    const fields = await pulsar.library.getFields();
    const lower = text.toLowerCase();
    // A key names itself; a field's id or name stands for all of its keys.
    const byKey = fields.find((f) => f.keys.includes(text));
    if (byKey) return { key: text, read: [text] };
    const field = fields.find((f) => f.id.toLowerCase() === lower || f.name.toLowerCase() === lower);
    return field ? { key: field.id, read: field.keys } : { key: text, read: [text] };
  };

  const preview = async () => {
    writeBtn.disabled = true;
    changes = [];
    const from = source.value;
    const to = target.value.trim();
    if (!from || !to) {
      status.textContent = "Choose a source key and a target key.";
      replace(body);
      return;
    }
    if (from === to) {
      status.textContent = "The source and target are the same key.";
      replace(body);
      return;
    }
    status.textContent = "Reading…";
    try {
      const scopeIds = scope.value === "batch" ? batch.trackIds : null;
      const sources = await valuesOf([from], scopeIds);
      const toFavorite = to.toLowerCase() === FAVORITE;
      const { read } = toFavorite ? { read: [] as string[] } : await targetKeys(to);
      const ids = [...sources.keys()];
      const targets = read.length && ids.length ? await valuesOf(read, ids) : new Map<number, string[]>();
      const tracks = new Map((await pulsar.library.getTracks(ids)).map((t) => [t.id, t]));
      const valueMap = parseValueMap(map.value);
      for (const id of ids) {
        const track = tracks.get(id);
        if (!track) continue;
        const src = sources.get(id) ?? [];
        if (toFavorite) {
          const mapped = src.map((v) => valueMap.get(v.trim()) ?? v).filter((v) => v.trim() && v.trim() !== "0");
          const before = track.favorite ? ["★"] : [];
          changes.push({
            track,
            source: src,
            targetBefore: before,
            targetAfter: mapped.length ? ["★"] : before,
            skip: mapped.length ? null : "the value maps to nothing",
          });
          continue;
        }
        const before = targets.get(id) ?? [];
        const { after, skip } = planChange(src, before, conflict.value as Conflict, valueMap);
        changes.push({ track, source: src, targetBefore: before, targetAfter: after, skip });
      }
      shown = settings();
      draw();
    } catch (e) {
      status.textContent = message(e);
      replace(body);
    }
  };

  const draw = () => {
    const writes = changes.filter((c) => !c.skip);
    const skips = changes.length - writes.length;
    status.textContent = changes.length
      ? `${writes.length.toLocaleString()} track${writes.length === 1 ? "" : "s"} will change${skips ? `, ${skips.toLocaleString()} skipped` : ""}.`
      : "No track has a value for this key.";
    writeBtn.disabled = writes.length === 0;
    const rows = changes.slice(0, MAX_PREVIEW_ROWS).map((c) =>
      h(
        "tr",
        { class: c.skip ? "is-dimmed" : null, title: c.track.path },
        h("td", null, c.track.title),
        h("td", null, c.source.join("; ")),
        h("td", null, c.targetBefore.join("; ")),
        h("td", null, c.skip ? `Skipped: ${c.skip}` : c.targetAfter.join("; ")),
      ),
    );
    replace(
      body,
      changes.length
        ? h(
            "table",
            { class: "pulsar-table" },
            h("thead", null, h("tr", null, h("th", null, "Track"), h("th", null, "From"), h("th", null, "Target now"), h("th", null, "Target after"))),
            h("tbody", null, rows),
          )
        : null,
      changes.length > MAX_PREVIEW_ROWS ? h("div", { class: "te-status pulsar-muted" }, `Showing the first ${MAX_PREVIEW_ROWS} of ${changes.length.toLocaleString()} tracks.`) : null,
    );
  };

  const write = async () => {
    if (shown !== settings()) {
      status.textContent = "The settings changed since the preview. Preview again.";
      writeBtn.disabled = true;
      return;
    }
    const from = source.value;
    const to = target.value.trim();
    const move = action.value === "move";
    const toFavorite = to.toLowerCase() === FAVORITE;
    const writes = changes.filter((c) => !c.skip);
    writeBtn.disabled = true;
    previewBtn.disabled = true;
    try {
      const { key } = toFavorite ? { key: FAVORITE } : await targetKeys(to);
      const label = `${move ? "Move" : "Copy"} ${from} to ${to}`;
      // Stars go through the favorites call, with whatever tag it is set up to use.
      const star = toFavorite ? writes.filter((c) => !c.track.favorite).map((c) => c.track.id) : [];
      if (star.length) {
        const starred = await pulsar.library.setFavorite(star, true);
        if (starred.failed.length) throw new Error(starred.failed[0].reason);
      }
      const entries: SaveEntry[] = writes.flatMap((c) => {
        // No prototype: a file's tag key can be `__proto__`.
        const changed: Record<string, string[]> = Object.create(null);
        const before: Record<string, string[]> = Object.create(null);
        if (!toFavorite) {
          changed[key] = c.targetAfter;
          before[key] = c.targetBefore;
        }
        if (move) {
          changed[from] = [];
          before[from] = c.source;
        }
        return Object.keys(changed).length ? [{ trackId: c.track.id, changes: changed, before }] : [];
      });
      cancelBtn.hidden = entries.length < 2;
      const result = await save(
        pulsar,
        entries,
        label,
        (done, total) => (status.textContent = `Writing ${done.toLocaleString()} of ${total.toLocaleString()}…`),
        (fn) => {
          cancel = fn;
        },
        star,
      );
      const written = Math.max(result.updated.length, star.length);
      replace(
        status,
        `${written.toLocaleString()} track${written === 1 ? "" : "s"} written.`,
        result.failed.length
          ? h("ul", { class: "te-failures" }, result.failed.slice(0, 50).map((f) => h("li", { class: "pulsar-error" }, f.reason)))
          : null,
      );
      changes = [];
      replace(body);
      await loadKeys();
    } catch (e) {
      status.textContent = message(e);
    } finally {
      cancel = null;
      cancelBtn.hidden = true;
      previewBtn.disabled = false;
      void drawUndo();
    }
  };

  previewBtn.addEventListener("click", () => void preview());
  writeBtn.addEventListener("click", () => void write());
  cancelBtn.addEventListener("click", () => cancel?.());
  undoBtn.addEventListener("click", async () => {
    undoBtn.disabled = true;
    try {
      const result = await undoLast(pulsar, (done, total) => (status.textContent = `Undoing ${done.toLocaleString()} of ${total.toLocaleString()}…`));
      status.textContent = result?.failed.length ? result.failed[0].reason : "Undone.";
      changes = [];
      replace(body);
      writeBtn.disabled = true;
      await loadKeys();
    } catch (e) {
      status.textContent = message(e);
    }
    void drawUndo();
  });
  void loadKeys().catch((e) => (status.textContent = message(e)));
  void drawUndo();
  return () => {
    gone = true;
  };
}
