import type { CSSProperties } from "react";
import type { TokenKinds } from "../../shared/types";

export type TokenKindKey = keyof TokenKinds;

export const KIND_ORDER: TokenKindKey[] = ["input", "cache_write", "cache_read", "reasoning", "output"];

export const KIND_LABEL: Record<TokenKindKey, string> = {
  input: "新输入",
  cache_write: "缓存写入",
  cache_read: "缓存读取",
  reasoning: "推理",
  output: "输出",
};

/** A model as shown. Calls the ledger has no model for are booked as "unknown". */
export const modelName = (model: string) => (model === "unknown" ? "没记下型号" : model);

export interface HudTheme {
  light: boolean;
  ground: string;
  text: string;
  secondary: string;
  tertiary: string;
  card: string;
  border: string;
  divider: string;
  track: string;
  segment: string;
  selected: string;
  surface: string;
  input: string;
  output: string;
  cache: string;
  cacheWrite: string;
  reasoning: string;
  accent: string;
  warning: string;
  compaction: string;
  action: string;
  pick: string;
  heat: readonly [string, string, string, string, string];
}

export function hudTheme(light: boolean): HudTheme {
  return light
    ? {
        light: true,
        ground: "#f8f8f7",
        text: "#18181b",
        secondary: "#52525b",
        tertiary: "#71717a",
        card: "#ffffff",
        border: "rgba(15,15,20,.08)",
        divider: "rgba(15,15,20,.08)",
        track: "rgba(15,15,20,.09)",
        segment: "rgba(15,15,20,.06)",
        selected: "#ffffff",
        surface: "#ffffff",
        input: "#2563eb",
        output: "#d97706",
        cache: "#0d9488",
        cacheWrite: "#6366f1",
        reasoning: "#db2777",
        accent: "#2563eb",
        warning: "#b45309",
        compaction: "#d97706",
        action: "#2563eb",
        pick: "rgba(37,99,235,.07)",
        heat: ["rgba(15,15,20,.06)", "#dbeafe", "#93c5fd", "#3b82f6", "#1d4ed8"],
      }
    : {
        light: false,
        ground: "#0d0d0f",
        text: "#f4f4f5",
        secondary: "#c4c4cc",
        tertiary: "#8e8e98",
        card: "#141417",
        border: "rgba(255,255,255,.09)",
        divider: "rgba(255,255,255,.08)",
        track: "rgba(255,255,255,.10)",
        segment: "rgba(255,255,255,.07)",
        selected: "#1f1f24",
        surface: "#1a1a1f",
        input: "#3b82f6",
        output: "#f59e0b",
        cache: "#14b8a6",
        cacheWrite: "#818cf8",
        reasoning: "#ec4899",
        accent: "#3b82f6",
        warning: "#f59e0b",
        compaction: "#f59e0b",
        action: "#3b82f6",
        pick: "rgba(59,130,246,.12)",
        heat: ["rgba(255,255,255,.06)", "#172554", "#1d4ed8", "#3b82f6", "#93c5fd"],
      };
}

export function kindColor(t: HudTheme, k: TokenKindKey): string {
  switch (k) {
    case "input":
      return t.input;
    case "output":
      return t.output;
    case "cache_read":
      return t.cache;
    case "cache_write":
      return t.cacheWrite;
    case "reasoning":
      return t.reasoning;
  }
}

const PALETTE = ["#3b82f6", "#14b8a6", "#6366f1", "#f59e0b", "#ec4899", "#64748b"];

function seriesColor(id: string): string {
  const lower = id.toLowerCase();
  if (lower.includes("claude") || lower.includes("fable")) return "#818cf8";
  if (lower.includes("gpt") || lower.includes("openai")) return "#14b8a6";
  if (lower.includes("gemini") || lower.includes("google")) return "#3b82f6";
  if (lower.includes("deepseek")) return "#60a5fa";
  if (lower.includes("swe")) return "#0ea5e9";
  let hash = 0;
  for (const ch of id) hash = ((hash << 5) - hash + ch.charCodeAt(0)) | 0;
  return PALETTE[(hash >>> 0) % PALETTE.length];
}

/** A color per model. Models of one maker share its hue, each a step fainter than the one before it. */
export function seriesColors(ids: string[]): Map<string, string> {
  const used = new Map<string, number>();
  return new Map(
    ids.map((id) => {
      const hue = seriesColor(id);
      const nth = used.get(hue) ?? 0;
      used.set(hue, nth + 1);
      return [id, nth === 0 ? hue : `color-mix(in srgb, ${hue} ${Math.max(25, 100 - nth * 40)}%, var(--bg-surface))`];
    }),
  );
}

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

export function cardStyle(t: HudTheme, pad = "14px 19px 18px"): CSSProperties {
  return {
    borderRadius: "var(--radius-card)",
    border: "1px solid var(--border-hairline)",
    background: "var(--bg-surface)",
    boxShadow: "none",
    color: t.text,
    padding: pad,
    minWidth: 0,
  };
}

export function raisedCardStyle(t: HudTheme): CSSProperties {
  return {
    display: "grid",
    gap: 5,
    padding: "10px 14px",
    borderRadius: "var(--r-menu)",
    border: "1px solid var(--border-hairline)",
    background: "var(--bg-menu)",
    color: t.text,
    boxShadow: "var(--shadow-pop)",
    zIndex: 50,
    pointerEvents: "none",
  };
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

/** Donut slice path (radians, clockwise from 12 o'clock). */
export function arcPath(
  cx: number,
  cy: number,
  outer: number,
  inner: number,
  start: number,
  end: number,
): string {
  const sweep = Math.min(end - start, Math.PI * 2 - 1e-6);
  const stop = start + sweep;
  const at = (radius: number, angle: number) =>
    `${cx + radius * Math.sin(angle)},${cy - radius * Math.cos(angle)}`;
  const large = sweep > Math.PI ? 1 : 0;
  return [
    `M${at(outer, start)}`,
    `A${outer},${outer} 0 ${large} 1 ${at(outer, stop)}`,
    `L${at(inner, stop)}`,
    `A${inner},${inner} 0 ${large} 0 ${at(inner, start)}`,
    "Z",
  ].join(" ");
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
