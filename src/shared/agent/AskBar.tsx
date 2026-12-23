import { useState } from "react";
import { api } from "../ipc";
import type { ToolCard } from "../types";

/** The options of an `Ask` card, one per line in `detail`. */
const askOptions = (card: ToolCard): string[] => (card.detail ? card.detail.split("\n").filter(Boolean) : []);

/** What the user answered, from the finished card's output. */
export const askAnswer = (card: ToolCard): string | null => card.output?.replace(/^用户的回答：/, "") ?? null;

/**
 * A question from the assistant or the agent (`Ask`): pick an option, several when allowed, or
 * write an answer of your own. The reply goes on from there.
 */
export function AskBar({ card, who = "Glimpse" }: { card: ToolCard; who?: string }) {
  const options = askOptions(card);
  const multi = card.note === "可多选";
  const [picked, setPicked] = useState<string[]>([]);
  const [own, setOwn] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  const send = (text: string) => {
    if (!text.trim() || busy) return;
    setBusy(true);
    setErr("");
    api.replyAgentQuestion(card.id, text).catch((e) => {
      setErr(String(e));
      setBusy(false);
    });
  };
  const combined = () => [picked.join("、"), own.trim()].filter(Boolean).join("；");

  return (
    <div className="agent-ask ui-pop">
      <div className="text-caption text-[var(--text-muted)]">{who} 想问你{multi ? " · 可多选" : ""}</div>
      <div className="mt-0.5 text-body font-medium leading-snug text-[var(--text-primary)]">{card.summary}</div>
      {options.length > 0 && (
        <div className="mt-2 space-y-1">
          {options.map((o, i) => {
            const on = picked.includes(o);
            return (
              <button
                key={o}
                type="button"
                disabled={busy}
                onClick={() => (multi ? setPicked((p) => (on ? p.filter((x) => x !== o) : [...p, o])) : send(o))}
                className={`w-full flex items-start gap-2 px-2.5 py-1.5 rounded-lg border text-left text-ui leading-snug cursor-pointer disabled:opacity-60 ${
                  on
                    ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--text-primary)]"
                    : "border-[var(--border-hairline)] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)]"
                }`}
              >
                <span className="shrink-0 font-mono-num text-caption text-[var(--text-muted)] pt-px">{i + 1}</span>
                <span className="min-w-0">{o}</span>
              </button>
            );
          })}
        </div>
      )}
      <form
        className="mt-2 flex items-center gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          send(multi ? combined() : own);
        }}
      >
        <input
          aria-label="自己写回答"
          value={own}
          disabled={busy}
          onChange={(e) => setOwn(e.target.value)}
          placeholder={options.length > 0 ? "都不合适？自己写" : "写下你的回答"}
          className="ui-input flex-1 min-w-0"
        />
        <button
          type="submit"
          disabled={busy || !(multi ? combined() : own.trim())}
          data-tone="primary"
          className="ui-pill"
        >
          {multi ? "确定" : "回答"}
        </button>
      </form>
      {err && <p className="mt-1 text-caption text-[var(--danger)]">{err}</p>}
    </div>
  );
}
