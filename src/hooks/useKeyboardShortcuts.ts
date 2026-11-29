import { useEffect } from "react";
import { playback } from "./usePlayback";
import { useUiStore } from "../store/uiStore";

/**
 * In-app shortcuts (active while Pulsar has focus). Hardware media keys are
 * handled by the OS media session in the backend, so they are NOT bound here
 * (binding them too would double-trigger).
 *
 *   Space            play/pause
 *   Ctrl+→ / Ctrl+←  next / previous
 *   Ctrl+↑ / Ctrl+↓  volume up / down
 *   Ctrl+M           mute
 *   Ctrl+F           focus search (switches to the Library)
 *   Ctrl+,           settings (Escape returns to the previous view)
 */
export function useKeyboardShortcuts() {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const typing =
        !!target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);
      const ui = useUiStore.getState();
      const ctrl = e.ctrlKey || e.metaKey;

      if (ctrl && e.key === ",") {
        e.preventDefault();
        ui.openSettings();
        return;
      }
      if (ctrl && e.key.toLowerCase() === "f") {
        e.preventDefault();
        ui.requestSearchFocus();
        return;
      }
      if (typing) return;

      if (e.key === " " && !ctrl && !e.altKey) {
        e.preventDefault();
        playback.toggle();
      } else if (ctrl && e.key === "ArrowRight") {
        e.preventDefault();
        playback.next();
      } else if (ctrl && e.key === "ArrowLeft") {
        e.preventDefault();
        playback.previous();
      } else if (ctrl && e.key === "ArrowUp") {
        e.preventDefault();
        playback.nudgeVolume(0.05);
      } else if (ctrl && e.key === "ArrowDown") {
        e.preventDefault();
        playback.nudgeVolume(-0.05);
      } else if (ctrl && e.key.toLowerCase() === "m") {
        e.preventDefault();
        playback.toggleMute();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
