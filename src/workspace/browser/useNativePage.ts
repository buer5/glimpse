import { useEffect, useRef } from "react";
import { api } from "../../shared/ipc";

/** Keeps the web page over the returned element while `shown`. The page is a window of its own that covers whatever
 *  this one draws there, so anything that has to be seen in its place hides it. */
export function useNativePage(shown: boolean) {
  const area = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let frame = 0;
    const place = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const r = area.current!.getBoundingClientRect();
        void api.browserBounds(r.left, r.top, r.width, r.height, shown);
      });
    };
    const size = new ResizeObserver(place);
    size.observe(area.current!);
    window.addEventListener("resize", place);
    // Moved to a screen of another scale.
    let scale: MediaQueryList;
    const rescaled = () => {
      place();
      watchScale();
    };
    const watchScale = () => {
      scale = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      scale.addEventListener("change", rescaled, { once: true });
    };
    watchScale();
    return () => {
      cancelAnimationFrame(frame);
      size.disconnect();
      window.removeEventListener("resize", place);
      scale.removeEventListener("change", rescaled);
    };
  }, [shown]);
  useEffect(() => () => void api.browserBounds(0, 0, 0, 0, false), []);
  return area;
}
