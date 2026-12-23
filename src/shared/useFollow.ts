import { useCallback, useEffect, useRef, useState } from "react";

const NEAR = 80;

/** Keeps a growing conversation at its end, unless the reader scrolled away from it or is writing in it. */
export function useFollow() {
  const box = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [away, setAway] = useState(false);
  const toEnd = useCallback(() => {
    following.current = true;
    setAway(false);
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, []);
  useEffect(() => {
    const el = box.current;
    const inner = content.current;
    if (!el || !inner) return;
    const grown = new ResizeObserver(() => {
      const writing = inner.querySelector(":is(input, textarea):focus") !== null;
      if (following.current && !writing) el.scrollTop = el.scrollHeight;
    });
    grown.observe(inner);
    const scrolled = () => {
      following.current = el.scrollHeight - el.scrollTop - el.clientHeight < NEAR;
      setAway(!following.current);
    };
    el.addEventListener("scroll", scrolled, { passive: true });
    return () => {
      grown.disconnect();
      el.removeEventListener("scroll", scrolled);
    };
  }, []);
  return { box, content, away, toEnd };
}
