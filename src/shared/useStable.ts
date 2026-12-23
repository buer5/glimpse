import { useRef } from "react";

type Functions = Record<string, (...args: never[]) => unknown>;

/** The same object at every render, whose functions always run the latest ones given. For handing to memoized parts. */
export function useStable<T extends Functions>(functions: T): T {
  const latest = useRef(functions);
  latest.current = functions;
  const stable = useRef<T>(null);
  stable.current ??= Object.fromEntries(
    Object.keys(functions).map((name) => [name, (...args: never[]) => latest.current[name](...args)])
  ) as T;
  return stable.current;
}
