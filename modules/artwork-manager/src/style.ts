// Artwork Manager styles ("am-" classes on top of the module kit).

export const CSS = `
.am-view { display: flex; flex-direction: column; height: 100%; background: var(--bg-panel-alt); }
.am-search { width: 220px; }
.am-notice:empty { display: none; }
.am-notice { padding: var(--space-3) var(--space-5); }
.am-split { flex: 1; min-height: 0; display: flex; }
.am-grid-wrap { flex: 1; min-width: 0; }
.am-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: var(--space-5); padding: var(--space-5); outline: none; }
.am-tile { min-width: 0; padding: var(--space-2); border-radius: var(--radius-md); cursor: default; content-visibility: auto; contain-intrinsic-size: 140px 190px; }
.am-tile:hover { background: var(--bg-hover); }
.am-tile.is-selected { background: var(--bg-selected); box-shadow: inset 0 0 0 1px var(--accent); }
.am-tile-art { position: relative; aspect-ratio: 1; border-radius: var(--radius-sm); overflow: hidden; background: var(--bg-elevated); }
.am-tile-art img { width: 100%; height: 100%; object-fit: cover; display: block; }
.am-tile-empty { width: 100%; height: 100%; display: grid; place-items: center; font-size: 32px; color: var(--text-faint); }
.am-tile-title { margin-top: var(--space-2); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.am-tile-sub { font-size: var(--font-size-xs); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.am-badges { position: absolute; left: 4px; bottom: 4px; right: 4px; display: flex; flex-wrap: wrap; gap: 3px; pointer-events: none; }
.am-badge { padding: 1px 5px; border-radius: var(--radius-sm); font-size: 10px; line-height: 14px; background: color-mix(in srgb, var(--bg-app) 80%, transparent); color: var(--text); }
.am-badge--danger { background: var(--danger); color: var(--text-on-accent); }
.am-badge--warn { background: color-mix(in srgb, var(--accent) 85%, black); color: var(--text-on-accent); }

.am-filter-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.am-side-foot { padding: var(--space-3) var(--space-5); font-size: var(--font-size-xs); }
.am-side-foot:empty { display: none; }

.am-detail-wrap { width: 460px; flex: none; border-left: 1px solid var(--border); min-height: 0; display: flex; }
.am-detail { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.am-detail-head { display: flex; align-items: center; gap: var(--space-4); padding: var(--space-5); border-bottom: 1px solid var(--border); }
.am-head-text { flex: 1; min-width: 0; }
.am-title { font-size: var(--font-size-lg); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.am-sub { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.am-detail-body { flex: 1; min-height: 0; padding-bottom: var(--space-7); }

.am-source { display: flex; gap: var(--space-5); margin: var(--space-5); padding: var(--space-4); border: 1px dashed var(--border-strong); border-radius: var(--radius-md); }
.am-source.is-drop { border-color: var(--accent); background: var(--accent-soft); }
.am-source-img, .am-source-empty { width: 96px; height: 96px; flex: none; border-radius: var(--radius-sm); object-fit: contain; background: var(--bg-elevated); }
.am-source-empty { display: grid; place-items: center; font-size: 28px; color: var(--text-faint); }
.am-source-text { min-width: 0; display: flex; flex-direction: column; gap: var(--space-2); }
.am-source-buttons { display: flex; flex-wrap: wrap; gap: var(--space-2); margin-top: auto; }

.am-actions { padding: 0 var(--space-5); display: flex; flex-direction: column; gap: var(--space-3); }
.am-actions-scope { font-size: var(--font-size-xs); }
.am-action-row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-3); }
.am-action-row:empty { display: none; }
.am-estimate { font-size: var(--font-size-xs); }
.am-progress { flex: 1; height: 6px; border-radius: 3px; background: var(--bg-elevated); overflow: hidden; }
.am-progress-bar { height: 100%; width: 0; background: var(--accent); transition: width var(--transition-fast); }
.am-status { padding: var(--space-3) var(--space-5); font-size: var(--font-size-xs); }
.am-status:empty { display: none; }
.am-ok { color: var(--text-muted); }

.am-tracks .pulsar-section-header { display: flex; align-items: center; gap: var(--space-3); padding-left: var(--space-5); }
.am-none { font-weight: normal; text-transform: none; }
.am-folder { display: flex; align-items: center; gap: var(--space-4); padding: var(--space-2) var(--space-5); }
.am-folder img, .am-pic img { width: 56px; height: 56px; flex: none; object-fit: cover; border-radius: var(--radius-sm); background: var(--bg-elevated); }
.am-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
.am-track { padding: var(--space-3) var(--space-5); border-top: 1px solid var(--border); }
.am-track-head { display: flex; align-items: center; gap: var(--space-3); min-width: 0; }
.am-track-no { width: 22px; text-align: right; flex: none; font-variant-numeric: tabular-nums; }
.am-track-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.am-pics { display: flex; flex-direction: column; gap: var(--space-2); margin: var(--space-2) 0 0 46px; }
.am-pic { display: flex; gap: var(--space-4); align-items: center; }
.am-pic-text { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 2px; font-size: var(--font-size-xs); }
.am-pic-buttons { display: flex; gap: var(--space-2); align-items: center; }
.am-type { max-width: 160px; }
.am-more { padding: var(--space-4) var(--space-5); }
`;
