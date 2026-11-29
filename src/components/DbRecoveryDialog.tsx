import { useEffect, useState } from "react";
import { rebuildDatabase, retryDatabase } from "../hooks/useLibrary";
import { useLibraryStore } from "../store/libraryStore";

/**
 * Shown when the library database can't be used. Instead of crashing, offer the
 * way out that fits: only damage is a reason to move the file aside. A database
 * from a newer Pulsar is healthy, and one that is out of reach is probably fine.
 */
export function DbRecoveryDialog() {
  const problem = useLibraryStore((s) => s.dbProblem);
  const [dismissed, setDismissed] = useState(false);
  const [busy, setBusy] = useState(false);

  const message = problem?.message;
  useEffect(() => setDismissed(false), [message]);

  if (!problem || dismissed) return null;

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    await action();
    setBusy(false);
  };

  return (
    <div className="modal-backdrop">
      <div className="modal modal--narrow" role="alertdialog" aria-modal="true" aria-labelledby="db-title">
        <div className="modal-header">
          <h2 id="db-title">
            {problem.kind === "damaged" && "Library database damaged"}
            {problem.kind === "newer" && "Library database is from a newer Pulsar"}
            {problem.kind === "unavailable" && "Library database can't be used right now"}
          </h2>
        </div>
        <div className="modal-body">
          <pre className="error-detail">{problem.message}</pre>
          {problem.kind === "damaged" && (
            <p>
              Pulsar can move the damaged file aside (it is kept, not deleted) and rebuild the library
              by rescanning your music folders. Date Added, tag names and Group/Sort choices carry over
              as far as the old file can still be read. Your music files and settings are not affected.
            </p>
          )}
          {problem.kind === "newer" && (
            <p>
              The file is fine, and Pulsar hasn't changed it. Install the newer version to keep using
              this library. Starting over sets the file aside (it is kept, not deleted) and builds a new
              library for this version by rescanning your music folders. Your music files and settings
              are not affected.
            </p>
          )}
          {problem.kind === "unavailable" && (
            <p>
              The file doesn't look damaged, and Pulsar hasn't moved it. Another program may be using it,
              it may be read-only, or the disk may be full. Fix that, then try again. Your music files
              and settings are not affected.
            </p>
          )}
        </div>
        <div className="modal-footer">
          <button className="button" disabled={busy} onClick={() => setDismissed(true)}>
            Not now
          </button>
          {problem.kind === "damaged" && (
            <button className="button button--primary" disabled={busy} onClick={() => void run(rebuildDatabase)}>
              {busy ? "Rebuilding…" : "Rebuild library"}
            </button>
          )}
          {problem.kind === "newer" && (
            <button className="button" disabled={busy} onClick={() => void run(rebuildDatabase)}>
              {busy ? "Starting over…" : "Start over"}
            </button>
          )}
          {problem.kind === "unavailable" && (
            <button className="button button--primary" disabled={busy} onClick={() => void run(retryDatabase)}>
              {busy ? "Trying…" : "Try again"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
