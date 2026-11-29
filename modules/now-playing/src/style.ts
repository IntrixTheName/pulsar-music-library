// Now Playing styles. Classes start with "np-"; colors and sizes come from
// Pulsar's theme variables and the module kit (pulsar-*), so the player follows
// the theme and accent color.

export const CSS = `
.np {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
  color: var(--text);
  background: var(--bg-panel);
}
.np-backdrop {
  position: absolute;
  inset: -60px;
  background-size: cover;
  background-position: center;
  filter: blur(48px) saturate(1.4);
  opacity: 0.45;
  pointer-events: none;
}
.np-header {
  position: relative;
  display: flex;
  flex: none;
  align-items: center;
  gap: var(--space-4);
  height: var(--toolbar-height);
  padding: 0 var(--space-5);
}
.np-view-label {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  color: var(--text-muted);
}
.np-header .pulsar-spacer { flex: 1; }
.np-stage {
  position: relative;
  flex: 1;
  min-height: 0;
}
.np-view {
  height: 100%;
}
.np-view-error {
  margin: var(--space-7);
}
.np-view-error pre {
  font-family: var(--font-mono);
  font-size: var(--font-size-xs);
  white-space: pre-wrap;
  padding: var(--space-4);
  border-radius: var(--radius-md);
  background: var(--danger-soft);
  color: var(--danger);
  user-select: text;
}

/* ---- Shared pieces ---- */
.np-art {
  width: min(100%, 52vh);
  aspect-ratio: 1;
  border-radius: 8px;
  overflow: hidden;
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.45);
  background: var(--bg-elevated);
  display: grid;
  place-items: center;
  flex: none;
}
.np-art img, .np-jb-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.np-art img[hidden], .np-art-empty[hidden] { display: none; }
.np-art-empty {
  font-size: 64px;
  color: var(--text-faint);
}
.np-info { text-align: center; max-width: 100%; }
.np-info--left { text-align: left; }
.np-title {
  margin-top: 20px;
  font-size: 22px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.np-artist {
  margin-top: 4px;
  font-size: var(--font-size-lg);
  color: var(--text-muted);
}
.np-album {
  margin-top: 2px;
  color: var(--text-muted);
}
.np-progress-wrap { width: min(100%, 52vh); margin-top: 18px; }
.np-info--left + .np-progress-wrap, .np-q-now-info .np-progress-wrap { width: 100%; }
.np-progress {
  padding: 6px 0;
  cursor: pointer;
  touch-action: none;
}
.np-bar {
  height: 4px;
  border-radius: 2px;
  background: color-mix(in srgb, var(--text) 18%, transparent);
  overflow: hidden;
}
.np-fill {
  height: 100%;
  width: 0;
  background: var(--accent);
}
.np-times {
  display: flex;
  justify-content: space-between;
  font-size: var(--font-size-xs);
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.np-controls {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 14px;
  margin-top: 10px;
}
.np-btn {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--text);
}
.np-btn svg { width: 22px; height: 22px; pointer-events: none; }
.np-btn:hover { background: color-mix(in srgb, var(--text) 12%, transparent); }
.np-btn--main {
  width: 54px;
  height: 54px;
  background: var(--accent);
  color: var(--text-on-accent);
}
.np-btn--main:hover { background: var(--accent-hover); }
.np-controls--small { gap: 6px; margin-top: 0; }
.np-controls--small .np-btn { width: 32px; height: 32px; }
.np-controls--small .np-btn--main { width: 40px; height: 40px; }
.np-thumb {
  width: 32px;
  height: 32px;
  border-radius: var(--radius-sm);
  object-fit: cover;
  flex: none;
  background: var(--bg-elevated);
}
.np-thumb--large { width: 44px; height: 44px; }
.np-thumb--empty {
  display: grid;
  place-items: center;
  color: var(--text-faint);
}
.np-rows > li { min-height: 40px; }
.np-row-num {
  width: 28px;
  flex: none;
  color: var(--text-faint);
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.np-row-title {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  text-overflow: ellipsis;
}
.np-row-artist {
  color: var(--text-muted);
  font-size: var(--font-size-xs);
  overflow: hidden;
  text-overflow: ellipsis;
}
.np-row-time {
  flex: none;
  color: var(--text-faint);
  font-variant-numeric: tabular-nums;
}

/* A panel-style surface that separates content from the backdrop; it blends
   into the background when there is no backdrop. */
.np-surface {
  border-radius: 8px;
  background: color-mix(in srgb, var(--bg-panel) 72%, transparent);
  backdrop-filter: blur(6px);
}
.np--plain .np-surface {
  background: transparent;
  backdrop-filter: none;
}

/* ---- Album Art ---- */
.np-aa {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 16px;
  height: 100%;
  padding: 8px 32px 24px;
  box-sizing: border-box;
}
.np-aa-art {
  flex: 1;
  min-height: 0;
  width: 100%;
  display: grid;
  place-items: center;
  container-type: size;
}
.np-aa-art .np-art { width: min(100cqw, 100cqh); }
.np-aa-bar {
  flex: none;
  display: flex;
  align-items: center;
  gap: 20px;
  width: min(100%, 960px);
  padding: 10px 16px;
  box-sizing: border-box;
}
.np-aa-bar[hidden] { display: none; }
.np-aa-bar .np-info { flex: 0 1 34%; min-width: 0; }
.np-aa-bar .np-title { margin-top: 0; font-size: var(--font-size-lg); }
.np-aa-bar .np-artist, .np-aa-bar .np-album {
  margin-top: 0;
  font-size: var(--font-size-xs);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.np-aa-bar .np-progress-wrap { flex: 1; min-width: 120px; width: auto; margin-top: 0; }

/* ---- Karaoke and Detail: the player on the left, content on the right ---- */
.np-split {
  position: relative;
  display: flex;
  gap: 32px;
  height: 100%;
  padding: 8px 32px 32px;
  box-sizing: border-box;
}
.np-split-left {
  flex: 1 1 50%;
  min-width: 240px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
}
.np-now-box {
  width: min(100%, 52vh);
  margin-top: 16px;
  padding: 2px 16px 12px;
  box-sizing: border-box;
}
.np-now-box .np-title { margin-top: 10px; }
.np-now-box .np-progress-wrap { width: 100%; margin-top: 10px; }
.np-panel {
  flex: 1 1 50%;
  min-width: 220px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.np-cards {
  flex: 1 1 50%;
  min-width: 220px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-y: auto;
}
.np-card { flex: none; }
.np-card-title {
  margin: 0;
  padding: 12px 20px 0;
  font-size: var(--font-size-md);
  font-weight: 600;
}
.np-card-body .np-text { padding: 8px 20px 16px; }
.np-card-empty {
  padding: 8px 20px 16px;
  color: var(--text-muted);
}
.np-card-body .pulsar-list { background: transparent; }
.np-panel-body {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow-x: hidden;
  overflow-y: auto;
}
.np-text {
  padding: 16px 20px;
  white-space: pre-wrap;
  line-height: 1.6;
  user-select: text;
}
.np-lyrics-bar {
  position: sticky;
  top: 0;
  z-index: 1;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 8px 12px 0;
}
.np-lyrics-bar select[hidden] { display: none; }
.np-lyrics-body { flex: 1; }
.np-synced { padding: 30% 20px; }
.np-line {
  padding: 4px 0;
  font-size: var(--font-size-lg);
  line-height: 1.5;
  color: var(--text-muted);
  cursor: pointer;
  transition: color 160ms ease-out, transform 160ms ease-out;
  transform-origin: left center;
}
.np-line:empty { min-height: 1.5em; }
.np-line.has-break { margin-bottom: 1.5em; }
.np-line:hover { color: var(--text); }
.np-line.is-active {
  color: var(--text);
  font-weight: 600;
  transform: scale(1.04);
}
.np-details {
  margin: 12px 16px;
  border-collapse: collapse;
}
.np-details th {
  padding: 4px 16px 4px 0;
  color: var(--text-muted);
  font-weight: 400;
  text-align: left;
  vertical-align: top;
  white-space: nowrap;
}
.np-details td {
  padding: 4px 0;
  word-break: break-word;
  user-select: text;
}
.np-album-head {
  padding: 12px 20px 4px;
  color: var(--text-muted);
}
.np-album-head strong { color: var(--text); }

/* ---- Jukebox ---- */
.np-jb {
  position: relative;
  height: 100%;
  overflow: hidden;
}
.np-jb-disc {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: 50%;
  border: 1px solid color-mix(in srgb, var(--text) 10%, transparent);
  box-sizing: border-box;
  background:
    repeating-radial-gradient(circle, color-mix(in srgb, var(--text) 4%, transparent) 0 1px, transparent 1px 6px),
    color-mix(in srgb, var(--bg-panel) 82%, transparent);
  box-shadow: 0 18px 60px rgba(0, 0, 0, 0.35);
  backdrop-filter: blur(6px);
  transition: transform 420ms ease-out, width 420ms ease-out, height 420ms ease-out;
}
.np--plain .np-jb-disc {
  border-color: transparent;
  background: transparent;
  box-shadow: none;
  backdrop-filter: none;
}
.np-jb-info {
  position: absolute;
  transform: translateY(-50%);
  z-index: 200;
}
.np-jb-info .np-title {
  margin-top: 0;
  font-size: var(--np-jb-title, 24px);
  line-height: 1.2;
  white-space: normal;
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 3;
}
.np-jb-cover {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: 8px;
  overflow: hidden;
  background: var(--bg-elevated);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4);
  display: grid;
  place-items: center;
  filter: saturate(0.35) brightness(0.62);
  transition: transform 420ms ease-out, width 420ms ease-out, height 420ms ease-out, filter 420ms ease-out;
  cursor: pointer;
}
.np-jb-cover.is-current {
  filter: none;
  box-shadow: 0 18px 56px rgba(0, 0, 0, 0.55);
  cursor: default;
}
.np-jb-count {
  position: absolute;
  right: 6px;
  bottom: 6px;
  padding: 0 6px;
  border-radius: 9px;
  background: rgba(0, 0, 0, 0.6);
  color: #fff;
  font-size: var(--font-size-xs);
}

/* ---- Queue ---- */
.np-q {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100%;
}
.np-q-now {
  display: flex;
  align-items: center;
  gap: 20px;
  padding: 8px 24px 20px;
}
.np-art--row { width: 140px; }
.np-q-now-info { flex: 1; min-width: 0; }
.np-q-now-info .np-title { margin-top: 0; font-size: 24px; }
.np-q-head {
  display: flex;
  justify-content: space-between;
  padding: 0 24px 6px;
  border-bottom: 1px solid color-mix(in srgb, var(--border) 70%, transparent);
  color: var(--text-muted);
  font-weight: 600;
}
.np-q-scroll { flex: 1; min-height: 0; overflow: auto; }
.np-q-list > li { min-height: 54px; padding: 0 24px; }

/* ---- Settings page ---- */
.np-settings h3 { margin: 0 0 6px; font-size: var(--font-size-md); }
.np-settings p { margin: 6px 0; }
.np-path {
  font-family: var(--font-mono);
  font-size: var(--font-size-xs);
  user-select: text;
}
.np-custom-list { margin: 6px 0; }
.np-custom-view { padding: 6px 0; }
.np-custom-setting {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 6px;
}
`;
