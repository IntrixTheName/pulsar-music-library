// Lyrics (official module): view and edit a track's lyrics, sync
// unsynchronized lyrics line by line while the song plays, keep several
// versions (ID3v2: language + description, e.g. the original and a
// romanization), and import/export .lrc files.
//
// A nav-bar view: the track and its versions in the left sidebar, the editor
// in the main panel. It follows the playing track unless opened on a track
// with "Edit lyrics…" (or while there are unsaved changes). Saving goes
// through `library.setLyrics` (Pulsar's safe-write protocol).

import type { Pulsar } from "pulsar";
import { h, message, replace, style } from "../../shared/dom";
import { playTrackNow } from "../../shared/play";
import { describe, Editor, linesOf, type Tab, type Version } from "./editor";
import { isBlank, parseLrc, shortTime, toLrc } from "./lrc";
import { CSS } from "./style";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h10M4 10h10M4 14h6"/><circle cx="16.5" cy="17" r="2.5"/><path d="M19 17V6l3-1"/></svg>';

const STAMP_KEYS: Record<string, { key: string; label: string }> = {
  space: { key: " ", label: "Space" },
  enter: { key: "Enter", label: "Enter" },
  j: { key: "j", label: "J" },
  f8: { key: "F8", label: "F8" },
};

const LRC_FILTERS = [{ name: "Lyrics (LRC)", extensions: ["lrc", "txt"] }];

export async function activate(pulsar: Pulsar) {
  const editor = new Editor(pulsar);
  editor.follow = (await pulsar.settings.get("follow_playing")) !== false;
  editor.skipBlanks = (await pulsar.settings.get("skip_blank_lines")) !== false;
  const state = await pulsar.playback.getState();
  await editor.open(state.trackId);

  const confirmDiscard = () => !editor.dirty || window.confirm("Discard your unsaved lyrics changes?");

  const editTrack = async (trackId: number) => {
    if (editor.track?.id !== trackId) {
      if (!confirmDiscard()) return;
      await editor.open(trackId);
    }
    editor.follow = false;
    editor.notify();
    pulsar.ui.openView("editor");
  };

  pulsar.events.on("playback.track_changed", ({ trackId }) => {
    if (!editor.follow || trackId === null || trackId === editor.track?.id) {
      editor.notify();
      return;
    }
    if (editor.dirty) {
      editor.status = "The playing track changed. Save or revert to follow it.";
      editor.notify();
      return;
    }
    void editor.open(trackId);
  });
  pulsar.events.on("library.tracks_changed", ({ trackIds }) => {
    if (editor.track && trackIds.includes(editor.track.id) && !editor.dirty && !editor.saving) void editor.reload();
  });
  pulsar.events.on("library.reset", () => void editor.open(null));

  pulsar.ui.registerMenu("tracks", ({ trackIds }) =>
    trackIds.length === 1 ? [{ label: "Edit lyrics…", action: () => editTrack(trackIds[0]) }] : [],
  );
  pulsar.ui.registerMenu("queue", ({ trackIds }) =>
    trackIds.length === 1 ? [{ label: "Edit lyrics…", action: () => editTrack(trackIds[0]) }] : [],
  );
  pulsar.ui.registerView({
    id: "editor",
    label: "Lyrics",
    icon: ICON,
    sidebar: (el) => mountSidebar(pulsar, editor, el, confirmDiscard),
    main: (el) => mountMain(pulsar, editor, el),
  });
}

// ---- Sidebar: track, versions, save ---------------------------------------------------

function mountSidebar(pulsar: Pulsar, editor: Editor, root: HTMLElement, confirmDiscard: () => boolean): () => void {
  const card = h("div", { class: "ly-card" });
  const follow = h("input", { type: "checkbox" });
  const list = h("ul", { class: "pulsar-list ly-versions" });
  const note = h("div", { class: "ly-note pulsar-muted" });
  const addSynced = h("button", { class: "pulsar-button pulsar-button--small" }, "+ Synced");
  const addPlain = h("button", { class: "pulsar-button pulsar-button--small" }, "+ Unsynced");
  const del = h("button", { class: "pulsar-button pulsar-button--small pulsar-button--danger" }, "Delete");
  const save = h("button", { class: "pulsar-button pulsar-button--primary" }, "Save");
  const revert = h("button", { class: "pulsar-button" }, "Revert");
  const status = h("div", { class: "ly-status" });

  root.append(
    style(CSS),
    h(
      "div",
      { class: "pulsar-panel pulsar-panel--sidebar" },
      h("div", { class: "pulsar-toolbar" }, "Lyrics"),
      card,
      h("label", { class: "pulsar-checkbox ly-follow", title: "Show the lyrics of whatever is playing" }, follow, "Follow the playing track"),
      h("div", { class: "pulsar-section-header" }, "Versions"),
      h("div", { class: "pulsar-scroll" }, list, note),
      h("div", { class: "ly-actions" }, addSynced, addPlain, del),
      h("div", { class: "ly-save" }, save, revert, status),
    ),
  );

  follow.addEventListener("change", async () => {
    editor.follow = follow.checked;
    if (editor.follow) {
      const s = await pulsar.playback.getState();
      if (s.trackId !== editor.track?.id && confirmDiscard()) await editor.open(s.trackId);
    }
    editor.notify();
  });
  addSynced.addEventListener("click", () => void editor.add(true));
  addPlain.addEventListener("click", () => void editor.add(false));
  del.addEventListener("click", () => {
    const v = editor.current();
    if (v && window.confirm(`Delete “${describe(v)}”? It is removed from the file when you save.`)) editor.remove(v.uid);
  });
  save.addEventListener("click", () => void editor.save());
  revert.addEventListener("click", () => void editor.reload());

  const draw = () => {
    const t = editor.track;
    replace(
      card,
      t
        ? [
            editor.art ? h("img", { class: "ly-card-art", src: editor.art, alt: "" }) : h("div", { class: "ly-card-art ly-card-art--empty" }, "♪"),
            h("div", { class: "ly-card-text" }, h("div", { class: "ly-card-title" }, t.title), h("div", { class: "pulsar-muted" }, t.artist ?? t.albumArtist ?? "")),
          ]
        : h("div", { class: "pulsar-faint" }, "Nothing is playing. Play a track, or right-click one and choose Edit lyrics…"),
    );
    follow.checked = editor.follow;
    replace(
      list,
      editor.versions.length
        ? editor.versions.map((v) =>
            h("li", { class: v.uid === editor.selected ? "is-selected" : null, onclick: () => editor.select(v.uid) }, describe(v)),
          )
        : h("li", { class: "is-dimmed" }, t ? "No lyrics yet." : ""),
    );
    note.textContent = t && !editor.multiple ? "This file format holds one lyrics text, without language or description." : "";
    const one = !editor.multiple && editor.versions.length >= 1;
    addSynced.disabled = !t || one;
    addPlain.disabled = !t || one;
    del.disabled = !editor.current();
    save.disabled = !t || !editor.dirty || editor.saving;
    revert.disabled = !editor.dirty || editor.saving;
    replace(
      status,
      editor.dirty ? h("span", { class: "ly-dirty" }, "Unsaved changes") : null,
      editor.status ? h("div", { class: "pulsar-muted" }, editor.status) : null,
      editor.error ? h("div", { class: "pulsar-error" }, editor.error) : null,
    );
  };
  draw();
  return editor.subscribe(draw);
}

// ---- Main: the editor -------------------------------------------------------------------

function mountMain(pulsar: Pulsar, editor: Editor, root: HTMLElement): () => void {
  const heading = h("strong", { class: "ly-heading" });
  const language = h("input", { class: "pulsar-input ly-lang", maxlength: "3", title: "Language: three letters (eng, jpn, …)", placeholder: "eng" });
  const description = h("input", { class: "pulsar-input ly-desc", placeholder: "Description (e.g. Romaji)", title: "Tells versions with the same language apart" });
  const importBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Load an .lrc file into this version" }, "Import .lrc");
  const exportBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Save this version as an .lrc file" }, "Export .lrc");
  const tabs = h("div", { class: "pulsar-tabs" });
  const body = h("div", { class: "ly-body" });
  const empty = h("div", { class: "pulsar-empty" });
  root.append(
    style(CSS),
    h(
      "div",
      { class: "pulsar-panel ly-main" },
      h("div", { class: "pulsar-toolbar" }, heading, language, description, h("span", { class: "pulsar-spacer" }), importBtn, exportBtn),
      tabs,
      body,
      empty,
    ),
  );

  language.addEventListener("input", () => {
    const v = editor.current();
    if (v) {
      v.language = language.value.trim().toLowerCase();
      editor.notify();
    }
  });
  description.addEventListener("input", () => {
    const v = editor.current();
    if (v) {
      v.description = description.value;
      editor.notify();
    }
  });

  importBtn.addEventListener("click", async () => {
    try {
      const file = await pulsar.files.openText({ title: "Import lyrics", filters: LRC_FILTERS });
      if (!file) return;
      const v = editor.current();
      const parsed = parseLrc(file.text);
      if (v?.synced && v.lines.length && !window.confirm(`Replace the lines of “${describe(v)}” with ${file.name}?`)) return;
      if (v?.synced) {
        v.lines = parsed.lines;
        editor.cursor = editor.firstUnstamped();
        editor.notify();
      } else if (v && !v.text.trim()) {
        if (parsed.lines.some((l) => l.time !== null)) {
          editor.remove(v.uid);
          await editor.add(true);
          const n = editor.current();
          if (n) n.lines = parsed.lines;
        } else v.text = parsed.lines.map((l) => l.text).join("\n");
        editor.notify();
      } else {
        await editor.add(true);
        const n = editor.current();
        if (n) n.lines = parsed.lines;
        editor.notify();
      }
      editor.status = `Imported ${file.name}. Save to write it to the file.`;
      force();
    } catch (e) {
      pulsar.ui.showNotice(message(e));
    }
  });
  exportBtn.addEventListener("click", async () => {
    const v = editor.current();
    const t = editor.track;
    if (!v || !t) return;
    const text = v.synced
      ? toLrc(v.lines, { ti: t.title, ar: t.artist ?? "", al: t.album ?? "", la: v.language })
      : v.text;
    try {
      const path = await pulsar.files.saveText(text, {
        title: "Export lyrics",
        defaultName: `${[t.artist, t.title].filter(Boolean).join(" - ")}.${v.synced ? "lrc" : "txt"}`,
        filters: v.synced ? LRC_FILTERS : [{ name: "Text", extensions: ["txt"] }],
      });
      if (path) pulsar.ui.showNotice(`Saved ${path}`);
    } catch (e) {
      pulsar.ui.showNotice(message(e));
    }
  });

  // The body is redrawn only when what it shows changes (track, version,
  // tab), so typing in a text box keeps its caret.
  let shownKey = "";
  let cleanup: (() => void) | null = null;
  const force = () => {
    shownKey = "";
    draw();
  };

  const draw = () => {
    const v = editor.current();
    const t = editor.track;
    empty.hidden = !!v;
    body.hidden = !v;
    tabs.hidden = !v;
    empty.textContent = !t ? "Nothing to edit." : "This track has no lyrics yet. Add a version in the sidebar, or import an .lrc file.";
    importBtn.disabled = !t;
    exportBtn.disabled = !v;
    heading.textContent = v ? describe(v) : t ? t.title : "Lyrics";
    language.hidden = description.hidden = !v || !editor.multiple;
    if (v && document.activeElement !== language) language.value = v.language;
    if (v && document.activeElement !== description) description.value = v.description;
    const available: [Tab, string][] = v?.synced
      ? [
          ["sync", "Sync"],
          ["text", "Text (LRC)"],
          ["preview", "Preview"],
        ]
      : [["text", "Text"]];
    replace(
      tabs,
      available.map(([id, label]) =>
        h(
          "button",
          {
            class: editor.tab === id ? "is-active" : null,
            onclick: () => {
              editor.tab = id;
              force();
            },
          },
          label,
        ),
      ),
    );
    const k = `${t?.id}|${v?.uid}|${editor.tab}|${v?.synced}`;
    if (k === shownKey) return;
    shownKey = k;
    cleanup?.();
    cleanup = null;
    body.replaceChildren();
    if (!v) return;
    if (!v.synced) cleanup = textTab(editor, body, v, force);
    else if (editor.tab === "text") cleanup = lrcTab(editor, body, v, force);
    else if (editor.tab === "preview") cleanup = previewTab(pulsar, editor, body, v);
    else cleanup = syncTab(pulsar, editor, body, v);
  };
  draw();
  const off = editor.subscribe(draw);
  return () => {
    off();
    cleanup?.();
  };
}

// ---- Text tabs ---------------------------------------------------------------------------

function textTab(editor: Editor, body: HTMLElement, v: Version, force: () => void): () => void {
  const area = h("textarea", { class: "pulsar-textarea ly-textarea", spellcheck: "false", placeholder: "Type or paste the lyrics" });
  area.value = v.text;
  area.addEventListener("input", () => {
    v.text = area.value;
    editor.notify();
  });
  const toSynced = h(
    "button",
    {
      class: "pulsar-button pulsar-button--small",
      title: "A new synced version with these lines, ready to stamp in the Sync tool",
      onclick: async () => {
        if (!v.text.trim()) return;
        if (!editor.multiple) {
          // One version only: turn this one into synced lyrics.
          const lines = linesOf(v.text);
          editor.remove(v.uid);
          await editor.add(true);
          const n = editor.current();
          if (n) n.lines = lines;
        } else await editor.add(true, v);
        force();
      },
    },
    editor.multiple ? "Create a synced version" : "Convert to synced",
  );
  body.append(h("div", { class: "ly-text" }, area, h("div", { class: "ly-text-actions" }, toSynced)));
  return () => {};
}

function lrcTab(editor: Editor, body: HTMLElement, v: Version, force: () => void): () => void {
  const area = h("textarea", { class: "pulsar-textarea ly-textarea ly-mono", spellcheck: "false" });
  area.value = toLrc(v.lines);
  let timer = 0;
  area.addEventListener("input", () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => editor.setLrc(v, area.value), 300);
  });
  const toPlain = h(
    "button",
    {
      class: "pulsar-button pulsar-button--small",
      title: "A new unsynced version with the same lines, without times",
      hidden: !editor.multiple,
      onclick: async () => {
        await editor.add(false, v);
        force();
      },
    },
    "Create an unsynced version",
  );
  body.append(
    h(
      "div",
      { class: "ly-text" },
      h("div", { class: "pulsar-muted ly-hint" }, "One line per lyric line, as [mm:ss.xx]text. Lines without a time can be stamped in the Sync tab."),
      area,
      h("div", { class: "ly-text-actions" }, toPlain),
    ),
  );
  return () => {
    window.clearTimeout(timer);
    editor.setLrc(v, area.value);
  };
}

// ---- Playback helpers --------------------------------------------------------------------

/** The playback position, interpolated between position events. */
function positionTracker(pulsar: Pulsar, onChange: () => void) {
  let s = { trackId: null as number | null, status: "stopped", positionMs: 0, durationMs: null as number | null, sampledAt: Date.now() };
  void pulsar.playback.getState().then((x) => {
    s = { ...s, ...x };
    onChange();
  });
  const offs = [
    pulsar.events.on("playback.state_changed", (x) => {
      s = { ...s, ...x };
      onChange();
    }),
    pulsar.events.on("playback.position", (x) => {
      s = { ...s, ...x };
    }),
  ];
  return {
    get: () => s,
    now: () => (s.status === "playing" ? s.positionMs + Math.max(0, Date.now() - s.sampledAt) : s.positionMs),
    dispose: () => offs.forEach((off) => off()),
  };
}

/** Index of the last line that has started at `pos` (-1: none). */
function lineAt(lines: { time: number | null }[], pos: number): number {
  let found = -1;
  lines.forEach((l, i) => {
    if (l.time !== null && l.time <= pos && (found < 0 || (lines[found].time as number) <= l.time)) found = i;
  });
  return found;
}

function scrollInto(scroller: HTMLElement, row: HTMLElement | undefined) {
  if (!row) return;
  const top = row.offsetTop - scroller.clientHeight / 2 + row.offsetHeight / 2;
  scroller.scrollTo({ top, behavior: "smooth" });
}

// ---- Sync tool -----------------------------------------------------------------------------

function syncTab(pulsar: Pulsar, editor: Editor, body: HTMLElement, v: Version): () => void {
  const fail = (e: unknown) => pulsar.ui.showNotice(message(e));
  const banner = h("div", { class: "ly-banner" });
  const time = h("span", { class: "ly-time" });
  const toggle = h("button", { class: "pulsar-button pulsar-button--small ly-toggle" }, "Play");
  const offset = h("input", { class: "pulsar-input ly-offset", type: "number", step: "10", value: "0", title: "Milliseconds to add to every time (negative = earlier)" });
  const skipBlanks = h("input", { type: "checkbox" });
  skipBlanks.checked = editor.skipBlanks;
  const keysHint = h("span", { class: "pulsar-faint ly-keys" });
  const list = h("div", { class: "ly-lines" });
  const scroller = h("div", { class: "pulsar-scroll ly-lines-scroll" }, list);
  let nudge = 100;
  let stampKey = STAMP_KEYS.space;

  const button = (label: string, title: string, run: () => void) => h("button", { class: "pulsar-button pulsar-button--small", title, onclick: run }, label);
  body.append(
    h(
      "div",
      { class: "ly-sync" },
      banner,
      h(
        "div",
        { class: "ly-sync-bar" },
        button("−5 s", "Back 5 seconds", () => seekBy(-5000)),
        toggle,
        button("+5 s", "Forward 5 seconds", () => seekBy(5000)),
        time,
        h("span", { class: "ly-sep" }),
        button("−", "Earlier (the line at the cursor)", () => nudgeCursor(-1)),
        button("+", "Later (the line at the cursor)", () => nudgeCursor(1)),
        button("Play from line", "Jump to a little before the line at the cursor", () => playFromCursor()),
        h("span", { class: "ly-sep" }),
        h("label", { class: "ly-offset-label" }, "Shift all", offset, "ms"),
        button("Apply", "Add the offset to every stamped line", () => shiftAll()),
        h("span", { class: "pulsar-spacer" }),
        h("label", { class: "pulsar-checkbox", title: "Off: the cursor stops on blank lines too, so a long instrumental break can get a time" }, skipBlanks, "Auto-skip blank lines"),
      ),
      keysHint,
      scroller,
    ),
  );

  const pos = positionTracker(pulsar, () => drawState());
  const rows: HTMLElement[] = [];

  const drawRows = () => {
    rows.length = 0;
    replace(
      list,
      v.lines.map((line, i) => {
        const row = h(
          "div",
          { class: line.text.trim() ? "ly-line" : "ly-line is-blank", onclick: () => setCursor(i) },
          h(
            "button",
            {
              class: "ly-line-time",
              title: line.time === null ? "Not stamped yet" : "Play from here",
              onclick: (e: Event) => {
                e.stopPropagation();
                if (line.time !== null) pulsar.playback.seek(line.time).catch(fail);
                setCursor(i);
              },
            },
            shortTime(line.time),
          ),
          h("span", { class: "ly-line-text" }, line.text),
        );
        rows.push(row);
        return row;
      }),
    );
    if (!v.lines.length) list.append(h("div", { class: "pulsar-empty" }, "No lines yet. Paste the lyrics in the Text (LRC) tab, or import an .lrc file."));
    markRows();
  };

  let playing = -1;
  const markRows = () => {
    rows.forEach((r, i) => {
      r.classList.toggle("is-cursor", i === editor.cursor);
      r.classList.toggle("is-stamped", v.lines[i]?.time !== null);
    });
  };

  const isPlayingThis = () => pos.get().trackId === editor.track?.id;

  const drawState = () => {
    const s = pos.get();
    toggle.textContent = s.status === "playing" ? "Pause" : "Play";
    const here = isPlayingThis();
    banner.hidden = here;
    replace(
      banner,
      "This track isn't playing, so stamps would use another song's time. ",
      h(
        "button",
        {
          class: "pulsar-button pulsar-button--small pulsar-button--primary",
          onclick: async () => {
            const id = editor.track?.id;
            if (id === undefined) return;
            try {
              await playTrackNow(pulsar, id);
            } catch (e) {
              fail(e);
            }
          },
        },
        "Play it",
      ),
    );
    keysHint.textContent = `${stampKey.label}: stamp the line at the cursor and move on · ↑/↓: move the cursor · [ / ]: earlier/later by ${nudge} ms · Click a time to play from there`;
  };

  // Highlight the line playing now and show the time.
  let frame = 0;
  const tick = () => {
    frame = requestAnimationFrame(tick);
    const now = pos.now();
    time.textContent = shortTime(Math.round(now));
    if (!isPlayingThis()) return;
    const i = lineAt(v.lines, now);
    if (i !== playing) {
      rows[playing]?.classList.remove("is-playing");
      playing = i;
      rows[playing]?.classList.add("is-playing");
    }
  };
  frame = requestAnimationFrame(tick);

  const setCursor = (i: number) => {
    editor.cursor = Math.max(0, Math.min(v.lines.length - 1, i));
    markRows();
    scrollInto(scroller, rows[editor.cursor]);
  };
  const changed = () => {
    editor.notify();
    drawRows();
  };
  const stampLine = () => {
    if (!v.lines.length) return;
    if (!isPlayingThis()) {
      pulsar.ui.showNotice("Play this track first: stamps use the playing song's time.");
      return;
    }
    v.lines[editor.cursor].time = Math.round(pos.now());
    changed();
    setCursor(editor.nextCursor(editor.cursor, 1));
  };
  const nudgeCursor = (dir: number) => {
    const line = v.lines[editor.cursor];
    if (!line || line.time === null) return;
    line.time = Math.max(0, line.time + dir * nudge);
    changed();
  };
  const seekBy = (delta: number) => pulsar.playback.seek(Math.max(0, pos.now() + delta)).catch(fail);
  const playFromCursor = () => {
    const line = v.lines[editor.cursor];
    const before = v.lines.slice(0, editor.cursor).reverse().find((l) => l.time !== null);
    const target = line?.time ?? before?.time ?? 0;
    pulsar.playback.seek(Math.max(0, target - 2000)).then(() => pulsar.playback.play()).catch(fail);
  };
  const shiftAll = () => {
    const ms = Math.round(Number(offset.value) || 0);
    if (!ms) return;
    for (const l of v.lines) if (l.time !== null) l.time = Math.max(0, l.time + ms);
    offset.value = "0";
    changed();
  };
  toggle.addEventListener("click", () => pulsar.playback.toggle().catch(fail));
  skipBlanks.addEventListener("change", () => {
    editor.skipBlanks = skipBlanks.checked;
    pulsar.settings.set("skip_blank_lines", skipBlanks.checked).catch(fail);
    // Don't leave the cursor on a blank line it would now pass over.
    const line = v.lines[editor.cursor];
    if (line && editor.skipBlanks && isBlank(line)) setCursor(editor.nextCursor(editor.cursor, 1));
  });

  // Keys, while this tab is on screen and no text box has focus. Capture
  // phase: the stamp key (Space by default) is Pulsar's play/pause otherwise.
  const onKey = (e: KeyboardEvent) => {
    if (!body.isConnected || !body.checkVisibility?.({ visibilityProperty: true })) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable)) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    let handled = true;
    if (e.key === stampKey.key || (stampKey.key.length === 1 && e.key.toLowerCase() === stampKey.key)) stampLine();
    else if (e.key === "ArrowUp" || e.key === "Backspace") setCursor(editor.nextCursor(editor.cursor, -1));
    else if (e.key === "ArrowDown") setCursor(editor.nextCursor(editor.cursor, 1));
    else if (e.key === "[") nudgeCursor(-1);
    else if (e.key === "]") nudgeCursor(1);
    else handled = false;
    if (handled) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  };
  window.addEventListener("keydown", onKey, true);

  void pulsar.settings.getAll().then((s) => {
    nudge = Math.max(10, Number(s.nudge_ms ?? 100));
    stampKey = STAMP_KEYS[String(s.stamp_key ?? "space")] ?? STAMP_KEYS.space;
    drawState();
  });
  const offSettings = pulsar.settings.onChange((key, value) => {
    if (key === "nudge_ms") nudge = Math.max(10, Number(value ?? 100));
    if (key === "stamp_key") stampKey = STAMP_KEYS[String(value)] ?? STAMP_KEYS.space;
    if (key === "skip_blank_lines") skipBlanks.checked = editor.skipBlanks = value !== false;
    drawState();
  });

  drawRows();
  drawState();
  setCursor(editor.cursor);
  return () => {
    cancelAnimationFrame(frame);
    window.removeEventListener("keydown", onKey, true);
    pos.dispose();
    offSettings();
  };
}

// ---- Preview -------------------------------------------------------------------------------

function previewTab(pulsar: Pulsar, editor: Editor, body: HTMLElement, v: Version): () => void {
  const list = h("div", { class: "ly-preview" });
  const scroller = h("div", { class: "pulsar-scroll" }, list);
  const lines = v.lines.filter((l) => l.time !== null).sort((a, b) => (a.time as number) - (b.time as number));
  const sectionEnds = new Set(v.lines.filter((l, i) => isBlank(v.lines[i + 1] ?? l) && l.text.trim()));
  const rows = lines.map((l) =>
    h(
      "div",
      {
        class: `ly-preview-line${l.text.trim() ? "" : " is-blank"}${sectionEnds.has(l) ? " has-break" : ""}`,
        onclick: () => pulsar.playback.seek(l.time as number).catch(() => {}),
      },
      l.text,
    ),
  );
  list.append(...rows);
  if (!rows.length) list.append(h("div", { class: "pulsar-empty" }, "No stamped lines yet."));
  body.append(scroller);
  const pos = positionTracker(pulsar, () => {});
  let active = -1;
  let frame = 0;
  const tick = () => {
    frame = requestAnimationFrame(tick);
    if (pos.get().trackId !== editor.track?.id) return;
    const i = lineAt(lines, pos.now());
    if (i === active) return;
    rows[active]?.classList.remove("is-active");
    active = i;
    rows[active]?.classList.add("is-active");
    scrollInto(scroller, rows[active]);
  };
  frame = requestAnimationFrame(tick);
  return () => {
    cancelAnimationFrame(frame);
    pos.dispose();
  };
}
