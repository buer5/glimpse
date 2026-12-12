import { useCallback, useEffect, useRef, useState } from "react";

/** Which item was just copied. The tick goes away `ms` after the last copy, so copying again keeps it up. */
export function useCopyFeedback<T = true>(ms = 2500) {
  const [copied, setCopied] = useState<T | null>(null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const markCopied = useCallback(
    (key: T) => {
      window.clearTimeout(timer.current);
      setCopied(() => key);
      timer.current = window.setTimeout(() => setCopied(null), ms);
    },
    [ms]
  );
  return [copied, markCopied] as const;
}
