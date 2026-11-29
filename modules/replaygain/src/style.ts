// ReplayGain styles ("rg-" classes on top of the module kit).

export const CSS = `
.rg-view { display: flex; flex-direction: column; height: 100%; background: var(--bg-panel-alt); }
.rg-bar { gap: var(--space-4); flex: none; height: auto; min-height: var(--toolbar-height); flex-wrap: wrap; padding-top: var(--space-2); padding-bottom: var(--space-2); }
.rg-label { display: flex; align-items: center; gap: var(--space-3); color: var(--text-muted); }
.rg-status { padding: var(--space-3) var(--space-5); font-size: var(--font-size-sm); flex: none; }
.rg-progress { height: 4px; background: var(--bg-elevated); margin: 0 var(--space-5); overflow: hidden; border-radius: 2px; flex: none; }
.rg-progress-bar { height: 100%; width: 0; background: var(--accent); transition: width var(--transition-fast); }
.rg-body { padding: 0 var(--space-5) var(--space-6); }
.rg-table td { vertical-align: top; }
.rg-nowrap { white-space: nowrap; }
.rg-title { user-select: text; }
.rg-new { color: var(--accent); }
.rg-same { color: var(--text-muted); }
.rg-kept { color: var(--text-muted); text-decoration: line-through; }
.rg-note { font-size: var(--font-size-xs); }
.rg-list { list-style: none; margin: var(--space-2) 0; padding: 0; display: flex; flex-direction: column; gap: 2px; font-size: var(--font-size-xs); }
`;
