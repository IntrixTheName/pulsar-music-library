// Library Health (official module): a report of tag inconsistencies. A nav-bar
// view: the checks by category and the user's own reports in the left sidebar,
// the findings in the main panel, and the tracks of the selected finding below
// them, with Pulsar's track menu and "Select in Library". It only changes tags
// through Quick Resolve on a finding, which the user confirms and can undo.

import type { Pulsar, Track } from "pulsar";
import { h, message, replace, style } from "../../shared/dom";
import { CATEGORIES, CHECKS, count, type Finding } from "./checks";
import { Health } from "./health";
import { mountReport } from "./reportView";
import { applyResolve, lastResolve, planResolve, resolveOptions, undoResolve } from "./resolve";
import { CSS } from "./style";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.8 4.6a5.5 5.5 0 0 0-7.8 0L12 5.7l-1-1.1a5.5 5.5 0 0 0-7.8 7.8l1 1.1L12 21l7.8-7.5 1-1.1a5.5 5.5 0 0 0 0-7.8z"/><path d="M3.5 12h4l2-3 3 6 2-3h6"/></svg>';

/** Most track rows drawn for one finding; "Select in Library" shows them all. */
const MAX_TRACK_ROWS = 1000;

export async function activate(pulsar: Pulsar) {
  const health = new Health(pulsar);
  await health.init();
  pulsar.settings.onChange((key) => {
    if (key !== "run_after_scan") void health.settingsChanged();
  });
  pulsar.ui.registerView({
    id: "report",
    label: "Library Health",
    icon: ICON,
    sidebar: (element) => mountSidebar(pulsar, health, element),
    main: (element) => mountMain(pulsar, health, element),
  });
}

function when(ms: number | null): string {
  if (ms === null) return "Not checked yet.";
  return `Checked ${new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}.`;
}

// ---- Sidebar: checks by category ----------------------------------------------------

function mountSidebar(pulsar: Pulsar, health: Health, root: HTMLElement): () => void {
  const runButton = h("button", { class: "pulsar-button pulsar-button--primary", onclick: () => void health.run(true) }, "Run checks");
  const status = h("div", { class: "lh-status" });
  const list = h("div", { class: "pulsar-scroll lh-checks" });
  const showDismissed = h("input", { type: "checkbox" });
  const dismissedLabel = h("span");
  const undoResolveBtn = h("button", { class: "pulsar-button pulsar-button--small lh-undo", hidden: true }, "Undo Quick Resolve");
  undoResolveBtn.addEventListener("click", async () => {
    undoResolveBtn.disabled = true;
    try {
      const result = await undoResolve(pulsar, (text) => pulsar.ui.showNotice(text));
      pulsar.ui.showNotice(result?.failed.length ? result.failed[0].reason : "Quick Resolve undone.");
      health.recheck();
    } catch (e) {
      pulsar.ui.showNotice(message(e));
    }
    undoResolveBtn.disabled = false;
    health.notify();
  });
  showDismissed.addEventListener("change", () => {
    health.showDismissed = showDismissed.checked;
    health.notify();
  });
  root.append(
    style(CSS),
    h(
      "div",
      { class: "pulsar-panel pulsar-panel--sidebar" },
      h("div", { class: "pulsar-toolbar" }, "Library Health"),
      h("div", { class: "lh-run" }, runButton, status),
      list,
      undoResolveBtn,
      h("label", { class: "pulsar-checkbox lh-dismissed-toggle" }, showDismissed, dismissedLabel),
    ),
  );

  const draw = async () => {
    const settings = await pulsar.settings.getAll();
    runButton.disabled = health.running;
    replace(
      status,
      health.running ? h("span", null, health.step || "Checking…") : h("span", null, when(health.ranAt)),
      health.stale && !health.running ? h("div", { class: "pulsar-muted" }, "Tracks changed since then. Run the checks again to update.") : null,
      health.error ? h("div", { class: "pulsar-error" }, health.error) : null,
    );
    const counts = health.counts();
    const total = [...counts.values()].reduce((a, b) => a + b, 0);
    const row = (id: string | null, label: string, n: number | null, off = false) =>
      h(
        "li",
        {
          class: [health.selectedReport === null && health.selectedCheck === id ? "is-selected" : "", off ? "is-dimmed" : ""].filter(Boolean).join(" ") || null,
          onclick: () => {
            health.selectedCheck = id;
            health.selectedFinding = null;
            health.selectedReport = null;
            health.selection.clear();
            health.notify();
          },
          title: off ? "Turned off in this module's settings" : null,
        },
        h("span", { class: "lh-check-label" }, label),
        off ? h("span", { class: "pulsar-faint" }, "off") : n ? h("span", { class: "pulsar-badge" }, n.toLocaleString()) : null,
      );
    replace(
      list,
      h("ul", { class: "pulsar-list" }, row(null, "All findings", total)),
      CATEGORIES.flatMap((cat) => [
        h("div", { class: "pulsar-section-header" }, cat.label),
        h(
          "ul",
          { class: "pulsar-list" },
          CHECKS.filter((c) => c.category === cat.id).map((c) => row(c.id, c.label, counts.get(c.id) ?? 0, settings[c.setting] === false)),
        ),
      ]),
      h(
        "div",
        { class: "pulsar-section-header lh-reports-header" },
        "My reports",
        h("button", {
          class: "pulsar-icon-button",
          title: "New report",
          onclick: () => {
            health.selectedReport = health.reports.add().id;
            health.notify();
          },
        }, "+"),
      ),
      h(
        "ul",
        { class: "pulsar-list" },
        health.reports.list.map((r) => {
          const result = health.reports.results[r.id];
          return h(
            "li",
            {
              class: health.selectedReport === r.id ? "is-selected" : null,
              onclick: () => {
                health.selectedReport = r.id;
                health.notify();
              },
            },
            h("span", { class: "lh-check-label" }, r.name || "Untitled"),
            result?.error ? h("span", { class: "pulsar-faint", title: result.error }, "error") : result?.total ? h("span", { class: "pulsar-badge" }, result.total.toLocaleString()) : null,
          );
        }),
      ),
    );
    undoResolveBtn.hidden = (await lastResolve(pulsar)) === null;
    const dismissed = Object.keys(health.dismissed).length;
    showDismissed.checked = health.showDismissed;
    dismissedLabel.textContent = `Show dismissed${dismissed ? ` (${dismissed.toLocaleString()})` : ""}`;
  };
  void draw();
  return health.subscribe(() => void draw());
}

// ---- Main: findings and their tracks ----------------------------------------------------

function mountMain(pulsar: Pulsar, health: Health, root: HTMLElement): () => void {
  const heading = h("strong");
  const summary = h("span", { class: "pulsar-faint" });
  const bulkDismiss = h("button", { class: "pulsar-button pulsar-button--small", hidden: true });
  const bulkRestore = h("button", { class: "pulsar-button pulsar-button--small", hidden: true });
  const filter = h("input", { class: "pulsar-input lh-filter", type: "search", placeholder: "Filter findings" });
  const findingsBody = h("tbody");
  const findingsTable = h(
    "table",
    { class: "pulsar-table lh-findings" },
    h("thead", null, h("tr", null, h("th", null, "Finding"), h("th", null, "Details"), h("th", { class: "is-number" }, "Tracks"))),
    findingsBody,
  );
  const empty = h("div", { class: "pulsar-empty" });
  const findingsScroll = h("div", { class: "pulsar-scroll lh-findings-scroll", tabindex: "0" }, findingsTable, empty);
  const detail = h("div", { class: "lh-detail" });
  const findingsPanel = h(
    "div",
    { class: "pulsar-panel lh-main" },
    h("div", { class: "pulsar-toolbar" }, heading, summary, h("span", { class: "pulsar-spacer" }), bulkDismiss, bulkRestore, filter),
    findingsScroll,
    detail,
  );
  const reportPanel = h("div", { class: "pulsar-panel lh-main", hidden: true });
  root.append(style(CSS), findingsPanel, reportPanel);
  filter.addEventListener("input", () => drawFindings());
  const stopReport = mountReport(pulsar, health, reportPanel);

  let visibleNow: Finding[] = [];
  let anchor: string | null = null;
  /** The picked findings still on screen. */
  const picked = () => visibleNow.filter((f) => health.selection.has(f.key));
  const pick = (f: Finding, e: MouseEvent) => {
    if (e.shiftKey && anchor) {
      const keys = visibleNow.map((x) => x.key);
      const [a, b] = [keys.indexOf(anchor), keys.indexOf(f.key)].sort((x, y) => x - y);
      if (a >= 0) {
        if (!(e.ctrlKey || e.metaKey)) health.selection.clear();
        keys.slice(a, b + 1).forEach((k) => health.selection.add(k));
      }
    } else if (e.ctrlKey || e.metaKey) {
      if (!health.selection.delete(f.key)) health.selection.add(f.key);
      anchor = f.key;
    } else {
      health.selection.clear();
      health.selection.add(f.key);
      anchor = f.key;
    }
    health.selectedFinding = f.key;
    health.notify();
  };
  const dismissPicked = (dismissed: boolean) => {
    const items = picked().filter((f) => health.isDismissed(f) !== dismissed);
    void health.setManyDismissed(items, dismissed);
  };
  bulkDismiss.addEventListener("click", () => dismissPicked(true));
  bulkRestore.addEventListener("click", () => dismissPicked(false));
  findingsScroll.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      visibleNow.forEach((f) => health.selection.add(f.key));
      health.notify();
    }
  });

  /** Quick Resolve ▸ with the finding's values, most common first. */
  const resolveItem = async (f: Finding) => {
    if (!f.resolve || !f.trackIds.length) return [];
    const options = await resolveOptions(pulsar, f).catch(() => []);
    if (options.length < 1) return [];
    return [
      {
        label: "Quick Resolve…",
        submenu: options.map((o) => ({ label: `${o.value} (${o.count.toLocaleString()})`, action: () => void quickResolve(f, o.value) })),
      },
    ];
  };
  const quickResolve = async (f: Finding, value: string) => {
    try {
      const plan = await planResolve(pulsar, f, value);
      if (!plan.entries.length) {
        pulsar.ui.showNotice("Nothing to change: the tracks already have this value.");
        return;
      }
      const field = f.resolve!.field;
      if (!window.confirm(`Set ${field} to “${value}” on ${count(plan.entries.length, "track")}? This writes to the music files. You can undo it from the sidebar.`)) return;
      const result = await applyResolve(pulsar, plan, `${field}: ${value}`, (text) => pulsar.ui.showNotice(text));
      pulsar.ui.showNotice(
        result.failed.length
          ? `${count(result.updated.length, "track")} changed, ${count(result.failed.length, "track")} not: ${result.failed[0].reason}`
          : `${field} set on ${count(result.updated.length, "track")}.`,
      );
      health.recheck();
      health.notify();
    } catch (e) {
      pulsar.ui.showNotice(message(e));
    }
  };

  let detailKey: string | null = null;
  let detailGeneration = 0;

  const drawFindings = () => {
    const check = CHECKS.find((c) => c.id === health.selectedCheck);
    heading.textContent = check?.label ?? "All findings";
    const term = filter.value.trim().toLowerCase();
    const visible = health.visible().filter((f) => !term || `${f.title}\n${f.detail}`.toLowerCase().includes(term));
    visibleNow = visible;
    const chosen = picked();
    const canDismiss = chosen.filter((f) => !health.isDismissed(f)).length;
    const canRestore = chosen.length - canDismiss;
    bulkDismiss.hidden = chosen.length < 2 || canDismiss === 0;
    bulkDismiss.textContent = `Dismiss ${canDismiss.toLocaleString()}`;
    bulkRestore.hidden = chosen.length < 2 || canRestore === 0;
    bulkRestore.textContent = `Restore ${canRestore.toLocaleString()}`;
    summary.textContent = health.findings.length || health.ranAt ? count(visible.length, "finding") : "";
    findingsTable.hidden = visible.length === 0;
    empty.hidden = visible.length > 0;
    empty.textContent = health.ranAt === null ? "Press Run checks to look for problems." : term ? "No findings match the filter." : "Nothing found. 🎉";
    replace(
      findingsBody,
      visible.map((f) =>
        h(
          "tr",
          {
            class: [health.selection.has(f.key) || f.key === health.selectedFinding ? "is-selected" : "", health.isDismissed(f) ? "is-dimmed" : ""].filter(Boolean).join(" ") || null,
            onclick: (e: Event) => pick(f, e as MouseEvent),
            oncontextmenu: async (e: Event) => {
              e.preventDefault();
              const at = { clientX: (e as MouseEvent).clientX, clientY: (e as MouseEvent).clientY };
              if (!health.selection.has(f.key)) {
                health.selection.clear();
                health.selection.add(f.key);
                anchor = f.key;
              }
              health.selectedFinding = f.key;
              health.notify();
              const chosen = picked();
              const dismissal = chosen.length > 1
                ? [
                    { label: `Dismiss ${chosen.length.toLocaleString()} findings`, action: () => dismissPicked(true) },
                    { label: `Restore ${chosen.length.toLocaleString()} findings`, action: () => dismissPicked(false) },
                  ]
                : [{ label: health.isDismissed(f) ? "Restore" : "Dismiss", action: () => void health.setDismissed(f, !health.isDismissed(f)) }];
              const extra = [...(chosen.length > 1 ? [] : await resolveItem(f)), ...dismissal];
              pulsar.ui.showTrackMenu([...new Set(chosen.flatMap((x) => x.trackIds))], at, extra);
            },
            title: f.detail,
          },
          h("td", null, f.title, health.isDismissed(f) ? h("span", { class: "pulsar-badge lh-badge" }, "dismissed") : null),
          h("td", { class: "pulsar-muted" }, f.detail.split("\n")[0]),
          h("td", { class: "is-number" }, (f.trackIds.length || f.paths.length).toLocaleString()),
        ),
      ),
    );
  };

  const drawDetail = async () => {
    const finding = health.findings.find((f) => f.key === health.selectedFinding) ?? null;
    detail.hidden = !finding;
    if (!finding) {
      detailKey = null;
      return;
    }
    const dismissed = health.isDismissed(finding);
    const key = `${finding.key}|${dismissed}|${finding.trackIds.length}`;
    if (key === detailKey) return;
    detailKey = key;
    const mine = ++detailGeneration;

    const actions = h(
      "div",
      { class: "pulsar-toolbar" },
      h("strong", { class: "lh-detail-title" }, finding.title),
      h("span", { class: "pulsar-spacer" }),
      finding.trackIds.length
        ? h(
            "button",
            { class: "pulsar-button pulsar-button--small", onclick: () => pulsar.ui.revealTracks(finding.trackIds), title: "Show these tracks in the Library, selected" },
            "Select in Library",
          )
        : null,
      h(
        "button",
        {
          class: "pulsar-button pulsar-button--small",
          title: dismissed ? "Show this finding again" : "Hide this finding (for example, a spelling that is intentional)",
          onclick: () => void health.setDismissed(finding, !dismissed),
        },
        dismissed ? "Restore" : "Dismiss",
      ),
    );
    const note = finding.detail ? h("div", { class: "lh-detail-note" }, finding.detail) : null;
    const body = h("div", { class: "pulsar-scroll" });
    replace(detail, actions, note, body);

    if (finding.trackIds.length === 0) {
      replace(body, h("ul", { class: "pulsar-list lh-paths" }, finding.paths.map((p) => h("li", { title: p }, p))));
      return;
    }
    const ids = finding.trackIds.slice(0, MAX_TRACK_ROWS);
    let tracks: Track[];
    try {
      tracks = await pulsar.library.getTracks(ids);
    } catch (e) {
      replace(body, h("div", { class: "pulsar-error" }, message(e)));
      return;
    }
    if (mine !== detailGeneration) return;
    const selected = new Set<number>();
    const rows = tracks.map((t) => {
      const tr = h(
        "tr",
        {
          title: t.path,
          onclick: (e: Event) => {
            const ev = e as MouseEvent;
            if (!(ev.ctrlKey || ev.metaKey)) {
              selected.clear();
              rows.forEach((r) => r.classList.remove("is-selected"));
            }
            selected.add(t.id);
            tr.classList.add("is-selected");
          },
          ondblclick: () => pulsar.ui.revealTracks([t.id]),
          oncontextmenu: (e: Event) => {
            e.preventDefault();
            if (!selected.has(t.id)) {
              selected.clear();
              rows.forEach((r) => r.classList.remove("is-selected"));
              selected.add(t.id);
              tr.classList.add("is-selected");
            }
            pulsar.ui.showTrackMenu([...selected], e as MouseEvent);
          },
        },
        h("td", null, t.title),
        h("td", null, t.artist ?? ""),
        h("td", null, t.album ?? ""),
        h("td", { class: "pulsar-muted" }, t.path),
      );
      return tr;
    });
    replace(
      body,
      h(
        "table",
        { class: "pulsar-table" },
        h("thead", null, h("tr", null, h("th", null, "Title"), h("th", null, "Artist"), h("th", null, "Album"), h("th", null, "File"))),
        h("tbody", null, rows),
      ),
      finding.trackIds.length > MAX_TRACK_ROWS
        ? h("div", { class: "lh-more pulsar-muted" }, `Showing the first ${MAX_TRACK_ROWS.toLocaleString()} of ${count(finding.trackIds.length, "track")}. Select in Library shows them all.`)
        : null,
    );
  };

  const draw = () => {
    reportPanel.hidden = health.selectedReport === null;
    findingsPanel.hidden = health.selectedReport !== null;
    drawFindings();
    void drawDetail();
  };
  draw();
  const stop = health.subscribe(draw);
  return () => {
    stop();
    stopReport();
  };
}
