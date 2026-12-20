import { useEffect, useMemo, useState } from "react";
import { SOURCE_LABEL } from "../../shared/format";
import { api } from "../../shared/ipc";
import type {
  LedgerSessionDetail,
  LedgerSessionSummary,
  LedgerSessionTurn,
} from "../../shared/types";
import {
  cardStyle,
  compact,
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
  const W = 720;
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
    <section style={cardStyle(theme, "12px 14px")} className="relative">
      <div className="flex items-center justify-between mb-2">
        <div className="flex items-center gap-3">
          <h3 className="text-[13px] font-medium">每轮新增用量</h3>
          <span className="inline-flex items-center gap-1 text-[11px]" style={{ color: theme.warning }}>
            <svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M13 8a5 5 0 1 1-1.46-3.54" />
              <path d="M13 2.5v3h-3" />
            </svg>
            缓存失效
          </span>
          <span className="text-[11px]" style={{ color: theme.compaction }}>
            ┆ 上下文压缩
          </span>
        </div>
        <div className="inline-flex p-0.5 rounded-md" style={{ background: theme.segment }}>
          {(
            [
              ["tokens", "Token"],
              ["cost", "费用"],
            ] as const
          ).map(([id, lbl]) => (
            <button
              key={id}
              type="button"
              onClick={() => setMode(id)}
              className="px-2.5 py-0.5 rounded text-[11.5px] cursor-pointer"
              style={{
                background: mode === id ? theme.selected : "transparent",
                color: mode === id ? theme.text : theme.secondary,
                border: 0,
              }}
            >
              {lbl}
            </button>
          ))}
        </div>
      </div>

      <svg viewBox={`0 0 ${W} ${H}`} className="w-full h-[180px] block" role="img" aria-label="每轮新增用量柱状图">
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
            top: 42,
            right: 14,
            minWidth: 195,
          }}
        >
          <div className="flex justify-between gap-3 text-[11.5px]" style={{ color: theme.secondary }}>
            <span>
              第 {activeIdx + 1} 轮 · {shortTime(active.ts)}
            </span>
            <span>{active.model}</span>
          </div>
          <div style={{ fontSize: 13, fontWeight: 600, ...numStyle }}>
            新增 {compact(active.new_tokens)} · 上下文 {compact(active.context)}
          </div>
          {active.cache_expired && (
            <div className="text-[11px]" style={{ color: theme.warning }}>
              缓存失效（未命中读缓存）
            </div>
          )}
          {active.compacted && (
            <div className="text-[11px]" style={{ color: theme.compaction }}>
              检测到上下文压缩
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
  const W = 720;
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
    <section style={cardStyle(theme, "12px 14px")}>
      <div className="flex items-center justify-between mb-2">
        <h3 className="text-[13px] font-medium">上下文窗口曲线</h3>
        <span className="text-[11.5px]" style={{ color: theme.secondary, ...numStyle }}>
          峰值 {compact(peak)} / 上限 {compact(limit)} ({Math.round((peak / Math.max(1, limit)) * 100)}%)
        </span>
      </div>
      <svg viewBox={`0 0 ${W} ${H}`} className="w-full h-[150px] block" role="img" aria-label="上下文窗口趋势">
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

export function SessionsDashboard({ theme }: { theme: HudTheme }) {
  const [sessions, setSessions] = useState<LedgerSessionSummary[]>([]);
  const [search, setSearch] = useState("");
  const [source, setSource] = useState("");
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
    for (const s of sessions) {
      const k = dayHeading(s.updated_at);
      const list = map.get(k) ?? [];
      list.push(s);
      map.set(k, list);
    }
    return Array.from(map.entries());
  }, [sessions]);

  const totalTokens = detail ? tokensOfKinds(detail.total.kinds) : 0;

  return (
    <div className="stats-reveal grid gap-3.5 lg:grid-cols-[310px_minmax(0,1fr)] items-start">
      {/* Left date-grouped session list */}
      <aside style={{ ...cardStyle(theme, "10px"), display: "grid", gap: 8 }}>
        <div className="flex items-center gap-1.5">
          <input
            aria-label="搜索会话"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="搜索标题或模型"
            className="flex-1 min-w-0 h-8 px-2.5 rounded-md text-[12px]"
            style={{
              background: theme.ground,
              color: theme.text,
              border: `1px solid ${theme.border}`,
            }}
          />
          <select
            aria-label="来源筛选"
            value={source}
            onChange={(e) => setSource(e.target.value)}
            className="h-8 px-2 rounded-md text-[11.5px] cursor-pointer"
            style={{
              background: theme.ground,
              color: theme.text,
              border: `1px solid ${theme.border}`,
            }}
          >
            <option value="">全部</option>
            {Object.entries(SOURCE_LABEL).map(([v, l]) => (
              <option key={v} value={v}>
                {l}
              </option>
            ))}
          </select>
        </div>

        <div className="max-h-[calc(100vh-220px)] overflow-y-auto space-y-2 pr-0.5">
          {groups.length === 0 ? (
            <div className="py-8 text-center text-[12px]" style={{ color: theme.tertiary }}>
              暂无带会话 ID 的用量记录
            </div>
          ) : (
            groups.map(([day, list]) => {
              const closed = !!collapsedDays[day];
              return (
                <div key={day}>
                  <button
                    type="button"
                    onClick={() => setCollapsedDays((p) => ({ ...p, [day]: !closed }))}
                    className="w-full flex items-center justify-between px-1.5 py-1 text-[11px] font-medium cursor-pointer"
                    style={{ color: theme.tertiary, background: "transparent", border: 0 }}
                  >
                    <span>
                      {closed ? "▸" : "▾"} {day}
                    </span>
                    <span style={numStyle}>{list.length}</span>
                  </button>
                  {!closed && (
                    <div className="space-y-1">
                      {list.map((s) => {
                        const on = selectedId === s.session_id;
                        const maxBar = Math.max(1, ...s.turn_bars);
                        return (
                          <button
                            key={s.session_id}
                            type="button"
                            onClick={() => setSelectedId(s.session_id)}
                            className="w-full text-left rounded-lg px-2.5 py-2 cursor-pointer transition-colors"
                            style={{
                              background: on ? theme.selected : "transparent",
                              border: `1px solid ${on ? theme.border : "transparent"}`,
                              color: theme.text,
                            }}
                          >
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-[12.5px] font-medium truncate">{s.title}</span>
                              <span className="text-[11px] shrink-0" style={{ color: theme.secondary, ...numStyle }}>
                                {compact(tokensOfKinds(s.kinds))}
                              </span>
                            </div>
                            <div className="mt-1 flex items-end gap-[2px] h-[14px]" aria-hidden="true">
                              {s.turn_bars.map((v, idx) => (
                                <span
                                  key={idx}
                                  className="flex-1 rounded-[1px]"
                                  style={{
                                    height: `${Math.max(16, Math.round((v / maxBar) * 100))}%`,
                                    background: on ? theme.input : theme.track,
                                  }}
                                />
                              ))}
                            </div>
                            <div
                              className="mt-1 flex items-center justify-between text-[11px]"
                              style={{ color: theme.tertiary }}
                            >
                              <span>
                                {SOURCE_LABEL[s.source] ?? s.source} · {s.turns} 轮
                              </span>
                              <span style={numStyle}>
                                {moneyShort(s.cost_micros, s.unpriced_calls, s.calls)}
                              </span>
                            </div>
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      </aside>

      {/* Right drill-down detail */}
      <div className="space-y-3.5 min-w-0">
        {!detail ? (
          <div style={{ ...cardStyle(theme, "40px 20px"), textAlign: "center", color: theme.tertiary }}>
            从左侧选择一个会话查看每轮 Token、上下文曲线与缓存命中情况
          </div>
        ) : (
          <>
            <header style={cardStyle(theme, "12px 16px")}>
              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2 className="text-[15px] font-semibold truncate">{detail.title}</h2>
                <span className="text-[12px]" style={{ color: theme.secondary, ...numStyle }}>
                  {compact(totalTokens)} tokens · {detail.turns.length} 次调用 ·{" "}
                  {moneyShort(detail.total.cost_micros, detail.total.unpriced_calls, detail.total.calls)}
                </span>
              </div>
            </header>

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

            {/* BreakdownCards: 5-kind bar + share table & models */}
            <div className="grid gap-3.5 md:grid-cols-2">
              <section style={cardStyle(theme, "12px 14px")}>
                <h3 className="text-[13px] font-medium mb-2.5">五类 Token 占比</h3>
                <div className="flex h-3 rounded overflow-hidden mb-3" style={{ background: theme.track }}>
                  {KIND_ORDER.map((k) => {
                    const v = detail.total.kinds[k];
                    if (v <= 0 || totalTokens <= 0) return null;
                    return (
                      <div
                        key={k}
                        title={`${KIND_LABEL[k]} ${integer(v)}`}
                        style={{ width: `${(v / totalTokens) * 100}%`, background: kindColor(theme, k) }}
                      />
                    );
                  })}
                </div>
                <table className="w-full text-[12px]">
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
              </section>

              <section style={cardStyle(theme, "12px 14px")}>
                <h3 className="text-[13px] font-medium mb-2.5">会话内模型分布</h3>
                <table className="w-full text-[12px]">
                  <thead>
                    <tr className="text-left" style={{ color: theme.tertiary }}>
                      <th className="font-normal pb-1.5">模型</th>
                      <th className="font-normal pb-1.5 text-right">调用</th>
                      <th className="font-normal pb-1.5 text-right">Token</th>
                      <th className="font-normal pb-1.5 text-right">花费</th>
                    </tr>
                  </thead>
                  <tbody>
                    {detail.by_model.map(([m, t]) => (
                      <tr key={m} style={{ borderTop: `1px solid ${theme.divider}` }}>
                        <td className="py-1.5 truncate max-w-[160px]">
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
              </section>
            </div>

            {/* Per-turn calls table */}
            <section style={cardStyle(theme, "12px 14px")} className="overflow-x-auto">
              <h3 className="text-[13px] font-medium mb-2">调用明细</h3>
              <table className="w-full text-[12px] min-w-[540px]">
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
                      <td className="py-1.5 truncate max-w-[160px]">{t.model}</td>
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
                      <td className="py-1.5 text-right text-[11px]">
                        {t.cache_expired && <span style={{ color: theme.warning }}>冷缓存 </span>}
                        {t.compacted && <span style={{ color: theme.compaction }}>压缩</span>}
                        {!t.cache_expired && !t.compacted && (
                          <span style={{ color: theme.tertiary }}>—</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </section>
          </>
        )}
      </div>
    </div>
  );
}
