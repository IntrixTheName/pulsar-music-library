import { useViews, type ViewDefinition } from "../../layout/views";
import { useUiStore } from "../../store/uiStore";
import { cx } from "../../utils/format";

function ViewButton({ view, active }: { view: ViewDefinition; active: boolean }) {
  const setActiveView = useUiStore((s) => s.setActiveView);
  const title = view.shortcut ? `${view.label} (${view.shortcut})` : view.label;
  return (
    <button
      className={cx("navbar-button", active && "is-active")}
      title={title}
      aria-label={view.label}
      aria-current={active ? "page" : undefined}
      onClick={() => setActiveView(view.id)}
    >
      {view.icon}
    </button>
  );
}

/** Leftmost bar: switches top-level views; Settings is pinned to the bottom. */
export function NavBar() {
  const activeView = useUiStore((s) => s.activeView);
  const views = useViews();
  const top = views.filter((v) => v.placement !== "bottom");
  const bottom = views.filter((v) => v.placement === "bottom");

  return (
    <div className="navbar">
      <div className="navbar-views">
        {top.map((view) => (
          <ViewButton key={view.id} view={view} active={activeView === view.id} />
        ))}
      </div>
      <div className="navbar-views">
        {bottom.map((view) => (
          <ViewButton key={view.id} view={view} active={activeView === view.id} />
        ))}
      </div>
    </div>
  );
}
