import type { ReactNode } from "react";
import { CloseIcon } from "../../shared/icons";
import type { LedgerTally } from "../../shared/types";
import { compact, modelName, moneyShort, numStyle, seriesColors, tokensOfKinds, type HudTheme } from "./theme";

/** What the figures are narrowed down to; a click widens them again. */
export function FilterChip({ label, onClear }: { label: string; onClear: () => void }) {
  return (
    <button type="button" title="看全部" data-active="true" onClick={onClear} className="ui-pick">
      只看{label}
      <CloseIcon className="w-3.5 h-3.5" />
    </button>
  );
}

/** Calls, tokens and money by model or by use. With `onPick`, a click on a row narrows the page down to it. */
export function Breakdown({
  theme,
  title,
  rows,
  name,
  onPick,
}: {
  theme: HudTheme;
  title: string;
  rows: [string, LedgerTally][];
  name: (id: string) => ReactNode;
  onPick?: (id: string) => void;
}) {
  if (rows.length === 0)
    return (
      <p className="text-ui" style={{ color: theme.tertiary }}>
        这段时间没有调用
      </p>
    );
  return (
    <table className="w-full self-start text-ui">
      <thead>
        <tr style={{ color: theme.tertiary }} className="text-left">
          <th className="font-normal pb-1.5">{title}</th>
          <th className="font-normal pb-1.5 text-right">调用</th>
          <th className="font-normal pb-1.5 text-right">Token</th>
          <th className="font-normal pb-1.5 text-right">花费</th>
        </tr>
      </thead>
      <tbody>
        {rows.map(([id, t]) => (
          <tr
            key={id}
            onClick={onPick && (() => onPick(id))}
            className={onPick && "cursor-pointer"}
            style={{ borderTop: `1px solid ${theme.divider}` }}
          >
            <td className="py-1.5 pr-2 truncate max-w-[200px]">{name(id)}</td>
            <td className="py-1.5 text-right" style={numStyle}>
              {t.calls}
            </td>
            <td className="py-1.5 text-right" style={numStyle}>
              {compact(tokensOfKinds(t.kinds))}
            </td>
            <td className="py-1.5 text-right" style={numStyle}>
              {moneyShort(t.cost_micros, t.unpriced_calls, t.calls)}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** `Breakdown` by model, each with its colour in the charts. */
export function ModelBreakdown({ theme, rows, onPick }: { theme: HudTheme; rows: [string, LedgerTally][]; onPick?: (model: string) => void }) {
  const colors = seriesColors(rows.map(([m]) => m));
  return (
    <Breakdown
      theme={theme}
      title="模型"
      rows={rows}
      name={(m) => (
        <>
          <span className="inline-block w-2 h-2 rounded-full mr-1.5" style={{ background: colors.get(m) }} />
          {modelName(m)}
        </>
      )}
      onPick={onPick}
    />
  );
}
