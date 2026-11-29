import { api } from "./ipc";
import { addDaysKey, normalizeReminderWhen, parseQuickEntry, shortMonthDay, smartReminderSlot } from "./lifeParser";
import type { AssistantEntryPlan, AssistantEntryRequest } from "./types";

function inferScene(text: string, fallback = "日常"): string {
  const lower = text.toLowerCase();
  if (/代码|开发|bug|api|git|rust|ts|react|pnpm|部署|构建|项目/.test(lower)) return "开发";
  if (/阅读|论文|书|笔记|文档|文章/.test(lower)) return "阅读";
  if (/买|购物|咖啡|茶|外卖|电影|旅行/.test(lower)) return "生活";
  return fallback;
}

function shouldUseDetailed(text: string, source: AssistantEntryRequest["source"]): boolean {
  if (text.length >= 26) return true;
  if (/[，,；;。]|因为|需要|顺便|步骤|计划|项目|配置/.test(text)) return true;
  if (source === "memory" && text.length >= 16) return true;
  return false;
}

function refineContent(raw: string, detailed: boolean, source: AssistantEntryRequest["source"]): string {
  const clean = raw.trim().replace(/\s+/g, " ");
  if (!detailed) {
    return clean.replace(/^(记住|帮我记一下|提醒我|每天|每日)\s*/, "").trim() || clean;
  }
  if (source === "memory") {
    return clean.endsWith("。") ? clean : `${clean}（由对话场景整理）`;
  }
  // 详细场景：尽量把长句整理成紧凑清晰的重点句
  return clean
    .replace(/^(帮我|请)?(记一下|记录一下|记住)\s*/, "")
    .replace(/，/g, " · ")
    .trim();
}

export function buildMockEntryPlan(req: AssistantEntryRequest): { leadText: string; plan: AssistantEntryPlan } {
  const raw = req.rawText.trim();
  const detailed = shouldUseDetailed(raw, req.source);
  const parsed = parseQuickEntry(raw);

  // 1. 记忆本来源（新增或编辑）
  if (req.source === "memory" || req.target === "memory") {
    const action: "add" | "edit" = req.editId ? "edit" : "add";
    const category =
      req.category ||
      (/每天|习惯|通常|总是/.test(raw) ? "习惯" : /在做|项目|开发|推进/.test(raw) ? "进行中项目" : "偏好");
    const scene = req.scene?.trim() || inferScene(raw, "通用");
    const content = refineContent(raw, detailed, "memory");
    const plan: AssistantEntryPlan = {
      action,
      target: "memory",
      detail_level: detailed ? "detailed" : "concise",
      reason: detailed ? "内容包含较多背景信息，已按场景提炼后写入记忆本" : "偏好较明确，保持精简直记",
      payload: { id: req.editId, category, scene, content },
    };
    return {
      leadText: `${action === "edit" ? "已按场景整理并修改这条记忆" : "已按场景整理并记进记忆本"}（${
        detailed ? "详细" : "简略"
      }）：「${content}」`,
      plan,
    };
  }

  // 2. 提醒页来源，或随手记页明确选了「提醒」
  if (req.source === "reminders" || req.target === "reminder") {
    let when = req.whenHint?.trim() || "";
    let text = raw;
    if (parsed.kind === "reminder") {
      when = when || parsed.when;
      text = parsed.text;
    } else if (!when) {
      when = smartReminderSlot().when;
    }
    const refined = refineContent(text, detailed, "reminders");
    const plan: AssistantEntryPlan = {
      action: "add",
      target: "reminder",
      detail_level: detailed ? "detailed" : "concise",
      reason: req.whenHint ? "沿用你指定的时间并梳理提醒内容" : "未指定具体时间，自动匹配最近合适时段",
      payload: { when, text: refined },
    };
    return {
      leadText: `好，设好了 ${when} 的提醒（${detailed ? "详细" : "简略"}）：「${refined}」`,
      plan,
    };
  }

  // 3. 随手记页（指定目标 or 自动判断）
  const effectiveTarget =
    req.target !== "auto"
      ? req.target
      : parsed.kind === "habit"
        ? "habit"
        : parsed.kind === "countdown"
          ? "countdown"
          : parsed.kind === "reminder"
            ? "reminder"
            : "note";

  if (effectiveTarget === "habit") {
    const title = parsed.kind === "habit" ? parsed.title : refineContent(raw, false, "life");
    const plan: AssistantEntryPlan = {
      action: "add",
      target: "habit",
      detail_level: "concise",
      reason: "属于每日重复动作，精简为习惯条目",
      payload: { title },
    };
    return {
      leadText: `已加入每日习惯（简略）：「${title}」`,
      plan,
    };
  }

  if (effectiveTarget === "countdown") {
    const targetDate =
      parsed.kind === "countdown"
        ? parsed.targetDate
        : new Date(Date.now() + 3 * 86400000).toISOString().slice(0, 10);
    const title = parsed.kind === "countdown" ? parsed.title : refineContent(raw, detailed, "life");
    const plan: AssistantEntryPlan = {
      action: "add",
      target: "countdown",
      detail_level: detailed ? "detailed" : "concise",
      reason: "包含明确日期节点，归入重要日子倒数",
      payload: { title, target_date: targetDate },
    };
    return {
      leadText: `已记进日子（${shortMonthDay(targetDate)}）：「${title}」`,
      plan,
    };
  }

  const content = refineContent(raw, detailed, "life");
  const plan: AssistantEntryPlan = {
    action: "add",
    target: "note",
    detail_level: detailed ? "detailed" : "concise",
    reason: detailed ? "信息较丰富，保留要点便于后续回看" : "零碎想法，保持一句话轻记",
    payload: { content },
  };
  return {
    leadText: `已记进随手记（${detailed ? "详细" : "简略"}）：「${content}」`,
    plan,
  };
}

export function buildMockChatText(userText: string): string {
  const lower = userText.toLowerCase();
  if (/天气|几度/.test(lower)) {
    return "今天南京晴，现在 14°C（最高 18°C / 最低 6°C），空气良。早晚温差比较大，出门记得带件薄外套。";
  }
  if (/总结|汇总|今天/.test(lower)) {
    return "今天你已经完成了「喝够八杯水」，工作区还留着一份改好的 `sync.toml` 副本。剩下的随手记和提醒都在「随手记」里帮你排好了。";
  }
  return `收到（网页测试假模型演示）：「${userText.slice(0, 48)}」。现在处于浏览器预览模式，你可以在随手记、提醒、记忆本底部输入内容，测试跳转过来由 AI 返回 JSON 自动填写与编辑的完整流程。`;
}

export async function streamMockReply(
  fullReply: string,
  onDelta: (chunk: string) => void,
  signal?: AbortSignal
): Promise<void> {
  const chars = Array.from(fullReply);
  const step = 4;
  for (let i = 0; i < chars.length; i += step) {
    if (signal?.aborted) return;
    onDelta(chars.slice(i, i + step).join(""));
    await new Promise((r) => setTimeout(r, 18));
  }
}

function normalizePlanTarget(rawTarget: unknown): AssistantEntryPlan["target"] | null {
  if (typeof rawTarget !== "string") return null;
  const k = rawTarget.trim().toLowerCase();
  if (k === "note" || k === "notes" || k === "随手记" || k === "备忘") return "note";
  if (k === "habit" || k === "habits" || k === "习惯") return "habit";
  if (k === "countdown" || k === "countdowns" || k === "日子" || k === "倒数日") return "countdown";
  if (k === "reminder" || k === "reminders" || k === "提醒") return "reminder";
  if (k === "memory" || k === "memories" || k === "记忆" || k === "记忆本") return "memory";
  return null;
}

function coerceEntryPlan(obj: unknown): AssistantEntryPlan | null {
  if (!obj || typeof obj !== "object") return null;
  const rec = obj as Record<string, unknown>;
  const target = normalizePlanTarget(rec.target ?? rec.type ?? rec.kind);
  if (!target) return null;
  const rawPayload =
    rec.payload && typeof rec.payload === "object"
      ? (rec.payload as AssistantEntryPlan["payload"])
      : {
          id: typeof rec.id === "string" ? rec.id : undefined,
          content: typeof rec.content === "string" ? rec.content : undefined,
          title: typeof rec.title === "string" ? rec.title : undefined,
          target_date: typeof rec.target_date === "string" ? rec.target_date : undefined,
          when: typeof rec.when === "string" ? rec.when : undefined,
          text: typeof rec.text === "string" ? rec.text : undefined,
          category: typeof rec.category === "string" ? rec.category : undefined,
          scene: typeof rec.scene === "string" ? rec.scene : undefined,
        };
  return {
    action: rec.action === "edit" ? "edit" : "add",
    target,
    detail_level: rec.detail_level === "detailed" ? "detailed" : "concise",
    reason: typeof rec.reason === "string" ? rec.reason : "",
    payload: rawPayload,
  };
}

export function parseAssistantPlans(replyText: string): AssistantEntryPlan[] {
  const candidates: string[] = [];
  for (const m of replyText.matchAll(/```(?:json)?\s*([\s\S]*?)```/gi)) {
    if (m[1]?.trim()) candidates.push(m[1].trim());
  }
  // Fallback: extract trailing bare JSON object or array if the model skipped fences.
  const firstBrace = replyText.indexOf("{");
  const lastBrace = replyText.lastIndexOf("}");
  if (firstBrace >= 0 && lastBrace > firstBrace) {
    candidates.push(replyText.slice(firstBrace, lastBrace + 1));
  }
  const firstBracket = replyText.indexOf("[");
  const lastBracket = replyText.lastIndexOf("]");
  if (firstBracket >= 0 && lastBracket > firstBracket) {
    candidates.push(replyText.slice(firstBracket, lastBracket + 1));
  }

  for (const raw of candidates) {
    try {
      const parsed = JSON.parse(raw) as unknown;
      if (Array.isArray(parsed)) {
        const list = parsed.map(coerceEntryPlan).filter((x): x is AssistantEntryPlan => x !== null);
        if (list.length > 0) return list;
      } else {
        const one = coerceEntryPlan(parsed);
        if (one) return [one];
      }
    } catch {
      // try next candidate
    }
  }
  return [];
}

export function parseAssistantPlan(replyText: string): AssistantEntryPlan | null {
  return parseAssistantPlans(replyText)[0] ?? null;
}

export async function executeAssistantPlan(
  plan: AssistantEntryPlan,
  fallbackEditId?: string
): Promise<string> {
  const levelLabel = plan.detail_level === "detailed" ? "详细" : "简略";
  const p = plan.payload;
  switch (plan.target) {
    case "note": {
      const content = p.content || p.text || p.title || "";
      if (!content.trim()) return "内容为空，未写入随手记";
      await api.addLifeNote(content.trim());
      return `已添加到随手记（${levelLabel}）· ${content.trim()}`;
    }
    case "habit": {
      const title = p.title || p.content || p.text || "";
      if (!title.trim()) return "内容为空，未写入习惯";
      await api.addHabit(title.trim());
      return `已添加到习惯（${levelLabel}）· ${title.trim()}`;
    }
    case "countdown": {
      const title = p.title || p.content || p.text || "";
      const date = p.target_date && /^\d{4}-\d{2}-\d{2}$/.test(p.target_date.trim())
        ? p.target_date.trim()
        : addDaysKey(1);
      if (!title.trim()) return "内容为空，未写入日子";
      await api.addCountdown(title.trim(), date);
      return `已添加到日子（${shortMonthDay(date)}）· ${title.trim()}`;
    }
    case "reminder": {
      const when = normalizeReminderWhen(p.when || smartReminderSlot().when);
      const text = p.text || p.content || p.title || "";
      if (!text.trim()) return "内容为空，未创建提醒";
      await api.addReminder(when, text.trim(), null);
      return `已创建提醒（${levelLabel}）· ${when} ${text.trim()}`;
    }
    case "memory": {
      const content = p.content || p.text || p.title || "";
      if (!content.trim()) return "内容为空，未写入记忆本";
      const editId = plan.action === "edit" ? p.id || fallbackEditId : undefined;
      await api.upsertMemory({
        id: editId,
        category: p.category || "偏好",
        scene: p.scene || "通用",
        content: content.trim(),
      });
      return `${editId ? "已更新" : "已写入"}记忆本（${levelLabel}）· [${p.category || "偏好"}] ${content.trim()}`;
    }
  }
}
