import { useRef, type PointerEvent } from "react";
import { cx } from "../utils/format";

interface PanelDividerProps {
  /** "vertical" = a vertical bar resizing horizontally (left/right panels). */
  orientation: "vertical" | "horizontal";
  className?: string;
  onDragStart: () => void;
  /** Cumulative pointer delta in px since the drag started. */
  onDrag: (delta: number) => void;
  onDragEnd: () => void;
}

/** Draggable resize handle between two panels (pointer-capture based). */
export function PanelDivider({ orientation, className, onDragStart, onDrag, onDragEnd }: PanelDividerProps) {
  const origin = useRef<number | null>(null);

  const coord = (e: PointerEvent) => (orientation === "vertical" ? e.clientX : e.clientY);

  return (
    <div
      role="separator"
      aria-orientation={orientation}
      className={cx("panel-divider", `panel-divider--${orientation}`, className)}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        origin.current = coord(e);
        document.body.classList.add("is-resizing");
        onDragStart();
      }}
      onPointerMove={(e) => {
        if (origin.current === null) return;
        onDrag(coord(e) - origin.current);
      }}
      onPointerUp={(e) => {
        if (origin.current === null) return;
        e.currentTarget.releasePointerCapture(e.pointerId);
        origin.current = null;
        document.body.classList.remove("is-resizing");
        onDragEnd();
      }}
      onPointerCancel={() => {
        if (origin.current === null) return;
        origin.current = null;
        document.body.classList.remove("is-resizing");
        onDragEnd();
      }}
    />
  );
}
