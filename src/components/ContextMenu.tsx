import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { useUiStore, type ContextMenuItem } from "../store/uiStore";
import { cx } from "../utils/format";

/** Keep a menu of this size inside the window, preferring (x, y) as its top-left corner. */
function fit(x: number, y: number, el: HTMLElement, flipFrom?: number) {
  const rect = el.getBoundingClientRect();
  let left = x;
  if (left + rect.width > window.innerWidth - 4) {
    // Submenus open to the left of their parent instead.
    left = flipFrom !== undefined ? flipFrom - rect.width : window.innerWidth - rect.width - 4;
  }
  return {
    x: Math.max(4, left),
    y: Math.max(4, Math.min(y, window.innerHeight - rect.height - 4)),
  };
}

function MenuItems({ items, close }: { items: ContextMenuItem[]; close: () => void }) {
  const [open, setOpen] = useState<{ index: number; rect: DOMRect } | null>(null);
  const openItem = open ? items[open.index] : undefined;

  return (
    <>
      {items.map((item, i) => (
        <button
          key={`${i}:${item.label}`}
          role={item.checked === undefined ? "menuitem" : "menuitemcheckbox"}
          aria-checked={item.checked}
          aria-haspopup={item.submenu ? "menu" : undefined}
          aria-expanded={item.submenu ? open?.index === i : undefined}
          className={cx(
            "context-menu-item",
            item.separator && "has-separator",
            item.checked !== undefined && "is-checkable",
            item.danger && "is-danger",
            item.submenu && "has-submenu",
            open?.index === i && "is-open",
          )}
          disabled={item.disabled}
          onMouseEnter={(e) =>
            setOpen(item.submenu ? { index: i, rect: e.currentTarget.getBoundingClientRect() } : null)
          }
          onClick={(e) => {
            if (item.submenu) {
              setOpen({ index: i, rect: e.currentTarget.getBoundingClientRect() });
              return;
            }
            close();
            item.action?.();
          }}
        >
          {item.checked !== undefined && (
            <span className="context-menu-check" aria-hidden="true">
              {item.checked ? "✓" : ""}
            </span>
          )}
          <span className="context-menu-label">{item.label}</span>
          {item.submenu && (
            <span className="context-menu-arrow" aria-hidden="true">
              ▸
            </span>
          )}
        </button>
      ))}
      {open && openItem?.submenu && (
        <Submenu key={open.index} items={openItem.submenu} anchor={open.rect} close={close} />
      )}
    </>
  );
}

function Submenu({
  items,
  anchor,
  close,
}: {
  items: ContextMenuItem[];
  anchor: DOMRect;
  close: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);
  useLayoutEffect(() => {
    if (ref.current) setPos(fit(anchor.right - 2, anchor.top - 4, ref.current, anchor.left + 2));
  }, [anchor]);
  const style: CSSProperties = {
    left: pos?.x ?? anchor.right,
    top: pos?.y ?? anchor.top,
    visibility: pos ? "visible" : "hidden",
  };
  return (
    <div ref={ref} className="context-menu context-menu--sub" role="menu" style={style}>
      {items.length === 0 ? (
        <div className="context-menu-empty">Nothing here</div>
      ) : (
        <MenuItems items={items} close={close} />
      )}
    </div>
  );
}

/**
 * Single app-wide context menu, opened via `useUiStore().openContextMenu`.
 * Items may open submenus (`submenu`), which open to the side on hover/click.
 */
export function ContextMenu() {
  const menu = useUiStore((s) => s.contextMenu);
  const close = useUiStore((s) => s.closeContextMenu);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);

  // Keep the menu inside the window.
  useLayoutEffect(() => {
    if (!menu || !ref.current) {
      setPos(null);
      return;
    }
    setPos(fit(menu.x, menu.y, ref.current));
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    const inside = (e: Event) => !!ref.current && ref.current.contains(e.target as Node);
    const onDown = (e: Event) => {
      if (!inside(e)) close();
    };
    const onWheel = (e: Event) => {
      if (!inside(e)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("wheel", onWheel, true);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("wheel", onWheel, true);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [menu, close]);

  if (!menu) return null;

  return (
    <div
      ref={ref}
      className="context-menu"
      role="menu"
      style={{
        left: pos?.x ?? menu.x,
        top: pos?.y ?? menu.y,
        visibility: pos ? "visible" : "hidden",
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <MenuItems items={menu.items} close={close} />
    </div>
  );
}
