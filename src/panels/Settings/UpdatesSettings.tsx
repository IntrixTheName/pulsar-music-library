import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { checkForUpdates, openRelease, setCheckOnStartup, skipVersion, useUpdateStore } from "../../hooks/useUpdates";
import { useSettingsStore } from "../../store/settingsStore";
import { HelpArea } from "./Help";

const HELP = {
  version: {
    title: "Version",
    body: "The version of Pulsar you're running. Release notes for every version are on the Releases page.",
  },
  startup: {
    title: "Check when Pulsar starts",
    body: "Once per start, Pulsar asks GitHub for the latest release and compares it with this version. Nothing else is sent; GitHub sees your IP address, as with any web request. When a newer version exists, the status bar says so. Nothing is downloaded or installed.",
  },
  check: {
    title: "Check now",
    body: "Ask GitHub for the latest release right away, whether or not the check at startup is on.",
  },
  result: {
    title: "Newer version",
    body: "Release notes opens the release page, where the installers are. Install the new version over this one; your library, settings and modules are kept. Skip this version hides the status bar notice until an even newer version is released.",
  },
};

function formatDate(iso: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleDateString();
}

/** Settings → General → Updates: the version and the opt-in update check. */
export function UpdatesSettings() {
  const updates = useSettingsStore((s) => s.config?.updates);
  const { result, checking, error } = useUpdateStore();
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    void getVersion().then(setVersion);
  }, []);
  if (!updates) return <p className="settings-hint">Loading…</p>;

  const skipped = !!result?.latest && result.latest === updates.skipped_version;

  return (
    <>
      <section className="settings-section">
        <h3>Version</h3>
        <HelpArea topic={HELP.version} className="settings-row">
          <span className="settings-label">This version</span>
          <span>
            Pulsar {version ?? result?.current ?? ""}{" "}
            <button className="button button--small" onClick={() => openRelease()}>
              Releases page
            </button>
          </span>
        </HelpArea>
      </section>

      <section className="settings-section">
        <h3>Update check</h3>
        <HelpArea topic={HELP.startup} className="settings-row">
          <span className="settings-label">Automatic</span>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={updates.check_on_startup}
              onChange={(e) => void setCheckOnStartup(e.currentTarget.checked)}
            />
            Check for a new version when Pulsar starts
          </label>
        </HelpArea>
        <div className="settings-actions">
          <HelpArea topic={HELP.check}>
            <button className="button" disabled={checking} onClick={() => void checkForUpdates()}>
              {checking ? "Checking…" : "Check now"}
            </button>
          </HelpArea>
        </div>
        {error && <p className="settings-error">The check failed: {error}</p>}
        {result && !error && (
          <HelpArea topic={HELP.result} className="updates-result">
            {result.newer ? (
              <>
                <p>
                  <strong>Pulsar {result.latest}</strong> is available
                  {formatDate(result.publishedAt) && <> (released {formatDate(result.publishedAt)})</>}.
                  {skipped && " You chose to skip this version."}
                </p>
                <div className="settings-actions">
                  <button className="button button--primary" onClick={() => openRelease(result.url)}>
                    Release notes and download
                  </button>
                  {skipped ? (
                    <button className="button" onClick={() => void skipVersion("")}>
                      Don't skip it
                    </button>
                  ) : (
                    <button className="button" onClick={() => void skipVersion(result.latest ?? "")}>
                      Skip this version
                    </button>
                  )}
                </div>
              </>
            ) : result.latest ? (
              <p className="settings-hint">Pulsar {result.current} is the latest version.</p>
            ) : (
              <p className="settings-hint">No release has been published yet.</p>
            )}
          </HelpArea>
        )}
        <p className="settings-hint settings-footnote">
          Pulsar doesn't update itself. This check is the only time Pulsar itself connects to the internet, and it's off
          until you turn it on or choose Check now.
        </p>
      </section>
    </>
  );
}
