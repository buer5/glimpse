import { useEffect, useMemo, useRef, useState } from "react";
import { usdToCny } from "../../shared/currency";
import { SOURCE_LABEL } from "../../shared/format";
import { api } from "../../shared/ipc";
import type {
  LedgerHeatmap,
  LedgerPoint,
  LedgerStatistics,
  LedgerTally,
  LedgerWeekdayHeatmap,
} from "../../shared/types";
import {
  arcPath,
  cardStyle,
  compact,
  dayStartSec,
  heatLevel,
  integer,
  KIND_LABEL,
  KIND_ORDER,
  kindColor,
  moneyShort,
  numStyle,
  raisedCardStyle,
  seriesColor,
  smoothPath,
  tokensOfKinds,
  type HudTheme,
} from "./theme";

const RANGES = [
  { id: "today", label: "今天", days: 1, step: 3600 },
  { id: "7d", label: "7 天", days: 7, step: 86400 },
  { id: "30d", label: "30 天", days: 30, step: 86400 },
  { id: "90d", label: "90 天", days: 90, step: 86400 },
] as const;
type RangeId = (typeof RANGES)[number]["id"];

const WEEKDAYS = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

function formatBucket(start: number, step: number): string {
  const d = new Date(start * 1000);
  return step < 86400
    ? `${String(d.getHours()).padStart(2, "0")}:00`
    : `${String(d.getMonth() + 1).padStart(2, "0")}/${String(d.getDate()).padStart(2, "0")}`;
}

function TrendLine({
  values,
  color,
  id,
}: {
  values: number[];
  color: string;
  id: string;
}) {
  const w = 120;
  const h = 30;
  const pad = 2;
  if (values.length === 0) return <div style={{ height: h }} />;
  const max = Math.max(1, ...values);
  const pts: [number, number][] =
    values.length === 1
      ? [
          [0, h - pad - (values[0] / max) * (h - pad * 2)],
          [w, h - pad - (values[0] / max) * (h - pad * 2)],
        ]
      : values.map((v, i) => [
          (i / (values.length - 1)) * w,
          h - pad - (v / max) * (h - pad * 2),
        ]);
  const line = smoothPath(pts);
  const area = `${line} L${w},${h} L0,${h} Z`;
  return (
    <svg
      viewBox={`0 0 ${w} ${h}`}
      preserveAspectRatio="none"
      className="w-full h-[30px] block"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.22" />
          <stop offset="100%" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>
      <path d={area} fill={`url(#${id})`} />
      <path d={line} fill="none" stroke={color} strokeWidth={1.6} vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

function FigureTile({
  theme,
  label,
  value,
  sub,
  color,
  series,
  id,
}: {
  theme: HudTheme;
  label: string;
  value: string;
  sub?: string;
  color: string;
  series: number[];
  id: string;
}) {
  return (
    <div style={{ ...cardStyle(theme, "12px 14px 8px"), display: "grid", gap: 6 }}>
      <div style={{ fontSize: 12, color: theme.secondary }}>{label}</div>
      <div style={{ ...numStyle, fontSize: 22, fontWeight: 600, letterSpacing: -0.3 }}>{value}</div>
      <div style={{ ...numStyle, fontSize: 11.5, color: theme.tertiary, minHeight: 16 }}>
        {sub ?? "\u00A0"}
      </div>
      <TrendLine values={series} color={color} id={id} />
    </div>
  );
}

/** Stacked bar chart rendered on `<canvas>` (DPR-aware), matching agent-hud-open's UsageChart. */
function UsageChart({
  theme,
  buckets,
  step,
}: {
  theme: HudTheme;
  buckets: { start: number; tally: LedgerTally | null }[];
  step: number;
}) {
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [size, setSize] = useState({ w: 600, h: 220 });
  const [hover, setHover] = useState<number | null>(null);

  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const r = entries[0]?.contentRect;
      if (r && r.width > 0) setSize({ w: Math.round(r.width), h: 220 });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const maxVal = useMemo(
    () => Math.max(1, ...buckets.map((b) => (b.tally ? tokensOfKinds(b.tally.kinds) : 0))),
    [buckets],
  );

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const { w, h } = size;
    const plotBottom = h - 24;
    const plotTop = 10;
    const plotLeft = 44;
    const plotRight = w - 8;
    const plotW = Math.max(10, plotRight - plotLeft);
    const plotH = Math.max(20, plotBottom - plotTop);
    canvas.width = w * dpr;
    canvas.height = h * dpr;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    // Y gridlines
    ctx.font = "11px 'IBM Plex Mono', monospace";
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    for (const frac of [0, 0.5, 1]) {
      const y = Math.round(plotBottom - frac * plotH) + 0.5;
      ctx.strokeStyle = theme.divider;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(plotLeft, y);
      ctx.lineTo(plotRight, y);
      ctx.stroke();
      ctx.fillStyle = theme.tertiary;
      ctx.fillText(frac === 0 ? "0" : compact(maxVal * frac), plotLeft - 6, y);
    }

    const n = Math.max(1, buckets.length);
    const slotW = plotW / n;
    const barW = Math.max(2, Math.min(28, slotW * 0.68));
    const labelEvery = Math.max(1, Math.ceil(n / Math.max(4, Math.floor(plotW / 58))));

    buckets.forEach((b, i) => {
      const cx = plotLeft + (i + 0.5) * slotW;
      if (hover === i) {
        ctx.fillStyle = theme.pick;
        ctx.fillRect(plotLeft + i * slotW, plotTop, slotW, plotH);
      }
      if (b.tally) {
        let curY = plotBottom;
        const alpha = hover === null || hover === i ? 1 : 0.45;
        ctx.globalAlpha = alpha;
        for (const k of KIND_ORDER) {
          const val = b.tally.kinds[k];
          if (val <= 0) continue;
          const bh = (val / maxVal) * plotH;
          ctx.fillStyle = kindColor(theme, k);
          ctx.fillRect(cx - barW / 2, curY - bh, barW, bh);
          curY -= bh;
        }
        ctx.globalAlpha = 1;
      }
      if (i % labelEvery === 0 || i === n - 1) {
        ctx.fillStyle = theme.tertiary;
        ctx.textAlign = "center";
        ctx.textBaseline = "top";
        ctx.fillText(formatBucket(b.start, step), cx, plotBottom + 7);
      }
    });
  }, [buckets, hover, maxVal, size, step, theme]);

  const onMove = (clientX: number) => {
    const el = wrapRef.current;
    if (!el || buckets.length === 0) return;
    const rect = el.getBoundingClientRect();
    const plotLeft = 44;
    const plotRight = rect.width - 8;
    const rel = clientX - rect.left - plotLeft;
    if (rel < 0 || rel > plotRight - plotLeft) {
      setHover(null);
      return;
    }
    const idx = Math.floor((rel / (plotRight - plotLeft)) * buckets.length);
    setHover(Math.max(0, Math.min(buckets.length - 1, idx)));
  };

  const shown = hover !== null ? buckets[hover] : null;
  return (
    <div
      ref={wrapRef}
      className="relative w-full"
      onMouseMove={(e) => onMove(e.clientX)}
      onMouseLeave={() => setHover(null)}
    >
      <canvas ref={canvasRef} style={{ width: "100%", height: size.h, display: "block" }} aria-label="Token 堆叠柱状图" />
      <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11.5px]" style={{ color: theme.secondary }}>
        {KIND_ORDER.map((k) => (
          <span key={k} className="inline-flex items-center gap-1.5">
            <span className="inline-block w-2.5 h-2.5 rounded-[2px]" style={{ background: kindColor(theme, k) }} />
            {KIND_LABEL[k]}
          </span>
        ))}
      </div>
      {shown && (
        <div
          style={{
            ...raisedCardStyle(theme),
            position: "absolute",
            top: 4,
            left: `clamp(8px, ${(hover! / Math.max(1, buckets.length)) * 82}%, calc(100% - 210px))`,
            minWidth: 185,
          }}
        >
          <div style={{ fontSize: 11.5, color: theme.secondary, ...numStyle }}>
            {formatBucket(shown.start, step)}
          </div>
          {shown.tally ? (
            <>
              <div style={{ fontSize: 13, fontWeight: 600, ...numStyle }}>
                {compact(tokensOfKinds(shown.tally.kinds))} tokens · {shown.tally.calls} 次
              </div>
              <div style={{ display: "grid", gap: 2, fontSize: 11.5 }}>
                {KIND_ORDER.map((k) =>
                  shown.tally!.kinds[k] > 0 ? (
                    <div key={k} className="flex justify-between gap-4">
                      <span className="inline-flex items-center gap-1.5" style={{ color: theme.secondary }}>
                        <span className="w-2 h-2 rounded-[2px]" style={{ background: kindColor(theme, k) }} />
                        {KIND_LABEL[k]}
                      </span>
                      <span style={numStyle}>{integer(shown.tally!.kinds[k])}</span>
                    </div>
                  ) : null,
                )}
              </div>
            </>
          ) : (
            <div style={{ fontSize: 12, color: theme.tertiary }}>无调用</div>
          )}
        </div>
      )}
    </div>
  );
}

/** Interactive SVG donut + legend row drill-down, matching agent-hud-open's AgentBreakdown. */
function ModelDonut({
  theme,
  rows,
  selectedModel,
  onSelectModel,
}: {
  theme: HudTheme;
  rows: [string, LedgerTally][];
  selectedModel: string;
  onSelectModel: (model: string) => void;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const total = rows.reduce((s, [, t]) => s + tokensOfKinds(t.kinds), 0);
  const slices = useMemo(() => {
    let angle = 0;
    return rows.slice(0, 6).map(([name, tally]) => {
      const value = tokensOfKinds(tally.kinds);
      const frac = total > 0 ? value / total : 0;
      const start = angle;
      const end = angle + frac * Math.PI * 2;
      angle = end;
      return { name, tally, value, frac, start, end, color: seriesColor(name) };
    });
  }, [rows, total]);

  const active = hoverIdx !== null ? slices[hoverIdx] : null;
  return (
    <div className="stats-donut-layout">
      <svg viewBox="0 0 132 132" className="w-full h-auto block" role="img" aria-label="模型占比环形图">
        {total === 0 ? (
          <circle cx={66} cy={66} r={50} fill="none" stroke={theme.track} strokeWidth={16} />
        ) : (
          slices.map((s, i) => (
            <path
              key={s.name}
              d={arcPath(66, 66, hoverIdx === i ? 61 : 58, 40, s.start, s.end)}
              fill={s.color}
              opacity={
                (selectedModel && selectedModel !== s.name) || (hoverIdx !== null && hoverIdx !== i)
                  ? 0.42
                  : 1
              }
              className="cursor-pointer transition-opacity"
              onMouseEnter={() => setHoverIdx(i)}
              onMouseLeave={() => setHoverIdx(null)}
              onClick={() => onSelectModel(selectedModel === s.name ? "" : s.name)}
            />
          ))
        )}
        <text
          x={66}
          y={62}
          textAnchor="middle"
          fill={theme.text}
          fontSize={16}
          fontWeight={600}
          style={numStyle}
        >
          {active ? `${Math.round(active.frac * 100)}%` : compact(total)}
        </text>
        <text x={66} y={79} textAnchor="middle" fill={theme.secondary} fontSize={10.5}>
          {active ? active.name.slice(0, 12) : "总 Token"}
        </text>
      </svg>

      <div style={{ display: "grid", gap: 6, minWidth: 0 }}>
        {slices.length === 0 ? (
          <div style={{ fontSize: 12, color: theme.tertiary }}>暂无模型数据</div>
        ) : (
          slices.map((s, i) => {
            const on = selectedModel === s.name;
            return (
              <button
                key={s.name}
                type="button"
                onClick={() => onSelectModel(on ? "" : s.name)}
                onMouseEnter={() => setHoverIdx(i)}
                onMouseLeave={() => setHoverIdx(null)}
                className="flex items-center gap-2 text-left rounded px-1.5 py-1 cursor-pointer transition-colors"
                style={{
                  background: on ? theme.selected : hoverIdx === i ? theme.segment : "transparent",
                  color: theme.text,
                  border: 0,
                }}
              >
                <span className="w-2.5 h-2.5 rounded-full shrink-0" style={{ background: s.color }} />
                <span className="truncate flex-1 text-[12px]">{s.name}</span>
                <span className="text-[11.5px]" style={{ color: theme.secondary, ...numStyle }}>
                  {Math.round(s.frac * 100)}%
                </span>
              </button>
            );
          })
        )}
      </div>
    </div>
  );
}

/** Activity heatmap: toggles between daily calendar (DayCalendar + DayFactList) and 7x24 HourGrid. */
function ActivityCard({
  theme,
  heatmap,
  weekday,
}: {
  theme: HudTheme;
  heatmap: LedgerHeatmap | null;
  weekday: LedgerWeekdayHeatmap | null;
}) {
  const [mode, setMode] = useState<"days" | "hours">("days");
  const [hoverInfo, setHoverInfo] = useState<string | null>(null);

  const dayStats = useMemo(() => {
    const cells = heatmap?.cells ?? [];
    const totals = cells.map((row) => row.reduce((a, b) => a + b, 0));
    const maxDay = Math.max(1, ...totals);
    const activeDays = totals.filter((v) => v > 0).length;
    const sum = totals.reduce((a, b) => a + b, 0);
    let streak = 0;
    for (let i = totals.length - 1; i >= 0; i--) {
      if (totals[i] > 0) streak++;
      else if (i < totals.length - 1) break;
    }
    const peak = Math.max(0, ...totals);
    return { totals, maxDay, activeDays, avg: activeDays ? sum / activeDays : 0, streak, peak };
  }, [heatmap]);

  return (
    <section className="stats-panel" style={cardStyle(theme, "12px 14px")}>
      <div className="flex items-center justify-between gap-2 mb-3">
        <div className="flex items-center gap-3">
          <h2 className="text-[13px] font-medium">活跃热力图</h2>
          {hoverInfo && (
            <span className="text-[11.5px]" style={{ color: theme.secondary, ...numStyle }}>
              {hoverInfo}
            </span>
          )}
        </div>
        <div className="inline-flex p-0.5 rounded-md" style={{ background: theme.segment }}>
          {(
            [
              ["days", "按天"],
              ["hours", "按小时"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => {
                setMode(id);
                setHoverInfo(null);
              }}
              className="px-2.5 py-0.5 rounded text-[11.5px] cursor-pointer"
              style={{
                background: mode === id ? theme.selected : "transparent",
                color: mode === id ? theme.text : theme.secondary,
                border: 0,
              }}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {mode === "days" ? (
        <div className="stats-days">
          <div>
            <div
              className="grid gap-1.5"
              style={{ gridTemplateColumns: "repeat(auto-fill, minmax(18px, 1fr))" }}
            >
              {(heatmap?.cells ?? []).map((row, idx) => {
                const v = row.reduce((a, b) => a + b, 0);
                const level = heatLevel(v, dayStats.maxDay);
                const d = new Date(`${heatmap!.first_day}T00:00:00`);
                d.setDate(d.getDate() + idx);
                const dateLabel = `${d.getMonth() + 1}/${d.getDate()}`;
                return (
                  <div
                    key={idx}
                    title={`${dateLabel} · ${integer(v)} tokens`}
                    onMouseEnter={() => setHoverInfo(`${dateLabel} · ${compact(v)} tokens`)}
                    onMouseLeave={() => setHoverInfo(null)}
                    className="aspect-square rounded-[3px] cursor-default"
                    style={{ background: theme.heat[level] }}
                  />
                );
              })}
            </div>
            <div className="mt-2.5 flex items-center gap-1.5 text-[11px]" style={{ color: theme.tertiary }}>
              <span>少</span>
              {theme.heat.map((c, i) => (
                <span key={i} className="w-2.5 h-2.5 rounded-[2px]" style={{ background: c }} />
              ))}
              <span>多</span>
            </div>
          </div>

          <div className="stats-day-facts" style={{ ["--stats-divider" as string]: theme.divider }}>
            {[
              ["活跃天数", `${dayStats.activeDays} / ${heatmap?.cells.length ?? 30}`],
              ["当前连续", `${dayStats.streak} 天`],
              ["活跃日均", compact(dayStats.avg)],
              ["单日峰值", compact(dayStats.peak)],
            ].map(([k, v]) => (
              <div key={k}>
                <div style={{ fontSize: 11, color: theme.tertiary }}>{k}</div>
                <div style={{ ...numStyle, fontSize: 16, fontWeight: 600, marginTop: 2 }}>{v}</div>
              </div>
            ))}
          </div>
        </div>
      ) : (
        <div className="overflow-x-auto">
          <div
            className="grid gap-1 min-w-[540px]"
            style={{ gridTemplateColumns: "36px repeat(24, minmax(0, 1fr))" }}
          >
            <div />
            {Array.from({ length: 24 }, (_, h) => (
              <div
                key={h}
                className="text-[10px] text-center"
                style={{ color: theme.tertiary, ...numStyle }}
              >
                {h % 3 === 0 ? `${h}` : ""}
              </div>
            ))}
            {WEEKDAYS.map((day, w) => (
              <div key={day} className="contents">
                <div className="text-[10.5px] flex items-center" style={{ color: theme.tertiary }}>
                  {day}
                </div>
                {Array.from({ length: 24 }, (_, h) => {
                  const v = weekday?.tokens[w]?.[h] ?? 0;
                  const level = heatLevel(v, weekday?.max ?? 0);
                  return (
                    <div
                      key={`${w}-${h}`}
                      title={`${day} ${String(h).padStart(2, "0")}:00 · ${integer(v)} tokens`}
                      onMouseEnter={() => {
                        const topModel = weekday?.cell_models.find(
                          (m) => m.weekday === w && m.hour === h,
                        );
                        setHoverInfo(
                          `${day} ${String(h).padStart(2, "0")}:00 · ${compact(v)}${topModel ? ` · ${topModel.model}` : ""}`,
                        );
                      }}
                      onMouseLeave={() => setHoverInfo(null)}
                      className="h-[15px] rounded-[2px]"
                      style={{ background: theme.heat[level] }}
                    />
                  );
                })}
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}

export function UsageDashboard({ theme }: { theme: HudTheme }) {
  const [range, setRange] = useState<RangeId>("7d");
  const [source, setSource] = useState("");
  const [model, setModel] = useState("");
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
        api.ledgerStatistics({
          from: win.from,
          to: win.to,
          step: spec.step,
          source: source || null,
          model: model || null,
        }),
        api.ledgerHeatmap(Math.min(31, Math.max(7, spec.days))),
        api.ledgerWeekdayHeatmap(win.from, win.to, source || null),
      ])
        .then(([s, h, w]) => {
          if (!live) return;
          setStats(s);
          setHeatmap(h);
          setWeekday(w);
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
    for (let s = win.from; s < win.to; s += spec.step) {
      out.push({ start: s, tally: map.get(s) ?? null });
    }
    return out;
  }, [stats, win, spec.step]);

  const total = stats?.total;
  const k = total?.kinds;
  const promptTotal = k ? k.input + k.cache_write + k.cache_read : 0;
  const cacheRate = promptTotal > 0 && k ? (k.cache_read / promptTotal) * 100 : 0;
  const usd = total ? total.cost_micros / 1e6 : 0;

  return (
    <div className="stats-scope stats-reveal space-y-3.5">
      {/* FilterBar */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="inline-flex p-0.5 rounded-md" style={{ background: theme.segment }}>
          {RANGES.map((r) => (
            <button
              key={r.id}
              type="button"
              onClick={() => setRange(r.id)}
              className="h-7 px-3 rounded text-[12px] cursor-pointer"
              style={{
                background: range === r.id ? theme.selected : "transparent",
                color: range === r.id ? theme.text : theme.secondary,
                fontWeight: range === r.id ? 600 : 400,
                border: 0,
              }}
            >
              {r.label}
            </button>
          ))}
        </div>

        <select
          aria-label="用途筛选"
          value={source}
          onChange={(e) => setSource(e.target.value)}
          className="h-8 px-2.5 rounded-md text-[12px] cursor-pointer"
          style={{
            background: theme.card,
            color: theme.text,
            border: `1px solid ${theme.border}`,
          }}
        >
          <option value="">全部用途</option>
          {Object.entries(SOURCE_LABEL).map(([val, lbl]) => (
            <option key={val} value={val}>
              {lbl}
            </option>
          ))}
        </select>

        {model && (
          <button
            type="button"
            onClick={() => setModel("")}
            className="h-8 px-2.5 rounded-md text-[12px] cursor-pointer"
            style={{
              background: theme.selected,
              color: theme.text,
              border: `1px solid ${theme.border}`,
            }}
          >
            模型：{model} ×
          </button>
        )}

        <div className="flex-1" />

        <button
          type="button"
          onClick={() =>
            api
              .exportLedgerCsv()
              .then((p) => p && setNote(`已导出到 ${p}`))
              .catch((e) => setNote(String(e)))
          }
          className="h-8 px-3 rounded-md text-[12px] cursor-pointer"
          style={{
            background: theme.card,
            color: theme.text,
            border: `1px solid ${theme.border}`,
          }}
        >
          导出 CSV
        </button>
      </div>

      {/* 5 KPI FigureTiles with Sparklines */}
      <div className="stats-figures">
        <FigureTile
          theme={theme}
          id="kpi-total"
          label="总 Token"
          value={total ? compact(tokensOfKinds(total.kinds)) : "—"}
          sub={k ? `输出 ${compact(k.output)} · 推理 ${compact(k.reasoning)}` : undefined}
          color={theme.input}
          series={buckets.map((b) => (b.tally ? tokensOfKinds(b.tally.kinds) : 0))}
        />
        <FigureTile
          theme={theme}
          id="kpi-cost"
          label="预估花费"
          value={total ? moneyShort(total.cost_micros, total.unpriced_calls, total.calls) : "—"}
          sub={
            total && total.calls - total.unpriced_calls > 0
              ? `≈ ¥${(usd * usdToCny()).toFixed(2)}`
              : "可在设置配置单价"
          }
          color={theme.accent}
          series={buckets.map((b) => (b.tally ? b.tally.cost_micros : 0))}
        />
        <FigureTile
          theme={theme}
          id="kpi-calls"
          label="模型调用"
          value={total ? integer(total.calls) : "—"}
          sub={total && total.unpriced_calls ? `${total.unpriced_calls} 次未定价` : "全部已计价"}
          color={theme.output}
          series={buckets.map((b) => (b.tally ? b.tally.calls : 0))}
        />
        <FigureTile
          theme={theme}
          id="kpi-cache"
          label="缓存命中率"
          value={k ? `${cacheRate.toFixed(1)}%` : "—"}
          sub={k ? `命中 ${compact(k.cache_read)} · 新写 ${compact(k.cache_write)}` : undefined}
          color={theme.cache}
          series={buckets.map((b) => {
            if (!b.tally) return 0;
            const p = b.tally.kinds.input + b.tally.kinds.cache_write + b.tally.kinds.cache_read;
            return p > 0 ? (b.tally.kinds.cache_read / p) * 100 : 0;
          })}
        />
        <FigureTile
          theme={theme}
          id="kpi-out"
          label="输出与推理"
          value={k ? compact(k.output + k.reasoning) : "—"}
          sub={k ? `推理占比 ${k.output + k.reasoning > 0 ? Math.round((k.reasoning / (k.output + k.reasoning)) * 100) : 0}%` : undefined}
          color={theme.reasoning}
          series={buckets.map((b) => (b.tally ? b.tally.kinds.output + b.tally.kinds.reasoning : 0))}
        />
      </div>

      {/* Main grid: ActivityCard + Trend (8) + Donut (4) */}
      <div className="stats-grid">
        <ActivityCard theme={theme} heatmap={heatmap} weekday={weekday} />

        <section className="stats-area-trend stats-panel" style={cardStyle(theme, "12px 14px")}>
          <div className="flex items-center justify-between mb-3">
            <h2 className="text-[13px] font-medium">
              {spec.step < 86400 ? "按小时 Token 分布" : "按天 Token 分布"}
            </h2>
            <span className="text-[11.5px]" style={{ color: theme.tertiary }}>
              五类分桶堆叠
            </span>
          </div>
          <UsageChart theme={theme} buckets={buckets} step={spec.step} />
        </section>

        <section className="stats-area-agents stats-panel" style={cardStyle(theme, "12px 14px")}>
          <div className="flex items-center justify-between mb-3">
            <h2 className="text-[13px] font-medium">模型占比</h2>
            <span className="text-[11.5px]" style={{ color: theme.tertiary }}>
              点击筛选
            </span>
          </div>
          <ModelDonut
            theme={theme}
            rows={stats?.by_model ?? []}
            selectedModel={model}
            onSelectModel={setModel}
          />
        </section>

        {/* Breakdown tables */}
        <div className="grid gap-3.5 md:grid-cols-2">
          <section style={cardStyle(theme, "12px 14px")}>
            <h2 className="text-[13px] font-medium mb-2.5">按模型明细</h2>
            {(stats?.by_model.length ?? 0) === 0 ? (
              <p className="text-[12px]" style={{ color: theme.tertiary }}>
                这段时间没有调用
              </p>
            ) : (
              <table className="w-full text-[12px]">
                <thead>
                  <tr style={{ color: theme.tertiary }} className="text-left">
                    <th className="font-normal pb-1.5">模型</th>
                    <th className="font-normal pb-1.5 text-right">调用</th>
                    <th className="font-normal pb-1.5 text-right">Token</th>
                    <th className="font-normal pb-1.5 text-right">花费</th>
                  </tr>
                </thead>
                <tbody>
                  {(stats?.by_model ?? []).map(([m, t]) => (
                    <tr
                      key={m}
                      onClick={() => setModel(model === m ? "" : m)}
                      className="cursor-pointer"
                      style={{ borderTop: `1px solid ${theme.divider}` }}
                    >
                      <td className="py-1.5 pr-2 truncate max-w-[200px]">
                        <span
                          className="inline-block w-2 h-2 rounded-full mr-1.5"
                          style={{ background: seriesColor(m) }}
                        />
                        {m}
                      </td>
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
            )}
          </section>

          <section style={cardStyle(theme, "12px 14px")}>
            <h2 className="text-[13px] font-medium mb-2.5">按用途明细</h2>
            {(stats?.by_source.length ?? 0) === 0 ? (
              <p className="text-[12px]" style={{ color: theme.tertiary }}>
                这段时间没有调用
              </p>
            ) : (
              <table className="w-full text-[12px]">
                <thead>
                  <tr style={{ color: theme.tertiary }} className="text-left">
                    <th className="font-normal pb-1.5">用途</th>
                    <th className="font-normal pb-1.5 text-right">调用</th>
                    <th className="font-normal pb-1.5 text-right">Token</th>
                    <th className="font-normal pb-1.5 text-right">花费</th>
                  </tr>
                </thead>
                <tbody>
                  {(stats?.by_source ?? []).map(([s, t]) => (
                    <tr
                      key={s}
                      onClick={() => setSource(source === s ? "" : s)}
                      className="cursor-pointer"
                      style={{ borderTop: `1px solid ${theme.divider}` }}
                    >
                      <td className="py-1.5 pr-2">{SOURCE_LABEL[s] ?? s}</td>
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
            )}
          </section>
        </div>
      </div>

      {note && (
        <p className="text-[12px]" style={{ color: theme.secondary }}>
          {note}
        </p>
      )}
    </div>
  );
}
