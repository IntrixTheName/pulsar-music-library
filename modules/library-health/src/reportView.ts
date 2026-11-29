// The main panel for a report of the user's own: its definition above, the
// rows below.

import type { Pulsar } from "pulsar";
import { h, replace } from "../../shared/dom";
import { count } from "./checks";
import type { Health } from "./health";
import { FILE_COLUMNS, MAX_REPORT_ROWS, columnLabel, trackColumn, type Report } from "./reports";

/** Fields too long to be a column. */
const LONG_TEXT = ["lyrics", "synced_lyrics", "comment", "description"];

const rowKey = (report: Report, trackId: number) => `report:${report.id}:${trackId}`;

export function mountReport(pulsar: Pulsar, health: Health, root: HTMLElement): () => void {
  const form = h("div", { class: "lh-report-form" });
  const toolbar = h("div", { class: "pulsar-toolbar" });
  const body = h("div", { class: "pulsar-scroll" });
  root.append(form, toolbar, body);

  let drawnReport: string | null = null;
  let drawnFormVersion = -1;
  let formVersion = 0;
  let drawnResult: unknown = null;
  let drawnDismissKey = "";

  const drawForm = async (report: Report) => {
    const name = h("input", { class: "pulsar-input lh-report-name", "aria-label": "Report name" });
    name.value = report.name;
    name.addEventListener("input", () => {
      report.name = name.value;
      health.reports.saveSoon();
      health.notify();
    });
    const kind = h(
      "select",
      { class: "pulsar-select" },
      h("option", { value: "sql", selected: report.kind === "sql" }, "SQL query"),
      h("option", { value: "playlist", selected: report.kind === "playlist" }, "Auto-playlist"),
    );
    kind.addEventListener("change", () => {
      report.kind = kind.value as Report["kind"];
      health.reports.saveSoon();
      formVersion++;
      health.notify();
    });
    const run = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small", onclick: () => void health.reports.run(report) }, "Run");
    const remove = h(
      "button",
      {
        class: "pulsar-button pulsar-button--small pulsar-button--danger",
        onclick: async () => {
          if (!window.confirm(`Delete the report “${report.name}”?`)) return;
          health.selectedReport = null;
          await health.reports.remove(report.id);
          health.notify();
        },
      },
      "Delete",
    );
    const head = h("div", { class: "lh-report-row" }, name, kind, h("span", { class: "pulsar-spacer" }), run, remove);
    if (report.kind === "sql") {
      const sql = h("textarea", {
        class: "pulsar-textarea lh-report-sql",
        rows: "4",
        spellcheck: "false",
        placeholder: "SELECT t.track_id, t.file_name, t.bitrate FROM track_info t WHERE t.bitrate < 128",
      });
      sql.value = report.sql;
      sql.addEventListener("input", () => {
        report.sql = sql.value;
        health.reports.saveSoon();
      });
      replace(form, head, sql, h("div", { class: "pulsar-faint lh-report-help" }, "Read-only SQL over track_info, tag_values and tag_definitions (see Playlists › SQL reference). Every column shows as returned. Include track_id for the track menu, Select in Library and dismissing rows."));
      return;
    }
    const [playlists, fields] = await Promise.all([pulsar.playlists.list(), pulsar.library.getFields()]);
    if (health.selectedReport !== report.id) return;
    const autos = playlists.filter((p) => p.kind === "auto");
    const playlist = h(
      "select",
      { class: "pulsar-select" },
      h("option", { value: "" }, autos.length ? "Choose an auto-playlist…" : "No auto-playlists yet"),
      autos.map((p) => h("option", { value: p.id, selected: p.id === report.playlistId }, p.folder ? `${p.folder}/${p.name}` : p.name)),
    );
    playlist.addEventListener("change", () => {
      report.playlistId = playlist.value;
      health.reports.saveSoon();
    });
    const names = [...new Set([...report.columns, ...fields.filter((f) => !LONG_TEXT.includes(f.id)).map((f) => f.name), ...Object.keys(FILE_COLUMNS)])];
    const checks = names.map((c) => {
      const box = h("input", { type: "checkbox" });
      box.checked = report.columns.includes(c);
      box.addEventListener("change", () => {
        report.columns = box.checked ? [...report.columns, c] : report.columns.filter((x) => x !== c);
        health.reports.saveSoon();
      });
      return h("label", { class: "pulsar-checkbox" }, box, columnLabel(c));
    });
    replace(form, head, h("div", { class: "lh-report-row" }, h("span", { class: "pulsar-muted" }, "Tracks of"), playlist), h("details", { class: "lh-report-columns" }, h("summary", { class: "pulsar-muted" }, "Columns"), h("div", { class: "lh-report-checks" }, checks)));
  };

  const drawRows = (report: Report) => {
    const result = health.reports.results[report.id];
    const dismissedKey = Object.keys(health.dismissed).filter((k) => k.startsWith(`report:${report.id}:`)).join();
    if (result === drawnResult && dismissedKey === drawnDismissKey && body.dataset.showDismissed === String(health.showDismissed)) return;
    drawnResult = result;
    drawnDismissKey = dismissedKey;
    body.dataset.showDismissed = String(health.showDismissed);
    if (!result) return replace(body, h("div", { class: "pulsar-empty" }, "Press Run, or Run checks in the sidebar."));
    if (result.error) return replace(body, h("div", { class: "pulsar-error lh-report-error" }, result.error));
    const idCol = trackColumn(result.columns);
    const shown = report.kind === "playlist" ? result.columns.map((_, i) => i).filter((i) => i !== idCol) : result.columns.map((_, i) => i);
    const isDismissed = (id: number) => rowKey(report, id) in health.dismissed;
    const visible = result.rows.filter((row) => idCol < 0 || health.showDismissed || !isDismissed(Number(row[idCol])));
    if (!visible.length) return replace(body, h("div", { class: "pulsar-empty" }, "Nothing found. 🎉"));
    const rows = visible.map((row) => {
      const id = idCol >= 0 ? Number(row[idCol]) : null;
      const gone = id !== null && isDismissed(id);
      const dismissItem = (trackId: number) => ({
        label: gone ? "Restore" : "Dismiss",
        action: () => void health.setManyDismissed([{ key: rowKey(report, trackId), title: `${report.name}: ${String(row[shown[0]] ?? trackId)}` }], !gone),
      });
      return h(
        "tr",
        {
          class: gone ? "is-dimmed" : null,
          ondblclick: id !== null ? () => pulsar.ui.revealTracks([id]) : null,
          oncontextmenu:
            id !== null
              ? (e: Event) => {
                  e.preventDefault();
                  pulsar.ui.showTrackMenu([id], e as MouseEvent, [dismissItem(id)]);
                }
              : null,
        },
        shown.map((i) => h("td", null, row[i] === null ? "" : String(row[i]))),
      );
    });
    replace(
      body,
      h("table", { class: "pulsar-table" }, h("thead", null, h("tr", null, shown.map((i) => h("th", null, result.columns[i])))), h("tbody", null, rows)),
      result.total > MAX_REPORT_ROWS ? h("div", { class: "lh-more pulsar-muted" }, `Showing the first ${MAX_REPORT_ROWS.toLocaleString()} of ${result.total.toLocaleString()} rows.`) : null,
    );
  };

  const draw = () => {
    const report = health.reports.list.find((r) => r.id === health.selectedReport);
    if (!report) return;
    if (drawnReport !== report.id || drawnFormVersion !== formVersion) {
      drawnReport = report.id;
      drawnFormVersion = formVersion;
      drawnResult = null;
      void drawForm(report);
    }
    const result = health.reports.results[report.id];
    const idCol = result ? trackColumn(result.columns) : -1;
    const running = health.reports.running.has(report.id);
    replace(
      toolbar,
      h("strong", null, report.name || "Untitled"),
      h("span", { class: "pulsar-faint" }, running ? "Running…" : result && !result.error ? count(result.total, "row") : ""),
      h("span", { class: "pulsar-spacer" }),
      result && idCol < 0 && !result.error && result.rows.length ? h("span", { class: "pulsar-faint" }, "Display only: no track_id column") : null,
      idCol >= 0 && result?.rows.length
        ? h(
            "button",
            {
              class: "pulsar-button pulsar-button--small",
              title: "Show these tracks in the Library, selected",
              onclick: () => pulsar.ui.revealTracks(result.rows.map((r) => Number(r[idCol]))),
            },
            "Select in Library",
          )
        : null,
    );
    drawRows(report);
  };
  draw();
  return health.subscribe(draw);
}
