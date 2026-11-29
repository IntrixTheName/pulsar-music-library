// The report's state, shared by the sidebar and the main panel: the latest
// findings (cached in the data folder, so the report shows at once next
// time), dismissals, and the runs that produce them.

import type { LeftoverFiles, Pulsar } from "pulsar";
import { message } from "../../shared/dom";
import { CHECKS, runChecks, type Finding } from "./checks";
import { fieldList, Model } from "./model";
import { Reports } from "./reports";

const RESULTS_FILE = "results.json";
const DISMISSED_FILE = "dismissed.json";
/** Wait this long after the last change before re-checking changed tracks. */
const REFRESH_DELAY_MS = 1500;

interface Saved {
  ranAt: number | null;
  findings: Finding[];
  leftovers: LeftoverFiles | null;
}

export interface Dismissal {
  at: number;
  title: string;
}

export class Health {
  findings: Finding[] = [];
  ranAt: number | null = null;
  running = false;
  step = "";
  /** Tracks changed since the last run and the model isn't loaded to catch up. */
  stale = false;
  error: string | null = null;
  dismissed: Record<string, Dismissal> = {};
  showDismissed = false;
  /** null = all checks. */
  selectedCheck: string | null = null;
  selectedFinding: string | null = null;
  /** Findings picked with Ctrl or Shift, for Dismiss and Restore. */
  selection = new Set<string>();
  /** A report of the user's own shows instead of the findings. */
  selectedReport: string | null = null;
  reports: Reports;

  private model: Model;
  private loaded = false;
  private leftovers: LeftoverFiles | null = null;
  private listeners = new Set<() => void>();
  private pending = new Set<number>();
  private timer = 0;
  private queued: Promise<void> = Promise.resolve();

  constructor(private pulsar: Pulsar) {
    this.model = new Model(pulsar);
    this.reports = new Reports(pulsar, () => this.notify());
    const { events } = pulsar;
    events.on("library.tracks_changed", ({ trackIds }) => this.changed(trackIds));
    events.on("library.tracks_moved", ({ trackIds }) => this.changed(trackIds));
    events.on("library.tracks_removed", ({ trackIds }) => {
      if (this.loaded) {
        this.model.remove(trackIds);
        this.schedule();
      } else this.markStale();
    });
    events.on("library.reset", () => {
      this.loaded = false;
      this.markStale();
    });
    events.on("scan.finished", async () => {
      if ((await pulsar.settings.get("run_after_scan")) === false) return;
      // Changed tracks were caught up as they arrived; a full run is only
      // needed when nothing is loaded yet (or ids were reset).
      if (this.loaded) this.schedule();
      else void this.run(false);
    });
  }

  subscribe(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  notify() {
    this.listeners.forEach((fn) => fn());
  }

  async init() {
    try {
      const saved = await this.pulsar.data.readJson<Saved>(RESULTS_FILE);
      if (saved) {
        this.findings = saved.findings ?? [];
        this.ranAt = saved.ranAt ?? null;
        this.leftovers = saved.leftovers ?? null;
      }
      this.dismissed = (await this.pulsar.data.readJson<Record<string, Dismissal>>(DISMISSED_FILE)) ?? {};
      await this.reports.load();
    } catch (e) {
      this.pulsar.log.warn("could not read the saved report", e);
    }
    this.notify();
  }

  private markStale() {
    if (this.ranAt !== null && !this.stale) {
      this.stale = true;
      this.notify();
    }
  }

  private changed(ids: number[]) {
    if (!this.loaded) {
      this.markStale();
      return;
    }
    ids.forEach((id) => this.pending.add(id));
    this.schedule();
  }

  /** Re-check changed tracks soon (scans send changes in batches). */
  private schedule() {
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => {
      const ids = [...this.pending];
      this.pending.clear();
      this.queued = this.queued.then(() => this.refresh(ids));
    }, REFRESH_DELAY_MS);
  }

  /**
   * Run the checks. `searchFiles` also looks for leftover temporary files
   * (walks the watched folders, so only when the user asks).
   */
  run(searchFiles: boolean): Promise<void> {
    this.queued = this.queued.then(() => this.fullRun(searchFiles));
    return this.queued;
  }

  private async settings() {
    const settings = await this.pulsar.settings.getAll();
    const variantFields = settings.check_variants === false ? [] : fieldList(settings.variant_fields);
    const requiredFields = settings.check_required === false ? [] : fieldList(settings.required_fields);
    const mixedFields = settings.check_album_mixed === false ? [] : fieldList(settings.mixed_fields ?? "Year, Genre");
    return {
      settings,
      variantFields,
      requiredFields,
      mixedFields,
      names: [...new Set([...variantFields, ...requiredFields, ...mixedFields])],
      lyrics: settings.check_lyrics_dup !== false,
    };
  }

  private async fullRun(searchFiles: boolean) {
    if (this.running) return;
    this.running = true;
    this.error = null;
    this.notify();
    try {
      const s = await this.settings();
      await this.model.load({ names: s.names, lyrics: s.lyrics }, null, (step) => this.setStep(step));
      this.loaded = true;
      if (searchFiles && s.settings.check_leftovers !== false) {
        this.setStep("Looking for leftover temporary files");
        const job = await this.pulsar.library.findLeftoverFiles();
        const off = job.onProgress((info) => this.setStep(`Looking for leftover temporary files (${info.done.toLocaleString()} folders)`));
        try {
          this.leftovers = await job.done;
        } finally {
          off();
        }
      }
      await this.compute(s);
      this.stale = false;
      // Reports the user defined run when the user asks, not after every scan.
      if (searchFiles && this.reports.list.length) {
        this.setStep("Running your reports");
        await this.reports.runAll();
      }
    } catch (e) {
      this.error = message(e);
      this.pulsar.log.error("checks failed", e);
    } finally {
      this.running = false;
      this.step = "";
      this.notify();
    }
  }

  /** Re-read only `ids`, then run the checks over the model again. */
  private async refresh(ids: number[]) {
    if (!this.loaded || this.running) return;
    try {
      const s = await this.settings();
      if (ids.length) await this.model.load({ names: s.names, lyrics: s.lyrics }, ids);
      await this.compute(s);
    } catch (e) {
      this.pulsar.log.warn("could not re-check changed tracks", e);
    }
    this.notify();
  }

  private async compute(s: Awaited<ReturnType<Health["settings"]>>) {
    this.setStep("Checking");
    const scan = await this.pulsar.library.getScanIssues().catch(() => null);
    this.findings = runChecks({
      model: this.model,
      settings: s.settings,
      variantFields: s.variantFields,
      requiredFields: s.requiredFields,
      mixedFields: s.mixedFields,
      scan,
      leftovers: s.settings.check_leftovers === false ? null : this.leftovers,
    });
    this.ranAt = Date.now();
    if (this.selectedFinding && !this.findings.some((f) => f.key === this.selectedFinding)) this.selectedFinding = null;
    const known = new Set(this.findings.map((f) => f.key));
    for (const key of this.selection) if (!known.has(key)) this.selection.delete(key);
    const saved: Saved = { ranAt: this.ranAt, findings: this.findings, leftovers: this.leftovers };
    await this.pulsar.data.writeJson(RESULTS_FILE, saved).catch((e) => this.pulsar.log.warn("could not save the report", e));
  }

  /** Settings changed (a check turned on/off, a field list): re-check. */
  async settingsChanged() {
    if (this.loaded) {
      // New field lists need values the model hasn't read.
      await this.run(false);
    }
  }

  private setStep(step: string) {
    this.step = step;
    this.notify();
  }

  // ---- Views of the findings ---------------------------------------------------

  isDismissed(f: Finding) {
    return f.key in this.dismissed;
  }

  /** Findings of the selected check (or all), dismissed ones only when shown. */
  visible(): Finding[] {
    return this.findings.filter(
      (f) => (this.selectedCheck === null || f.check === this.selectedCheck) && (this.showDismissed || !this.isDismissed(f)),
    );
  }

  /** Not-dismissed findings per check. */
  counts(): Map<string, number> {
    const counts = new Map<string, number>(CHECKS.map((c) => [c.id, 0]));
    for (const f of this.findings) if (!this.isDismissed(f)) counts.set(f.check, (counts.get(f.check) ?? 0) + 1);
    return counts;
  }

  async setDismissed(f: Finding, dismissed: boolean) {
    await this.setManyDismissed([{ key: f.key, title: f.title }], dismissed);
  }

  /** Dismiss or restore several at once, in one save. */
  async setManyDismissed(items: { key: string; title: string }[], dismissed: boolean) {
    for (const { key, title } of items) {
      if (dismissed) this.dismissed[key] = { at: Date.now(), title };
      else delete this.dismissed[key];
    }
    this.notify();
    await this.pulsar.data.writeJson(DISMISSED_FILE, this.dismissed).catch((e) => this.pulsar.ui.showNotice(message(e)));
  }

  /** After tags were written: changed tracks are re-checked, or everything if nothing is loaded yet. */
  recheck() {
    if (!this.loaded) void this.run(false);
  }
}
