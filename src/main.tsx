import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";

import "./styles/tokens.css";
import "./styles/themes/dark.css";
import "./styles/themes/light.css";
import "./styles/global.css";
import "./styles/module-kit.css";

// Suppress the WebView's native context menu; Pulsar shows its own where relevant.
window.addEventListener("contextmenu", (e) => {
  const target = e.target as HTMLElement | null;
  const editable = target?.closest("input, textarea, [contenteditable='true']");
  if (!editable) e.preventDefault();
});

// The UI only works inside the Tauri window, which injects the IPC bridge.
// Opening the Vite dev server URL in a regular browser has no backend, so
// explain that instead of crashing on the first `invoke`.
const inTauri = "__TAURI_INTERNALS__" in window;

function NotInTauri() {
  return (
    <div className="app-fatal">
      <h1>Pulsar must run in its own window</h1>
      <p>
        This page is the development server for Pulsar's UI. It has no backend when opened in a web
        browser. Start the desktop app with <code>npm run tauri dev</code> (development) or build the
        executable with <code>npm run tauri build</code>.
      </p>
    </div>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary fatal>{inTauri ? <App /> : <NotInTauri />}</ErrorBoundary>
  </React.StrictMode>,
);
