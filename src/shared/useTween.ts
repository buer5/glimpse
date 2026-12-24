import { useEffect, useRef, useState } from "react";

const MS = 480;

/** Counts from the figure before to `target`; the first one counts up from zero. */
export function useTween(target: number): number {
  const [shown, setShown] = useState(0);
  const at = useRef(0);
  useEffect(() => {
    const from = at.current;
    const put = (n: number) => {
      at.current = n;
      setShown(n);
    };
    if (from === target) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      put(target);
      return;
    }
    const start = performance.now();
    let frame = requestAnimationFrame(function step(now) {
      const t = Math.min(1, Math.max(0, (now - start) / MS));
      put(t === 1 ? target : from + (target - from) * (1 - (1 - t) ** 3));
      if (t < 1) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [target]);
  return shown;
}
