// Hosts a module's DOM content (`Mount`) inside Pulsar's React tree. A module
// draws into the element it is given; if its mount function throws, the area
// shows the error instead and the rest of the app keeps working.

import { useEffect, useRef, useState, type ComponentType } from "react";
import type { Mount } from "../../examples/modules/pulsar";
import { reportModuleError } from "./context";

interface ModuleMountProps {
  moduleId: string;
  mount: Mount;
  className?: string;
}

export function ModuleMount({ moduleId, mount, className }: ModuleMountProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    let cleanup: (() => void) | undefined;
    setError(null);
    try {
      const result = mount(element);
      if (typeof result === "function") cleanup = result;
    } catch (e) {
      setError(reportModuleError(moduleId, "drawing its content", e));
    }
    return () => {
      try {
        cleanup?.();
      } catch (e) {
        reportModuleError(moduleId, "cleaning up", e);
      }
      element.replaceChildren();
    };
  }, [moduleId, mount]);

  return (
    <div className={className ?? "module-mount"}>
      {error && (
        <div className="module-error" role="alert">
          <strong>This module stopped working.</strong>
          <pre className="error-detail">{error}</pre>
        </div>
      )}
      <div ref={ref} className="module-mount-content" hidden={!!error} />
    </div>
  );
}

/** A stable component that hosts `mount` (one per registration). */
export function mountComponent(moduleId: string, mount: Mount, className?: string): ComponentType {
  const Component = () => <ModuleMount moduleId={moduleId} mount={mount} className={className} />;
  Component.displayName = `Module(${moduleId})`;
  return Component;
}

/** Left sidebar for a module view without its own: just the view's name. */
export function labelSidebar(label: string): ComponentType {
  const Sidebar = () => (
    <div className="module-sidebar">
      <div className="filter-pane-header">{label}</div>
    </div>
  );
  return Sidebar;
}
