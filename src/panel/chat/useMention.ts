import { useEffect, useState, type RefObject } from "react";
import { api } from "../../shared/ipc";

const WAIT_MS = 120;
const SHOWN = 12;

/** Whether a path being typed starts outside the workspace. */
export const isElsewhere = (query: string) => /^(~|\/|[a-zA-Z]:)/.test(query);

/** The file named after an `@` in the draft: what matches so far, and putting one in. */
export function useMention({
  input,
  draft,
  setDraft,
}: {
  input: RefObject<HTMLTextAreaElement | null>;
  draft: string;
  setDraft: (text: string) => void;
}) {
  /** Where the `@` stands, and what follows it. */
  const [at, setAt] = useState<{ start: number; query: string } | null>(null);
  /** `null` until the first answer is there. */
  const [hits, setHits] = useState<string[] | null>(null);
  const query = at?.query ?? null;

  useEffect(() => {
    if (query === null) {
      setHits(null);
      return;
    }
    const id = window.setTimeout(() => {
      api
        .listWorkspaceFiles(query)
        .then((found) => setHits(found.slice(0, SHOWN)))
        .catch(() => setHits([]));
    }, WAIT_MS);
    return () => window.clearTimeout(id);
  }, [query]);

  /** Looks for an `@…` right before the caret. */
  const look = (value: string, caret: number) => {
    const m = /(?:^|\s)@([^\s@"]*)$/.exec(value.slice(0, caret));
    setAt(m && { start: caret - m[1].length - 1, query: m[1] });
  };

  const pick = (path: string) => {
    const el = input.current!;
    const { start } = at!;
    const spaced = /\s/.test(path);
    // A folder goes on to what is in it; a file is the end of it.
    const folder = path.endsWith("/") && !spaced;
    const token = folder ? `@${path}` : spaced ? `@"${path}" ` : `@${path} `;
    setDraft(draft.slice(0, start) + token + draft.slice(el.selectionStart));
    setAt(folder ? { start, query: path } : null);
    const caret = start + token.length;
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(caret, caret);
    });
  };

  return { query, hits, look, pick, close: () => setAt(null) };
}
