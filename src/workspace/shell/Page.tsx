import { createContext, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** The right end of the tab row, where the open page puts its own actions. */
export const PageActionsSlot = createContext<HTMLElement | null>(null);

export function PageActions({ children }: { children: ReactNode }) {
  const slot = useContext(PageActionsSlot);
  return slot ? createPortal(children, slot) : null;
}

/** A page that scrolls as a whole: centred at `width`, or in line with the tabs above it. */
export function Page({ width, children }: { width?: number; children: ReactNode }) {
  return (
    <div className="h-full overflow-y-auto glass-scroll">
      <div className={`page-rise px-2 pb-8 ${width ? "mx-auto" : ""}`} style={{ maxWidth: width ?? 1480 }}>
        {children}
      </div>
    </div>
  );
}
