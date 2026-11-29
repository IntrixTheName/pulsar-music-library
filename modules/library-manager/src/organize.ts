// The Organize view: move library files to where the path template says. A
// preview lists every old and new path; Move is explicit, Pulsar confirms it,
// and Undo reverses the last run through the same call.

import type { LibraryFolder, MovePlan, MoveResult, Pulsar } from "pulsar";
import { h, message, replace } from "../../shared/dom";
import { missingTokens, placePath } from "../../shared/template";
import { DEFAULT_TEMPLATE, LAST_IMPORT, MAX_PREVIEW_ROWS, MOVE_JOURNAL, inFolder, jobResult, plural, readJson, sourceOf, undoItems } from "./model";

/** A track the template can't place. */
interface Unplaced {
  trackId: number;
  path: string;
  reason: string;
}

export function mountOrganize(pulsar: Pulsar, root: HTMLElement): () => void {
  const template = h("input", { class: "pulsar-input lm-template", spellcheck: "false", placeholder: DEFAULT_TEMPLATE });
  const scope = h("select", { class: "pulsar-select" });
  const previewBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Preview");
  const moveBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small", disabled: true }, "Move");
  const cancelBtn = h("button", { class: "pulsar-button pulsar-button--small", hidden: true }, "Cancel");
  const undoBtn = h("button", { class: "pulsar-button pulsar-button--small", disabled: true }, "Undo last move");
  const status = h("div", { class: "lm-status" });
  const progress = h("div", { class: "lm-progress-bar" });
  const progressWrap = h("div", { class: "lm-progress", hidden: true }, progress);
  const body = h("div", { class: "pulsar-scroll lm-body" });
  root.append(
    h(
      "div",
      { class: "pulsar-panel" },
      h(
        "div",
        { class: "lm-form" },
        h("label", { class: "lm-row" }, h("span", { class: "pulsar-muted lm-label" }, "Path template"), template),
        h("label", { class: "lm-row" }, h("span", { class: "pulsar-muted lm-label" }, "Tracks"), scope),
        h("div", { class: "pulsar-faint lm-help" }, "Paths are relative to each file's watched folder, and files never leave it. {Grouping|_Ungrouped} uses _Ungrouped when the field is empty. Files only move when you press Move."),
      ),
      h("div", { class: "pulsar-toolbar lm-bar" }, previewBtn, moveBtn, cancelBtn, h("span", { class: "pulsar-spacer" }), undoBtn),
      status,
      progressWrap,
      body,
    ),
  );

  let gone = false;
  let folders: LibraryFolder[] = [];
  let plan: MovePlan | null = null;
  let unplaced: Unplaced[] = [];
  let items: { trackId: number; path: string }[] = [];
  let shown = "";
  let running: { cancel(): Promise<boolean> } | null = null;

  const signature = () => JSON.stringify([template.value, scope.value]);
  const setStatus = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "pulsar-error" : "pulsar-muted" }, text) : null);

  const drawScopes = async () => {
    const [lastImport, list] = await Promise.all([readJson<number[]>(pulsar, LAST_IMPORT), pulsar.library.getFolders()]);
    if (gone) return;
    folders = list;
    const keep = scope.value;
    const selected = pulsar.ui.getSelection().trackIds.length;
    replace(
      scope,
      h("option", { value: "library" }, "The whole library"),
      folders.length > 1 ? folders.map((f) => h("option", { value: `folder:${f.id}` }, `Folder: ${f.path}`)) : null,
      h("option", { value: "selection" }, `The selected tracks (${selected.toLocaleString()})`),
      lastImport?.length ? h("option", { value: "import" }, `The last import (${lastImport.length.toLocaleString()})`) : null,
    );
    if ([...scope.options].some((o) => o.value === keep)) scope.value = keep;
  };

  const drawUndo = async () => {
    const last = await readJson<MoveResult["moved"]>(pulsar, MOVE_JOURNAL);
    if (gone) return;
    undoBtn.disabled = !last?.length;
    undoBtn.title = last?.length ? `Move ${plural(last.length, "file")} back` : "Nothing to undo";
  };

  const scopeIds = async (): Promise<number[]> => {
    const value = scope.value;
    if (value === "selection") return pulsar.ui.getSelection().trackIds;
    if (value === "import") return (await readJson<number[]>(pulsar, LAST_IMPORT)) ?? [];
    const tracks = await pulsar.library.getTracks();
    if (value === "library") return tracks.map((t) => t.id);
    const folder = folders.find((f) => `folder:${f.id}` === value);
    if (!folder) return [];
    return tracks.filter((t) => inFolder(t.path, folder.path)).map((t) => t.id);
  };

  const preview = async () => {
    moveBtn.disabled = true;
    plan = null;
    previewBtn.disabled = true;
    replace(body);
    const text = template.value.trim() || DEFAULT_TEMPLATE;
    try {
      void pulsar.settings.set("template", text);
      setStatus("Selecting tracks…");
      const ids = await scopeIds();
      if (!ids.length) {
        setStatus("There are no tracks in this scope.");
        return;
      }
      items = [];
      unplaced = [];
      for (let i = 0; i < ids.length; i += 400) {
        const chunk = ids.slice(i, i + 400);
        const [tracks, tags] = await Promise.all([pulsar.library.getTracks(chunk), pulsar.library.getTags(chunk)]);
        const byId = new Map(tags.map((t) => [t.trackId, t]));
        for (const t of tracks) {
          const source = sourceOf(t.path, byId.get(t.id)?.fields ?? []);
          const missing = missingTokens(source, text);
          if (missing.length) unplaced.push({ trackId: t.id, path: t.path, reason: `no value for ${missing.map((m) => `{${m}}`).join(", ")}` });
          else items.push({ trackId: t.id, path: placePath(source, text) });
        }
        setStatus(`Reading tracks… ${Math.min(ids.length, i + chunk.length).toLocaleString()} of ${ids.length.toLocaleString()}`);
      }
      plan = await pulsar.library.planMoves(items);
      shown = signature();
      draw();
    } catch (e) {
      setStatus(message(e), true);
    } finally {
      previewBtn.disabled = false;
    }
  };

  const draw = () => {
    if (!plan) return;
    const notMoved = plan.conflicts.length + unplaced.length;
    const parts = [`${plural(plan.moves.length, "file")} will move`];
    if (plan.unchanged) parts.push(`${plan.unchanged.toLocaleString()} already in place`);
    if (notMoved) parts.push(`${notMoved.toLocaleString()} can't move`);
    if (plan.images.length) parts.push(`${plural(plan.images.length, "folder image")} will follow`);
    setStatus(`${parts.join(", ")}.`);
    moveBtn.disabled = plan.moves.length === 0;
    const notes = [...unplaced.map((u) => ({ path: u.path, reason: u.reason })), ...plan.conflicts];
    replace(
      body,
      notes.length
        ? h(
            "details",
            { class: "lm-notes", open: true },
            h("summary", null, `Can't move (${notes.length.toLocaleString()})`),
            h("ul", { class: "lm-list" }, notes.slice(0, MAX_PREVIEW_ROWS).map((n) => h("li", null, h("span", { class: "lm-path" }, n.path), h("span", { class: "pulsar-error" }, ` ${n.reason}`)))),
          )
        : null,
      plan.moves.length
        ? h(
            "table",
            { class: "pulsar-table lm-table" },
            h("thead", null, h("tr", null, h("th", null, "From"), h("th", null, "To"))),
            h("tbody", null, plan.moves.slice(0, MAX_PREVIEW_ROWS).map((m) => h("tr", { title: m.from }, h("td", { class: "lm-path" }, m.fromRel), h("td", { class: "lm-path" }, m.toRel)))),
          )
        : null,
      plan.moves.length > MAX_PREVIEW_ROWS ? h("div", { class: "lm-status pulsar-muted" }, `Showing the first ${MAX_PREVIEW_ROWS} of ${plan.moves.length.toLocaleString()} files.`) : null,
      plan.images.length
        ? h(
            "details",
            { class: "lm-notes" },
            h("summary", null, `Folder images that follow (${plan.images.length.toLocaleString()})`),
            h("ul", { class: "lm-list" }, plan.images.slice(0, MAX_PREVIEW_ROWS).map((i) => h("li", { class: "lm-path" }, `${i.from} → ${i.to}`))),
          )
        : null,
    );
  };

  /** Run a move; the journal keeps what it did, for Undo. */
  const run = async (list: { trackId: number; path: string }[], undoing: boolean) => {
    moveBtn.disabled = true;
    previewBtn.disabled = true;
    undoBtn.disabled = true;
    try {
      const job = await pulsar.library.moveFiles(list);
      if (!job) {
        setStatus("Nothing was moved.");
        if (plan) moveBtn.disabled = plan.moves.length === 0;
        return;
      }
      running = job;
      cancelBtn.hidden = false;
      progressWrap.hidden = false;
      progress.style.width = "0%";
      job.onProgress((info) => {
        if (info.total) progress.style.width = `${Math.round((info.done / info.total) * 100)}%`;
        setStatus(`Moving ${info.done.toLocaleString()} of ${(info.total ?? 0).toLocaleString()}… ${info.message ?? ""}`);
      });
      const result = await jobResult(job);
      if (result.moved.length) {
        // An undo that didn't finish keeps the files still to go back.
        const back = new Set(result.moved.map((m) => m.trackId));
        const remaining = undoing ? ((await readJson<MoveResult["moved"]>(pulsar, MOVE_JOURNAL)) ?? []).filter((m) => !back.has(m.trackId)) : result.moved;
        await pulsar.data.writeText(MOVE_JOURNAL, JSON.stringify(remaining));
      }
      plan = null;
      replace(
        status,
        h(
          "div",
          { class: "pulsar-muted" },
          [
            `${plural(result.moved.length, "file")} moved`,
            result.images.length ? plural(result.images.length, "folder image") + " moved" : "",
            result.foldersRemoved ? plural(result.foldersRemoved, "empty folder") + " removed" : "",
          ]
            .filter(Boolean)
            .join(", ") + ".",
        ),
      );
      replace(
        body,
        result.failed.length || result.imagesKept.length
          ? h(
              "ul",
              { class: "lm-list" },
              [...result.failed, ...result.imagesKept].slice(0, MAX_PREVIEW_ROWS).map((f) => h("li", null, h("span", { class: "lm-path" }, f.path), h("span", { class: "pulsar-error" }, ` ${f.reason}`))),
            )
          : null,
      );
    } catch (e) {
      setStatus(message(e), true);
    } finally {
      running = null;
      cancelBtn.hidden = true;
      progressWrap.hidden = true;
      previewBtn.disabled = false;
      void drawUndo();
    }
  };

  previewBtn.addEventListener("click", () => void preview());
  moveBtn.addEventListener("click", () => {
    if (shown !== signature()) {
      setStatus("The settings changed since the preview. Preview again.");
      moveBtn.disabled = true;
      return;
    }
    void run(items, false);
  });
  cancelBtn.addEventListener("click", () => void running?.cancel());
  undoBtn.addEventListener("click", async () => {
    const last = await readJson<MoveResult["moved"]>(pulsar, MOVE_JOURNAL);
    if (last?.length) void run(undoItems(last), true);
  });

  const offSelection = pulsar.events.on("library.selection_changed", () => void drawScopes());
  void (async () => {
    const saved = await pulsar.settings.get("template");
    if (gone) return;
    template.value = typeof saved === "string" && saved ? saved : DEFAULT_TEMPLATE;
    await drawScopes();
    await drawUndo();
  })().catch((e) => setStatus(message(e), true));
  return () => {
    gone = true;
    offSelection();
  };
}
