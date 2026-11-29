import { CloseIcon } from "../components/Icons";
import { useAvailableUpdate, useUpdateStore } from "../hooks/useUpdates";
import { useLibraryStore } from "../store/libraryStore";
import { usePlaybackStore } from "../store/playbackStore";
import { useUiStore } from "../store/uiStore";
import type { ScanProgress } from "../types";
import { formatCount } from "../utils/format";

function scanText(p: ScanProgress | null): string {
  if (!p) return "Scanning…";
  switch (p.phase) {
    case "discovering":
      return `Scanning folders… ${formatCount(p.discovered)} files found`;
    case "reading":
      return p.total > 0
        ? `Reading tags… ${formatCount(p.processed)} / ${formatCount(p.total)}`
        : "Checking for changes…";
    case "removing":
      return "Removing missing tracks…";
    case "done":
      return "Scan complete";
  }
}

/** Thin strip under the transport bar: scan progress, errors, output device. */
export function StatusBar() {
  const scanning = useLibraryStore((s) => s.scanning);
  const progress = useLibraryStore((s) => s.progress);
  const scanError = useLibraryStore((s) => s.scanError);
  const trackCount = useLibraryStore((s) => s.tracks.length);
  const lastError = usePlaybackStore((s) => s.lastError);
  const deviceName = usePlaybackStore((s) => s.snapshot.deviceName);
  const notice = useUiStore((s) => s.notice);
  const update = useAvailableUpdate();

  const pct =
    scanning && progress?.phase === "reading" && progress.total > 0
      ? Math.round((progress.processed / progress.total) * 100)
      : null;

  const error = lastError?.message ?? scanError;

  return (
    <div className="statusbar">
      <span className="statusbar-section">
        {scanning ? scanText(progress) : `${formatCount(trackCount)} tracks`}
        {pct !== null && (
          <span className="statusbar-progress" aria-hidden="true">
            <span style={{ width: `${pct}%` }} />
          </span>
        )}
        {!scanning && progress && (progress.skipped > 0 || progress.warnings > 0) && (
          <button
            className="statusbar-muted statusbar-link"
            title="Open Settings to see which files and why"
            onClick={() => useUiStore.getState().openSettings("library")}
          >
            ·{" "}
            {[
              progress.skipped > 0 && `${formatCount(progress.skipped)} skipped`,
              progress.warnings > 0 && `${formatCount(progress.warnings)} with warnings`,
            ]
              .filter(Boolean)
              .join(", ")}
          </button>
        )}
      </span>

      {error && (
        <span className="statusbar-error" title={error}>
          {error}
          <button
            className="statusbar-dismiss"
            aria-label="Dismiss"
            onClick={() => {
              usePlaybackStore.getState().setError(null);
              useLibraryStore.getState().setScanState({ scanError: null });
            }}
          >
            <CloseIcon />
          </button>
        </span>
      )}

      {update && !error && !notice && (
        <span className="statusbar-update">
          <button
            className="statusbar-link"
            title="Open Settings → Updates"
            onClick={() => useUiStore.getState().openSettings("updates")}
          >
            Pulsar {update.latest} is available
          </button>
          <button
            className="statusbar-dismiss"
            aria-label="Hide until Pulsar restarts"
            title="Hide until Pulsar restarts"
            onClick={() => useUpdateStore.setState({ noticeHidden: true })}
          >
            <CloseIcon />
          </button>
        </span>
      )}

      {notice && !error && (
        <span className="statusbar-notice" role="status">
          {notice}
        </span>
      )}

      <span className="statusbar-section statusbar-right">{deviceName ?? ""}</span>
    </div>
  );
}
