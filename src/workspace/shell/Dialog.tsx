import { useEffect, useSyncExternalStore, type ReactNode } from "react";
import { useDismiss } from "../../shared/ui";

let open = 0;
const watchers = new Set<() => void>();
const count = (by: 1 | -1) => {
  open += by;
  watchers.forEach((tell) => tell());
};
const watch = (tell: () => void) => {
  watchers.add(tell);
  return () => void watchers.delete(tell);
};

/** Whether a dialog lies over the window. */
export const useDialogOpen = () => useSyncExternalStore(watch, () => open > 0);

/** A panel over the window. A click beside it or Escape closes it. */
export function Dialog({
  label,
  width,
  top = false,
  onClose,
  children,
}: {
  label: string;
  width: number;
  /** Near the top of the window, for content that grows and shrinks while it is open. */
  top?: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useDismiss(true, onClose);
  useEffect(() => {
    count(1);
    return () => count(-1);
  }, []);
  return (
    <div className="ui-scrim" data-top={top}>
      <div ref={ref} role="dialog" aria-modal="true" aria-label={label} className="ui-dialog ui-pop" style={{ maxWidth: width }}>
        {children}
      </div>
    </div>
  );
}
