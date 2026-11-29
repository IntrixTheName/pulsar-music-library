import { useEffect, useState } from "react";
import { forceRescanLibrary } from "../../hooks/useLibrary";
import { errorMessage } from "../../ipc";

interface ForceRescanDialogProps {
  onClose: () => void;
}

/** Confirmation for Settings → Library → "Force rescan". Escape cancels. */
export function ForceRescanDialog({ onClose }: ForceRescanDialogProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Capture phase, so Escape closes this dialog rather than the Settings view.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (!busy) onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [busy, onClose]);

  const confirm = async () => {
    setBusy(true);
    try {
      await forceRescanLibrary();
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div
        className="modal modal--narrow"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="force-rescan-title"
      >
        <div className="modal-header">
          <h2 id="force-rescan-title">Force rescan?</h2>
        </div>
        <div className="modal-body">
          <p>
            This removes every track and all tag information from Pulsar's library database, then
            scans your watched folders again as if for the first time.
          </p>
          <ul className="confirm-list">
            <li>
              <strong>Tag settings are reset:</strong> custom tag names and Group/Sort choices in
              Library › Tags return to their defaults.
            </li>
            <li>
              <strong>Date Added is reset:</strong> every track gets the date of this rescan, which
              can't be undone.
            </li>
            <li>The play queue is cleared.</li>
            <li>
              A Group by or Sort by choice whose tag no longer exists falls back to Album.
            </li>
          </ul>
          <p className="settings-hint">
            Your music files, watched folders and other settings are not changed.
          </p>
          {error && <p className="settings-error">{error}</p>}
        </div>
        <div className="modal-footer">
          <button className="button" disabled={busy} onClick={onClose} autoFocus>
            Cancel
          </button>
          <button className="button button--danger-solid" disabled={busy} onClick={() => void confirm()}>
            {busy ? "Resetting…" : "Force rescan"}
          </button>
        </div>
      </div>
    </div>
  );
}
