// The shared right sidebar: the play queue, plus a tab per module panel
// (`pulsar.ui.registerPanel`). Without module panels it is just the queue.
// Panels stay mounted while another tab is shown, so they keep their state.

import { useState } from "react";
import { useModuleStore } from "../../modules/store";
import { cx } from "../../utils/format";
import { QueuePanel } from "./QueuePanel";

const QUEUE_TAB = "queue";

export function RightSidebar() {
  const panels = useModuleStore((s) => s.panels);
  const [tab, setTab] = useState(QUEUE_TAB);
  if (panels.length === 0) return <QueuePanel />;

  // A panel that went away (module disabled) falls back to the queue.
  const active = panels.some((p) => p.key === tab) ? tab : QUEUE_TAB;
  return (
    <div className="right-sidebar">
      <div className="right-tabs" role="tablist" aria-label="Right sidebar">
        {[{ key: QUEUE_TAB, label: "Queue" }, ...panels].map((p) => (
          <button
            key={p.key}
            role="tab"
            aria-selected={active === p.key}
            className={cx("right-tab", active === p.key && "is-active")}
            onClick={() => setTab(p.key)}
          >
            {p.label}
          </button>
        ))}
      </div>
      <div className="right-tab-body" hidden={active !== QUEUE_TAB}>
        <QueuePanel />
      </div>
      {panels.map(({ key, Component }) => (
        <div key={key} className="right-tab-body" hidden={active !== key} role="tabpanel">
          <Component />
        </div>
      ))}
    </div>
  );
}
