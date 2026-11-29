// Saved custom formats: one list per module, kept in its settings, edited on its
// Settings page and offered in its format menus below the presets. Sync and the
// Library Manager share all of this. The rules are the backend's, as for any
// custom format (`export.formatInfo` refuses a bad one).

import type { CustomFormat, EncoderInfo, Pulsar } from "pulsar";
import { CUSTOM_FORMAT_CSS, DEFAULT_CUSTOM, customFormatEditor } from "./custom-format";
import { h, message, replace } from "./dom";

export interface SavedFormat {
  id: string;
  name: string;
  format: CustomFormat;
}

/** The setting that holds the list. */
export const SAVED_FORMATS_KEY = "saved_formats";
export const MAX_NAME_LENGTH = 32;
/** A format menu's value for a saved format is this and its id. */
const MENU_PREFIX = "saved:";

export const SAVED_FORMATS_CSS = `${CUSTOM_FORMAT_CSS}
.sf-list { display: flex; flex-direction: column; gap: var(--space-3); max-width: 760px; }
.sf-row { display: flex; align-items: flex-start; gap: var(--space-4); padding: var(--space-3) var(--space-4); border: 1px solid var(--border); border-radius: var(--radius-md); }
.sf-text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
.sf-name { font-weight: 600; overflow-wrap: anywhere; }
.sf-actions { flex: none; display: flex; gap: var(--space-2); }
.sf-form { display: flex; flex-direction: column; gap: var(--space-3); padding: var(--space-4); border: 1px solid var(--accent); border-radius: var(--radius-md); }
.sf-name-input { width: 280px; max-width: 100%; }
.sf-help { margin: 0 0 var(--space-4); max-width: 760px; }
.sf-add { margin-top: var(--space-4); }
`;

/** The list from the setting's value; anything unusable is left out. */
export function parseSavedFormats(value: unknown): SavedFormat[] {
  if (!Array.isArray(value)) return [];
  return value.filter((s): s is SavedFormat => typeof s?.id === "string" && typeof s?.name === "string" && typeof s?.format?.encoder === "string");
}

/** Why a name can't be used. Names are unique ignoring letter case. */
export function nameProblem(name: string, list: SavedFormat[], selfId: string | null): string | null {
  const n = name.trim();
  if (!n) return "Give the format a name.";
  if (n.length > MAX_NAME_LENGTH) return `Keep the name to ${MAX_NAME_LENGTH} characters.`;
  if (list.some((s) => s.id !== selfId && s.name.trim().toLowerCase() === n.toLowerCase())) return `There is already a format named “${n}”.`;
  return null;
}

/** The format a menu value stands for, if it is a saved one. */
export function savedFormatOf(value: string, list: SavedFormat[]): SavedFormat | null {
  return value.startsWith(MENU_PREFIX) ? (list.find((s) => s.id === value.slice(MENU_PREFIX.length)) ?? null) : null;
}

/** Whether a menu value names a saved format (even one that no longer exists). */
export function isSavedValue(value: string): boolean {
  return value.startsWith(MENU_PREFIX);
}

/** What goes below the presets in a format menu: a divider, then the saved formats. */
export function savedFormatOptions(list: SavedFormat[]): HTMLOptionElement[] {
  if (!list.length) return [];
  return [
    h("option", { disabled: true, value: "", "aria-hidden": "true" }, "────────────"),
    ...list.map((s) => h("option", { value: `${MENU_PREFIX}${s.id}` }, s.name)),
  ];
}

export async function loadSavedFormats(pulsar: Pulsar): Promise<SavedFormat[]> {
  return parseSavedFormats(await pulsar.settings.get(SAVED_FORMATS_KEY));
}

function newId(): string {
  return `f${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
}

export interface SavedFormatsPageOptions {
  /** What happens to what uses a format when it is deleted, for the confirmation. */
  deleteNote: string;
}

/** The "Saved custom formats" list on a module's Settings page. */
export function mountSavedFormats(pulsar: Pulsar, root: HTMLElement, options: SavedFormatsPageOptions): () => void {
  const body = h("div", { class: "sf-list" });
  const addBtn = h("button", { class: "pulsar-button pulsar-button--small sf-add" }, "Add");
  const status = h("p", { class: "pulsar-error" });
  status.hidden = true;
  root.append(
    h("h3", null, "Saved custom formats"),
    h("p", { class: "pulsar-muted sf-help" }, "Formats you use again and again, listed in the format menus below the presets. Each one is checked like a Custom… format, and its ffmpeg command is shown read-only."),
    body,
    addBtn,
    status,
  );

  let list: SavedFormat[] = [];
  let encoders: EncoderInfo[] = [];
  let ffmpegEncoders: Record<string, boolean> | null = null;
  /** The form that is open: a saved format's id, "" for a new one, null for none. */
  let editing: string | null = null;
  let gone = false;

  const setStatus = (text: string) => {
    status.textContent = text;
    status.hidden = !text;
  };
  const save = async (next: SavedFormat[]) => {
    await pulsar.settings.set(SAVED_FORMATS_KEY, next as never);
    list = next;
  };

  const form = (current: SavedFormat | null) => {
    const draft: CustomFormat = { ...(current?.format ?? DEFAULT_CUSTOM) };
    const name = h("input", { class: "pulsar-input sf-name-input", placeholder: "Name", maxlength: MAX_NAME_LENGTH, "aria-label": "Name" });
    name.value = current?.name ?? "";
    const error = h("div", { class: "pulsar-error" });
    const fields = h("div");
    const drawFields = () =>
      replace(
        fields,
        customFormatEditor({
          pulsar,
          format: draft,
          encoders,
          ffmpegEncoders,
          changed: (redraw) => {
            if (redraw) drawFields();
          },
        }),
      );
    drawFields();
    const saveBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small" }, "Save");
    saveBtn.addEventListener("click", async () => {
      const problem = nameProblem(name.value, list, current?.id ?? null);
      if (problem) {
        error.textContent = problem;
        return;
      }
      try {
        // The backend's check: an out-of-range value never gets saved.
        await pulsar.export.formatInfo(draft);
        const entry: SavedFormat = { id: current?.id ?? newId(), name: name.value.trim(), format: draft };
        await save(current ? list.map((s) => (s.id === current.id ? entry : s)) : [...list, entry]);
        editing = null;
        draw();
      } catch (e) {
        error.textContent = message(e);
      }
    });
    const cancelBtn = h("button", {
      class: "pulsar-button pulsar-button--small",
      onclick: () => {
        editing = null;
        draw();
      },
    }, "Cancel");
    return h("div", { class: "sf-form" }, name, fields, error, h("div", { class: "sf-actions" }, saveBtn, cancelBtn));
  };

  const row = (s: SavedFormat) => {
    const command = h("code", { class: "cf-command" });
    pulsar.export.formatInfo(s.format).then(
      (info) => (command.textContent = info.command),
      (e) => {
        command.className = "cf-command pulsar-error";
        command.textContent = message(e);
      },
    );
    return h(
      "div",
      { class: "sf-row" },
      h("div", { class: "sf-text" }, h("span", { class: "sf-name" }, s.name), command),
      h(
        "div",
        { class: "sf-actions" },
        h("button", {
          class: "pulsar-button pulsar-button--small",
          onclick: () => {
            editing = s.id;
            draw();
          },
        }, "Edit"),
        h("button", {
          class: "pulsar-button pulsar-button--small",
          onclick: async () => {
            if (!window.confirm(`Delete “${s.name}”? ${options.deleteNote}`)) return;
            try {
              await save(list.filter((x) => x.id !== s.id));
              if (editing === s.id) editing = null;
              draw();
            } catch (e) {
              setStatus(message(e));
            }
          },
        }, "Delete"),
      ),
    );
  };

  const draw = () => {
    setStatus("");
    addBtn.disabled = editing !== null;
    replace(
      body,
      list.map((s) => (editing === s.id ? form(s) : row(s))),
      editing === "" ? form(null) : null,
      !list.length && editing === null ? h("div", { class: "pulsar-faint" }, "None yet.") : null,
    );
  };
  addBtn.addEventListener("click", () => {
    editing = "";
    draw();
  });

  /** Only offer what the installed ffmpeg has, once its path is known. */
  const loadFfmpeg = async () => {
    const path = await pulsar.settings.get("ffmpeg_path");
    ffmpegEncoders = typeof path === "string" && path ? await pulsar.export.checkFfmpeg(path).then((info) => info.encoders, () => null) : null;
  };
  const off = pulsar.settings.onChange((key) => {
    if (key === "ffmpeg_path" && editing === null) void loadFfmpeg();
  });

  void (async () => {
    [list, encoders] = await Promise.all([loadSavedFormats(pulsar), pulsar.export.encoders()]);
    await loadFfmpeg();
    if (!gone) draw();
  })().catch((e) => setStatus(message(e)));
  return () => {
    gone = true;
    off();
  };
}
