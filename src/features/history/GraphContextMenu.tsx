import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

export interface GraphMenuTarget {
  x: number;
  y: number;
  source: HTMLElement;
  oid: string;
  referenceId?: string;
}
export function GraphContextMenu({
  target,
  label,
  actions,
  close,
}: {
  target: GraphMenuTarget;
  label: string;
  actions: { label: string; disabled?: boolean; run: () => void }[];
  close: () => void;
}) {
  const menu = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = menu.current!;
    const rect = element.getBoundingClientRect();
    element.style.left = `${Math.max(8, Math.min(target.x, window.innerWidth - rect.width - 8))}px`;
    element.style.top = `${Math.max(8, Math.min(target.y, window.innerHeight - rect.height - 8))}px`;
    element.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
    const outside = (event: PointerEvent) => {
      if (!element.contains(event.target as Node)) close();
    };
    document.addEventListener("pointerdown", outside);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("pointerdown", outside);
      window.removeEventListener("resize", close);
      if (target.source.isConnected)
        target.source.focus({ preventScroll: true });
    };
  }, [target, close]);
  return createPortal(
    <div
      ref={menu}
      className="ref-context-menu"
      role="menu"
      aria-label={label}
      style={{ left: target.x, top: target.y }}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={(event) => {
        const buttons = [
          ...menu.current!.querySelectorAll<HTMLButtonElement>(
            "button:not(:disabled)",
          ),
        ];
        const index = buttons.indexOf(
          document.activeElement as HTMLButtonElement,
        );
        if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
          event.preventDefault();
          const next =
            event.key === "Home"
              ? 0
              : event.key === "End"
                ? buttons.length - 1
                : (index +
                    (event.key === "ArrowDown" ? 1 : -1) +
                    buttons.length) %
                  buttons.length;
          buttons[next]?.focus();
        } else if (["Escape", "Tab"].includes(event.key)) {
          if (event.key === "Escape") event.preventDefault();
          close();
        }
      }}
    >
      {actions.map((action) => (
        <button
          key={action.label}
          type="button"
          role="menuitem"
          disabled={action.disabled}
          onClick={() => {
            close();
            action.run();
          }}
        >
          {action.label}
        </button>
      ))}
    </div>,
    document.body,
  );
}
