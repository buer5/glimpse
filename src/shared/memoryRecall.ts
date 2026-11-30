import type { MemoryItem } from "./types";

export interface ScoredMemory {
  item: MemoryItem;
  score: number;
  reasons: string[];
}

function extractQueryTokens(query: string): string[] {
  const tokens = new Set<string>();
  const ascii = query.toLowerCase().match(/[a-z0-9_.-]{2,}/g) ?? [];
  for (const w of ascii) tokens.add(w);
  const cjkRuns = query.match(/[\u4e00-\u9fff]{2,}/g) ?? [];
  for (const run of cjkRuns) {
    const chars = Array.from(run);
    for (let i = 0; i < chars.length - 1; i++) {
      tokens.add(chars[i] + chars[i + 1]);
    }
  }
  return Array.from(tokens);
}

/**
 * Scores memories against the active scene and user query so relevant context
 * is surfaced first without bloating the prompt.
 */
export function scoreMemoriesForContext(
  memories: MemoryItem[],
  sceneTag: string,
  userQuery: string,
  limit = 12
): ScoredMemory[] {
  const tokens = extractQueryTokens(userQuery);
  const candidates = memories.filter((m) => m.category !== "待处理问题");
  const maxUpdated = candidates.reduce((acc, m) => Math.max(acc, m.updated_at), 1);
  const minUpdated = candidates.reduce((acc, m) => Math.min(acc, m.updated_at), maxUpdated);
  const span = Math.max(1, maxUpdated - minUpdated);

  const scored: ScoredMemory[] = candidates.map((item) => {
    let score = 0;
    const reasons: string[] = [];

    if (item.scene === sceneTag) {
      score += 30;
      reasons.push(`场景匹配(${sceneTag}) +30`);
    } else if (item.scene === "通用") {
      score += 8;
      reasons.push("通用场景 +8");
    }

    const hay = `${item.category} ${item.scene} ${item.content}`.toLowerCase();
    let kwScore = 0;
    const hitTerms: string[] = [];
    for (const tk of tokens) {
      if (hay.includes(tk)) {
        kwScore += 18;
        hitTerms.push(tk);
        if (kwScore >= 54) break;
      }
    }
    if (kwScore > 0) {
      score += kwScore;
      reasons.push(`关键词(${hitTerms.join("/")}) +${kwScore}`);
    }

    if (sceneTag === "开发" && item.category === "进行中项目") {
      score += 10;
      reasons.push("开发项目优先 +10");
    } else if (item.category === "偏好") {
      score += 6;
      reasons.push("长期偏好 +6");
    }

    const recency = Math.round(((item.updated_at - minUpdated) / span) * 8);
    if (recency > 0) {
      score += recency;
      reasons.push(`近况加权 +${recency}`);
    }

    return { item, score, reasons };
  });

  scored.sort((a, b) => b.score - a.score || b.item.updated_at - a.item.updated_at);
  return scored.slice(0, limit);
}

export function buildDynamicMemoryXml(memories: MemoryItem[], sceneTag: string, userQuery: string): string {
  const top = scoreMemoriesForContext(memories, sceneTag, userQuery, 6);
  if (top.length === 0) return "<user_memory>\n（暂无匹配记忆）\n</user_memory>";
  const lines = top.map(
    ({ item, score }) => `- [${item.category} / ${item.scene} · ${score}分] ${item.content}`
  );
  return `<user_memory scene="${sceneTag}" query="${userQuery.slice(0, 24)}">\n${lines.join("\n")}\n</user_memory>`;
}
