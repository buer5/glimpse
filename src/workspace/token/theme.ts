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
        ground: "#f5f5f7",
        text: "#1d1d1f",
        secondary: "#6e6e73",
        tertiary: "#8e8e93",
        card: "#ffffff",
        border: "rgba(0,0,0,.06)",
        divider: "rgba(0,0,0,.08)",
        track: "rgba(0,0,0,.10)",
        segment: "rgba(0,0,0,.08)",
        selected: "#ffffff",
        surface: "#ffffff",
        input: "#398ad6",
        output: "#c26e12",
        cache: "#00a091",
        cacheWrite: "#9470cd",
        reasoning: "#c35f92",
        accent: "#1f9d55",
        warning: "#b7791f",
        compaction: "#d97706",
        action: "#0a6cdf",
        pick: "rgba(0,0,0,.05)",
        heat: ["rgba(0,0,0,.06)", "#c2e7cb", "#7ccb92", "#3a9d57", "#1d6b35"],
      }
    : {
        light: false,
        ground: "#282828",
        text: "#f5f5f7",
        secondary: "#98989d",
        tertiary: "#6e6e73",
        card: "rgba(255,255,255,.05)",
        border: "rgba(255,255,255,.12)",
        divider: "rgba(255,255,255,.10)",
        track: "rgba(255,255,255,.12)",
        segment: "rgba(255,255,255,.08)",
        selected: "rgba(255,255,255,.24)",
        surface: "#333333",
        input: "#6db0f4",
        output: "#e29858",
        cache: "#31c3b5",
        cacheWrite: "#b699eb",
        reasoning: "#e38ab5",
        accent: "#4ade80",
        warning: "#eab308",
        compaction: "#f59e0b",
        action: "#0a84ff",
        pick: "rgba(255,255,255,.07)",
        heat: ["rgba(255,255,255,.06)", "#0e4429", "#006d32", "#26a641", "#39d353"],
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

const PALETTE = ["#c084fc", "#60a5fa", "#2dd4bf", "#fb923c", "#f472b6", "#a3e635"];

export function seriesColor(id: string): string {
  const lower = id.toLowerCase();
  if (lower.includes("claude") || lower.includes("fable")) return "#d18b68";
  if (lower.includes("gpt") || lower.includes("openai")) return "#10a37f";
  if (lower.includes("gemini") || lower.includes("google")) return "#8e75ff";
  if (lower.includes("deepseek")) return "#60a5fa";
  if (lower.includes("swe")) return "#2dd4bf";
  let hash = 0;
  for (const ch of id) hash = ((hash << 5) - hash + ch.charCodeAt(0)) | 0;
  return PALETTE[(hash >>> 0) % PALETTE.length];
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

export function cardStyle(t: HudTheme, pad = "12px 14px"): CSSProperties {
  return {
    borderRadius: 10,
    border: `1px solid ${t.border}`,
    background: t.card,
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
    padding: 10,
    borderRadius: 8,
    border: `1px solid ${t.border}`,
    background: t.ground,
    color: t.text,
    boxShadow: "0 4px 16px rgba(0,0,0,.28)",
    zIndex: 50,
    pointerEvents: "none",
  };
}

export const numStyle: CSSProperties = {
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
