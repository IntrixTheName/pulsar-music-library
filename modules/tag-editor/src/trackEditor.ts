// The Track editor: the selected tracks' fields, laid out in groups (the
// layout is edited on the module's Settings page). Used as the "Tags" panel
// beside the queue and as the Track view of the Tag Editor.

import type { Pulsar } from "pulsar";
import { h, message, replace } from "../../shared/dom";
import { CLEAR, EditSet } from "./editset";
import { familyOf, loadFields, loadLayout, storable, type FieldDef, type LayoutField } from "./fields";
import { lastSave, save, undoLast } from "./save";

export function mountTrackEditor(pulsar: Pulsar, root: HTMLElement, opts: { compact: boolean }): () => void {
  const set = new EditSet(pulsar);
  // Picture editing belongs to the Artwork Manager: the cover opens Pulsar's
  // track menu, where it adds "Open in Artwork Manager" when it is turned on.
  const art = h("div", { class: "te-art", title: "Artwork: click for the track menu (Open in Artwork Manager)" });
  art.addEventListener("click", (e) => {
    if (set.trackIds.length) pulsar.ui.showTrackMenu(set.trackIds, e);
  });
  const title = h("div", { class: "te-title" });
  const sub = h("div", { class: "te-sub pulsar-muted" });
  const saveBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small" }, "Save");
  const revertBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Revert");
  const undoBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Write back the values from before the last save" }, "Undo last save");
  const status = h("div", { class: "te-status" });
  const body = h("div", { class: "pulsar-scroll te-body" });
  root.append(
    h(
      "div",
      { class: `pulsar-panel te ${opts.compact ? "te--compact" : ""}` },
      h("div", { class: "te-head" }, art, h("div", { class: "te-head-text" }, title, sub)),
      h("div", { class: "te-actions" }, saveBtn, revertBtn, h("span", { class: "pulsar-spacer" }), undoBtn),
      status,
      body,
    ),
  );

  let defs: FieldDef[] = [];
  let gone = false;
  let saving = false;
  let pendingSelection: number[] | null = null;
  const inputs = new Map<string, HTMLInputElement | HTMLTextAreaElement>();

  const setStatus = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "pulsar-error" : "pulsar-muted" }, text) : null);

  const drawHead = () => {
    const n = set.trackIds.length;
    const t = set.tracks[0];
    replace(art, set.art ? h("img", { src: set.art, alt: "" }) : h("div", { class: "te-art-empty" }, "♪"));
    title.textContent = n === 0 ? "No tracks selected" : n === 1 ? t.title : `${n.toLocaleString()} tracks`;
    const same = (pick: (x: typeof t) => string | null) => {
      const v = set.tracks.map(pick);
      return v.every((x) => x === v[0]) ? (v[0] ?? "") : "";
    };
    sub.textContent = n === 0 ? "Select tracks in the Library or a playlist." : [same((x) => x.artist), same((x) => x.album)].filter(Boolean).join(" — ");
    const dirty = set.dirty;
    saveBtn.disabled = !dirty || saving;
    revertBtn.disabled = !dirty || saving;
    for (const [id, input] of inputs) input.closest(".te-field")?.classList.toggle("is-changed", set.changed(id));
  };

  const fieldRow = (lf: LayoutField): HTMLElement | null => {
    const def = defs.find((d) => d.id === lf.id);
    if (!def) return null;
    const families = [...new Set(set.tracks.map(familyOf))];
    const blocked = families.filter((f) => !storable(def, f));
    const o = set.original(def.id);
    const input = lf.multiline
      ? h("textarea", { class: "pulsar-textarea te-input", rows: "3", spellcheck: "false" })
      : h("input", { class: "pulsar-input te-input", spellcheck: "false" });
    input.value = set.draft.has(def.id) ? (set.draft.get(def.id) === CLEAR ? "" : (set.draft.get(def.id) as string)) : o.text;
    if (o.mixed) input.placeholder = "‹keep›";
    input.disabled = blocked.length > 0 || set.trackIds.length === 0;
    input.addEventListener("input", () => {
      if (o.mixed && input.value === "") set.draft.delete(def.id);
      else set.draft.set(def.id, input.value);
      drawHead();
    });
    inputs.set(def.id, input);
    const clear = o.mixed
      ? h(
          "button",
          {
            class: "pulsar-icon-button te-clear",
            title: "Clear this field in every selected track",
            onclick: () => {
              set.draft.set(def.id, CLEAR);
              input.value = "";
              input.placeholder = "(cleared)";
              drawHead();
            },
          },
          "×",
        )
      : null;
    return h(
      "label",
      {
        class: `te-field te-field--${lf.width}${o.mixed ? " is-mixed" : ""}`,
        title: blocked.length ? `Can't be stored in ${blocked.join(", ")} files` : def.multi ? "Several values: separate them with ;" : null,
      },
      h("span", { class: "te-label" }, def.name, def.multi ? h("span", { class: "pulsar-faint" }, " ;") : null),
      h("span", { class: "te-control" }, input, clear),
    );
  };

  const drawBody = async () => {
    inputs.clear();
    if (!set.trackIds.length) {
      replace(body, h("div", { class: "pulsar-empty" }, "Select tracks in the Library or a playlist to edit their tags."));
      return;
    }
    const layout = await loadLayout(pulsar);
    if (gone) return;
    const placed = new Set(layout.flatMap((g) => g.fields.map((f) => f.id)));
    const groups = layout.map((g) =>
      h(
        "section",
        { class: "te-group" },
        h("div", { class: "pulsar-section-header" }, g.name),
        h("div", { class: "te-grid" }, g.fields.map(fieldRow)),
      ),
    );
    // Custom fields the tracks have (and any not placed in the layout).
    const custom = set
      .customIds()
      .filter((id) => !placed.has(id) && defs.some((d) => d.id === id && d.custom));
    const addInput = h("input", { class: "pulsar-input te-add", placeholder: "Add a custom field…", title: "A field name such as MOOD SCORE; press Enter" });
    addInput.addEventListener("keydown", (e) => {
      if (e.key !== "Enter") return;
      const name = addInput.value.trim();
      if (!name) return;
      if (!defs.some((d) => d.id === name)) defs.push({ id: name, name, multi: false, custom: true, formats: [] });
      addedCustom.add(name);
      void drawBody();
    });
    const customIds = [...new Set([...custom, ...addedCustom])];
    replace(
      body,
      groups,
      h(
        "section",
        { class: "te-group" },
        h("div", { class: "pulsar-section-header" }, "Custom fields"),
        h("div", { class: "te-grid" }, customIds.map((id) => fieldRow({ id, width: "full" }))),
        h("div", { class: "te-add-row" }, addInput),
      ),
    );
    drawHead();
  };
  const addedCustom = new Set<string>();

  const drawUndo = async () => {
    const last = await lastSave(pulsar);
    undoBtn.disabled = !last || saving;
    undoBtn.title = last ? `Undo “${last.label}” (${new Date(last.at).toLocaleString()})` : "Nothing to undo";
  };

  const load = async (ids: number[]) => {
    try {
      await set.load(ids);
    } catch (e) {
      setStatus(message(e), true);
    }
    if (gone) return;
    pendingSelection = null;
    addedCustom.clear();
    drawHead();
    await drawBody();
  };

  saveBtn.addEventListener("click", async () => {
    const entries = set.entries(defs);
    if (!entries.length) return;
    const names = [...new Set(entries.flatMap((e) => Object.keys(e.changes)))].map((id) => defs.find((d) => d.id === id)?.name ?? id);
    const label = `${names.join(", ")} on ${entries.length} track${entries.length === 1 ? "" : "s"}`;
    saving = true;
    drawHead();
    setStatus(entries.length > 1 ? `Saving 0 of ${entries.length}…` : "Saving…");
    try {
      const result = await save(pulsar, entries, label, (done, total) => setStatus(`Saving ${done} of ${total}…`));
      const failed = result.failed.length;
      setStatus(
        failed
          ? `Saved ${result.updated.length}; ${failed} not saved: ${result.failed[0].reason}`
          : `Saved ${result.updated.length} track${result.updated.length === 1 ? "" : "s"}.`,
        failed > 0,
      );
    } catch (e) {
      setStatus(message(e), true);
    }
    saving = false;
    await load(set.trackIds);
    await drawUndo();
  });
  revertBtn.addEventListener("click", () => {
    set.draft.clear();
    setStatus("");
    void (pendingSelection ? load(pendingSelection) : drawBody());
  });
  undoBtn.addEventListener("click", async () => {
    const last = await lastSave(pulsar);
    if (!last || !window.confirm(`Undo “${last.label}”? The previous values are written back.`)) return;
    saving = true;
    setStatus("Undoing…");
    try {
      const result = await undoLast(pulsar, (d, t) => setStatus(`Undoing ${d} of ${t}…`));
      setStatus(result?.failed.length ? `Not everything was undone: ${result.failed[0].reason}` : "Undone.", !!result?.failed.length);
    } catch (e) {
      setStatus(message(e), true);
    }
    saving = false;
    await load(set.trackIds);
    await drawUndo();
  });

  const offs = [
    pulsar.events.on("library.selection_changed", ({ trackIds }) => {
      if (set.dirty) {
        pendingSelection = trackIds;
        setStatus("The selection changed. Save or revert to edit the new selection.");
        return;
      }
      void load(trackIds);
    }),
    pulsar.events.on("library.tracks_changed", ({ trackIds }) => {
      if (!saving && !set.dirty && trackIds.some((id) => set.trackIds.includes(id))) void load(set.trackIds);
    }),
  ];

  void (async () => {
    defs = await loadFields(pulsar);
    if (gone) return;
    await load(pulsar.ui.getSelection().trackIds);
    await drawUndo();
  })().catch((e) => setStatus(message(e), true));

  return () => {
    gone = true;
    offs.forEach((off) => off());
  };
}

/** For the Batch grid and settings: a field's display name. */
export function fieldName(defs: FieldDef[], id: string): string {
  return defs.find((d) => d.id === id)?.name ?? id;
}

