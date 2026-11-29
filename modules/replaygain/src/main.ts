// ReplayGain (official module): measures loudness and writes ReplayGain tags,
// so Pulsar fills in the values itself instead of relying on another tool.
// Measuring changes nothing: it fills a preview of old and new values, and only
// Write tags touches files, through the same safe write as every other tag.
// An existing value is replaced only when asked, behind a confirmation.

import type { Pulsar, Track, WriteResult } from "pulsar";
import { h, message, replace, style } from "../../shared/dom";
import {
  EXISTING_SQL,
  MAX_ROWS,
  buildRows,
  existingFromRows,
  jobResult,
  planGroups,
  planRow,
  plural,
  showNext,
  showOld,
  type Existing,
  type GainRow,
  type Group,
  type Scope,
} from "./model";
import { CSS } from "./style";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12h3l2-6 4 14 4-11 2 3h5"/></svg>';

export async function activate(pulsar: Pulsar) {
  /** Tracks from a menu, until the next time the scope changes. */
  let fromMenu: number[] | null = null;
  let openWith: ((ids: number[]) => void) | null = null;

  pulsar.ui.registerView({
    id: "main",
    label: "ReplayGain",
    icon: ICON,
    sidebar: false,
    right: false,
    main: (root) => {
      const off = mountView(pulsar, root, () => fromMenu, () => (fromMenu = null), (fn) => (openWith = fn));
      return () => {
        openWith = null;
        off();
      };
    },
  });

  const open = (trackIds: number[]) => {
    if (!trackIds.length) return;
    fromMenu = trackIds;
    pulsar.ui.openView("main");
    openWith?.(trackIds);
  };
  pulsar.ui.registerMenu("tracks", ({ trackIds }) => [{ label: "Measure ReplayGain…", action: () => open(trackIds) }]);
  pulsar.ui.registerMenu("album", ({ trackIds }) => [{ label: "Measure ReplayGain…", action: () => open(trackIds) }]);
}

function mountView(
  pulsar: Pulsar,
  root: HTMLElement,
  menuTracks: () => number[] | null,
  clearMenu: () => void,
  listen: (fn: (ids: number[]) => void) => void,
): () => void {
  const scope = h(
    "select",
    { class: "pulsar-select" },
    h("option", { value: "selected" }, "Selected tracks"),
    h("option", { value: "albums" }, "Albums of the selected tracks"),
    h("option", { value: "library" }, "Whole library"),
  );
  const missing = h("input", { type: "checkbox" });
  missing.checked = true;
  const album = h("input", { type: "checkbox" });
  album.checked = true;
  const measureBtn = h("button", { class: "pulsar-button pulsar-button--small" }, "Measure");
  const cancelBtn = h("button", { class: "pulsar-button pulsar-button--small", hidden: true }, "Cancel");
  const overwrite = h("input", { type: "checkbox" });
  const writeBtn = h("button", { class: "pulsar-button pulsar-button--primary pulsar-button--small", disabled: true }, "Write tags");
  const status = h("div", { class: "rg-status" });
  const progress = h("div", { class: "rg-progress-bar" });
  const progressWrap = h("div", { class: "rg-progress", hidden: true }, progress);
  const body = h("div", { class: "pulsar-scroll rg-body" });
  root.append(
    style(CSS),
    h(
      "div",
      { class: "rg-view" },
      h(
        "div",
        { class: "pulsar-toolbar rg-bar" },
        h("label", { class: "rg-label" }, "Tracks", scope),
        h("label", { class: "pulsar-checkbox", title: "Skip tracks that already have a gain" }, missing, "Only tracks missing gain"),
        h("label", { class: "pulsar-checkbox", title: "Album gain is measured across each whole album, even if only some of its tracks get tags" }, album, "Album gain"),
        measureBtn,
        cancelBtn,
        h("span", { class: "pulsar-spacer" }),
        h("label", { class: "pulsar-checkbox", title: "Replace values that differ from the new ones. Pulsar asks first." }, overwrite, "Overwrite existing values"),
        writeBtn,
      ),
      status,
      progressWrap,
      body,
    ),
  );

  let running: { cancel(): Promise<boolean> } | null = null;
  let rows: GainRow[] = [];
  let tracks = new Map<number, Track>();
  let groups: Group[] = [];

  const setStatus = (text: string, error = false) => replace(status, text ? h("div", { class: error ? "pulsar-error" : "pulsar-muted" }, text) : null);
  const busy = (on: boolean) => {
    measureBtn.disabled = on;
    scope.disabled = on;
    cancelBtn.hidden = !on;
    progressWrap.hidden = !on;
    if (on) progress.style.width = "0%";
  };
  const showProgress = (info: { done: number; total: number | null; message: string | null }, verb: string) => {
    if (info.total) progress.style.width = `${Math.round((info.done / info.total) * 100)}%`;
    setStatus(`${verb} ${info.done.toLocaleString()} of ${(info.total ?? 0).toLocaleString()}… ${info.message ?? ""}`);
  };

  const readExisting = async (): Promise<Map<number, Existing>> => existingFromRows((await pulsar.library.query(EXISTING_SQL)).rows);

  /** One cell: old value, and what happens to it. */
  const cell = (old: string, next: string | null, plan: { willWrite: boolean; note?: string | null }) => {
    if (next === null) return h("td", { class: "rg-nowrap" }, h("span", { class: "rg-same" }, old), plan.note ? h("div", { class: "pulsar-faint rg-note" }, plan.note) : null);
    if (old === next) return h("td", { class: "rg-nowrap rg-same" }, old);
    return h(
      "td",
      { class: "rg-nowrap" },
      plan.willWrite ? [h("span", { class: "rg-same" }, old), " → ", h("span", { class: "rg-new" }, next)] : [old, " ", h("span", { class: "rg-kept", title: "The existing value stays unless you overwrite it" }, next)],
    );
  };

  const draw = () => {
    if (!rows.length) {
      replace(body, h("div", { class: "pulsar-empty" }, "Choose which tracks, then Measure. Nothing is written until you ask."));
      writeBtn.disabled = true;
      writeBtn.textContent = "Write tags";
      return;
    }
    const plans = rows.map((r) => planRow(r, overwrite.checked));
    const toWrite = plans.filter((p) => Object.keys(p.changes).length).length;
    writeBtn.disabled = running !== null || toWrite === 0;
    writeBtn.textContent = toWrite ? `Write tags (${toWrite.toLocaleString()})` : "Write tags";
    const lines = rows.slice(0, MAX_ROWS).map((r, i) => {
      const t = tracks.get(r.trackId);
      const changes = plans[i].changes;
      const wrote = (...fields: string[]) => fields.some((f) => f in changes);
      return h(
        "tr",
        { class: r.error ? "is-dimmed" : null },
        h("td", { class: "rg-title" }, t?.title ?? t?.path ?? `Track ${r.trackId}`, h("div", { class: "pulsar-faint rg-note" }, [t?.artist, r.album].filter(Boolean).join(" · "))),
        r.error
          ? h("td", { colspan: 4 }, h("span", { class: "pulsar-error" }, r.error))
          : [
              h("td", { class: "rg-nowrap is-number" }, r.loudness === null ? "Silent or too short" : `${r.loudness.toFixed(1)} LUFS`),
              h("td", { class: "rg-nowrap is-number" }, r.peak === null ? "" : r.peak.toFixed(3)),
              cell(showOld(r.old.trackGain, r.old.r128Track), showNext(r.next.trackGain, r.next.r128Track), { willWrite: wrote("replaygain_track_gain", "r128_track_gain") }),
              cell(showOld(r.old.albumGain, r.old.r128Album), showNext(r.next.albumGain, r.next.r128Album), { willWrite: wrote("replaygain_album_gain", "r128_album_gain"), note: r.albumNote }),
            ],
      );
    });
    replace(
      body,
      h(
        "table",
        { class: "pulsar-table rg-table" },
        h("thead", null, h("tr", null, h("th", null, "Track"), h("th", { class: "is-number" }, "Loudness"), h("th", { class: "is-number" }, "True peak"), h("th", null, "Track gain"), h("th", null, "Album gain"))),
        h("tbody", null, lines),
      ),
      rows.length > MAX_ROWS ? h("div", { class: "rg-status pulsar-muted" }, `Showing the first ${MAX_ROWS} of ${rows.length.toLocaleString()} tracks. All of them are written.`) : null,
    );
  };

  const summary = () => {
    const plans = rows.map((r) => planRow(r, overwrite.checked));
    const failed = rows.filter((r) => r.error).length;
    const silent = rows.filter((r) => !r.error && r.loudness === null).length;
    const write = plans.filter((p) => Object.keys(p.changes).length).length;
    const kept = plans.filter((p) => p.kept).length;
    const parts = [`${plural(rows.length, "track")} measured`, `${write.toLocaleString()} would get new tags`];
    if (kept) parts.push(`${kept.toLocaleString()} keep values that differ (turn on Overwrite to replace them)`);
    if (silent) parts.push(`${silent.toLocaleString()} silent or too short`);
    if (failed) parts.push(`${failed.toLocaleString()} couldn't be measured`);
    return `${parts.join(", ")}.`;
  };

  const measure = async () => {
    rows = [];
    draw();
    setStatus("Finding tracks…");
    busy(true);
    try {
      const which = scope.value as Scope;
      const menu = menuTracks();
      const ids = menu ?? pulsar.ui.getSelection().trackIds;
      // A menu's tracks are for this run; the next one uses the selection again.
      clearMenu();
      if (which !== "library" && !ids.length) {
        setStatus("Select tracks in the Library first, or choose Whole library.");
        return;
      }
      const [albums, existing] = await Promise.all([pulsar.library.getAlbums(which === "library" ? undefined : ids), readExisting()]);
      groups = planGroups(albums, which, new Set(ids), existing, { missingOnly: missing.checked, albumGain: album.checked });
      if (!groups.length) {
        setStatus(missing.checked ? "Every one of these tracks already has its gain. Turn off Only tracks missing gain to measure them anyway." : "No tracks to measure.");
        return;
      }
      const threads = await pulsar.settings.get("threads");
      const job = await pulsar.library.measureLoudness(groups.map((g) => g.measure), { threads: typeof threads === "number" ? threads : 0 });
      running = job;
      job.onProgress((info) => showProgress(info, "Measuring"));
      const result = await jobResult(job);
      const targets = groups.flatMap((g) => g.targets);
      tracks = new Map((await pulsar.library.getTracks(targets)).map((t) => [t.id, t]));
      rows = buildRows(groups, result?.groups ?? [], existing);
      setStatus(job.info().state === "cancelled" ? `Stopped. ${summary()}` : summary());
    } catch (e) {
      setStatus(message(e), true);
    } finally {
      running = null;
      busy(false);
      draw();
    }
  };

  const write = async () => {
    const plans = rows.map((r) => ({ row: r, plan: planRow(r, overwrite.checked) })).filter((p) => Object.keys(p.plan.changes).length);
    if (!plans.length) return;
    const replacing = plans.filter((p) => p.plan.replaced).length;
    if (replacing && !window.confirm(`Replace existing ReplayGain values on ${plural(replacing, "track")}? This writes to the music files.`)) return;
    writeBtn.disabled = true;
    busy(true);
    measureBtn.disabled = true;
    let result: WriteResult | null = null;
    try {
      const job = await pulsar.library.writeTagsBatch(plans.map((p) => ({ trackId: p.row.trackId, changes: p.plan.changes })));
      running = job;
      job.onProgress((info) => showProgress(info, "Writing"));
      result = await jobResult(job);
      const existing = await readExisting();
      rows = rows.map((r) => ({ ...r, old: existing.get(r.trackId) ?? r.old }));
      const failed = result?.failed ?? [];
      replace(
        status,
        h("div", { class: failed.length ? "pulsar-error" : "pulsar-muted" }, `${plural(result?.updated.length ?? 0, "track")} written${failed.length ? `, ${failed.length.toLocaleString()} couldn't be` : ""}.`),
        failed.length ? h("ul", { class: "rg-list" }, failed.slice(0, MAX_ROWS).map((f) => h("li", null, `${tracks.get(f.trackId)?.title ?? `Track ${f.trackId}`}: ${f.reason}`))) : null,
      );
    } catch (e) {
      setStatus(message(e), true);
    } finally {
      running = null;
      busy(false);
      draw();
    }
  };

  measureBtn.addEventListener("click", () => void measure());
  writeBtn.addEventListener("click", () => void write());
  cancelBtn.addEventListener("click", () => void running?.cancel());
  overwrite.addEventListener("change", () => {
    draw();
    if (rows.length && !running) setStatus(summary());
  });
  scope.addEventListener("change", clearMenu);
  listen((ids) => {
    scope.value = "selected";
    setStatus(`${plural(ids.length, "track")} from the menu. Press Measure.`);
  });
  // A menu's tracks picked before this view was first drawn.
  const first = menuTracks();
  if (first) setStatus(`${plural(first.length, "track")} from the menu. Press Measure.`);
  draw();
  return () => {
    void running?.cancel();
  };
}
