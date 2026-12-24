import { useEffect, useMemo, useState } from "react";
import { usdToCny } from "../../shared/currency";
import { SOURCE_LABEL } from "../../shared/format";
import { api } from "../../shared/ipc";
import type { LedgerHeatmap, LedgerPoint, LedgerStatistics, LedgerTally, LedgerWeekdayHeatmap } from "../../shared/types";
import { Choice } from "../../shared/menu";
import { useTween } from "../../shared/useTween";
import { FilterChip, Shares } from "./parts";
import {
  compact,
  dayStartSec,
  HEAT,
  heatLevel,
  INK,
  integer,
  KIND_LABEL,
  KIND_ORDER,
  kindColor,
  modelName,
  numStyle,
  tokensOfKinds,
  type TokenKindKey,
} from "./theme";

export const RANGES = [
  { id: "today", label: "今天", days: 1, step: 3600 },
  { id: "7d", label: "7 天", days: 7, step: 86400 },
  { id: "30d", label: "30 天", days: 30, step: 86400 },
  { id: "90d", label: "90 天", days: 90, step: 86400 },
] as const;
export type RangeId = (typeof RANGES)[number]["id"];

const WEEKDAYS = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

const pad2 = (n: number) => String(n).padStart(2, "0");

function formatBucket(start: number, step: number): string {
  const d = new Date(start * 1000);
  return step < 86400 ? `${pad2(d.getHours())}:00` : `${pad2(d.getMonth() + 1)}/${pad2(d.getDate())}`;
}

const cacheRate = ({ kinds: k }: LedgerTally) => {
  const read = k.input + k.cache_write + k.cache_read;
  return read > 0 ? (k.cache_read / read) * 100 : 0;
};

/** What the chart can show, one at a time. Tokens are split by kind; the rest is one figure a bar. */
interface Measure {
  id: "tokens" | "cost" | "calls" | "cache" | "output";
  label: string;
  kinds?: readonly TokenKindKey[];
  of: (t: LedgerTally) => number;
  say: (n: number) => string;
}

const sumOf = (kinds: readonly TokenKindKey[]) => (t: LedgerTally) => kinds.reduce((sum, k) => sum + t.kinds[k], 0);
const SAID: readonly TokenKindKey[] = ["reasoning", "output"];

const MEASURES: readonly Measure[] = [
  { id: "tokens", label: "Token", kinds: KIND_ORDER, of: sumOf(KIND_ORDER), say: compact },
  { id: "cost", label: "预估花费", of: (t) => t.cost_micros, say: (n) => `$${(n / 1e6).toFixed(n < 1e6 ? 3 : 2)}` },
  { id: "calls", label: "模型调用", of: (t) => t.calls, say: integer },
  { id: "cache", label: "缓存命中", of: cacheRate, say: (n) => `${n.toFixed(n === 0 || n === 100 ? 0 : 1)}%` },
  { id: "output", label: "输出与推理", kinds: SAID, of: sumOf(SAID), say: compact },
];

/** One of the figures over the chart. It is also what picks the chart. */
function Figure({ measure, total, note, alert, on, onPick }: { measure: Measure; total?: LedgerTally; note?: string; alert?: string; on: boolean; onPick: () => void }) {
  const shown = useTween(total ? measure.of(total) : 0);
  const priced = !total || measure.id !== "cost" || total.calls > total.unpriced_calls;
  return (
    <button type="button" aria-pressed={on} onClick={onPick} className="figure">
      <span className="figure-name">{measure.label}</span>
      <span className="figure-value" style={numStyle}>
        {total && priced ? measure.say(shown) : "—"}
      </span>
      <span className="block truncate text-caption" style={{ ...numStyle, color: alert ? INK.warning : INK.tertiary }}>
        {alert ?? note ?? "\u00a0"}
      </span>
    </button>
  );
}

/** Bars over time; they grow and shrink from one look to the next. */
function Bars({ buckets, step, measure }: { buckets: { start: number; tally: LedgerTally | null }[]; step: number; measure: Measure }) {
  const [hover, setHover] = useState<number | null>(null);
  const values = buckets.map((b) => (b.tally ? measure.of(b.tally) : 0));
  const top = measure.id === "cache" ? 100 : Math.max(measure.id === "calls" ? 2 : 1, ...values);
  const every = Math.max(1, Math.ceil(buckets.length / 10));
  const shown = hover === null ? null : buckets[hover];
  return (
    <div>
      <div role="img" aria-label={`${measure.label}，按${step < 86400 ? "小时" : "天"}`} className="bars" onMouseLeave={() => setHover(null)}>
        {[1, 0.5, 0].map((f) => (
          <span key={f} className="bars-line" style={{ bottom: `${f * 100}%` }}>
            <span style={numStyle}>{f === 0 ? "0" : measure.say(top * f)}</span>
          </span>
        ))}
        {buckets.map((b, i) => (
          <span key={i} data-dim={hover !== null && hover !== i} onMouseEnter={() => setHover(i)} className="bars-slot">
            <span className="bars-bar" style={{ height: `${(values[i] / top) * 100}%` }}>
              {measure.kinds ? (
                measure.kinds.map((k) => <span key={k} style={{ flexGrow: b.tally?.kinds[k] ?? 0, background: kindColor(k) }} hidden={!b.tally?.kinds[k]} />)
              ) : (
                <span style={{ flexGrow: 1, background: INK.accent }} />
              )}
            </span>
            {i % every === 0 && (
              <span className="bars-when" style={numStyle}>
                {formatBucket(b.start, step)}
              </span>
            )}
          </span>
        ))}
        {shown && (
          <div className="chart-tip top-1" style={{ left: `clamp(0px, ${((hover! + 0.5) / buckets.length) * 100}% - 100px, 100% - 200px)` }}>
            <span className="text-caption" style={{ ...numStyle, color: INK.secondary }}>
              {formatBucket(shown.start, step)}
            </span>
            {shown.tally ? (
              <>
                <span className="font-semibold" style={numStyle}>
                  {measure.say(measure.of(shown.tally))}
                  {measure.id !== "calls" && ` · ${shown.tally.calls} 次`}
                </span>
                {measure.kinds?.map(
                  (k) =>
                    shown.tally!.kinds[k] > 0 && (
                      <span key={k} className="flex items-center gap-1.5 text-caption">
                        <span className="kind-mark" style={{ background: kindColor(k) }} />
                        <span className="flex-1" style={{ color: INK.secondary }}>
                          {KIND_LABEL[k]}
                        </span>
                        <span style={numStyle}>{integer(shown.tally!.kinds[k])}</span>
                      </span>
                    )
                )}
              </>
            ) : (
              <span style={{ color: INK.tertiary }}>没有调用</span>
            )}
          </div>
        )}
      </div>
      <div className="mt-9 flex flex-wrap items-center gap-x-4 gap-y-1 min-h-[18px] text-caption" style={{ color: INK.secondary }}>
        {measure.kinds?.map((k) => (
          <span key={k} className="inline-flex items-center gap-1.5">
            <span className="kind-mark" style={{ background: kindColor(k) }} />
            {KIND_LABEL[k]}
          </span>
        ))}
      </div>
    </div>
  );
}

const HEAT_MODES = [
  { id: "days", label: "按天" },
  { id: "hours", label: "按小时" },
] as const;

/** When it was busy: day by day, or by weekday and hour. */
function Activity({ heatmap, weekday }: { heatmap: LedgerHeatmap | null; weekday: LedgerWeekdayHeatmap | null }) {
  const [mode, setMode] = useState<"days" | "hours">("days");
  const [pointed, setPointed] = useState("");
  const days = useMemo(() => {
    const totals = (heatmap?.cells ?? []).map((row) => row.reduce((a, b) => a + b, 0));
    const active = totals.filter((v) => v > 0).length;
    // Today may still be empty without ending the streak.
    let end = totals.length - 1;
    if (totals[end] === 0) end--;
    let streak = 0;
    while (end - streak >= 0 && totals[end - streak] > 0) streak++;
    return { totals, active, streak, peak: Math.max(0, ...totals), mean: active ? totals.reduce((a, b) => a + b, 0) / active : 0 };
  }, [heatmap]);
  const dateOf = (i: number) => {
    const d = new Date(`${heatmap!.first_day}T00:00:00`);
    d.setDate(d.getDate() + i);
    return `${d.getMonth() + 1}/${d.getDate()}`;
  };
  const facts = `${days.totals.length} 天里用了 ${days.active} 天 · 连着 ${days.streak} 天 · 日均 ${compact(days.mean)} · 最多 ${compact(days.peak)}`;
  return (
    <section aria-label="活跃" className="ui-panel chart-card">
      <header className="mb-3 flex items-center gap-3">
        <h2 className="text-title font-semibold">活跃</h2>
        <span className="min-w-0 flex-1 truncate text-ui" style={{ ...numStyle, color: INK.tertiary }}>
          {pointed || facts}
        </span>
        <Choice
          label="活跃怎么排"
          value={mode}
          options={HEAT_MODES}
          onChange={(next) => {
            setMode(next);
            setPointed("");
          }}
        />
      </header>
      <div key={mode} onMouseLeave={() => setPointed("")} className="fade-in">
        {mode === "days" ? (
          <div className="grid gap-1" style={{ gridTemplateColumns: `repeat(${Math.max(1, days.totals.length)}, minmax(0, 1fr))` }}>
            {days.totals.map((v, i) => (
              <div key={i} title={`${dateOf(i)} · ${integer(v)} token`} onMouseEnter={() => setPointed(`${dateOf(i)} · ${compact(v)} token`)} className="min-w-0">
                <div className="heat h-9" style={{ background: HEAT[heatLevel(v, days.peak)] }} />
                {(days.totals.length <= 10 || i % 5 === 0) && (
                  <div className="mt-1.5 text-center text-micro whitespace-nowrap" style={{ ...numStyle, color: INK.tertiary }}>
                    {dateOf(i)}
                  </div>
                )}
              </div>
            ))}
          </div>
        ) : (
          <div className="grid gap-1" style={{ gridTemplateColumns: "36px repeat(24, minmax(0, 1fr))" }}>
            {WEEKDAYS.map((day, w) => (
              <div key={day} className="contents">
                <div className="flex items-center text-micro" style={{ color: INK.tertiary }}>
                  {day}
                </div>
                {Array.from({ length: 24 }, (_, h) => {
                  const v = weekday?.tokens[w]?.[h] ?? 0;
                  const most = weekday?.cell_models.find((m) => m.weekday === w && m.hour === h);
                  const at = `${day} ${pad2(h)}:00`;
                  return (
                    <div
                      key={h}
                      title={`${at} · ${integer(v)} token`}
                      onMouseEnter={() => setPointed([at, `${compact(v)} token`, most && modelName(most.model)].filter(Boolean).join(" · "))}
                      className="heat h-[18px]"
                      style={{ background: HEAT[heatLevel(v, weekday?.max ?? 0)] }}
                    />
                  );
                })}
              </div>
            ))}
            <div />
            {Array.from({ length: 24 }, (_, h) => (
              <div key={h} className="text-center text-micro" style={{ ...numStyle, color: INK.tertiary }}>
                {h % 3 === 0 ? h : ""}
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}

export function UsageDashboard({ range, source, onSource }: { range: RangeId; source: string; onSource: (source: string) => void }) {
  const [model, setModel] = useState("");
  const [measureId, setMeasureId] = useState<Measure["id"]>("tokens");
  const [stats, setStats] = useState<LedgerStatistics | null>(null);
  const [heatmap, setHeatmap] = useState<LedgerHeatmap | null>(null);
  const [weekday, setWeekday] = useState<LedgerWeekdayHeatmap | null>(null);
  const [note, setNote] = useState("");

  const spec = RANGES.find((r) => r.id === range)!;
  const win = useMemo(() => {
    const from = dayStartSec(spec.days - 1);
    const to = spec.step < 86400 ? from + 86400 : Math.floor(Date.now() / 1000) + 1;
    return { from, to };
  }, [spec]);

  useEffect(() => {
    let live = true;
    const load = () => {
      Promise.all([
        api.ledgerStatistics({ from: win.from, to: win.to, step: spec.step, source: source || null, model: model || null }),
        api.ledgerHeatmap(Math.min(31, Math.max(7, spec.days))),
        api.ledgerWeekdayHeatmap(win.from, win.to, source || null),
      ])
        .then(([s, h, w]) => {
          if (!live) return;
          setStats(s);
          setHeatmap(h);
          setWeekday(w);
          setNote("");
        })
        .catch((e) => live && setNote(String(e)));
    };
    load();
    const timer = window.setInterval(load, 60_000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [win, spec.step, spec.days, source, model]);

  const buckets = useMemo(() => {
    const map = new Map<number, LedgerPoint>((stats?.points ?? []).map((p) => [p.start, p]));
    const out: { start: number; tally: LedgerTally | null }[] = [];
    for (let s = win.from; s < win.to; s += spec.step) out.push({ start: s, tally: map.get(s) ?? null });
    return out;
  }, [stats, win, spec.step]);

  const total = stats?.total;
  const k = total?.kinds;
  const said = k ? k.output + k.reasoning : 0;
  const notes: Record<Measure["id"], string | undefined> = {
    tokens: k && `读进 ${compact(tokensOfKinds(k) - said)}`,
    cost: total && total.cost_micros > 0 ? `≈ ¥${((total.cost_micros / 1e6) * usdToCny()).toFixed(2)}` : undefined,
    calls: total && total.calls > 0 ? "都有单价" : undefined,
    cache: k && `命中 ${compact(k.cache_read)} · 新写 ${compact(k.cache_write)}`,
    output: said > 0 ? `推理占 ${Math.round((k!.reasoning / said) * 100)}%` : undefined,
  };
  const unpriced = total?.unpriced_calls ?? 0;
  const alerts: Partial<Record<Measure["id"], string>> = {
    cost: unpriced > 0 && total!.calls === unpriced ? "单价在设置里填" : undefined,
    calls: unpriced > 0 ? `${unpriced} 次没有单价` : undefined,
  };
  const measure = MEASURES.find((m) => m.id === measureId)!;

  return (
    <div className="space-y-2">
      {(source || model) && (
        <div className="flex flex-wrap items-center gap-1.5 pb-1">
          {source && <FilterChip label={SOURCE_LABEL[source]} onClear={() => onSource("")} />}
          {model && <FilterChip label={modelName(model)} onClear={() => setModel("")} />}
        </div>
      )}
      {note && <p className="px-2 py-1 text-ui text-[var(--danger)]">{note}</p>}

      <section aria-label="用量" className="ui-panel chart-card">
        <div role="group" aria-label="看哪个数" className="figures">
          {MEASURES.map((m) => (
            <Figure key={m.id} measure={m} total={total} note={notes[m.id]} alert={alerts[m.id]} on={m.id === measureId} onPick={() => setMeasureId(m.id)} />
          ))}
        </div>
        <Bars buckets={buckets} step={spec.step} measure={measure} />
      </section>

      <div className="grid gap-2 md:grid-cols-2 items-start">
        <section aria-label="模型" className="ui-panel chart-card">
          <h2 className="mb-2 text-title font-semibold">模型</h2>
          <Shares rows={stats?.by_model ?? []} name={modelName} picked={model} onPick={(m) => setModel(model === m ? "" : m)} />
        </section>
        <section aria-label="用途" className="ui-panel chart-card">
          <h2 className="mb-2 text-title font-semibold">用途</h2>
          <Shares rows={stats?.by_source ?? []} name={(id) => SOURCE_LABEL[id] ?? id} picked={source} onPick={(id) => onSource(source === id ? "" : id)} />
        </section>
      </div>

      <Activity heatmap={heatmap} weekday={weekday} />
    </div>
  );
}
