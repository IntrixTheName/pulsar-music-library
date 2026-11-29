// The Batch view: a grid of the chosen tracks ("Edit tags…" in track, album
// and playlist menus) with a configurable set of columns. Edit cells, fill
// down, find/replace within a column, then Save once (Revert drops the
// changes). Saving runs as a background job with progress and Cancel.

import type { Pulsar, Track } from "pulsar";
import { h, message, replace } from "../../shared/dom";
import { FILE_COLUMN, byName, clampColumnWidth, columnWidth, familyOf, loadColumnWidths, loadColumns, loadFields, storable, toText, toValues, type FieldDef } from "./fields";
import { lastSave, save, undoLast, type SaveEntry } from "./save";

interface Row {
  track: Track;
  /** Column id → original text. */
  original: Map<string, string>;
  /** Column id → edited text. */
  draft: Map<string, string>;
  /** Column id → original values (for undo). */
  values: Map<string, string[]>;
}

export class BatchModel {
  trackIds: number[] = [];
  listeners = new Set<() => void>();

  open(trackIds: number[]) {
    this.trackIds = trackIds;
    this.listeners.forEach((fn) => fn());
  }
}

export function mountBatch(pulsar: Pulsar, root: HTMLElement, model: BatchModel): () => void {
  const count = h("strong");
  const columnsBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Columns…");
  const columnsMenu = h("div", { class: "te-columns", hidden: true });
  const fillBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Copy the first selected cell into the selected cells below it (Ctrl+D)" }, "Fill down");
  const saveBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small" }, "Save");
  const revertBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Revert");
  const undoBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Undo last save");
  const dirtyMark = h("span", { class: "te-dirty" });
  const frCol = h("select", { class: "pulsar-select" });
  const frFind = h("input", { class: "pulsar-input", placeholder: "Find" });
  const frReplace = h("input", { class: "pulsar-input", placeholder: "Replace with" });
  const frCase = h("input", { type: "checkbox" });
  const frRegex = h("input", { type: "checkbox" });
  const frBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Replace");
  const status = h("div", { class: "te-status" });
  const table = h("table", { class: "pulsar-table te-grid-table" });
  const empty = h("div", { class: "pulsar-empty" }, "Right-click tracks, an album or a playlist and choose Edit tags… to edit them here.");
  root.append(
    h(
      "div",
      { class: "pulsar-panel te-batch" },
      h(
        "div",
        { class: "pulsar-toolbar te-batch-bar" },
        count,
        dirtyMark,
        h("span", { class: "pulsar-spacer" }),
        h("span", { class: "te-columns-wrap" }, columnsBtn, columnsMenu),
        fillBtn,
        revertBtn,
        saveBtn,
        undoBtn,
      ),
      h(
        "div",
        { class: "pulsar-toolbar te-batch-bar" },
        "Find and replace in",
        frCol,
        frFind,
        frReplace,
        h("label", { class: "pulsar-checkbox" }, frCase, "Match case"),
        h("label", { class: "pulsar-checkbox" }, frRegex, "Regular expression"),
        frBtn,
      ),
      status,
      h("div", { class: "pulsar-scroll te-grid-scroll" }, table, empty),
    ),
  );

  let defs: FieldDef[] = [];
  let columns: string[] = [];
  let widths: Record<string, number> = {};
  let rows: Row[] = [];
  let gone = false;
  let saving = false;
  let cancelSave: (() => void) | null = null;
  // Selection: one column, a range of rows.
  let sel: { col: string; from: number; to: number } | null = null;

  const setStatus = (text: string, error = false, cancel?: () => void) =>
    replace(
      status,
      text ? h("div", { class: error ? "pulsar-error" : "pulsar-muted" }, text, cancel ? h("button", { class: "pulsar-button pulsar-button--small te-cancel", onclick: cancel }, "Cancel") : null) : null,
    );
  const def = (id: string) => defs.find((d) => d.id === id);
  const text = (r: Row, col: string) => r.draft.get(col) ?? r.original.get(col) ?? "";
  const changed = (r: Row, col: string) => r.draft.has(col) && r.draft.get(col) !== (r.original.get(col) ?? "");
  const dirtyCount = () => rows.reduce((n, r) => n + columns.filter((c) => changed(r, c)).length, 0);

  const drawBar = () => {
    count.textContent = rows.length ? `${rows.length.toLocaleString()} track${rows.length === 1 ? "" : "s"}` : "Batch";
    const n = dirtyCount();
    dirtyMark.textContent = n ? `${n} unsaved change${n === 1 ? "" : "s"}` : "";
    saveBtn.disabled = !n || saving;
    revertBtn.disabled = !n || saving;
    fillBtn.disabled = !sel || sel.from === sel.to || saving;
    frBtn.disabled = !rows.length || saving;
    // Rebuild the column choice only when the columns change (keeps the pick).
    const key = columns.join("|");
    if (frCol.dataset.columns !== key) {
      const keep = frCol.value;
      frCol.dataset.columns = key;
      replace(frCol, columns.map((c) => h("option", { value: c, selected: c === keep }, def(c)?.name ?? c)));
    }
  };

  const cellClass = (r: Row, col: string, i: number) =>
    [changed(r, col) ? "is-changed" : "", sel && sel.col === col && i >= Math.min(sel.from, sel.to) && i <= Math.max(sel.from, sel.to) ? "is-selected" : "", !storable(def(col) ?? { id: col, name: col, multi: false, custom: true, formats: [] }, familyOf(r.track)) ? "is-blocked" : ""]
      .filter(Boolean)
      .join(" ");

  /** Every column's width in pixels: the table is as wide as they add up to, and scrolls sideways. */
  const setTableWidth = () => {
    table.style.width = `${[FILE_COLUMN, ...columns].reduce((sum, c) => sum + columnWidth(c, widths), 0)}px`;
  };

  /** A header cell with a handle on its right edge; dragging it resizes the column. */
  const headerCell = (col: string, label: string, colEl: HTMLTableColElement) => {
    const handle = h("span", { class: "te-col-resize", title: "Drag to resize" });
    let start: { x: number; width: number } | null = null;
    handle.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      handle.setPointerCapture(e.pointerId);
      start = { x: e.clientX, width: columnWidth(col, widths) };
    });
    handle.addEventListener("pointermove", (e) => {
      if (!start) return;
      widths = { ...widths, [col]: clampColumnWidth(start.width + e.clientX - start.x) };
      colEl.style.width = `${widths[col]}px`;
      setTableWidth();
    });
    const end = () => {
      if (!start) return;
      start = null;
      void pulsar.settings.set("batch_column_widths", widths);
    };
    handle.addEventListener("pointerup", end);
    handle.addEventListener("lostpointercapture", end);
    return h("th", { title: label }, label, handle);
  };

  const drawTable = () => {
    empty.hidden = rows.length > 0;
    table.hidden = rows.length === 0;
    setTableWidth();
    const cols = [FILE_COLUMN, ...columns].map((c) => h("col", { style: `width:${columnWidth(c, widths)}px` }));
    replace(
      table,
      h("colgroup", null, cols),
      h("thead", null, h("tr", null, headerCell(FILE_COLUMN, "File", cols[0]), columns.map((c, i) => headerCell(c, def(c)?.name ?? c, cols[i + 1])))),
      h(
        "tbody",
        null,
        rows.map((r, i) =>
          h(
            "tr",
            null,
            h("td", { class: "pulsar-muted te-file", title: r.track.path }, r.track.path.split(/[\\\\/]/).pop()),
            columns.map((c) => h("td", { class: cellClass(r, c, i), "data-row": i, "data-col": c }, text(r, c))),
          ),
        ),
      ),
    );
    drawBar();
  };

  const redrawCell = (i: number, col: string) => {
    const td = table.querySelector<HTMLTableCellElement>(`td[data-row="${i}"][data-col="${CSS.escape(col)}"]`);
    if (td) {
      td.className = cellClass(rows[i], col, i);
      td.textContent = text(rows[i], col);
    }
  };
  const redrawSelection = (prev: typeof sel) => {
    for (const s of [prev, sel]) {
      if (!s) continue;
      for (let i = Math.min(s.from, s.to); i <= Math.max(s.from, s.to); i++) redrawCell(i, s.col);
    }
    drawBar();
  };

  const setCell = (i: number, col: string, value: string) => {
    const r = rows[i];
    if (value === (r.original.get(col) ?? "")) r.draft.delete(col);
    else r.draft.set(col, value);
    redrawCell(i, col);
  };

  // ---- Editing a cell -------------------------------------------------------------
  let editing: HTMLInputElement | null = null;
  /** Save the open edit, if there is one. */
  let commitEdit: (() => void) | null = null;
  const edit = (i: number, col: string, initial?: string) => {
    const td = table.querySelector<HTMLTableCellElement>(`td[data-row="${i}"][data-col="${CSS.escape(col)}"]`);
    if (!td || saving || td.classList.contains("is-blocked")) return;
    const input = h("input", { class: "pulsar-input te-cell-input", spellcheck: "false" });
    input.value = initial ?? text(rows[i], col);
    td.replaceChildren(input);
    editing = input;
    input.focus();
    if (initial === undefined) input.select();
    const finish = (commit: boolean, move = 0) => {
      if (editing !== input) return;
      editing = null;
      commitEdit = null;
      if (commit) setCell(i, col, input.value);
      else redrawCell(i, col);
      drawBar();
      if (move && rows[i + move]) {
        const prev = sel;
        sel = { col, from: i + move, to: i + move };
        redrawSelection(prev);
      }
      table.focus();
    };
    commitEdit = () => finish(true);
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") finish(true, e.shiftKey ? -1 : 1);
      else if (e.key === "Escape") finish(false);
      else if (e.key === "Tab") {
        e.preventDefault();
        finish(true);
      }
      e.stopPropagation();
    });
    input.addEventListener("blur", () => finish(true));
  };

  table.tabIndex = 0;
  table.addEventListener("mousedown", (e) => {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    // Before the selection changes: redrawing the cell being edited would remove
    // its input, whose blur saves the edit, and then draw the old text over it.
    commitEdit?.();
    const td = (e.target as HTMLElement).closest<HTMLTableCellElement>("td[data-col]");
    if (!td) return;
    const i = Number(td.dataset.row);
    const col = td.dataset.col as string;
    const prev = sel;
    sel = e.shiftKey && sel && sel.col === col ? { col, from: sel.from, to: i } : { col, from: i, to: i };
    redrawSelection(prev);
  });
  table.addEventListener("dblclick", (e) => {
    const td = (e.target as HTMLElement).closest<HTMLTableCellElement>("td[data-col]");
    if (td) edit(Number(td.dataset.row), td.dataset.col as string);
  });
  table.addEventListener("contextmenu", (e) => {
    const td = (e.target as HTMLElement).closest<HTMLTableCellElement>("td");
    const tr = td?.closest("tr");
    const i = tr ? [...(tr.parentElement?.children ?? [])].indexOf(tr) : -1;
    if (i < 0 || !rows[i]) return;
    e.preventDefault();
    pulsar.ui.showTrackMenu([rows[i].track.id], e);
  });
  table.addEventListener("keydown", (e) => {
    if (!sel || editing) return;
    const lo = Math.min(sel.from, sel.to);
    if (e.key === "Enter" || e.key === "F2") {
      e.preventDefault();
      edit(lo, sel.col);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "d") {
      e.preventDefault();
      fillDown();
    } else if (e.key === "Delete") {
      for (let i = lo; i <= Math.max(sel.from, sel.to); i++) setCell(i, sel.col, "");
      drawBar();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const prev = sel;
      const i = Math.max(0, Math.min(rows.length - 1, (e.key === "ArrowDown" ? Math.max(sel.from, sel.to) + 1 : lo - 1)));
      sel = e.shiftKey ? { ...sel, to: i } : { col: sel.col, from: i, to: i };
      redrawSelection(prev);
    } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      const c = columns[Math.max(0, Math.min(columns.length - 1, columns.indexOf(sel.col) + (e.key === "ArrowRight" ? 1 : -1)))];
      const prev = sel;
      sel = { col: c, from: lo, to: lo };
      redrawSelection(prev);
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      edit(lo, sel.col, e.key);
    }
  });

  const fillDown = () => {
    if (!sel || sel.from === sel.to) return;
    const lo = Math.min(sel.from, sel.to);
    const hi = Math.max(sel.from, sel.to);
    const value = text(rows[lo], sel.col);
    for (let i = lo + 1; i <= hi; i++) setCell(i, sel.col, value);
    drawBar();
  };
  fillBtn.addEventListener("click", fillDown);

  frBtn.addEventListener("click", () => {
    const col = frCol.value;
    if (!col || !frFind.value) return;
    let pattern: RegExp;
    try {
      pattern = frRegex.checked
        ? new RegExp(frFind.value, frCase.checked ? "g" : "gi")
        : new RegExp(frFind.value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), frCase.checked ? "g" : "gi");
    } catch (e) {
      setStatus(`The expression is invalid: ${message(e)}`, true);
      return;
    }
    // Only the selected rows of that column when several are selected, else every row.
    const range = sel && sel.col === col && sel.from !== sel.to ? [Math.min(sel.from, sel.to), Math.max(sel.from, sel.to)] : [0, rows.length - 1];
    let n = 0;
    for (let i = range[0]; i <= range[1]; i++) {
      const before = text(rows[i], col);
      const after = before.replace(pattern, frReplace.value);
      if (after !== before) {
        setCell(i, col, after);
        n++;
      }
    }
    setStatus(`Replaced in ${n} cell${n === 1 ? "" : "s"}. Save to write the changes.`);
    drawBar();
  });

  // ---- Columns -----------------------------------------------------------------------
  const drawColumnsMenu = () => {
    replace(
      columnsMenu,
      byName(defs).map((d) => {
        const box = h("input", { type: "checkbox", checked: columns.includes(d.id) });
        box.addEventListener("change", () => {
          columns = box.checked ? [...columns, d.id] : columns.filter((c) => c !== d.id);
          void pulsar.settings.set("batch_columns", columns);
          void loadRows(model.trackIds, true);
        });
        return h("label", { class: "pulsar-checkbox" }, box, d.name);
      }),
    );
  };
  columnsBtn.addEventListener("click", () => {
    columnsMenu.hidden = !columnsMenu.hidden;
    if (!columnsMenu.hidden) drawColumnsMenu();
  });

  // ---- Loading and saving ----------------------------------------------------------------
  const loadRows = async (ids: number[], keepDrafts = false) => {
    const old = new Map(rows.map((r) => [r.track.id, r.draft]));
    const [tracks, tags] = await Promise.all([pulsar.library.getTracks(ids), pulsar.library.getTags(ids)]);
    if (gone) return;
    const byId = new Map(tags.map((t) => [t.trackId, t]));
    rows = tracks.map((track) => {
      const fields = byId.get(track.id)?.fields ?? [];
      const values = new Map(columns.map((c) => [c, fields.find((f) => f.id === c)?.values ?? []]));
      return {
        track,
        values,
        original: new Map([...values].map(([c, v]) => [c, toText(v)])),
        draft: keepDrafts ? (old.get(track.id) ?? new Map()) : new Map(),
      };
    });
    if (sel && (sel.from >= rows.length || !columns.includes(sel.col))) sel = null;
    drawTable();
  };

  const drawUndo = async () => {
    const last = await lastSave(pulsar);
    undoBtn.disabled = !last || saving;
    undoBtn.title = last ? `Undo “${last.label}”` : "Nothing to undo";
  };

  saveBtn.addEventListener("click", async () => {
    const entries: SaveEntry[] = [];
    const touched = new Set<string>();
    for (const r of rows) {
      // No prototype: a field can be named `__proto__`.
      const changes: Record<string, string[]> = Object.create(null);
      const before: Record<string, string[]> = Object.create(null);
      for (const c of columns) {
        if (!changed(r, c)) continue;
        changes[c] = toValues(def(c), text(r, c));
        before[c] = r.values.get(c) ?? [];
        touched.add(def(c)?.name ?? c);
      }
      if (Object.keys(changes).length) entries.push({ trackId: r.track.id, changes, before });
    }
    if (!entries.length) return;
    saving = true;
    drawBar();
    setStatus(`Saving 0 of ${entries.length}…`, false, () => cancelSave?.());
    try {
      const label = `${[...touched].join(", ")} on ${entries.length} track${entries.length === 1 ? "" : "s"}`;
      const result = await save(
        pulsar,
        entries,
        label,
        (done, total) => setStatus(`Saving ${done} of ${total}…`, false, () => cancelSave?.()),
        (cancel) => (cancelSave = cancel),
      );
      const failed = result.failed;
      // Saved rows lose their drafts; failed ones keep them for another try.
      const ok = new Set(result.updated);
      for (const r of rows) if (ok.has(r.track.id)) r.draft.clear();
      setStatus(
        failed.length
          ? `Saved ${result.updated.length}; ${failed.length} not saved (still marked): ${failed[0].reason}`
          : `Saved ${result.updated.length} track${result.updated.length === 1 ? "" : "s"}.`,
        failed.length > 0,
      );
    } catch (e) {
      setStatus(message(e), true);
    }
    saving = false;
    cancelSave = null;
    await loadRows(model.trackIds, true);
    await drawUndo();
  });
  revertBtn.addEventListener("click", () => {
    for (const r of rows) r.draft.clear();
    setStatus("");
    drawTable();
  });
  undoBtn.addEventListener("click", async () => {
    const last = await lastSave(pulsar);
    if (!last || !window.confirm(`Undo “${last.label}”? The previous values are written back.`)) return;
    saving = true;
    drawBar();
    try {
      const result = await undoLast(pulsar, (d, t) => setStatus(`Undoing ${d} of ${t}…`));
      setStatus(result?.failed.length ? `Not everything was undone: ${result.failed[0].reason}` : "Undone.", !!result?.failed.length);
    } catch (e) {
      setStatus(message(e), true);
    }
    saving = false;
    await loadRows(model.trackIds, true);
    await drawUndo();
  });

  const onOpen = () => {
    if (dirtyCount() && !window.confirm("Discard the unsaved changes in the Batch grid?")) return;
    sel = null;
    void loadRows(model.trackIds);
  };
  model.listeners.add(onOpen);
  const offChanged = pulsar.events.on("library.tracks_changed", ({ trackIds }) => {
    if (!saving && rows.some((r) => trackIds.includes(r.track.id))) void loadRows(model.trackIds, true);
  });

  void (async () => {
    [defs, columns, widths] = await Promise.all([loadFields(pulsar), loadColumns(pulsar), loadColumnWidths(pulsar)]);
    columns = columns.filter((c) => defs.some((d) => d.id === c));
    await loadRows(model.trackIds);
    await drawUndo();
  })().catch((e) => setStatus(message(e), true));

  return () => {
    gone = true;
    model.listeners.delete(onOpen);
    offChanged();
  };
}
