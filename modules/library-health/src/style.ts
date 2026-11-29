// Library Health styles ("lh-" classes on top of the module kit).

export const CSS = `
.lh-run {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-5);
  border-bottom: 1px solid var(--border);
}
.lh-run .pulsar-button { align-self: flex-start; }
.lh-status {
  color: var(--text-muted);
  font-size: var(--font-size-xs);
  line-height: 1.5;
}
.lh-checks .pulsar-list > li { cursor: pointer; }
.lh-check-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.lh-dismissed-toggle {
  flex: none;
  padding: var(--space-4) var(--space-5);
  border-top: 1px solid var(--border);
  color: var(--text-muted);
}
.lh-main .pulsar-toolbar strong { color: var(--text); }
.lh-filter { width: 220px; }
.lh-findings tbody tr { cursor: pointer; }
.lh-findings td:first-child { width: 45%; }
.lh-findings td:last-child { width: 70px; }
.lh-badge { margin-left: var(--space-3); }
.lh-detail {
  display: flex;
  flex-direction: column;
  flex: 0 0 42%;
  min-height: 0;
  border-top: 1px solid var(--border-strong);
  background: var(--bg-panel);
}
.lh-detail[hidden] { display: none; }
.lh-detail-title {
  overflow: hidden;
  text-overflow: ellipsis;
}
.lh-detail-note {
  flex: none;
  padding: var(--space-3) var(--space-5);
  color: var(--text-muted);
  white-space: pre-wrap;
  user-select: text;
  max-height: 72px;
  overflow: auto;
}
.lh-paths > li { user-select: text; }
.lh-more { padding: var(--space-4) var(--space-5); }
.lh-main[hidden] { display: none; }
.lh-findings-scroll { outline: none; }
.lh-undo { align-self: flex-start; flex: none; margin: var(--space-3) var(--space-5) 0; }
.lh-undo[hidden] { display: none; }
.lh-reports-header { display: flex; align-items: center; justify-content: space-between; }
.lh-report-form { flex: none; display: flex; flex-direction: column; gap: var(--space-3); padding: var(--space-4) var(--space-5); border-bottom: 1px solid var(--border); }
.lh-report-row { display: flex; align-items: center; gap: var(--space-3); }
.lh-report-row .pulsar-spacer { flex: 1; }
.lh-report-name { width: 260px; font-weight: 600; }
.lh-report-sql { width: 100%; box-sizing: border-box; font-family: var(--font-mono); font-size: var(--font-size-xs); }
.lh-report-help { font-size: var(--font-size-xs); }
.lh-report-columns summary { cursor: pointer; }
.lh-report-checks { display: flex; flex-wrap: wrap; gap: var(--space-2) var(--space-4); max-height: 120px; overflow-y: auto; padding-top: var(--space-2); }
.lh-report-error { padding: var(--space-5); user-select: text; white-space: pre-wrap; }
`;
