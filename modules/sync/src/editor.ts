// The profile editor (main panel): destination, Select, Transform, Place,
// and the run panel (preview, sync, progress, results).

import type { Pulsar } from "pulsar";
import { COMPARE_OPS, opTakesValue, type CompareOp } from "../../shared/compare";
import { DEFAULT_CUSTOM, customFormatEditor } from "../../shared/custom-format";
import { h, message, replace } from "../../shared/dom";
import { savedFormatOf, savedFormatOptions } from "../../shared/saved-formats";
import { DEFAULT_TEMPLATE, type Condition, type Profile, type Step, type When } from "./engine";
import type { Run, Store } from "./store";

const STEP_KINDS: { kind: Step["kind"]; label: string }[] = [
  { kind: "set", label: "Set a field" },
  { kind: "clear", label: "Clear a field" },
  { kind: "copy", label: "Copy a field" },
  { kind: "renumber", label: "Renumber tracks" },
  { kind: "format", label: "Convert format" },
  { kind: "lyrics", label: "Lyrics" },
  { kind: "artwork", label: "Artwork" },
];

function newStep(kind: Step["kind"]): Step {
  switch (kind) {
    case "set":
      return { kind, field: "album", value: "" };
    case "clear":
      return { kind, field: "" };
    case "copy":
      return { kind, from: "", to: "" };
    case "renumber":
      return { kind };
    case "format":
      return { kind, preset: "mp3-v0" };
    case "lyrics":
      return { kind, keep: false };
    case "artwork":
      return { kind, mode: "resize", maxSize: 600, quality: 85 };
  }
}

function formatBytes(n: number): string {
  if (n < 1024 * 1024) return `${Math.max(0, Math.round(n / 1024))} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

function when(ms: number | null): string {
  return ms ? new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) : "never";
}

export function mountEditor(pulsar: Pulsar, store: Store, root: HTMLElement): () => void {
  const editor = h("div", { class: "pulsar-scroll sy-editor" });
  const runPanel = h("div", { class: "sy-run" });
  root.append(h("div", { class: "sy-view" }, editor, runPanel));
  const fieldList = h("datalist", { id: "sy-fields" });
  root.append(fieldList);

  let drawnVersion = -1;
  let drawnProfile: string | null = null;

  const input = (value: string, onInput: (v: string) => void, attrs: Record<string, string> = {}) => {
    const el = h("input", { class: "pulsar-input", ...attrs });
    el.value = value;
    el.addEventListener("input", () => onInput(el.value));
    return el;
  };
  const select = <T extends string>(options: [T, string][], value: T, onChange: (v: T) => void) => {
    const el = h("select", { class: "pulsar-select" });
    for (const [v, label] of options) {
      const o = h("option", { value: v }, label);
      if (v === value) o.selected = true;
      el.append(o);
    }
    el.addEventListener("change", () => onChange(el.value as T));
    return el;
  };
  const fieldInput = (value: string, onInput: (v: string) => void) =>
    input(value, onInput, { list: "sy-fields", placeholder: "field", class: "pulsar-input sy-field" });

  // ---- Sections ----------------------------------------------------------------

  const destination = (p: Profile) => {
    const options: [string, string][] = [["", "Choose a folder…"], ...store.roots.map((r) => [r.id, `${r.path}${r.available ? "" : " (not available)"}`] as [string, string])];
    const sel = select(options, p.rootId ?? "", (v) => {
      p.rootId = v || null;
      store.changed(true);
    });
    const pick = h("button", {
      class: "pulsar-button pulsar-button--small",
      onclick: async () => {
        try {
          const r = await pulsar.export.pickRoot({ title: `Destination for “${p.name}”` });
          if (!r) return;
          p.rootId = r.id;
          await store.refreshLists();
          store.changed(true);
        } catch (e) {
          pulsar.ui.showNotice(message(e));
        }
      },
    }, "Choose folder…");
    const root = store.roots.find((r) => r.id === p.rootId);
    return h(
      "section",
      { class: "sy-section" },
      h("div", { class: "pulsar-section-header" }, "Destination"),
      h("div", { class: "sy-row" }, sel, pick),
      root && !root.available ? h("div", { class: "pulsar-error" }, "The folder isn't available now (is the drive connected?).") : null,
      h("div", { class: "pulsar-faint sy-help" }, "A folder outside your watched folders: a phone's card, a USB drive, or a folder another tool copies to your phone. Pulsar only writes there, and only deletes files it wrote."),
    );
  };

  const playlistChecks = (chosen: string[], onChange: () => void) => {
    if (!store.playlists.length) return h("div", { class: "pulsar-faint" }, "No playlists yet.");
    return h(
      "div",
      { class: "sy-checks" },
      store.playlists.map((pl) => {
        const box = h("input", { type: "checkbox" });
        box.checked = chosen.includes(pl.id);
        box.addEventListener("change", () => {
          const i = chosen.indexOf(pl.id);
          if (box.checked && i < 0) chosen.push(pl.id);
          if (!box.checked && i >= 0) chosen.splice(i, 1);
          onChange();
        });
        return h("label", { class: "pulsar-checkbox" }, box, pl.folder ? h("span", { class: "pulsar-faint" }, `${pl.folder}/`) : null, pl.name, pl.kind === "auto" ? h("span", { class: "pulsar-faint" }, " (auto)") : null);
      }),
    );
  };

  const selectSection = (p: Profile) => {
    const all = h("input", { type: "checkbox" });
    all.checked = p.select.all;
    all.addEventListener("change", () => {
      p.select.all = all.checked;
      store.changed(true);
    });
    const sql = h("textarea", { class: "pulsar-textarea sy-sql", rows: "3", placeholder: "SELECT track_id FROM tag_values WHERE tag_name = 'Genre' AND value = 'Jazz'", spellcheck: "false" });
    sql.value = p.select.sql;
    sql.addEventListener("input", () => {
      p.select.sql = sql.value;
      store.changed();
    });
    const exSql = h("textarea", { class: "pulsar-textarea sy-sql", rows: "2", placeholder: "Tracks to leave out (SQL)", spellcheck: "false" });
    exSql.value = p.select.excludeSql;
    exSql.addEventListener("input", () => {
      p.select.excludeSql = exSql.value;
      store.changed();
    });
    return h(
      "section",
      { class: "sy-section" },
      h("div", { class: "pulsar-section-header" }, "1 · Select"),
      h("label", { class: "pulsar-checkbox" }, all, "The whole library"),
      p.select.all
        ? null
        : [
            h("div", { class: "sy-label" }, "Tracks of these playlists (auto-playlists build rules without SQL)"),
            playlistChecks(p.select.playlists, () => store.changed()),
            h("div", { class: "sy-label" }, "and/or the tracks of a read-only SQL query (one track_id column; see Playlists › SQL reference)"),
            sql,
          ],
      h("div", { class: "sy-label" }, "Except the tracks of these playlists"),
      playlistChecks(p.select.excludePlaylists, () => store.changed()),
      exSql,
    );
  };

  const conditionRow = (when: When, c: Condition) =>
    h(
      "div",
      { class: "sy-row sy-condition" },
      fieldInput(c.field, (v) => ((c.field = v), store.changed())),
      select(COMPARE_OPS.map((o) => [o.op, o.label] as [CompareOp, string]), c.op, (v) => {
        c.op = v;
        store.changed(true);
      }),
      opTakesValue(c.op)
        ? input(c.value, (v) => ((c.value = v), store.changed()), { placeholder: COMPARE_OPS.find((o) => o.op === c.op)?.hint ?? "value", class: "pulsar-input sy-condition-value" })
        : null,
      h("button", {
        class: "pulsar-icon-button",
        title: "Remove condition",
        onclick: () => {
          when.conditions.splice(when.conditions.indexOf(c), 1);
          store.changed(true);
        },
      }, "×"),
    );

  const condition = (step: Step) => {
    const on = h("input", { type: "checkbox" });
    on.checked = !!step.when;
    on.addEventListener("change", () => {
      step.when = on.checked ? { match: "all", conditions: [{ field: "", op: "is", value: "" }] } : null;
      store.changed(true);
    });
    const when = step.when;
    return h(
      "div",
      { class: "sy-when" },
      h(
        "div",
        { class: "sy-row" },
        h("label", { class: "pulsar-checkbox" }, on, "Only when"),
        when
          ? [
              select([["all", "all"], ["any", "any"]] as ["all" | "any", string][], when.match, (v) => {
                when.match = v;
                store.changed(true);
              }),
              h("span", { class: "pulsar-faint" }, "of these match"),
            ]
          : null,
      ),
      when
        ? [
            ...when.conditions.map((c) => conditionRow(when, c)),
            h("div", { class: "sy-row" }, h("button", {
              class: "pulsar-button pulsar-button--small",
              onclick: () => {
                when.conditions.push({ field: "", op: "is", value: "" });
                store.changed(true);
              },
            }, "Add condition")),
          ]
        : null,
    );
  };

  /** The fields of a custom format; the backend checks them and builds the command. */
  const customFormat = (step: Extract<Step, { kind: "format" }>) =>
    customFormatEditor({
      pulsar,
      format: (step.custom ??= { ...DEFAULT_CUSTOM }),
      encoders: store.encoders,
      ffmpegEncoders: store.ffmpegEncoders,
      className: "sy-custom",
      changed: (redraw) => store.changed(redraw),
    });

  const stepParams = (step: Step) => {
    switch (step.kind) {
      case "set":
        return [fieldInput(step.field, (v) => ((step.field = v), store.changed())), h("span", null, "="), input(step.value, (v) => ((step.value = v), store.changed()), { placeholder: "value; several with “;”; {album} inserts a field", class: "pulsar-input sy-grow" })];
      case "clear":
        return [fieldInput(step.field, (v) => ((step.field = v), store.changed()))];
      case "copy":
        return [fieldInput(step.from, (v) => ((step.from = v), store.changed())), h("span", null, "→"), fieldInput(step.to, (v) => ((step.to = v), store.changed()))];
      case "renumber":
        return [h("span", { class: "pulsar-faint" }, "Track numbers 1…n within each album as transformed above, in the original disc and track order; disc numbers are cleared.")];
      case "format": {
        const menu = select(
          [...store.presets.map((pr) => [pr.id, pr.label] as [string, string]), ["custom", "Custom…"] as [string, string]],
          step.preset,
          (v) => {
            step.preset = v;
            // The step keeps a copy, so deleting the saved format changes nothing.
            const saved = savedFormatOf(v, store.savedFormats);
            if (saved) step.custom = { ...saved.format };
            store.changed(true);
          },
        );
        menu.append(...savedFormatOptions(store.savedFormats));
        menu.value = step.preset;
        return [menu, step.preset === "custom" ? customFormat(step) : null];
      }
      case "lyrics":
        return [select([["keep", "Keep"], ["strip", "Remove"]] as [string, string][], step.keep ? "keep" : "strip", (v) => ((step.keep = v === "keep"), store.changed(true)))];
      case "artwork":
        return [
          select([["keep", "Keep"], ["strip", "Remove"], ["resize", "Resize"]] as ["keep" | "strip" | "resize", string][], step.mode, (v) => ((step.mode = v), store.changed(true))),
          ...(step.mode === "resize"
            ? [
                input(String(step.maxSize ?? 600), (v) => ((step.maxSize = Math.max(16, parseInt(v, 10) || 600)), store.changed()), { type: "number", min: "16", max: "10000", class: "pulsar-input sy-num", title: "Largest side in px" }),
                h("span", { class: "pulsar-faint" }, "px, JPEG quality"),
                input(String(step.quality ?? 85), (v) => ((step.quality = Math.min(100, Math.max(1, parseInt(v, 10) || 85))), store.changed()), { type: "number", min: "1", max: "100", class: "pulsar-input sy-num" }),
              ]
            : []),
        ];
    }
  };

  const transformSection = (p: Profile) => {
    const move = (i: number, d: number) => {
      const j = i + d;
      if (j < 0 || j >= p.steps.length) return;
      [p.steps[i], p.steps[j]] = [p.steps[j], p.steps[i]];
      store.changed(true);
    };
    const rows = p.steps.map((step, i) =>
      h(
        "div",
        { class: "sy-step" },
        h(
          "div",
          { class: "sy-row" },
          h("span", { class: "sy-step-no pulsar-faint" }, `${i + 1}`),
          select(STEP_KINDS.map((k) => [k.kind, k.label] as [Step["kind"], string]), step.kind, (v) => {
            p.steps[i] = { ...newStep(v), when: step.when };
            store.changed(true);
          }),
          stepParams(step),
          h("span", { class: "pulsar-spacer" }),
          h("button", { class: "pulsar-icon-button", title: "Move up", onclick: () => move(i, -1) }, "↑"),
          h("button", { class: "pulsar-icon-button", title: "Move down", onclick: () => move(i, 1) }, "↓"),
          h("button", { class: "pulsar-icon-button", title: "Remove step", onclick: () => (p.steps.splice(i, 1), store.changed(true)) }, "×"),
        ),
        condition(step),
      ),
    );
    const add = select([["", "Add a step…"], ...STEP_KINDS.map((k) => [k.kind, k.label] as [string, string])], "", (v) => {
      if (!v) return;
      p.steps.push(newStep(v as Step["kind"]));
      store.changed(true);
    });
    return h(
      "section",
      { class: "sy-section" },
      h("div", { class: "pulsar-section-header" }, "2 · Transform"),
      h("div", { class: "pulsar-faint sy-help" }, "Steps run in order on each track's copy (your library is never changed). Fields are ids such as album, album_artist, artist, title, year, genre, track_number, or a custom field's name (e.g. LOVE RATING). Without steps, files are copied as they are."),
      rows,
      h("div", { class: "sy-row" }, add),
    );
  };

  const placeSection = (p: Profile) => {
    const tpl = input(p.template, (v) => ((p.template = v), store.changed()), { class: "pulsar-input sy-grow", placeholder: DEFAULT_TEMPLATE });
    const folder = input(p.playlistFolder, (v) => ((p.playlistFolder = v), store.changed()), { placeholder: "(the destination folder)" });
    const cut = input(String(p.playlistCut || 0), (v) => ((p.playlistCut = Math.max(0, parseInt(v, 10) || 0)), store.changed()), {
      type: "number",
      min: "0",
      max: "64",
      step: "1",
      class: "pulsar-input sy-cut",
      title: "Folders left out from the front of each track's path, before the prefix",
    });
    // Without a prefix the entries are relative and must lead to the file.
    const cutAllowed = () => (cut.disabled = !p.playlistPrefix.trim());
    cutAllowed();
    const prefix = input(p.playlistPrefix, (v) => ((p.playlistPrefix = v), cutAllowed(), store.changed()), { class: "pulsar-input sy-grow", placeholder: "(relative to the playlist)" });
    return h(
      "section",
      { class: "sy-section" },
      h("div", { class: "pulsar-section-header" }, "3 · Place"),
      h("div", { class: "sy-row" }, h("span", { class: "sy-label-inline" }, "Path"), tpl),
      h(
        "div",
        { class: "pulsar-faint sy-help" },
        "Folders separated by /; the extension is added. {field|default} uses the default when a field is empty, such as {Grouping|_Ungrouped}. Tokens: {albumartist} (else the artist), {artist}, {album}, {title}, {track} (two digits), {disc}, {year}, {genre}, {filename} (the source file's name), or any field id. A part in [ ] is left out when a token in it is empty. Characters Windows and FAT/exFAT don't allow become _.",
      ),
      h("div", { class: "sy-label" }, "Also write these playlists as .m3u8 (with their tracks that are synced)"),
      playlistChecks(p.playlists, () => store.changed()),
      h("div", { class: "sy-row" }, h("span", { class: "sy-label-inline" }, "Playlist folder"), folder, h("span", { class: "sy-label-inline" }, "Path prefix"), prefix),
      h("div", { class: "sy-row" }, h("span", { class: "sy-label-inline" }, "Cut folders"), cut, h("span", { class: "pulsar-faint" }, "from the front of each track's path, before the prefix")),
      h(
        "div",
        { class: "pulsar-faint sy-help" },
        "Leave the prefix empty for entries relative to the playlist. For a player that needs its own paths, each entry becomes the prefix plus the track's path from the destination folder, such as /storage/emulated/0/Music/ + Artist/Album/01 Title.mp3. Cut folders leaves out that many folders first, for a player that sees the destination's top folder under another name: with 1, Top/Album/01 Title.mp3 becomes the prefix + Album/01 Title.mp3. The file name is never cut, and without a prefix nothing is. The preview shows the first entry as it will be written.",
      ),
    );
  };

  const drawEditor = () => {
    const p = store.profile();
    replace(fieldList, store.fields.map((f) => h("option", { value: f.id }, f.name)));
    if (!p) {
      replace(editor, h("div", { class: "pulsar-empty" }, store.profiles.length ? "Select a profile." : "No sync profiles yet. Choose New profile in the sidebar."));
      return;
    }
    const name = input(p.name, (v) => {
      p.name = v;
      store.changed();
    }, { class: "pulsar-input sy-name" });
    name.addEventListener("change", () => store.changed(true));
    replace(
      editor,
      h(
        "div",
        { class: "sy-head" },
        name,
        h("span", { class: "pulsar-spacer" }),
        h("button", {
          class: "pulsar-button pulsar-button--small pulsar-button--danger",
          onclick: () => {
            if (window.confirm(`Delete the profile “${p.name}”? Files it synced stay in the destination folder (use Remove synced files first to delete them).`)) void store.remove(p.id);
          },
        }, "Delete profile"),
      ),
      destination(p),
      selectSection(p),
      transformSection(p),
      placeSection(p),
    );
  };

  // ---- Run panel ----------------------------------------------------------------

  let tab: "add" | "update" | "remove" | "conflicts" = "add";
  const drawRun = () => {
    const p = store.profile();
    if (!p) return replace(runPanel);
    const r: Run = store.run(p.id);
    const busy = r.phase === "working" || r.phase === "syncing";
    const btn = (label: string, run: () => void, cls = "", disabled = false) =>
      h("button", { class: `pulsar-button pulsar-button--small ${cls}`, disabled: busy || disabled || !p.rootId, onclick: run }, label);
    const plan = r.plan;
    const emptySelection = r.phase === "preview" && r.built?.count === 0;
    const status: (HTMLElement | null)[] = [];
    if (r.error) status.push(h("div", { class: "pulsar-error" }, r.error));
    if (r.phase === "working") status.push(h("div", { class: "pulsar-muted" }, r.step));
    if (r.phase === "syncing" && r.progress) {
      const pct = r.progress.total ? Math.round((r.progress.done / r.progress.total) * 100) : 0;
      status.push(
        h("div", { class: "sy-progress" }, h("div", { class: "sy-progress-bar", style: `width:${pct}%` })),
        h("div", { class: "pulsar-muted sy-ellipsis" }, `${r.progress.done.toLocaleString()} of ${(r.progress.total ?? 0).toLocaleString()} · ${r.progress.message ?? ""}`),
      );
    }
    if (r.phase === "done" && r.result) {
      const x = r.result;
      const parts = [`${x.written.toLocaleString()} written`, `${x.removed.toLocaleString()} removed`];
      if (x.failed.length) parts.push(`${x.failed.length.toLocaleString()} not written`);
      if (x.cancelled) parts.unshift("Cancelled");
      status.push(h("div", { class: x.failed.length ? "pulsar-error" : "pulsar-muted" }, parts.join(" · ")));
      const issues = [...x.failed, ...x.kept];
      if (issues.length)
        status.push(h("ul", { class: "sy-list" }, issues.slice(0, 200).map((f) => h("li", null, h("span", { class: "sy-path" }, f.path), h("span", { class: "pulsar-faint" }, ` — ${f.reason}`)))));
    }
    if (emptySelection) {
      status.push(h("div", { class: "pulsar-error" }, "No tracks are selected, so there is nothing to sync. Check the Select step (for example the SQL query's values), and that the library has finished scanning."));
    }
    if (plan && r.phase === "preview" && r.confirm) {
      status.push(
        h(
          "div",
          { class: "sy-confirm" },
          h(
            "span",
            null,
            emptySelection
              ? `Nothing is selected, so this would delete all ${plan.remove.length.toLocaleString()} files this profile wrote. Check the Select step first; delete them only if that is what you want:`
              : r.built?.request.force
                ? `This writes all ${(plan.add.length + plan.update.length).toLocaleString()} selected tracks again, even those that didn't change. Files Pulsar didn't write stay untouched. Check the list, then:`
                : plan.firstSync
                  ? "This is the profile's first sync into this folder. Check the list, then:"
                  : `This sync deletes ${plan.remove.length.toLocaleString()} files it wrote earlier. Check the list, then:`,
          ),
          h(
            "button",
            { class: `pulsar-button pulsar-button--small ${emptySelection ? "pulsar-button--danger" : "pulsar-button--primary"}`, onclick: () => void store.sync(p) },
            emptySelection ? `Delete ${plan.remove.length.toLocaleString()} files` : "Confirm and sync",
          ),
        ),
      );
    }
    if (plan && (r.phase === "preview" || r.phase === "syncing" || r.phase === "done")) {
      const counts: [typeof tab, string, number][] = [
        ["add", "New", plan.add.length],
        ["update", "Updated", plan.update.length],
        ["remove", "To remove", plan.remove.length],
        ["conflicts", "Not written", plan.conflicts.length],
      ];
      const list =
        tab === "add" ? plan.add.map((e) => [e.path, ""]) : tab === "update" ? plan.update.map((e) => [e.path, e.reason]) : tab === "remove" ? plan.remove.map((x) => [x, ""]) : plan.conflicts.map((c) => [c.path, c.reason]);
      status.push(
        h(
          "div",
          { class: "sy-summary" },
          `${(r.built?.count ?? 0).toLocaleString()} tracks selected · ${plan.unchanged.toLocaleString()} unchanged · writes ≈ ${formatBytes(plan.bytes)}${plan.remove.length ? ` · frees ${formatBytes(plan.bytesRemoved)}` : ""} · last sync ${when(plan.lastSync)}`,
        ),
        r.built?.examples.length ? h("div", { class: "pulsar-faint sy-ellipsis" }, `e.g. ${r.built.examples[0]}`) : null,
        plan.playlistExample ? h("div", { class: "pulsar-faint sy-path sy-entry" }, `First playlist entry: ${plan.playlistExample}`) : null,
        h(
          "div",
          { class: "pulsar-segmented sy-tabs" },
          counts.map(([id, label, n]) =>
            h("button", { class: tab === id ? "is-active" : null, onclick: () => ((tab = id), drawRun()) }, `${label} (${n.toLocaleString()})`),
          ),
        ),
        h(
          "ul",
          { class: "sy-list" },
          list.slice(0, 300).map(([path, why]) => h("li", null, h("span", { class: "sy-path" }, path), why ? h("span", { class: "pulsar-faint" }, ` — ${why}`) : null)),
          list.length > 300 ? h("li", { class: "pulsar-faint" }, `… and ${(list.length - 300).toLocaleString()} more`) : null,
          !list.length ? h("li", { class: "pulsar-faint" }, "None.") : null,
        ),
      );
    }
    replace(
      runPanel,
      h(
        "div",
        { class: "sy-run-bar" },
        btn("Preview", () => void store.preview(p, false)),
        btn("Sync now", () => void store.preview(p, true), "pulsar-button--primary", emptySelection),
        btn("Full re-sync", () => void store.preview(p, false, true)),
        r.phase === "syncing" ? h("button", { class: "pulsar-button pulsar-button--small", onclick: () => void r.job?.cancel() }, "Cancel") : null,
        h("span", { class: "pulsar-spacer" }),
        btn("Remove synced files…", () => {
          if (window.confirm(`Delete every file “${p.name}” synced into its destination folder? Files Pulsar didn't write stay.`)) void store.sync(p, { removeAll: true });
        }, "pulsar-button--danger"),
      ),
      p.rootId ? null : h("div", { class: "pulsar-faint" }, "Choose a destination folder to preview or sync."),
      status,
    );
  };

  const draw = () => {
    try {
      if (store.version !== drawnVersion || store.selected !== drawnProfile) {
        drawnVersion = store.version;
        drawnProfile = store.selected;
        drawEditor();
      }
      drawRun();
    } catch (e) {
      replace(runPanel, h("div", { class: "pulsar-error" }, message(e)));
    }
  };
  draw();
  return store.subscribe(draw);
}
