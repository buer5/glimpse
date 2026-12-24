import { CloseIcon } from "../../shared/icons";
import type { LedgerTally } from "../../shared/types";
import { compact, INK, moneyShort, numStyle, tokensOfKinds } from "./theme";

/** What the figures are narrowed down to; a click widens them again. */
export function FilterChip({ label, onClear }: { label: string; onClear: () => void }) {
  return (
    <button type="button" title="看全部" data-active="true" onClick={onClear} className="ui-pick">
      只看{label}
      <CloseIcon className="w-3.5 h-3.5" />
    </button>
  );
}

/** Who used how much, the most first. With `onPick`, a click narrows the page down to one of them, or widens it again. */
export function Shares({
  rows,
  name,
  picked,
  onPick,
}: {
  rows: [string, LedgerTally][];
  name: (id: string) => string;
  picked?: string;
  onPick?: (id: string) => void;
}) {
  if (rows.length === 0) return <p className="py-1 text-[var(--text-muted)]">这段时间没有调用</p>;
  const total = rows.reduce((sum, [, t]) => sum + tokensOfKinds(t.kinds), 0);
  return (
    <ul className="-mx-row">
      {rows.map(([id, t]) => {
        const tokens = tokensOfKinds(t.kinds);
        const part = total > 0 ? (tokens / total) * 100 : 0;
        const body = (
          <>
            <span className="flex items-baseline gap-3">
              <span className="min-w-0 flex-1 truncate">{name(id)}</span>
              <span className="shrink-0 text-ui" style={{ ...numStyle, color: INK.tertiary }}>
                {t.calls} 次 · {moneyShort(t.cost_micros, t.unpriced_calls, t.calls)}
              </span>
              <span className="shrink-0 w-14 text-right font-semibold" style={numStyle}>
                {compact(tokens)}
              </span>
            </span>
            <span className="ui-meter mt-2 block" title={`${part.toFixed(1)}%`}>
              <span style={{ width: `${part}%` }} />
            </span>
          </>
        );
        return (
          <li key={id}>
            {onPick ? (
              <button
                type="button"
                aria-pressed={picked === id}
                title={picked === id ? "看全部" : `只看${name(id)}`}
                onClick={() => onPick(id)}
                className="share-row"
              >
                {body}
              </button>
            ) : (
              <div className="share-row">{body}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
}
