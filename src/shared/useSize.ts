import { useCallback, useState } from "react";

export interface Size {
  w: number;
  h: number;
}

/** How large an element is, for a window that follows it. `null` while it is not there. */
export function useSize(): [(el: HTMLElement | null) => void, Size | null] {
  const [size, setSize] = useState<Size | null>(null);
  const [watch] = useState<{ stop?: () => void }>({});
  const ref = useCallback(
    (el: HTMLElement | null) => {
      watch.stop?.();
      watch.stop = undefined;
      if (!el) {
        setSize(null);
        return;
      }
      const read = () => setSize((was) => (was?.w === el.offsetWidth && was.h === el.offsetHeight ? was : { w: el.offsetWidth, h: el.offsetHeight }));
      read();
      const ro = new ResizeObserver(read);
      ro.observe(el);
      watch.stop = () => ro.disconnect();
    },
    [watch]
  );
  return [ref, size];
}
