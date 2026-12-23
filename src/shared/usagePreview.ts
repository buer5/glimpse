import type {
  LedgerHeatmap,
  LedgerPoint,
  LedgerQuery,
  LedgerSessionDetail,
  LedgerSessionSummary,
  LedgerSessionTurn,
  LedgerStatistics,
  LedgerTally,
  LedgerWeekdayHeatmap,
  TokenKinds,
} from "./types";

/** The usage the browser preview shows; nothing here runs inside the app. Every view adds up the same hours. */

const HOUR = 3600;
const MODELS: [string, number][] = [["gpt-4o-mini", 0.72], ["gpt-4o", 0.28]];
const SOURCES: [string, number][] = [["chat", 0.46], ["agent", 0.31], ["routine", 0.14], ["scan", 0.09]];

/** How busy an hour was, from 0 to 1: nothing at night, less at weekends, the same after every reload. */
function busy(ts: number): number {
  const d = new Date(ts * 1000);
  const h = d.getHours();
  if (h < 8 || ts * 1000 > Date.now()) return 0;
  const shape = h < 12 ? 0.8 : h < 14 ? 0.3 : h < 19 ? 1 : 0.45;
  const weekend = d.getDay() === 0 || d.getDay() === 6 ? 0.3 : 1;
  return Math.abs(Math.sin(d.getDate() * 12.9 + h * 78.2)) * shape * weekend;
}

const kindsOf = (w: number): TokenKinds => ({
  input: Math.round(2400 * w),
  cache_write: 0,
  cache_read: Math.round(9800 * w),
  reasoning: Math.round(420 * w),
  output: Math.round(1300 * w),
});
const sumOf = (k: TokenKinds) => k.input + k.cache_write + k.cache_read + k.reasoning + k.output;
const tallyOf = (w: number): LedgerTally => ({ calls: Math.ceil(5 * w), kinds: kindsOf(w), cost_micros: Math.round(3600 * w), unpriced_calls: 0 });

const shareOf = (parts: [string, number][], id?: string | null) => (id ? (parts.find(([x]) => x === id)?.[1] ?? 0) : 1);

export function previewLedger(q: LedgerQuery): LedgerStatistics {
  const share = shareOf(SOURCES, q.source) * shareOf(MODELS, q.model);
  const points: LedgerPoint[] = [];
  let total = 0;
  for (let start = q.from; start < q.to; start += q.step) {
    let w = 0;
    for (let t = start; t < start + q.step; t += HOUR) w += busy(t);
    if (w === 0) continue;
    total += w;
    points.push({ start, ...tallyOf(w * share) });
  }
  const split = (parts: [string, number][], other: number): [string, LedgerTally][] => parts.map(([id, part]) => [id, tallyOf(total * part * other)]);
  return {
    total: tallyOf(total * share),
    points,
    by_model: split(MODELS.filter(([m]) => !q.model || m === q.model), shareOf(SOURCES, q.source)),
    by_source: split(SOURCES.filter(([s]) => !q.source || s === q.source), shareOf(MODELS, q.model)),
    covered_from: null,
  };
}

export function previewHeatmap(days: number): LedgerHeatmap {
  const first = new Date();
  first.setHours(0, 0, 0, 0);
  first.setDate(first.getDate() - days + 1);
  const at = (day: number, h: number) => new Date(first.getFullYear(), first.getMonth(), first.getDate() + day, h).getTime() / 1000;
  const two = (n: number) => String(n).padStart(2, "0");
  return {
    first_day: `${first.getFullYear()}-${two(first.getMonth() + 1)}-${two(first.getDate())}`,
    cells: Array.from({ length: days }, (_, day) => Array.from({ length: 24 }, (_, h) => sumOf(kindsOf(busy(at(day, h)))))),
  };
}

export function previewWeekdayHeatmap(from: number, to: number, source?: string | null): LedgerWeekdayHeatmap {
  const grid = () => Array.from({ length: 7 }, () => Array<number>(24).fill(0));
  const [tokens, calls] = [grid(), grid()];
  const share = shareOf(SOURCES, source);
  for (let t = from; t < to; t += HOUR) {
    const w = busy(t) * share;
    if (w === 0) continue;
    const d = new Date(t * 1000);
    const day = (d.getDay() + 6) % 7;
    tokens[day][d.getHours()] += sumOf(kindsOf(w));
    calls[day][d.getHours()] += tallyOf(w).calls;
  }
  const cell_models = tokens.flatMap((row, weekday) => row.flatMap((n, hour) => (n > 0 ? [{ weekday, hour, model: MODELS[0][0], tokens: Math.round(n * MODELS[0][1]) }] : [])));
  return { tokens, calls, max: Math.max(...tokens.flat()), cell_models };
}

interface Seed {
  id: string;
  title: string;
  source: string;
  model: string;
  hoursAgo: number;
  /** Tokens each turn added; a negative number marks the turn that compacted what came before it. */
  added: number[];
  /** The turn whose cache had gone cold. */
  cold?: number;
}
const SEEDS: Seed[] = [
  { id: "u1", title: "给读书笔记小站加上全文搜索", source: "agent", model: "gpt-4o", hoursAgo: 1, added: [5200, 3100, 8600, 4200, 12_400, 6900, 9800, -3600, 4100, 7300, 2900, 5600], cold: 9 },
  { id: "u2", title: "周报怎么写更清楚", source: "chat", model: "gpt-4o-mini", hoursAgo: 3, added: [1400, 900, 2100, 1600] },
  { id: "u3", title: "每天早上看一眼 GitHub", source: "routine", model: "gpt-4o-mini", hoursAgo: 9, added: [3800, 2600] },
  { id: "u4", title: "把会议录音整理成待办", source: "chat", model: "gpt-4o-mini", hoursAgo: 26, added: [6400, 1900, 1200, 2400, 1700], cold: 3 },
  { id: "u5", title: "查一下 WebView2 的圆角限制", source: "agent", model: "gpt-4o", hoursAgo: 29, added: [4600, 9100, 7400, 5200, 3300, 6100, 4800] },
  { id: "u6", title: "搬家前要办的事", source: "chat", model: "gpt-4o-mini", hoursAgo: 52, added: [1100, 800, 1500] },
];

function detailOf(s: Seed): LedgerSessionDetail {
  const end = Math.floor(Date.now() / 1000) - s.hoursAgo * HOUR;
  let held = 0;
  const turns = s.added.map((n, i): LedgerSessionTurn => {
    const added = Math.abs(n);
    if (n < 0) held = Math.round(held * 0.2);
    const cold = s.cold === i;
    const kinds: TokenKinds = {
      input: Math.round(added * 0.6) + (cold ? held : 0),
      cache_write: 0,
      cache_read: cold ? 0 : held,
      reasoning: Math.round(added * 0.12),
      output: Math.round(added * 0.28),
    };
    held += added;
    return {
      id: i + 1,
      ts: end - (s.added.length - 1 - i) * 95,
      source: s.source,
      provider: "OpenAiCompatible",
      model: s.model,
      kinds,
      cost_micros: Math.round((kinds.input * 0.15 + kinds.cache_read * 0.075 + (kinds.output + kinds.reasoning) * 0.6) * (s.model === "gpt-4o" ? 16 : 1)),
      new_tokens: kinds.input + kinds.reasoning + kinds.output,
      context: kinds.input + kinds.cache_read,
      compacted: n < 0,
      cache_expired: cold,
    };
  });
  const add = (key: keyof TokenKinds) => turns.reduce((sum, t) => sum + t.kinds[key], 0);
  const total: LedgerTally = {
    calls: turns.length,
    kinds: { input: add("input"), cache_write: 0, cache_read: add("cache_read"), reasoning: add("reasoning"), output: add("output") },
    cost_micros: turns.reduce((sum, t) => sum + (t.cost_micros ?? 0), 0),
    unpriced_calls: 0,
  };
  return { session_id: s.id, title: s.title, updated_at: end, total, by_model: [[s.model, total]], turns, context_limit: 128_000 };
}

export function previewSessionUsage(search?: string, source?: string | null): LedgerSessionSummary[] {
  return SEEDS.filter((s) => (!source || s.source === source) && (!search || s.title.includes(search) || s.model.includes(search))).map((s) => {
    const d = detailOf(s);
    return {
      session_id: s.id,
      title: s.title,
      source: s.source,
      updated_at: d.updated_at,
      calls: d.turns.length,
      turns: d.turns.length,
      kinds: d.total.kinds,
      cost_micros: d.total.cost_micros,
      unpriced_calls: 0,
      models: [s.model],
      context_peak: Math.max(...d.turns.map((t) => t.context)),
      turn_bars: d.turns.map((t) => t.new_tokens),
    };
  });
}

export function previewSessionDetail(id: string): LedgerSessionDetail {
  return detailOf(SEEDS.find((s) => s.id === id)!);
}
