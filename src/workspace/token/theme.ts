import type { CSSProperties } from "react";
import type { TokenKinds } from "../../shared/types";

export type TokenKindKey = keyof TokenKinds;

/** From the bottom of a bar to its top. */
export const KIND_ORDER: readonly TokenKindKey[] = ["cache_read", "cache_write", "input", "reasoning", "output"];

export const KIND_LABEL: Record<TokenKindKey, string> = {
  input: "新输入",
  cache_write: "缓存写入",
  cache_read: "缓存读取",
  reasoning: "推理",
  output: "输出",
};

/** A model as shown. Calls the ledger has no model for are booked as "unknown". */
export const modelName = (model: string) => (model === "unknown" ? "没记下型号" : model);

/** The inks of the charts, from the theme. */
export const INK = {
  text: "var(--text-primary)",
  secondary: "var(--text-secondary)",
  tertiary: "var(--text-muted)",
  divider: "var(--border-hairline)",
  track: "var(--bg-subtle)",
  accent: "var(--accent)",
  pick: "var(--accent-soft)",
  warning: "var(--warning)",
} as const;

const accent = (percent: number) => `color-mix(in srgb, var(--accent) ${percent}%, var(--bg-surface))`;

/** One colour in five steps: the dearer the kind, the stronger. */
const KIND_STEP: Record<TokenKindKey, number> = { output: 100, reasoning: 78, input: 56, cache_write: 38, cache_read: 22 };
export const kindColor = (k: TokenKindKey) => accent(KIND_STEP[k]);

export const HEAT = ["var(--bg-subtle)", accent(25), accent(48), accent(72), accent(100)] as const;

export const tokensOfKinds = (k: TokenKinds): number =>
  k.input + k.cache_write + k.cache_read + k.reasoning + k.output;

export function compact(n: number): string {
  if (!Number.isFinite(n) || n === 0) return "0";
  const abs = Math.abs(n);
  if (abs >= 1e9) return `${(n / 1e9).toFixed(abs >= 1e10 ? 0 : 1)}B`;
  if (abs >= 1e6) return `${(n / 1e6).toFixed(abs >= 1e7 ? 0 : 1)}M`;
  if (abs >= 1e3) return `${(n / 1e3).toFixed(abs >= 1e4 ? 0 : 1)}k`;
  return String(Math.round(n));
}

export function integer(n: number): string {
  return Math.round(n).toLocaleString("en-US");
}

export function moneyShort(micros: number, unpriced = 0, calls = 1): string {
  if (calls - unpriced <= 0) return "—";
  const usd = micros / 1e6;
  if (usd === 0) return "免费";
  const digits = usd < 0.01 ? 4 : usd < 1 ? 3 : 2;
  return `≈$${usd.toFixed(digits)}${unpriced > 0 ? "+" : ""}`;
}

export const numStyle: CSSProperties = {
  fontFamily: "\"Plex Figures\", var(--font-sans)",
  wordSpacing: "0.14em",
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
};

/** Fritsch-Carlson monotone cubic curve (never overshoots peaks or dips below zero). */
export function smoothPath(points: [number, number][], continued = false): string {
  if (!points.length) return "";
  const start = `${continued ? "L" : "M"}${points[0][0]},${points[0][1]}`;
  if (points.length === 1) return start;
  const n = points.length;
  const secants: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    const dx = points[i + 1][0] - points[i][0];
    secants.push(dx === 0 ? 0 : (points[i + 1][1] - points[i][1]) / dx);
  }
  const tangents = points.map((_, i) => {
    if (i === 0) return secants[0];
    if (i === n - 1) return secants[n - 2];
    const a = secants[i - 1];
    const b = secants[i];
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  });
  let path = start;
  for (let i = 0; i < n - 1; i++) {
    const [x0, y0] = points[i];
    const [x1, y1] = points[i + 1];
    const third = (x1 - x0) / 3;
    path += ` C${x0 + third},${y0 + tangents[i] * third} ${x1 - third},${y1 - tangents[i + 1] * third} ${x1},${y1}`;
  }
  return path;
}

export function heatLevel(value: number, max: number): 0 | 1 | 2 | 3 | 4 {
  if (value <= 0 || max <= 0) return 0;
  const r = value / max;
  if (r < 0.2) return 1;
  if (r < 0.45) return 2;
  if (r < 0.72) return 3;
  return 4;
}

export function dayStartSec(daysAgo: number): number {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() - daysAgo);
  return Math.floor(d.getTime() / 1000);
}
