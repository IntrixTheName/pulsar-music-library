import type { ReactNode } from "react";
import { useUiStore, type HelpTopic } from "../../store/uiStore";

interface HelpAreaProps {
  topic: HelpTopic;
  className?: string;
  children: ReactNode;
}

/**
 * Wraps one setting: while it is under the mouse or has keyboard focus, the
 * Settings view's right panel describes it.
 */
export function HelpArea({ topic, className, children }: HelpAreaProps) {
  const setHelp = useUiStore((s) => s.setSettingsHelp);
  return (
    <div
      className={className}
      onMouseEnter={() => setHelp(topic)}
      onMouseLeave={() => setHelp(null)}
      onFocus={() => setHelp(topic)}
    >
      {children}
    </div>
  );
}
