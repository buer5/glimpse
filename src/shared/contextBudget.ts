export interface ContextBudgetInput {
  systemChars: number;
  memoryChars: number;
  todayChars: number;
  conversationChars: number;
  toolChars: number;
  limitChars?: number;
}

export interface ContextBudgetSegment {
  label: string;
  chars: number;
  pct: number;
  cacheable: boolean;
}

export interface ContextBudgetReport {
  totalChars: number;
  limitChars: number;
  usagePct: number;
  cacheablePct: number;
  status: "ok" | "prune" | "compact";
  recommendation: string;
  segments: ContextBudgetSegment[];
}

/**
 * Computes prompt-cache friendliness and context pressure across prompt segments
 * (mirroring the backend 30k prune / 60k compact thresholds).
 */
export function computeContextBudget(input: ContextBudgetInput): ContextBudgetReport {
  const limitChars = input.limitChars ?? 60_000;
  const totalChars =
    input.systemChars +
    input.memoryChars +
    input.todayChars +
    input.conversationChars +
    input.toolChars;
  const safeTotal = Math.max(1, totalChars);
  const usagePct = Math.min(100, Math.round((totalChars / Math.max(1, limitChars)) * 100));
  const cacheableChars = input.systemChars + input.memoryChars;
  const cacheablePct = totalChars > 0 ? Math.round((cacheableChars / safeTotal) * 100) : 100;

  const status: ContextBudgetReport["status"] =
    totalChars >= limitChars * 0.9 ? "compact" : totalChars >= limitChars * 0.5 ? "prune" : "ok";

  const recommendation =
    status === "compact"
      ? "接近上限 · 建议触发 /compact 摘要压缩前文"
      : status === "prune"
        ? "工具输出较多 · 将自动保留最近 2 轮并折叠早期输出"
        : "前缀稳定 · 保持 Prompt 缓存高命中";

  const raw: [string, number, boolean][] = [
    ["系统指令", input.systemChars, true],
    ["动态记忆", input.memoryChars, true],
    ["今日上下文", input.todayChars, false],
    ["对话正文", input.conversationChars, false],
    ["工具输出", input.toolChars, false],
  ];

  const segments: ContextBudgetSegment[] = raw.map(([label, chars, cacheable]) => ({
    label,
    chars,
    pct: totalChars > 0 ? Math.round((chars / safeTotal) * 100) : 0,
    cacheable,
  }));

  return { totalChars, limitChars, usagePct, cacheablePct, status, recommendation, segments };
}
