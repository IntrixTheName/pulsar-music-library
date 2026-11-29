// Styles for the Now Playing view. Every class starts with "np-" so nothing
// clashes with Pulsar's own styles; colors come from Pulsar's theme variables
// (--text, --accent, …), so the view follows the theme and accent color.

export const css = `
.np {
  position: relative;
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
.np-body {
  position: relative;
  display: flex;
  gap: 32px;
  height: 100%;
  padding: 32px;
  box-sizing: border-box;
}
.np-left {
  flex: 1 1 50%;
  min-width: 240px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
}
.np-art {
  width: min(100%, 52vh);
  aspect-ratio: 1;
  border-radius: 8px;
  overflow: hidden;
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.45);
  background: var(--bg-elevated);
  display: grid;
  place-items: center;
}
.np-art img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.np-art img[hidden], .np-art-empty[hidden] { display: none; }
.np-art-empty {
  font-size: 96px;
  color: var(--text-faint);
}
.np-title {
  margin-top: 24px;
  font-size: 24px;
  font-weight: 600;
}
.np-artist {
  margin-top: 4px;
  font-size: 16px;
}
.np-album {
  margin-top: 2px;
  color: var(--text-muted);
}
.np-progress {
  width: min(100%, 52vh);
  margin-top: 20px;
  padding: 6px 0;
  cursor: pointer;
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
  width: min(100%, 52vh);
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.np-controls {
  display: flex;
  gap: 16px;
  margin-top: 12px;
}
.np-btn {
  width: 40px;
  height: 40px;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--text);
  display: grid;
  place-items: center;
  cursor: pointer;
}
.np-btn svg { width: 20px; height: 20px; }
.np-btn:hover { background: color-mix(in srgb, var(--text) 12%, transparent); }
.np-btn--main {
  width: 52px;
  height: 52px;
  background: var(--accent);
  color: var(--text-on-accent);
}
.np-btn--main:hover { background: var(--accent-hover); }
.np-panel {
  flex: 1 1 40%;
  min-width: 220px;
  max-width: 520px;
  display: flex;
  flex-direction: column;
  border-radius: 8px;
  background: color-mix(in srgb, var(--bg-panel) 70%, transparent);
  backdrop-filter: blur(8px);
  overflow: hidden;
}
.np-tabs {
  display: flex;
  border-bottom: 1px solid var(--border);
}
.np-tabs button {
  flex: 1;
  padding: 10px;
  border: none;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  cursor: pointer;
}
.np-tabs button.is-active {
  color: var(--text);
  border-bottom-color: var(--accent);
}
.np-panel-body {
  flex: 1;
  overflow: auto;
  padding: 12px 16px;
}
.np-text { white-space: pre-wrap; line-height: 1.6; }
.np-none { color: var(--text-muted); }
.np-queue {
  margin: 0;
  padding: 0;
  list-style: none;
}
.np-queue li {
  display: flex;
  flex-direction: column;
  padding: 6px 8px;
  border-radius: 4px;
  cursor: default;
}
.np-queue li:hover { background: color-mix(in srgb, var(--text) 8%, transparent); }
.np-q-artist { color: var(--text-muted); font-size: 12px; }
`;
