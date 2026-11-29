// The Inbox view: new files in a folder outside the library. Choose a format,
// strip junk tags, then Import, which puts each file where the path template
// says. The folder isn't watched: the list refreshes when asked. Tags are
// edited after the import, because the tag tools work on scanned tracks.

import type { CustomFormat, EncoderInfo, ExportRoot, FormatPreset, ImportItem, ImportPlan, ImportResult, InboxFile, LibraryFolder, Pulsar } from "pulsar";
import { DEFAULT_CUSTOM, customExtension, customFormatEditor, customIsLossless } from "../../shared/custom-format";
import { h, message, replace } from "../../shared/dom";
import { SAVED_FORMATS_KEY, isSavedValue, loadSavedFormats, savedFormatOf, savedFormatOptions, type SavedFormat } from "../../shared/saved-formats";
import { missingTokens, placePath } from "../../shared/template";
import { DEFAULT_TEMPLATE, LAST_IMPORT, MAX_PREVIEW_ROWS, jobResult, lossyConversion, parseKeys, plural, readJson, sourceOf } from "./model";

const CHOICES = "inbox.json";
/** The `format` of a row that uses the custom profile. */
const CUSTOM = "custom";

interface Row {
  file: InboxFile;
  checked: boolean;
  /** A format preset id, "custom" for the custom profile, or a saved format; "copy" keeps the file's format. */
  format: string;
  /** Relative to the watched folder, without the extension; "" when it can't be placed. */
  path: string;
  /** Why it can't be imported. */
  problem: string | null;
}

function field(file: InboxFile, id: string): string {
  return file.fields.find((f) => f.id === id)?.values.join("; ") ?? "";
}

function sizeText(bytes: number): string {
  return `${(bytes / 1048576).toFixed(1)} MB`;
}

export function mountInbox(pulsar: Pulsar, root: HTMLElement): () => void {
  const folder = h("select", { class: "pulsar-select lm-folder" });
  const chooseBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Choose folder…");
  const forgetBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Stop using this folder; its files stay" }, "Forget");
  const refreshBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Read the folder again" }, "Refresh");
  const target = h("select", { class: "pulsar-select lm-folder" });
  const template = h("input", { class: "pulsar-input lm-template", spellcheck: "false", placeholder: DEFAULT_TEMPLATE });
  const strip = h("input", { type: "checkbox" });
  const stripList = h("input", { class: "pulsar-input lm-template", spellcheck: "false" });
  const bulkFormat = h("select", { class: "pulsar-select", title: "Format for the checked files" });
  const customRow = h("div", { class: "lm-row lm-custom-row", hidden: true });
  const previewBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Preview");
  const importBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small", disabled: true }, "Import");
  const cancelBtn = h("button", { class: "pulsar-button pulsar-button--small", hidden: true }, "Cancel");
  const status = h("div", { class: "lm-status" });
  const progress = h("div", { class: "lm-progress-bar" });
  const progressWrap = h("div", { class: "lm-progress", hidden: true }, progress);
  const body = h("div", { class: "pulsar-scroll lm-body" });
  const row = (label: string, ...children: (HTMLElement | string)[]) => h("div", { class: "lm-row" }, h("span", { class: "pulsar-muted lm-label" }, label), ...children);
  root.append(
    h(
      "div",
      { class: "pulsar-panel" },
      h(
        "div",
        { class: "lm-form" },
        row("Inbox folder", folder, chooseBtn, forgetBtn, refreshBtn),
        row("Library folder", target),
        row("Path template", template),
        h("div", { class: "lm-row" }, h("label", { class: "pulsar-checkbox lm-label" }, strip, "Strip tags"), stripList),
        customRow,
      ),
      h("div", { class: "pulsar-toolbar lm-bar" }, h("label", { class: "lm-view-label" }, "Format of checked files", bulkFormat), previewBtn, importBtn, cancelBtn),
      status,
      progressWrap,
      body,
    ),
  );

  let gone = false;
  let roots: ExportRoot[] = [];
  let folders: LibraryFolder[] = [];
  let presets: FormatPreset[] = [];
  let encoders: EncoderInfo[] = [];
  let ffmpegEncoders: Record<string, boolean> | null = null;
  // One profile, used by every file set to Custom… and remembered between runs.
  let custom: CustomFormat = { ...DEFAULT_CUSTOM };
  let saved: SavedFormat[] = [];
  let rows: Row[] = [];
  let plan: ImportPlan | null = null;
  let shown = "";
  let running: { cancel(): Promise<boolean> } | null = null;

  const setStatus = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "pulsar-error" : "pulsar-muted" }, text) : null);
  const signature = () => JSON.stringify([folder.value, target.value, template.value, strip.checked, stripList.value, custom, saved, rows.map((r) => [r.file.file, r.checked, r.format])]);
  const saveChoices = () => void pulsar.data.writeText(CHOICES, JSON.stringify({ rootId: folder.value, folderId: target.value, custom }));
  const presetLabel = (p: FormatPreset) => (p.id === "copy" ? "Keep" : p.label);
  const formatOptions = () => [...presets.map((p) => h("option", { value: p.id }, presetLabel(p))), h("option", { value: CUSTOM }, "Custom…"), ...savedFormatOptions(saved)];
  /** The settings of a format that isn't a preset. */
  const customOf = (format: string): CustomFormat | null => (format === CUSTOM ? custom : (savedFormatOf(format, saved)?.format ?? null));
  const extensionOf = (format: string) => {
    const c = customOf(format);
    return (c ? customExtension(c, encoders) : presets.find((p) => p.id === format)?.extension) ?? null;
  };

  const losesQuality = (r: Row) => !customIsLossless(customOf(r.format), encoders) && lossyConversion(r.file.format, r.file.bitrate, r.format);

  /** The custom profile's fields, while a file uses it. */
  const drawCustom = () => {
    customRow.hidden = !rows.some((r) => r.format === CUSTOM);
    if (customRow.hidden) {
      replace(customRow);
      return;
    }
    replace(
      customRow,
      h("span", { class: "pulsar-muted lm-label" }, "Custom format"),
      customFormatEditor({
        pulsar,
        format: custom,
        encoders,
        ffmpegEncoders,
        className: "lm-custom",
        changed: (redraw) => {
          saveChoices();
          invalidate();
          if (redraw) {
            drawCustom();
            draw();
          }
        },
      }),
    );
  };

  /** Only offer what the installed ffmpeg has, once its path is known. */
  const loadFfmpeg = async () => {
    const path = await pulsar.settings.get("ffmpeg_path");
    ffmpegEncoders = typeof path === "string" && path ? await pulsar.export.checkFfmpeg(path).then((info) => info.encoders, () => null) : null;
  };

  /** Work out each row's target from the template. */
  const place = () => {
    const text = template.value.trim() || DEFAULT_TEMPLATE;
    for (const r of rows) {
      r.problem = r.file.error ? `can't be read: ${r.file.error}` : null;
      r.path = "";
      if (r.problem) continue;
      const source = sourceOf(r.file.file, r.file.fields);
      const missing = missingTokens(source, text);
      if (missing.length) r.problem = `no value for ${missing.map((m) => `{${m}}`).join(", ")}`;
      else r.path = placePath(source, text);
    }
  };

  const draw = () => {
    if (!folder.value) {
      replace(body, h("div", { class: "pulsar-empty" }, "Choose a folder to use as the Inbox. It can't be inside a watched folder."));
      return;
    }
    if (!rows.length) {
      replace(body, h("div", { class: "pulsar-empty" }, "No music files in this folder."));
      return;
    }
    place();
    const planned = new Map((plan?.imports ?? []).map((i) => [i.file, i]));
    const conflicts = new Map((plan?.conflicts ?? []).map((c) => [c.file, c.reason]));
    const all = h("input", { type: "checkbox", title: "Check or uncheck every file" }) as HTMLInputElement;
    all.checked = rows.every((r) => r.checked);
    all.addEventListener("change", () => {
      rows.forEach((r) => (r.checked = all.checked));
      invalidate();
      draw();
    });
    const lines = rows.slice(0, MAX_PREVIEW_ROWS).map((r) => {
      const check = h("input", { type: "checkbox" }) as HTMLInputElement;
      check.checked = r.checked;
      check.addEventListener("change", () => {
        r.checked = check.checked;
        invalidate();
      });
      const format = h("select", { class: "pulsar-select lm-format" }, formatOptions());
      format.value = r.format;
      format.addEventListener("change", () => {
        r.format = format.value;
        invalidate();
        drawCustom();
        draw();
      });
      const conflict = conflicts.get(r.file.file);
      const reason = r.problem ?? conflict ?? null;
      const f = r.file;
      const lossy = losesQuality(r);
      const dest = planned.get(f.file)?.targetRel ?? (r.path ? `${r.path}.${r.format === "copy" ? f.format : (extensionOf(r.format) ?? f.format)}` : "");
      return h(
        "tr",
        { class: reason ? "is-dimmed" : null },
        h("td", { class: "lm-check" }, check),
        h("td", { class: "lm-path", title: f.file }, f.file),
        h("td", { class: "lm-nowrap" }, `${f.format.toUpperCase()}${f.bitrate ? ` ${f.bitrate} kbit/s` : ""}`, h("div", { class: "pulsar-faint" }, sizeText(f.size))),
        h("td", null, field(f, "title"), h("div", { class: "pulsar-faint" }, [field(f, "artist"), field(f, "album")].filter(Boolean).join(" · "))),
        h("td", null, format, lossy ? h("div", { class: "lm-warning", title: "Converting one lossy format to another loses quality. It is allowed." }, "Lossy to lossy") : null),
        h("td", { class: "lm-path" }, reason ? h("span", { class: "pulsar-error" }, reason) : dest),
      );
    });
    replace(
      body,
      h(
        "table",
        { class: "pulsar-table lm-table" },
        h("thead", null, h("tr", null, h("th", { class: "lm-check" }, all), h("th", null, "File"), h("th", null, "Format"), h("th", null, "Tags"), h("th", null, "Convert to"), h("th", null, "Goes to"))),
        h("tbody", null, lines),
      ),
      rows.length > MAX_PREVIEW_ROWS ? h("div", { class: "lm-status pulsar-muted" }, `Showing the first ${MAX_PREVIEW_ROWS} of ${rows.length.toLocaleString()} files.`) : null,
      plan?.images.length
        ? h(
            "details",
            { class: "lm-notes" },
            h("summary", null, `Folder images that come along (${plan.images.length.toLocaleString()})`),
            h("ul", { class: "lm-list" }, plan.images.slice(0, MAX_PREVIEW_ROWS).map((i) => h("li", { class: "lm-path" }, `${i.from} → ${i.to}`))),
          )
        : null,
    );
  };

  /** A change makes the preview out of date. */
  const invalidate = () => {
    if (plan) {
      plan = null;
      importBtn.disabled = true;
      setStatus("The choices changed. Preview again.");
    }
  };

  const refresh = async () => {
    plan = null;
    importBtn.disabled = true;
    rows = [];
    if (!folder.value) {
      setStatus("");
      draw();
      return;
    }
    refreshBtn.disabled = true;
    setStatus("Reading the folder…");
    replace(body);
    try {
      const job = await pulsar.library.listInbox(folder.value);
      job.onProgress((info) => setStatus(`Reading the folder… ${info.done.toLocaleString()} of ${(info.total ?? 0).toLocaleString()}`));
      const listing = await job.done;
      if (gone) return;
      rows = listing.files.map((file) => ({ file, checked: !file.error, format: "copy", path: "", problem: null }));
      setStatus(rows.length ? `${plural(rows.length, "file")} in ${listing.root}.` : "");
      await loadFfmpeg();
      drawCustom();
      draw();
    } catch (e) {
      setStatus(message(e), true);
    } finally {
      refreshBtn.disabled = false;
    }
  };

  /** The keys to strip; throws when one can't be removed. */
  const stripKeys = async (): Promise<string[]> => {
    if (!strip.checked) return [];
    const keys = parseKeys(stripList.value);
    const refused = (await pulsar.library.checkRemovable(keys)).filter((k) => k.reason);
    if (refused.length) throw new Error(refused.map((k) => `${k.key} can't be stripped: ${k.reason}`).join(" "));
    return keys;
  };

  const request = async (): Promise<{ rootId: string; items: ImportItem[] }> => {
    const keys = await stripKeys();
    place();
    const items = rows
      .filter((r) => r.checked && !r.problem)
      .map((r): ImportItem => {
        const c = customOf(r.format);
        return { file: r.file.file, folderId: target.value, path: r.path, format: c ? CUSTOM : r.format, ...(c ? { custom: c } : {}), strip: keys };
      });
    return { rootId: folder.value, items };
  };

  const preview = async () => {
    importBtn.disabled = true;
    plan = null;
    try {
      void pulsar.settings.set("template", template.value.trim() || DEFAULT_TEMPLATE);
      void pulsar.settings.set("strip_on", strip.checked);
      void pulsar.settings.set("strip_list", stripList.value);
      const req = await request();
      if (!req.items.length) {
        draw();
        setStatus("No files to import: check at least one that can be placed.");
        return;
      }
      plan = await pulsar.library.planImport(req);
      shown = signature();
      const lossy = rows.filter((r) => r.checked && losesQuality(r)).length;
      const ffmpeg = await pulsar.settings.get("ffmpeg_path");
      const skipped = rows.filter((r) => r.checked && r.problem).length + plan.conflicts.length;
      const parts = [`${plural(plan.imports.length, "file")} will be imported`];
      if (skipped) parts.push(`${skipped.toLocaleString()} can't be`);
      if (plan.images.length) parts.push(`${plural(plan.images.length, "folder image")} will come along`);
      if (lossy) parts.push(`${plural(lossy, "lossy file")} will be converted to a lossy format, which loses quality`);
      setStatus(`${parts.join(", ")}.`);
      if (plan.needsFfmpeg && !ffmpeg) {
        setStatus("A conversion needs ffmpeg: set its path in this module's settings.", true);
      } else {
        importBtn.disabled = plan.imports.length === 0;
      }
      draw();
    } catch (e) {
      setStatus(message(e), true);
    }
  };

  const showResult = async (result: ImportResult) => {
    const ids = result.imported.map((i) => i.trackId).filter((id): id is number => id !== null);
    if (ids.length) await pulsar.data.writeText(LAST_IMPORT, JSON.stringify(ids));
    const editBtn = ids.length ? h("button", { class: "pulsar-button pulsar-button--small" }, "Imported tracks…") : null;
    editBtn?.addEventListener("click", (e) => pulsar.ui.showTrackMenu(ids, e as MouseEvent));
    const problems = [...result.failed.map((f) => ({ path: f.file, reason: f.reason })), ...result.notRecycled.map((f) => ({ path: f.file, reason: `imported, but the original stayed: ${f.reason}` })), ...result.imagesKept];
    await refresh();
    replace(
      status,
      h(
        "div",
        { class: "lm-result" },
        h(
          "span",
          { class: "pulsar-muted" },
          `${plural(result.imported.length, "file")} imported${result.images.length ? `, ${plural(result.images.length, "folder image")} moved` : ""}. Edit tags from the track menu, then re-file with Organize's “last import”.`,
        ),
        editBtn,
      ),
      problems.length ? h("ul", { class: "lm-list" }, problems.slice(0, MAX_PREVIEW_ROWS).map((p) => h("li", null, h("span", { class: "lm-path" }, p.path), h("span", { class: "pulsar-error" }, ` ${p.reason}`)))) : null,
    );
  };

  const runImport = async () => {
    if (shown !== signature()) {
      setStatus("The choices changed since the preview. Preview again.");
      importBtn.disabled = true;
      return;
    }
    importBtn.disabled = true;
    previewBtn.disabled = true;
    try {
      const [req, ffmpeg, threads] = await Promise.all([request(), pulsar.settings.get("ffmpeg_path"), pulsar.settings.get("threads")]);
      const job = await pulsar.library.importFiles(req, { ffmpeg: typeof ffmpeg === "string" ? ffmpeg : "", threads: typeof threads === "number" ? threads : 0 });
      if (!job) {
        setStatus("Nothing was imported.");
        importBtn.disabled = false;
        return;
      }
      running = job;
      cancelBtn.hidden = false;
      progressWrap.hidden = false;
      progress.style.width = "0%";
      job.onProgress((info) => {
        if (info.total) progress.style.width = `${Math.round((info.done / info.total) * 100)}%`;
        setStatus(`Importing ${info.done.toLocaleString()} of ${(info.total ?? 0).toLocaleString()}… ${info.message ?? ""}`);
      });
      await showResult(await jobResult(job));
    } catch (e) {
      setStatus(message(e), true);
    } finally {
      running = null;
      cancelBtn.hidden = true;
      progressWrap.hidden = true;
      previewBtn.disabled = false;
    }
  };

  const drawFolders = (selected: string) => {
    replace(folder, roots.length ? roots.map((r) => h("option", { value: r.id, disabled: !r.available }, r.available ? r.path : `${r.path} (not available)`)) : h("option", { value: "" }, "No folder chosen"));
    folder.value = roots.some((r) => r.id === selected) ? selected : (roots[0]?.id ?? "");
    forgetBtn.disabled = !roots.length;
  };

  folder.addEventListener("change", () => {
    saveChoices();
    void refresh();
  });
  target.addEventListener("change", () => {
    saveChoices();
    invalidate();
  });
  chooseBtn.addEventListener("click", async () => {
    try {
      const picked = await pulsar.export.pickRoot({ title: "Choose the Inbox folder" });
      if (!picked) return;
      roots = await pulsar.export.roots();
      drawFolders(picked.id);
      saveChoices();
      await refresh();
    } catch (e) {
      setStatus(message(e), true);
    }
  });
  forgetBtn.addEventListener("click", async () => {
    await pulsar.export.forgetRoot(folder.value);
    roots = await pulsar.export.roots();
    drawFolders(roots[0]?.id ?? "");
    saveChoices();
    await refresh();
  });
  refreshBtn.addEventListener("click", () => void refresh());
  bulkFormat.addEventListener("change", () => {
    const value = bulkFormat.value;
    if (!value) return;
    rows.filter((r) => r.checked).forEach((r) => (r.format = value));
    bulkFormat.value = "";
    invalidate();
    drawCustom();
    draw();
  });
  for (const input of [template, stripList]) input.addEventListener("input", invalidate);
  strip.addEventListener("change", invalidate);
  template.addEventListener("change", () => draw());
  previewBtn.addEventListener("click", () => void preview());
  importBtn.addEventListener("click", () => void runImport());
  cancelBtn.addEventListener("click", () => void running?.cancel());

  const drawBulkFormat = () => replace(bulkFormat, h("option", { value: "" }, "Choose…"), formatOptions());
  const offSettings = pulsar.settings.onChange((key) => {
    if (key !== SAVED_FORMATS_KEY) return;
    void loadSavedFormats(pulsar).then((list) => {
      saved = list;
      // A file set to a format that was deleted goes back to its own format.
      const dropped = rows.filter((r) => isSavedValue(r.format) && !savedFormatOf(r.format, saved));
      dropped.forEach((r) => (r.format = "copy"));
      drawBulkFormat();
      invalidate();
      draw();
      if (dropped.length) setStatus(`A saved format was deleted, so ${plural(dropped.length, "file")} went back to Keep. Preview again.`);
    });
  });

  void (async () => {
    const [settings, choices] = await Promise.all([pulsar.settings.getAll(), readJson<{ rootId?: string; folderId?: string; custom?: CustomFormat }>(pulsar, CHOICES)]);
    [roots, folders, presets, encoders, saved] = await Promise.all([pulsar.export.roots(), pulsar.library.getFolders(), pulsar.export.presets(), pulsar.export.encoders(), loadSavedFormats(pulsar)]);
    if (gone) return;
    if (choices?.custom) custom = { ...DEFAULT_CUSTOM, ...choices.custom };
    template.value = typeof settings.template === "string" && settings.template ? settings.template : DEFAULT_TEMPLATE;
    strip.checked = settings.strip_on !== false;
    stripList.value = typeof settings.strip_list === "string" ? settings.strip_list : "";
    drawBulkFormat();
    replace(target, folders.map((f) => h("option", { value: f.id, disabled: !f.available }, f.available ? f.path : `${f.path} (not available)`)));
    const available = folders.filter((f) => f.available);
    target.value = available.some((f) => f.id === choices?.folderId) ? (choices?.folderId ?? "") : (available[0]?.id ?? "");
    drawFolders(choices?.rootId ?? "");
    if (!folders.length) setStatus("Add a watched folder in Settings › Library first: imported files go there.", true);
    await refresh();
  })().catch((e) => setStatus(message(e), true));
  return () => {
    gone = true;
    offSettings();
  };
}
