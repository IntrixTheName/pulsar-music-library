// Library Manager styles ("lm-" classes on top of the module kit).

import { CUSTOM_FORMAT_CSS } from "../../shared/custom-format";

export const CSS = `${CUSTOM_FORMAT_CSS}
.lm-view { display: flex; flex-direction: column; height: 100%; background: var(--bg-panel-alt); }
.lm-view-label { display: flex; align-items: center; gap: var(--space-3); color: var(--text-muted); }
.lm-stage, .lm-stage-inner { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.lm-form { display: flex; flex-direction: column; gap: var(--space-3); padding: var(--space-4) var(--space-5); flex: none; }
.lm-row { display: flex; align-items: center; gap: var(--space-3); flex-wrap: wrap; }
.lm-label { width: 110px; flex: none; }
.lm-template { flex: 1; min-width: 280px; font-family: var(--font-mono); font-size: var(--font-size-xs); }
.lm-folder { flex: 0 1 auto; min-width: 200px; max-width: 520px; }
.lm-format { max-width: 190px; }
.lm-custom-row { align-items: flex-start; }
.lm-custom-row[hidden] { display: none; }
.lm-custom { flex: 1; min-width: 280px; }
.lm-help { font-size: var(--font-size-xs); max-width: 820px; }
.lm-bar { gap: var(--space-3); flex: none; }
.lm-status { padding: var(--space-3) var(--space-5); font-size: var(--font-size-sm); flex: none; }
.lm-progress { height: 4px; background: var(--bg-elevated); margin: 0 var(--space-5); overflow: hidden; border-radius: 2px; flex: none; }
.lm-progress-bar { height: 100%; width: 0; background: var(--accent); transition: width var(--transition-fast); }
.lm-body { padding: 0 var(--space-5) var(--space-6); }
.lm-table td { vertical-align: top; }
.lm-path { word-break: break-all; font-size: var(--font-size-xs); user-select: text; }
.lm-nowrap { white-space: nowrap; }
.lm-check { width: 28px; }
.lm-notes { margin: var(--space-3) 0; font-size: var(--font-size-sm); }
.lm-notes summary { cursor: pointer; color: var(--text-muted); }
.lm-list { list-style: none; margin: var(--space-2) 0; padding: 0; display: flex; flex-direction: column; gap: 2px; font-size: var(--font-size-xs); }
.lm-warning { color: var(--danger); font-size: var(--font-size-xs); margin-top: 2px; }
.lm-result { display: flex; align-items: center; gap: var(--space-4); flex-wrap: wrap; }
`;
