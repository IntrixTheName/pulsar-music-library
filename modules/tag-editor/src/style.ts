// Tag Editor styles ("te-" classes on top of the module kit).

export const CSS = `
.te-view { display: flex; flex-direction: column; height: 100%; background: var(--bg-panel-alt); }
.te-view-label { display: flex; align-items: center; gap: var(--space-4); }
.te-view-label[hidden] { display: none; }
.te-stage { position: relative; flex: 1; min-height: 0; }
.te-stage-inner { height: 100%; }

.te-head { display: flex; align-items: center; gap: var(--space-5); padding: var(--space-5); }
.te-art { width: 56px; height: 56px; flex: none; border-radius: var(--radius-md); overflow: hidden; background: var(--bg-elevated); cursor: pointer; }
.te-art img { width: 100%; height: 100%; object-fit: cover; display: block; }
.te-art-empty { width: 100%; height: 100%; display: grid; place-items: center; color: var(--text-faint); }
.te-head-text { min-width: 0; }
.te-title { font-size: var(--font-size-lg); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.te-sub { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.te-actions { display: flex; align-items: center; gap: var(--space-3); padding: 0 var(--space-5) var(--space-4); border-bottom: 1px solid var(--border); }
.te-actions .pulsar-spacer { flex: 1; }
.te-status { padding: var(--space-3) var(--space-5); font-size: var(--font-size-xs); }
.te-status:empty { display: none; }
.te-body { padding-bottom: var(--space-7); }
.te-group { padding: 0 var(--space-5); }
.te-group .pulsar-section-header { padding-left: 0; }
.te-grid { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3) var(--space-5); }
.te-field { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.te-field--full { grid-column: 1 / -1; }
.te-label { color: var(--text-muted); font-size: var(--font-size-xs); }
.te-control { display: flex; gap: var(--space-2); }
.te-input { flex: 1; min-width: 0; width: 100%; box-sizing: border-box; }
.te-field.is-mixed .te-input::placeholder { color: var(--text-faint); font-style: italic; }
.te-field.is-changed .te-input { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, var(--bg-input)); }
.te-field.is-changed .te-label { color: var(--accent-text); }
.te-clear { width: 24px; height: 24px; }
.te-add-row { padding: var(--space-4) 0; }
.te-add { width: 100%; box-sizing: border-box; }
.te--compact .te-grid { grid-template-columns: 1fr; }
.te--compact .te-head { padding: var(--space-4) var(--space-5); }
.te--compact .te-art { width: 40px; height: 40px; }

.te-convert { display: flex; flex-direction: column; height: 100%; }
.te-convert-form { flex: none; display: grid; grid-template-columns: minmax(280px, 1fr) minmax(280px, 1fr); gap: var(--space-3) var(--space-6); padding: var(--space-5); }
.te-convert-row { display: flex; align-items: center; gap: var(--space-3); }
.te-convert-row > span:first-child { flex: none; width: 150px; }
.te-convert-row > :last-child { flex: 1; min-width: 0; }
.te-convert-map { font-family: var(--font-mono); font-size: var(--font-size-xs); }
.te-convert-help { grid-column: 1 / -1; font-size: var(--font-size-xs); }
.te-convert-preview { flex: 1; min-height: 0; }
.te-failures { margin: var(--space-2) 0 0; padding-left: var(--space-5); }
.te-batch-bar { gap: var(--space-3); }
.te-batch-bar .pulsar-input { width: 150px; }
.te-dirty { color: var(--accent-text); font-weight: 600; }
.te-columns-wrap { position: relative; }
.te-columns {
  position: absolute;
  right: 0;
  top: 28px;
  z-index: 10;
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 60vh;
  overflow: auto;
  padding: var(--space-4);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  background: var(--bg-elevated);
  box-shadow: var(--shadow);
  color: var(--text);
}
.te-columns[hidden] { display: none; }
.te-cancel { margin-left: var(--space-4); }
.te-grid-scroll { outline: none; }
.te-grid-table { outline: none; table-layout: fixed; }
.te-grid-table th { overflow: hidden; text-overflow: ellipsis; }
.te-col-resize { position: absolute; top: 0; right: 0; bottom: 0; width: 6px; cursor: col-resize; touch-action: none; }
.te-col-resize:hover { background: var(--accent-soft); }
.te-grid-table td { cursor: cell; }
.te-grid-table td.te-file { cursor: default; }
.te-grid-table td.is-selected { box-shadow: inset 0 0 0 1px var(--accent); background: var(--accent-soft); }
.te-grid-table td.is-changed { color: var(--accent-text); font-weight: 600; }
.te-grid-table td.is-blocked { color: var(--text-faint); background: repeating-linear-gradient(45deg, transparent 0 6px, color-mix(in srgb, var(--border) 50%, transparent) 6px 7px); }
.te-grid-table td:has(.te-cell-input) { padding: 0; }
.te-cell-input { width: 100%; height: 24px; box-sizing: border-box; border-radius: 0; }

.te-settings h3 { margin: 0 0 6px; font-size: var(--font-size-md); }
.te-layout { display: flex; flex-direction: column; gap: var(--space-5); max-width: 640px; }
.te-layout-group { border: 1px solid var(--border); border-radius: var(--radius-md); padding: var(--space-4); }
.te-layout-head { display: flex; align-items: center; gap: var(--space-2); }
.te-group-name { flex: 1; font-weight: 600; }
.te-layout-fields > li { gap: var(--space-3); padding: 0 var(--space-2); }
.te-layout-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.te-layout-actions { display: flex; align-items: center; gap: var(--space-4); }
.te-detail { padding: 0 var(--space-5) var(--space-6); }
.te-detail-picker { max-width: 420px; }
.te-detail-path { user-select: text; word-break: break-all; color: var(--text); }
.te-detail-table td { vertical-align: top; }
.te-detail-table .is-number { white-space: nowrap; }
.te-detail-frame { font-family: var(--font-mono); font-size: var(--font-size-xs); white-space: nowrap; user-select: text; }
.te-detail-value { white-space: pre-wrap; word-break: break-word; user-select: text; }
.te-detail-note { margin-left: var(--space-3); font-size: var(--font-size-xs); }
.te-detail-action { margin-left: var(--space-3); }
.te-detail-v1 { margin-top: var(--space-6); }
.te-detail-v1-help { font-size: var(--font-size-xs); margin-bottom: var(--space-3); }
`;
