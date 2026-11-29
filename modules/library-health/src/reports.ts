// Reports the user defines: a name plus read-only SQL, or an auto-playlist
// with chosen columns. Columns show as the query returns them. A `track_id`
// column adds the track menu, Select in Library and per-row dismiss; without
// one the report is display-only. They run with Run checks, or on their own.

import type { Pulsar } from "pulsar";
import { message } from "../../shared/dom";

const REPORTS_FILE = "reports.json";
const RESULTS_FILE = "report-results.json";
/** Most rows kept and drawn per report; a notice says when there are more. */
export const MAX_REPORT_ROWS = 2000;

export interface Report {
  id: string;
  name: string;
  kind: "sql" | "playlist";
  sql: string;
  playlistId: string;
  /** Playlist reports: field names, or file columns in angle brackets. */
  columns: string[];
}

export interface ReportResult {
  columns: string[];
  rows: (string | number | null)[][];
  /** Rows the query returned; more than `rows` when capped. */
  total: number;
  ranAt: number;
  error: string | null;
}

/** File columns a playlist report can show, as SQL over `track_info t`. */
export const FILE_COLUMNS: Record<string, string> = {
  "<Path>": "t.path",
  "<File Name>": "t.file_name",
  "<Format>": "t.format",
  "<Bitrate>": "t.bitrate",
  "<Time>": "printf('%d:%02d', t.duration_ms / 60000, (t.duration_ms / 1000) % 60)",
};

export function columnLabel(column: string): string {
  return column.replace(/^<|>$/g, "");
}

/** The index of the `track_id` column, or -1. */
export function trackColumn(columns: string[]): number {
  return columns.findIndex((c) => c.toLowerCase() === "track_id");
}

/** Keep at most the cap, remembering how many there were. */
export function capped(columns: string[], rows: ReportResult["rows"], ranAt: number): ReportResult {
  return { columns, rows: rows.slice(0, MAX_REPORT_ROWS), total: rows.length, ranAt, error: null };
}

export class Reports {
  list: Report[] = [];
  results: Record<string, ReportResult> = {};
  running = new Set<string>();
  private saveTimer = 0;

  constructor(
    private pulsar: Pulsar,
    private changed: () => void,
  ) {}

  async load() {
    const saved = await this.pulsar.data.readJson<{ reports?: Report[] }>(REPORTS_FILE).catch(() => null);
    this.list = Array.isArray(saved?.reports) ? saved!.reports : [];
    this.results = (await this.pulsar.data.readJson<Record<string, ReportResult>>(RESULTS_FILE).catch(() => null)) ?? {};
  }

  /** Save soon: the editor calls this as the user types. */
  saveSoon() {
    window.clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => void this.save(), 400);
  }

  private async save() {
    window.clearTimeout(this.saveTimer);
    await this.pulsar.data.writeJson(REPORTS_FILE, { version: 1, reports: this.list }).catch((e) => this.pulsar.ui.showNotice(message(e)));
  }

  add(): Report {
    const report: Report = {
      id: `r${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`,
      name: `Report ${this.list.length + 1}`,
      kind: "sql",
      sql: "",
      playlistId: "",
      columns: ["Title", "Artist", "Album"],
    };
    this.list.push(report);
    void this.save();
    return report;
  }

  async remove(id: string) {
    this.list = this.list.filter((r) => r.id !== id);
    delete this.results[id];
    await this.save();
    await this.saveResults();
  }

  private async saveResults() {
    await this.pulsar.data.writeJson(RESULTS_FILE, this.results).catch((e) => this.pulsar.log.warn("could not save the reports' results", e));
  }

  private async query(report: Report): Promise<ReportResult> {
    const now = Date.now();
    if (report.kind === "sql") {
      if (!report.sql.trim()) throw new Error("Write a query first.");
      const r = await this.pulsar.library.query(report.sql);
      return capped(r.columns, r.rows, now);
    }
    if (!report.playlistId) throw new Error("Choose an auto-playlist first.");
    const ids = await this.pulsar.playlists.getTrackIds(report.playlistId);
    const columns = report.columns.length ? report.columns : ["Title"];
    // Tag columns join several values, as Pulsar shows them.
    // A tag column's name comes from files, so it can be `constructor`.
    const isFileColumn = (c: string) => Object.hasOwn(FILE_COLUMNS, c);
    const select = columns.map((c) => (isFileColumn(c) ? FILE_COLUMNS[c] : "(SELECT group_concat(v.value, '; ') FROM tag_values v WHERE v.track_id = t.track_id AND v.tag_name = ?)"));
    const params = columns.filter((c) => !isFileColumn(c));
    const rows = new Map<number, (string | number | null)[]>();
    const wanted = ids.slice(0, MAX_REPORT_ROWS);
    for (let i = 0; i < wanted.length; i += 900) {
      const part = wanted.slice(i, i + 900);
      const r = await this.pulsar.library.query(`SELECT t.track_id, ${select.join(", ")} FROM track_info t WHERE t.track_id IN (${part.join(",")})`, params);
      for (const row of r.rows) rows.set(Number(row[0]), row);
    }
    const ordered = wanted.flatMap((id) => {
      const row = rows.get(id);
      return row ? [row] : [];
    });
    return { columns: ["track_id", ...columns.map(columnLabel)], rows: ordered, total: ids.length, ranAt: now, error: null };
  }

  async run(report: Report) {
    this.running.add(report.id);
    this.changed();
    try {
      this.results[report.id] = await this.query(report);
    } catch (e) {
      this.results[report.id] = { columns: [], rows: [], total: 0, ranAt: Date.now(), error: message(e) };
    }
    this.running.delete(report.id);
    await this.saveResults();
    this.changed();
  }

  async runAll() {
    for (const report of this.list) await this.run(report);
  }
}
