// Sync styles ("sy-" classes on top of the module kit).

import { CUSTOM_FORMAT_CSS } from "../../shared/custom-format";

export const CSS = `${CUSTOM_FORMAT_CSS}
.sy-view { display: flex; height: 100%; background: var(--bg-panel-alt); }
.sy-editor { flex: 1; min-width: 0; padding: var(--space-5) var(--space-6) var(--space-7); }
.sy-run { width: 440px; flex: none; border-left: 1px solid var(--border); padding: var(--space-5); overflow-y: auto; display: flex; flex-direction: column; gap: var(--space-3); }
/* A scrolling flex column: without this a long list squeezes the progress bar to nothing. */
.sy-run > * { flex: none; }
.sy-head { display: flex; align-items: center; gap: var(--space-4); margin-bottom: var(--space-4); }
.sy-name { font-size: var(--font-size-lg); font-weight: 600; width: 320px; }
.sy-section { margin-bottom: var(--space-6); display: flex; flex-direction: column; gap: var(--space-3); }
.sy-section > .pulsar-section-header { padding-left: 0; }
.sy-row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-3); }
.sy-grow { flex: 1; min-width: 240px; }
.sy-help { font-size: var(--font-size-xs); max-width: 760px; }
.sy-label { color: var(--text-muted); font-size: var(--font-size-xs); margin-top: var(--space-2); }
.sy-label-inline { color: var(--text-muted); min-width: 90px; }
.sy-checks { display: flex; flex-direction: column; gap: 2px; max-height: 170px; overflow-y: auto; padding: var(--space-2) var(--space-3); border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--bg-panel); }
.sy-sql { font-family: var(--font-mono); font-size: var(--font-size-xs); width: 100%; box-sizing: border-box; }
.sy-step { padding: var(--space-3); border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--bg-panel); display: flex; flex-direction: column; gap: var(--space-2); }
.sy-step-no { width: 16px; text-align: right; }
.sy-step .pulsar-spacer { flex: 1; }
.sy-when { display: flex; flex-direction: column; gap: var(--space-2); margin-left: 24px; font-size: var(--font-size-sm); }
.sy-condition { margin-left: 22px; }
.sy-condition-value { flex: 1; min-width: 120px; max-width: 320px; }
.sy-custom { flex-basis: 100%; margin-left: 24px; }
.sy-field { width: 150px; }
.sy-cut { width: 72px; }
.sy-run-bar { display: flex; flex-wrap: wrap; gap: var(--space-3); align-items: center; }
.sy-run-bar .pulsar-spacer { flex: 1; }
.sy-progress { height: 6px; border-radius: 3px; background: var(--bg-elevated); overflow: hidden; }
.sy-progress-bar { height: 100%; background: var(--accent); transition: width var(--transition-fast); }
.sy-summary { font-size: var(--font-size-sm); }
.sy-tabs { align-self: flex-start; }
.sy-list { list-style: none; margin: 0; padding: 0; font-size: var(--font-size-xs); display: flex; flex-direction: column; gap: 2px; }
.sy-path { word-break: break-all; }
.sy-entry { font-size: var(--font-size-xs); user-select: text; }
.sy-ellipsis { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--font-size-xs); }
.sy-confirm { display: flex; flex-direction: column; gap: var(--space-3); align-items: flex-start; padding: var(--space-4); border: 1px solid var(--accent); border-radius: var(--radius-md); background: var(--accent-soft); }
.sy-profile-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.sy-side-state { flex: none; display: flex; flex-direction: column; align-items: flex-end; gap: 2px; font-size: var(--font-size-xs); font-variant-numeric: tabular-nums; }
.sy-side-state .sy-progress { width: 72px; height: 3px; }
`;
