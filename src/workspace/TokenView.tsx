import { useEffect, useMemo, useState } from "react";
import { usdToCny } from "../shared/currency";
import { formatM, SOURCE_LABEL } from "../shared/format";
import { api } from "../shared/ipc";
import type { LedgerStatistics, LedgerTally } from "../shared/types";

const RANGES = [
  { id: "today", label: "今天", days: 1, step: 3600 },
  { id: "week", label: "7 天", days: 7, step: 86400 },
  { id: "month", label: "30 天", days: 30, step: 86400 },
] as const;
type RangeId = (typeof RANGES)[number]["id"];

const tokensOf = (t: LedgerTally) => t.kinds.input + t.kinds.cache_write + t.kinds.cache_read + t.kinds.reasoning + t.kinds.output;

function money(t: LedgerTally): string {
  if (t.calls - t.unpriced_calls <= 0) return "—";
  const usd = t.cost_micros / 1e6;
  return `$${usd.toFixed(usd < 1 ? 4 : 2)}`;
}

function bucketLabel(start: number, step: number): string {
  const d = new Date(start * 1000);
  return step < 86400
    ? `${String(d.getHours()).padStart(2, "0")}:00`
    : `${String(d.getMonth() + 1).padStart(2, "0")}/${String(d.getDate()).padStart(2, "0")}`;
}

function Stat({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <div className="flex-1 min-w-0 px-5 py-4 first:pl-0">
      <div className="text-[12px] text-[var(--text-muted)]">{label}</div>
      <div className="mt-1 text-[22px] font-medium font-mono-num tracking-tight">{value}</div>
      {note && <div className="mt-0.5 text-[11.5px] text-[var(--text-muted)] font-mono-num">{note}</div>}
    </div>
  );
}

function Bars({ buckets, step }: { buckets: { start: number; tally: LedgerTally | null }[]; step: number }) {
  const [hover, setHover] = useState<number | null>(null);
  const max = Math.max(1, ...buckets.map((b) => (b.tally ? tokensOf(b.tally) : 0)));
  const H = 180;
  const n = buckets.length;
  const labelEvery = n > 12 ? Math.ceil(n / 8) : 1;
  const shown = hover === null ? null : buckets[hover];
  return (
    <div className="relative">
      <svg viewBox={`0 0 ${n * 24} ${H + 22}`} preserveAspectRatio="none" className="w-full h-[202px] block" role="img" aria-label="Token 用量分布">
        {[0.5, 1].map((f) => (
          <line key={f} x1={0} x2={n * 24} y1={H - H * f + 0.5} y2={H - H * f + 0.5} stroke="var(--border-hairline)" strokeWidth={1} vectorEffect="non-scaling-stroke" />
        ))}
        <line x1={0} x2={n * 24} y1={H + 0.5} y2={H + 0.5} stroke="var(--border-hairline)" strokeWidth={1} vectorEffect="non-scaling-stroke" />
        {buckets.map((b, i) => {
          const v = b.tally ? tokensOf(b.tally) : 0;
          const h = v === 0 ? 0 : Math.max(2, (v / max) * (H - 4));
          return (
            <g key={b.start} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
              <rect x={i * 24} y={0} width={24} height={H} fill="transparent" />
              {h > 0 && (
                <path
                  d={`M${i * 24 + 3},${H} v${-(h - 3)} q0,-3 3,-3 h12 q3,0 3,3 v${h - 3} z`}
                  fill="var(--accent)"
                  opacity={hover === null || hover === i ? 1 : 0.45}
                />
              )}
            </g>
          );
        })}
      </svg>
      <div className="flex text-[10.5px] text-[var(--text-muted)] font-mono-num -mt-[18px] pointer-events-none">
        {buckets.map((b, i) => (
          <span key={b.start} className="flex-1 text-center">
            {i % labelEvery === 0 ? bucketLabel(b.start, step) : ""}
          </span>
        ))}
      </div>
      {shown && (
        <div
          className="absolute top-0 -translate-x-1/2 px-2.5 py-1.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] backdrop-blur text-[11.5px] pointer-events-none whitespace-nowrap shadow-sm"
          style={{ left: `${((hover! + 0.5) / n) * 100}%` }}
        >
          <div className="text-[var(--text-muted)] font-mono-num">{bucketLabel(shown.start, step)}</div>
          <div className="font-mono-num">
            {shown.tally ? `${formatM(tokensOf(shown.tally))} · ${shown.tally.calls} 次 · ${money(shown.tally)}` : "没有调用"}
          </div>
        </div>
      )}
    </div>
  );
}

function Breakdown({ title, rows, label }: { title: string; rows: [string, LedgerTally][]; label: (k: string) => string }) {
  return (
    <section className="flex-1 min-w-0">
      <h2 className="text-[13px] font-medium mb-2">{title}</h2>
      {rows.length === 0 ? (
        <p className="text-[12px] text-[var(--text-muted)]">这段时间没有调用</p>
      ) : (
        <table className="w-full text-[12.5px]">
          <thead>
            <tr className="text-[11.5px] text-[var(--text-muted)] text-left">
              <th className="font-normal pb-1.5">名称</th>
              <th className="font-normal pb-1.5 text-right">调用</th>
              <th className="font-normal pb-1.5 text-right">Token</th>
              <th className="font-normal pb-1.5 text-right">花费</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(([k, t]) => (
              <tr key={k} className="border-t border-[var(--border-hairline)]">
                <td className="py-1.5 pr-2 truncate max-w-[220px]">{label(k)}</td>
                <td className="py-1.5 text-right font-mono-num">{t.calls}</td>
                <td className="py-1.5 text-right font-mono-num">{formatM(tokensOf(t))}</td>
                <td className="py-1.5 text-right font-mono-num">{money(t)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

/** Token usage over a day, a week or a month, from the local ledger. */
export function TokenView() {
  const [range, setRange] = useState<RangeId>("today");
  const [source, setSource] = useState<string>("");
  const [stats, setStats] = useState<LedgerStatistics | null>(null);
  const [note, setNote] = useState("");
  const spec = RANGES.find((r) => r.id === range)!;

  const window_ = useMemo(() => {
    const midnight = new Date();
    midnight.setHours(0, 0, 0, 0);
    midnight.setDate(midnight.getDate() - (spec.days - 1));
    const from = Math.floor(midnight.getTime() / 1000);
    const to = spec.step < 86400 ? from + 86400 : Math.floor(Date.now() / 1000) + 1;
    return { from, to };
  }, [spec]);

  useEffect(() => {
    let live = true;
    const load = () =>
      api
        .ledgerStatistics({ from: window_.from, to: window_.to, step: spec.step, source: source || null })
        .then((s) => live && setStats(s))
        .catch((e) => live && setNote(String(e)));
    load();
    const timer = window.setInterval(load, 60_000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [window_, spec.step, source]);

  const buckets = useMemo(() => {
    const byStart = new Map((stats?.points ?? []).map((p) => [p.start, p]));
    const out: { start: number; tally: LedgerTally | null }[] = [];
    for (let s = window_.from; s < window_.to; s += spec.step) out.push({ start: s, tally: byStart.get(s) ?? null });
    return out;
  }, [stats, window_, spec.step]);

  const total = stats?.total;
  const k = total?.kinds;
  const hit = k ? Math.round((k.cache_read / Math.max(1, k.input + k.cache_write + k.cache_read)) * 100) : 0;
  const usd = total ? total.cost_micros / 1e6 : 0;

  return (
    <div className="max-w-[1080px] mx-auto px-8 py-6 space-y-6">
      <header className="flex items-center gap-3">
        <h1 className="text-[18px] font-semibold tracking-tight flex-1">Token</h1>
        <select
          aria-label="用途"
          value={source}
          onChange={(e) => setSource(e.target.value)}
          className="ui-input !w-auto !h-8 text-[12.5px]"
        >
          <option value="">全部用途</option>
          {Object.entries(SOURCE_LABEL).map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
        <div className="flex rounded-md border border-[var(--border-hairline)] p-0.5">
          {RANGES.map((r) => (
            <button
              key={r.id}
              type="button"
              onClick={() => setRange(r.id)}
              className={`h-7 px-3 rounded text-[12.5px] cursor-pointer ${
                range === r.id ? "bg-[var(--bg-subtle)] text-[var(--text-primary)] font-medium" : "text-[var(--text-secondary)]"
              }`}
            >
              {r.label}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={() =>
            api
              .exportLedgerCsv()
              .then((p) => p && setNote(`已导出到 ${p}`))
              .catch((e) => setNote(String(e)))
          }
          className="h-8 px-3 win-btn text-[12.5px] cursor-pointer"
        >
          导出 CSV
        </button>
      </header>

      <div className="flex divide-x divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
        <Stat label="Token" value={total ? formatM(tokensOf(total)) : "—"} note={k ? `输出 ${formatM(k.output)} · 推理 ${formatM(k.reasoning)}` : undefined} />
        <Stat
          label="花费"
          value={total && total.calls - total.unpriced_calls > 0 ? `$${usd.toFixed(usd < 1 ? 4 : 2)}` : "—"}
          note={total && total.calls - total.unpriced_calls > 0 ? `约 ¥${(usd * usdToCny()).toFixed(2)}${total.unpriced_calls ? ` · ${total.unpriced_calls} 次未定价` : ""}` : "在设置里填上模型单价"}
        />
        <Stat label="调用" value={total ? String(total.calls) : "—"} />
        <Stat label="缓存命中率" value={k ? `${hit}%` : "—"} note={k ? `命中 ${formatM(k.cache_read)} · 新输入 ${formatM(k.input)}` : undefined} />
      </div>

      <section>
        <h2 className="text-[13px] font-medium mb-3">{spec.step < 86400 ? "按小时" : "按天"}</h2>
        <Bars buckets={buckets} step={spec.step} />
      </section>

      <div className="flex gap-10">
        <Breakdown title="按模型" rows={stats?.by_model ?? []} label={(m) => m} />
        <Breakdown title="按用途" rows={stats?.by_source ?? []} label={(s) => SOURCE_LABEL[s] ?? s} />
      </div>

      {note && <p className="text-[12px] text-[var(--text-muted)]">{note}</p>}
    </div>
  );
}
