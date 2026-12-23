import { useEffect, useMemo, useRef, useState } from "react";
import { SOURCE_LABEL } from "../../shared/format";
import { ChevronDownIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type {
  LedgerSessionDetail,
  LedgerSessionSummary,
  LedgerSessionTurn,
} from "../../shared/types";
import { EmptyState, SearchField } from "../../shared/ui";
import { Choice } from "../../shared/menu";
import { Fold, PanelHead } from "../../shared/panels";
import { FilterChip, ModelBreakdown } from "./parts";
import {
  cardStyle,
  compact,
  integer,
  KIND_LABEL,
  KIND_ORDER,
  kindColor,
  modelName,
  moneyShort,
  numStyle,
  raisedCardStyle,
  smoothPath,
  tokensOfKinds,
  type HudTheme,
} from "./theme";

function dayHeading(ts: number): string {
  const d = new Date(ts * 1000);
  const now = new Date();
  const sameDay = (a: Date, b: Date) =>
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate();
  if (sameDay(d, now)) return "今天";
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (sameDay(d, y)) return "昨天";
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

function shortTime(ts: number): string {
  const d = new Date(ts * 1000);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** The width there is to draw in, so that a chart fills its card at its true size. */
function useWidth() {
  const ref = useRef<SVGSVGElement>(null);
  const [width, setWidth] = useState(720);
  useEffect(() => {
    const ro = new ResizeObserver(([e]) => setWidth(Math.max(280, Math.round(e.contentRect.width))));
    ro.observe(ref.current!);
    return () => ro.disconnect();
  }, []);
  return { ref, width };
}

const BAR_MODES = [
  { id: "tokens", label: "Token" },
  { id: "cost", label: "花费" },
] as const;

function TurnBarsChart({
  theme,
  turns,
  selectedIdx,
  onSelect,
}: {
  theme: HudTheme;
  turns: LedgerSessionTurn[];
  selectedIdx: number | null;
  onSelect: (idx: number | null) => void;
}) {
  const [mode, setMode] = useState<"tokens" | "cost">("tokens");
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const { ref, width: W } = useWidth();
  const H = 180;
  const padL = 44;
  const padR = 12;
  const padT = 22;
  const padB = 22;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const maxVal = useMemo(() => {
    if (mode === "cost") return Math.max(1, ...turns.map((t) => t.cost_micros ?? 0));
    return Math.max(1, ...turns.map((t) => t.new_tokens));
  }, [turns, mode]);

  const slotW = plotW / Math.max(1, turns.length);
  const barW = Math.max(4, Math.min(26, slotW * 0.68));
  const activeIdx = hoverIdx ?? selectedIdx;
  const active = activeIdx !== null ? turns[activeIdx] : null;

  return (
    <section style={cardStyle(theme)} className="relative">
      <div className="flex items-center justify-between mb-2">
        <div className="flex items-center gap-3">
          <h3 className="text-title font-semibold">每轮新增用量</h3>
          {turns.some((t) => t.cache_expired) && (
            <span className="inline-flex items-center gap-1 text-micro" style={{ color: theme.warning }}>
              <svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M13 8a5 5 0 1 1-1.46-3.54" />
                <path d="M13 2.5v3h-3" />
              </svg>
              缓存失效
            </span>
          )}
          {turns.some((t) => t.compacted) && (
            <span className="text-micro" style={{ color: theme.compaction }}>
              ┆ 上下文压缩
            </span>
          )}
        </div>
        <Choice label="柱子按什么算" value={mode} options={BAR_MODES} onChange={setMode} />
      </div>

      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} className="w-full h-[180px] block" role="img" aria-label="每轮新增用量柱状图">
        {[0, 0.5, 1].map((f) => {
          const y = padT + (1 - f) * plotH;
          return (
            <g key={f}>
              <line x1={padL} x2={W - padR} y1={y} y2={y} stroke={theme.divider} strokeWidth={1} />
              <text x={padL - 6} y={y + 4} textAnchor="end" fontSize={10} fill={theme.tertiary} style={numStyle}>
                {mode === "cost" ? `$${((maxVal * f) / 1e6).toFixed(3)}` : compact(maxVal * f)}
              </text>
            </g>
          );
        })}

        {turns.map((t, i) => {
          const cx = padL + (i + 0.5) * slotW;
          const x = cx - barW / 2;
          const isPicked = selectedIdx === i;
          const dim = activeIdx !== null && activeIdx !== i;
          const barVal = mode === "cost" ? t.cost_micros ?? 0 : t.new_tokens;
          const totalH = (barVal / maxVal) * plotH;

          return (
            <g
              key={t.id}
              className="cursor-pointer"
              onMouseEnter={() => setHoverIdx(i)}
              onMouseLeave={() => setHoverIdx(null)}
              onClick={() => onSelect(isPicked ? null : i)}
            >
              <rect x={padL + i * slotW} y={padT} width={slotW} height={plotH} fill={isPicked ? theme.pick : "transparent"} />
              {t.compacted && (
                <line
                  x1={padL + i * slotW}
                  x2={padL + i * slotW}
                  y1={padT - 6}
                  y2={padT + plotH}
                  stroke={theme.compaction}
                  strokeDasharray="3 3"
                  strokeWidth={1.2}
                />
              )}
              {mode === "cost" ? (
                <rect
                  x={x}
                  y={padT + plotH - totalH}
                  width={barW}
                  height={Math.max(1, totalH)}
                  rx={2}
                  fill={theme.accent}
                  opacity={dim ? 0.38 : 1}
                />
              ) : (
                (() => {
                  let y = padT + plotH;
                  return (["input", "cache_write", "reasoning", "output"] as const).map((k) => {
                    const v = t.kinds[k];
                    if (v <= 0) return null;
                    const h = (v / maxVal) * plotH;
                    y -= h;
                    return (
                      <rect
                        key={k}
                        x={x}
                        y={y}
                        width={barW}
                        height={h}
                        fill={kindColor(theme, k)}
                        opacity={dim ? 0.38 : 1}
                      />
                    );
                  });
                })()
              )}
              {t.cache_expired && (
                <g transform={`translate(${cx - 5}, ${padT - 15})`} style={{ color: theme.warning }}>
                  <circle cx={5} cy={5} r={5} fill="none" stroke={theme.warning} strokeWidth={1.2} />
                  <path d="M5 2v3l2 1" fill="none" stroke={theme.warning} strokeWidth={1.2} strokeLinecap="round" />
                </g>
              )}
              {(i === 0 || i === turns.length - 1 || (turns.length > 6 && i % Math.ceil(turns.length / 8) === 0)) && (
                <text x={cx} y={H - 5} textAnchor="middle" fontSize={10} fill={theme.tertiary} style={numStyle}>
                  #{i + 1}
                </text>
              )}
            </g>
          );
        })}
      </svg>

      {active && activeIdx !== null && (
        <div
          style={{
            ...raisedCardStyle(theme),
            position: "absolute",
            top: 54,
            right: 19,
            minWidth: 195,
          }}
        >
          <div className="flex justify-between gap-3 text-micro" style={{ color: theme.secondary }}>
            <span>
              第 {activeIdx + 1} 轮 · {shortTime(active.ts)}
            </span>
            <span>{modelName(active.model)}</span>
          </div>
          <div style={{ fontSize: 13, fontWeight: 600, ...numStyle }}>
            新增 {compact(active.new_tokens)} · 上下文 {compact(active.context)}
          </div>
          {active.cache_expired && (
            <div className="text-micro" style={{ color: theme.warning }}>
              缓存失效，重新读了一遍
            </div>
          )}
          {active.compacted && (
            <div className="text-micro" style={{ color: theme.compaction }}>
              这一轮压缩了上下文
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function ContextChart({
  theme,
  turns,
  limit,
  selectedIdx,
}: {
  theme: HudTheme;
  turns: LedgerSessionTurn[];
  limit: number;
  selectedIdx: number | null;
}) {
  const { ref, width: W } = useWidth();
  const H = 150;
  const padL = 44;
  const padR = 12;
  const padT = 12;
  const padB = 20;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;
  const peak = Math.max(1, ...turns.map((t) => t.context));
  const yMax = Math.max(limit * 0.25, peak * 1.15);

  const segments = useMemo(() => {
    const segs: [number, number][][] = [];
    let cur: [number, number][] = [];
    turns.forEach((t, i) => {
      const x = turns.length === 1 ? padL + plotW / 2 : padL + (i / (turns.length - 1)) * plotW;
      const y = padT + plotH - (t.context / yMax) * plotH;
      if (t.compacted && cur.length > 0) {
        segs.push(cur);
        cur = [];
      }
      cur.push([x, y]);
    });
    if (cur.length > 0) segs.push(cur);
    return segs;
  }, [turns, yMax, plotW, plotH]);

  const limitY = limit <= yMax ? padT + plotH - (limit / yMax) * plotH : null;

  return (
    <section style={cardStyle(theme)}>
      <div className="flex items-center justify-between mb-2">
        <h3 className="text-title font-semibold">上下文</h3>
        <span className="text-micro" style={{ color: theme.secondary, ...numStyle }}>
          峰值 {compact(peak)} / 上限 {compact(limit)} ({Math.round((peak / Math.max(1, limit)) * 100)}%)
        </span>
      </div>
      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} className="w-full h-[150px] block" role="img" aria-label="上下文窗口趋势">
        {[0, 0.5, 1].map((f) => {
          const y = padT + (1 - f) * plotH;
          return (
            <g key={f}>
              <line x1={padL} x2={W - padR} y1={y} y2={y} stroke={theme.divider} strokeWidth={1} />
              <text x={padL - 6} y={y + 4} textAnchor="end" fontSize={10} fill={theme.tertiary} style={numStyle}>
                {compact(yMax * f)}
              </text>
            </g>
          );
        })}
        {limitY !== null && (
          <line
            x1={padL}
            x2={W - padR}
            y1={limitY}
            y2={limitY}
            stroke={theme.warning}
            strokeDasharray="4 4"
            strokeWidth={1.2}
          />
        )}
        {segments.map((pts, sIdx) => {
          const line = smoothPath(pts);
          const area = `${line} L${pts[pts.length - 1][0]},${padT + plotH} L${pts[0][0]},${padT + plotH} Z`;
          return (
            <g key={sIdx}>
              <path d={area} fill={theme.input} fillOpacity={0.14} />
              <path d={line} fill="none" stroke={theme.input} strokeWidth={1.8} />
            </g>
          );
        })}
        {selectedIdx !== null && turns[selectedIdx] && (
          <circle
            cx={
              turns.length === 1
                ? padL + plotW / 2
                : padL + (selectedIdx / (turns.length - 1)) * plotW
            }
            cy={padT + plotH - (turns[selectedIdx].context / yMax) * plotH}
            r={4}
            fill={theme.text}
            stroke={theme.input}
            strokeWidth={2}
          />
        )}
      </svg>
    </section>
  );
}

export function SessionsDashboard({ theme, source, onSource }: { theme: HudTheme; source: string; onSource: (source: string) => void }) {
  const [sessions, setSessions] = useState<LedgerSessionSummary[] | null>(null);
  const [search, setSearch] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<LedgerSessionDetail | null>(null);
  const [selectedTurnIdx, setSelectedTurnIdx] = useState<number | null>(null);
  const [collapsedDays, setCollapsedDays] = useState<Record<string, boolean>>({});

  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      api
        .ledgerSessionList(120, search, source || null)
        .then((rows) => {
          if (!live) return;
          setSessions(rows);
          if (!selectedId && rows.length > 0) setSelectedId(rows[0].session_id);
        })
        .catch(() => live && setSessions([]));
    }, 120);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [search, source]);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    let live = true;
    setSelectedTurnIdx(null);
    api
      .ledgerSessionDetail(selectedId)
      .then((d) => live && setDetail(d))
      .catch(() => live && setDetail(null));
    return () => {
      live = false;
    };
  }, [selectedId]);

  const groups = useMemo(() => {
    const map = new Map<string, LedgerSessionSummary[]>();
    for (const s of sessions ?? []) {
      const k = dayHeading(s.updated_at);
      const list = map.get(k) ?? [];
      list.push(s);
      map.set(k, list);
    }
    return Array.from(map.entries());
  }, [sessions]);

  const totalTokens = detail ? tokensOfKinds(detail.total.kinds) : 0;

  if (!sessions) return null;
  if (sessions.length === 0 && !search && !source)
    return (
      <div className="page-columns">
        <section className="ui-panel flex-1">
          <EmptyState>还没有对话用过模型</EmptyState>
        </section>
      </div>
    );

  return (
    <div className="page-columns stats-reveal">
      <aside aria-label="对话" className="page-side !w-[300px]">
        <SearchField label="搜索对话" placeholder="标题或模型" value={search} onChange={setSearch} className="mb-2" />
        {source && (
          <div className="px-row pb-3">
            <FilterChip label={SOURCE_LABEL[source]} onClear={() => onSource("")} />
          </div>
        )}
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
          {groups.length === 0 && <EmptyState>没有匹配的对话</EmptyState>}
          {groups.map(([day, list]) => {
            const closed = !!collapsedDays[day];
            return (
              <section key={day} className="pb-3">
                <button
                  type="button"
                  aria-expanded={!closed}
                  onClick={() => setCollapsedDays((p) => ({ ...p, [day]: !closed }))}
                  className="side-title w-full flex items-center gap-1.5 cursor-pointer"
                >
                  {day}
                  <ChevronDownIcon className={`w-3.5 h-3.5 transition-transform ${closed ? "-rotate-90" : ""}`} />
                </button>
                {!closed &&
                  list.map((s) => {
                    const on = selectedId === s.session_id;
                    const maxBar = Math.max(1, ...s.turn_bars);
                    return (
                      <button
                        key={s.session_id}
                        type="button"
                        aria-current={on ? "true" : undefined}
                        data-active={on}
                        title={`${SOURCE_LABEL[s.source] ?? s.source} · ${s.turns} 轮 · ${moneyShort(s.cost_micros, s.unpriced_calls, s.calls)}`}
                        onClick={() => setSelectedId(s.session_id)}
                        className="side-item !block !py-2.5"
                      >
                        <span className="flex items-baseline justify-between gap-2">
                          <span className="truncate text-[var(--text-primary)]">{s.title}</span>
                          <span className="shrink-0 font-normal text-micro">{compact(tokensOfKinds(s.kinds))}</span>
                        </span>
                        <span className="mt-1.5 flex items-end gap-[2px] h-[14px]" aria-hidden="true">
                          {s.turn_bars.map((v, idx) => (
                            <span
                              key={idx}
                              className="flex-1 max-w-3 rounded-[1px]"
                              style={{
                                height: `${Math.max(16, Math.round((v / maxBar) * 100))}%`,
                                background: on ? theme.input : theme.track,
                              }}
                            />
                          ))}
                        </span>
                      </button>
                    );
                  })}
              </section>
            );
          })}
        </div>
      </aside>

      <div className="flex-1 min-w-0 -mb-2 pb-2 overflow-y-auto glass-scroll space-y-2">
        {detail && (
          <>
            <section className="ui-panel">
              <PanelHead
                title={detail.title}
                meta={`${compact(totalTokens)} token · ${detail.turns.length} 次调用 · ${moneyShort(detail.total.cost_micros, detail.total.unpriced_calls, detail.total.calls)}`}
              />
            </section>

            <TurnBarsChart
              theme={theme}
              turns={detail.turns}
              selectedIdx={selectedTurnIdx}
              onSelect={setSelectedTurnIdx}
            />

            <ContextChart
              theme={theme}
              turns={detail.turns}
              limit={detail.context_limit}
              selectedIdx={selectedTurnIdx}
            />

            <div className="ui-panel ui-panel-rows">
              <Fold
                title="Token 构成"
                value={
                  <span className="flex h-2 max-w-[420px] rounded-full overflow-hidden" style={{ background: theme.track }}>
                    {KIND_ORDER.map((k) => {
                      const v = detail.total.kinds[k];
                      if (v <= 0 || totalTokens <= 0) return null;
                      return (
                        <span
                          key={k}
                          title={`${KIND_LABEL[k]} ${integer(v)}`}
                          style={{ width: `${(v / totalTokens) * 100}%`, background: kindColor(theme, k) }}
                        />
                      );
                    })}
                  </span>
                }
              >
                <div className="px-row pb-3">
                  <table className="w-full text-ui">
                    <tbody>
                      {KIND_ORDER.map((k) => {
                        const v = detail.total.kinds[k];
                        const pct = totalTokens > 0 ? (v / totalTokens) * 100 : 0;
                        return (
                          <tr key={k} style={{ borderTop: `1px solid ${theme.divider}` }}>
                            <td className="py-1.5 flex items-center gap-1.5">
                              <span className="w-2.5 h-2.5 rounded-[2px]" style={{ background: kindColor(theme, k) }} />
                              {KIND_LABEL[k]}
                            </td>
                            <td className="py-1.5 text-right" style={numStyle}>
                              {integer(v)}
                            </td>
                            <td className="py-1.5 text-right w-14" style={{ color: theme.secondary, ...numStyle }}>
                              {pct.toFixed(1)}%
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              </Fold>
              <Fold title="用了哪些模型" value={detail.by_model.map(([m]) => modelName(m)).join("、")}>
                <div className="px-row pb-3">
                  <ModelBreakdown theme={theme} rows={detail.by_model} />
                </div>
              </Fold>
              <Fold title="调用明细" value={`${detail.turns.length} 次`}>
                <div className="px-row pb-3 overflow-x-auto glass-scroll">
                  <table className="w-full text-ui min-w-[540px]">
                    <thead>
                      <tr className="text-left" style={{ color: theme.tertiary }}>
                        <th className="font-normal pb-1.5">#</th>
                        <th className="font-normal pb-1.5">时间</th>
                        <th className="font-normal pb-1.5">模型</th>
                        <th className="font-normal pb-1.5 text-right">新输入</th>
                        <th className="font-normal pb-1.5 text-right">缓存读</th>
                        <th className="font-normal pb-1.5 text-right">输出</th>
                        <th className="font-normal pb-1.5 text-right">上下文</th>
                        <th className="font-normal pb-1.5 text-right">标记</th>
                      </tr>
                    </thead>
                    <tbody>
                      {detail.turns.map((t, i) => (
                        <tr
                          key={t.id}
                          onClick={() => setSelectedTurnIdx(selectedTurnIdx === i ? null : i)}
                          className="cursor-pointer"
                          style={{
                            borderTop: `1px solid ${theme.divider}`,
                            background: selectedTurnIdx === i ? theme.pick : "transparent",
                          }}
                        >
                          <td className="py-1.5" style={{ color: theme.tertiary, ...numStyle }}>
                            {i + 1}
                          </td>
                          <td className="py-1.5" style={numStyle}>
                            {shortTime(t.ts)}
                          </td>
                          <td className="py-1.5 truncate max-w-[160px]">{modelName(t.model)}</td>
                          <td className="py-1.5 text-right" style={numStyle}>
                            {integer(t.kinds.input)}
                          </td>
                          <td className="py-1.5 text-right" style={numStyle}>
                            {integer(t.kinds.cache_read)}
                          </td>
                          <td className="py-1.5 text-right" style={numStyle}>
                            {integer(t.kinds.output + t.kinds.reasoning)}
                          </td>
                          <td className="py-1.5 text-right" style={numStyle}>
                            {compact(t.context)}
                          </td>
                          <td className="py-1.5 text-right text-micro">
                            {t.cache_expired && <span style={{ color: theme.warning }}>缓存失效 </span>}
                            {t.compacted && <span style={{ color: theme.compaction }}>压缩</span>}
                            {!t.cache_expired && !t.compacted && (
                              <span style={{ color: theme.tertiary }}>—</span>
                            )}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </Fold>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
