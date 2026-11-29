// The Detail view: a read-only list of every tag a track's file holds, for
// finding what the Track view doesn't show clearly (`TXXX:USLT` beside `USLT`,
// duplicates, stray frames). ID3v2 files list their frames as stored; other
// formats, and tags Pulsar's frame parser refuses, list what the scanner reads.
// Nothing here writes: problems are fixed in Track, Batch, Convert or outside Pulsar.

import type { FileTagRow, FileTags, Pulsar } from "pulsar";
import { h, message, replace } from "../../shared/dom";

/** Longer values are cut until "Show all" is clicked. */
const SHORT_VALUE = 200;

/** The value column's text; several values are separated by " ; ". */
export function rowValue(row: FileTagRow): string {
  return row.values.join(" ; ");
}

/** What goes in a row without text. */
export function rowSize(row: FileTagRow): string {
  return row.size === null ? "" : `${row.size.toLocaleString()} bytes`;
}

function customText(custom: boolean | null): string {
  return custom === null ? "?" : custom ? "Yes" : "No";
}

/** Tracks in the library per scan key (`tag_values` holds what the scan stored). */
async function countKeys(pulsar: Pulsar, keys: string[]): Promise<Map<string, number>> {
  const out = new Map<string, number>();
  const unique = [...new Set(keys)];
  for (let i = 0; i < unique.length; i += 500) {
    const chunk = unique.slice(i, i + 500);
    const r = await pulsar.library.query(
      `SELECT tag_key, COUNT(DISTINCT track_id) FROM tag_values WHERE tag_key IN (${chunk.map(() => "?").join(",")}) GROUP BY tag_key`,
      chunk,
    );
    for (const [key, n] of r.rows) out.set(String(key), Number(n));
  }
  return out;
}

export function mountDetail(pulsar: Pulsar, root: HTMLElement): () => void {
  const picker = h("select", { class: "pulsar-select te-detail-picker" });
  const pickerLabel = h("label", { class: "te-view-label", hidden: true }, "Track", picker);
  const refreshBtn = h("button", { class: "pulsar-button pulsar-button--small", title: "Read the file again" }, "Refresh");
  const summary = h("div", { class: "te-status pulsar-muted" });
  const body = h("div", { class: "pulsar-scroll te-detail" });
  root.append(
    h(
      "div",
      { class: "pulsar-panel" },
      h("div", { class: "pulsar-toolbar te-batch-bar" }, pickerLabel, h("span", { class: "pulsar-spacer" }), refreshBtn),
      summary,
      body,
    ),
  );

  let gone = false;
  let trackIds: number[] = [];
  let current: number | null = null;
  // A newer request makes the answer to an older one irrelevant.
  let request = 0;

  const valueCell = (row: FileTagRow) => {
    if (!row.values.length) return h("td", { class: "pulsar-faint" }, [rowSize(row), row.note].filter(Boolean).join(" · "));
    const text = rowValue(row);
    const shown = h("span", { class: "te-detail-value" }, text.length > SHORT_VALUE ? `${text.slice(0, SHORT_VALUE)}…` : text);
    const copy = h("button", { class: "pulsar-button pulsar-button--small te-detail-action", title: "Copy this value" }, "Copy");
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(text);
        copy.textContent = "Copied";
      } catch (e) {
        copy.textContent = message(e);
      }
      window.setTimeout(() => (copy.textContent = "Copy"), 1200);
    });
    const more =
      text.length > SHORT_VALUE
        ? h("button", { class: "pulsar-button pulsar-button--small te-detail-action", title: `${text.length.toLocaleString()} characters` }, "Show all")
        : null;
    more?.addEventListener("click", () => {
      const open = more.textContent === "Show all";
      shown.textContent = open ? text : `${text.slice(0, SHORT_VALUE)}…`;
      more.textContent = open ? "Show less" : "Show all";
    });
    return h("td", null, shown, row.note ? h("span", { class: "pulsar-faint te-detail-note" }, row.note) : null, more, copy);
  };

  const draw = (tags: FileTags, counts: Map<string, number>) => {
    replace(
      summary,
      h("span", { class: "te-detail-path", title: tags.path }, tags.path),
      h("div", null, `${tags.tag ?? "No tag"} · ${tags.rows.length.toLocaleString()} ${tags.frames ? "frame" : "field"}${tags.rows.length === 1 ? "" : "s"}`),
      tags.notice ? h("div", { class: "pulsar-error" }, tags.notice) : null,
      !tags.frames && !tags.notice && tags.rows.length ? h("div", { class: "pulsar-faint" }, "Native keys, as the scanner reads them. A full frame list is for ID3 tags only.") : null,
    );
    const rows = tags.rows.map((row) => {
      const n = counts.get(row.key);
      return h(
        "tr",
        null,
        h("td", { class: "te-detail-frame" }, row.frame),
        h("td", null, row.field ?? ""),
        h("td", null, customText(row.custom)),
        valueCell(row),
        h("td", { class: "is-number", title: n === undefined ? "The scan doesn't store this key" : `Tracks in the library with ${row.key}` }, n === undefined ? "" : n.toLocaleString()),
      );
    });
    replace(
      body,
      rows.length
        ? h(
            "table",
            { class: "pulsar-table te-detail-table" },
            h("thead", null, h("tr", null, h("th", null, tags.frames ? "Frame" : "Key"), h("th", null, "Field"), h("th", null, "Custom"), h("th", null, "Value"), h("th", { class: "is-number" }, "Tracks"))),
            h("tbody", null, rows),
          )
        : h("div", { class: "pulsar-empty" }, "This file has no tags."),
      tags.id3v1
        ? h(
            "div",
            { class: "te-detail-v1" },
            h("div", { class: "pulsar-section-header" }, "ID3v1 tag"),
            h("div", { class: "pulsar-faint te-detail-v1-help" }, "A second, older tag at the end of the file. Other players may read it."),
            h("table", { class: "pulsar-table" }, h("tbody", null, tags.id3v1.map((f) => h("tr", null, h("td", { class: "te-detail-frame" }, f.name), h("td", null, f.value))))),
          )
        : null,
    );
    body.scrollTop = 0;
  };

  const load = async () => {
    const mine = ++request;
    if (current === null) {
      replace(summary);
      replace(body, h("div", { class: "pulsar-empty" }, "Select a track in the Library or a playlist."));
      return;
    }
    try {
      const tags = await pulsar.library.getFileTags(current);
      const counts = await countKeys(pulsar, tags.rows.map((r) => r.key));
      if (!gone && mine === request) draw(tags, counts);
    } catch (e) {
      if (gone || mine !== request) return;
      replace(summary, h("div", { class: "pulsar-error" }, message(e)));
      replace(body);
    }
  };

  /** Follow the selection; the picker chooses when several are selected. */
  const follow = async (ids: number[]) => {
    trackIds = ids;
    pickerLabel.hidden = ids.length < 2;
    if (ids.length > 1) {
      const shown = ids.slice(0, 1000);
      const tracks = await pulsar.library.getTracks(shown);
      if (gone || trackIds !== ids) return;
      replace(picker, tracks.map((t) => h("option", { value: t.id }, [t.title, t.artist].filter(Boolean).join(" · "))));
    }
    if (current === null || !ids.includes(current)) current = ids[0] ?? null;
    if (current !== null) picker.value = String(current);
    await load();
  };

  picker.addEventListener("change", () => {
    current = Number(picker.value);
    void load();
  });
  refreshBtn.addEventListener("click", () => void load());
  const off = pulsar.events.on("library.selection_changed", ({ trackIds: ids }) => void follow(ids));
  void follow(pulsar.ui.getSelection().trackIds);
  return () => {
    gone = true;
    off();
  };
}
