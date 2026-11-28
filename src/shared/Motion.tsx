import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

/** Expands and collapses its content with a height + fade tween. */
export function Collapse({ open, children }: { open: boolean; children: ReactNode }) {
  return (
    <div
      className="grid transition-[grid-template-rows,opacity] duration-200 ease-[cubic-bezier(0.22,1,0.36,1)]"
      style={{ gridTemplateRows: open ? "1fr" : "0fr", opacity: open ? 1 : 0 }}
      aria-hidden={!open}
    >
      <div className="min-h-0 overflow-hidden">{children}</div>
    </div>
  );
}

/**
 * Follows its content's height with a tween, so swapping what is inside (the composer turning
 * into an approval, attachments arriving) glides instead of jumping. Overflow is clipped only
 * while the height moves, which keeps popover menus inside the content visible at rest.
 */
export function AutoHeight({ children, className }: { children: ReactNode; className?: string }) {
  const inner = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState<number | undefined>(undefined);
  const [moving, setMoving] = useState(false);
  useLayoutEffect(() => {
    const el = inner.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      setHeight((prev) => {
        const next = el.offsetHeight;
        if (prev !== undefined && prev !== next) setMoving(true);
        return next;
      });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return (
    <div
      className={className}
      style={{
        height,
        overflow: moving ? "hidden" : "visible",
        transition: "height 220ms cubic-bezier(0.22, 1, 0.36, 1)",
      }}
      onTransitionEnd={(e) => {
        if (e.target === e.currentTarget) setMoving(false);
      }}
    >
      <div ref={inner}>{children}</div>
    </div>
  );
}
