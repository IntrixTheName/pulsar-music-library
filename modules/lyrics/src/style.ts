// Lyrics styles ("ly-" classes on top of the module kit).

export const CSS = `
.ly-card {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  padding: var(--space-5);
  border-bottom: 1px solid var(--border);
}
.ly-card-art {
  width: 48px;
  height: 48px;
  flex: none;
  border-radius: var(--radius-md);
  object-fit: cover;
  background: var(--bg-elevated);
}
.ly-card-art--empty { display: grid; place-items: center; color: var(--text-faint); }
.ly-card-text { min-width: 0; }
.ly-card-title {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ly-follow { padding: var(--space-4) var(--space-5); color: var(--text-muted); }
.ly-versions > li { cursor: pointer; }
.ly-note { padding: var(--space-3) var(--space-5); font-size: var(--font-size-xs); }
.ly-actions, .ly-save {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-4) var(--space-5);
  border-top: 1px solid var(--border);
}
.ly-status { flex-basis: 100%; font-size: var(--font-size-xs); line-height: 1.5; }
.ly-dirty { color: var(--accent-text); font-weight: 600; }

.ly-main .pulsar-toolbar { gap: var(--space-4); }
.ly-heading { color: var(--text); }
.ly-lang { width: 52px; text-transform: lowercase; }
.ly-desc { width: 200px; }
.ly-body {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.ly-body[hidden], .ly-main .pulsar-tabs[hidden] { display: none; }
.ly-text {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  height: 100%;
  padding: var(--space-5);
  box-sizing: border-box;
}
.ly-hint { font-size: var(--font-size-xs); }
.ly-textarea {
  flex: 1;
  min-height: 120px;
  font-size: var(--font-size-md);
  line-height: 1.6;
  resize: none;
}
.ly-mono { font-family: var(--font-mono); font-size: var(--font-size-sm); }
.ly-text-actions { display: flex; gap: var(--space-3); }

.ly-sync {
  display: flex;
  flex-direction: column;
  height: 100%;
}
.ly-banner {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  padding: var(--space-4) var(--space-5);
  background: var(--accent-soft);
  color: var(--text);
}
.ly-banner[hidden] { display: none; }
.ly-sync-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-4) var(--space-5);
  border-bottom: 1px solid var(--border);
}
.ly-toggle { min-width: 56px; justify-content: center; }
.ly-time {
  min-width: 72px;
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  color: var(--text);
}
.ly-sep { width: 1px; height: 18px; background: var(--border); margin: 0 var(--space-2); }
.ly-offset-label { display: flex; align-items: center; gap: var(--space-3); color: var(--text-muted); }
.ly-offset { width: 72px; }
.ly-sync-bar .pulsar-spacer { flex: 1; }
.ly-keys { padding: var(--space-3) var(--space-5); font-size: var(--font-size-xs); }
.ly-lines { padding: var(--space-4) 0 40vh; }
.ly-line {
  display: flex;
  align-items: baseline;
  gap: var(--space-5);
  padding: 3px var(--space-5);
  border-left: 3px solid transparent;
  cursor: pointer;
}
.ly-line:hover { background: var(--bg-hover); }
.ly-line-time {
  flex: none;
  width: 72px;
  padding: 0;
  border: none;
  background: none;
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: var(--font-size-sm);
  text-align: left;
}
.ly-line.is-stamped .ly-line-time { color: var(--text-muted); }
.ly-line-time:hover { color: var(--accent-text); }
.ly-line.is-blank { min-height: 1.5em; }
.ly-line.is-blank:not(.is-stamped) .ly-line-time { opacity: 0.45; }
.ly-line-text { font-size: var(--font-size-md); color: var(--text-muted); }
.ly-line.is-cursor {
  border-left-color: var(--accent);
  background: var(--accent-soft);
}
.ly-line.is-cursor .ly-line-text { color: var(--text); }
.ly-line.is-playing .ly-line-text { color: var(--playing); font-weight: 600; }

.ly-preview { padding: 30vh var(--space-7); }
.ly-preview-line {
  padding: 6px 0;
  font-size: var(--font-size-xl);
  line-height: 1.5;
  color: var(--text-faint);
  cursor: pointer;
  transition: color 160ms ease-out;
}
.ly-preview-line:hover { color: var(--text-muted); }
.ly-preview-line.is-active { color: var(--text); font-weight: 600; }
.ly-preview-line.is-blank { min-height: 1.5em; }
.ly-preview-line.has-break { margin-bottom: 1.5em; }
`;
