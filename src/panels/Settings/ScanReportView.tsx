import { useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../../ipc";
import { useLibraryStore } from "../../store/libraryStore";
import type { ScanReport } from "../../types";
import { cx, formatCount } from "../../utils/format";

/** Most issues rendered at once; the full list stays in the backend report. */
const MAX_SHOWN = 500;

/**
 * Settings → Library → Last scan: files the most recent scan skipped or imported with a
 * problem, with the reason. Refreshes whenever a scan finishes.
 */
export function ScanReportView() {
  const scanning = useLibraryStore((s) => s.scanning);
  const [report, setReport] = useState<ScanReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (scanning) return;
    api.library.getScanReport().then(
      (r) => {
        setReport(r);
        setError(null);
      },
      (e) => setError(errorMessage(e)),
    );
  }, [scanning]);

  // Skipped files first: those are missing from the library.
  const issues = useMemo(
    () =>
      [...(report?.issues ?? [])].sort(
        (a, b) => Number(a.kind === "warning") - Number(b.kind === "warning"),
      ),
    [report],
  );

  if (error) return <p className="settings-error">{error}</p>;
  if (scanning || (report?.startedAt != null && report.finishedAt === null)) {
    return <p className="settings-hint">Scanning… problems will be listed here when it finishes.</p>;
  }
  if (!report || report.startedAt === null) {
    return <p className="settings-hint">No scan has run since Pulsar started.</p>;
  }

  const skipped = issues.filter((i) => i.kind === "skipped").length;
  const warnings = issues.length - skipped;
  const finished = new Date((report.finishedAt ?? 0) * 1000).toLocaleString();
  const parts = [
    skipped > 0 && `${formatCount(skipped)} skipped`,
    warnings > 0 && `${formatCount(warnings)} ${warnings === 1 ? "warning" : "warnings"}`,
  ].filter(Boolean);

  return (
    <div className="scan-report">
      <p className="settings-hint">
        Last scan finished {finished}: {parts.length > 0 ? parts.join(", ") : "no problems"}.
      </p>
      {issues.length > 0 && (
        <div className="scan-log">
          <ul>
            {issues.slice(0, MAX_SHOWN).map((issue, i) => (
              <li key={`${issue.path}-${i}`}>
                <span className="scan-log-path">
                  <span className={cx("scan-issue-kind", `scan-issue-kind--${issue.kind}`)}>
                    {issue.kind === "skipped" ? "Skipped" : "Warning"}
                  </span>
                  {issue.path || "(library)"}
                </span>
                <span className={cx("scan-log-message", issue.kind === "warning" && "is-warning")}>
                  {issue.message}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
      {(issues.length > MAX_SHOWN || report.truncated) && (
        <p className="settings-hint">
          Only the first {formatCount(Math.min(issues.length, MAX_SHOWN))} problems are listed; the
          rest are in the application log.
        </p>
      )}
    </div>
  );
}
