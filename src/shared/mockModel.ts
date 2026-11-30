import { AGENT_SCOPE_SPEC } from "./agentScope";
import { api } from "./ipc";
import {
  addDaysKey,
  extractReminderRepeat,
  normalizeReminderWhen,
  parseQuickEntry,
  shortMonthDay,
  smartReminderSlot,
} from "./lifeParser";
import { upsertPreviewSession } from "./lifePreview";
import type {
  AgentMode,
  AssistantEntryPlan,
  AssistantEntryRequest,
  ChatWebStep,
  EntryReceipt,
  FileChange,
  ToolCard,
} from "./types";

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
    let repeat = parsed.kind === "reminder" ? parsed.repeat ?? null : null;
    if (parsed.kind === "reminder") {
      when = when || parsed.when;
      text = parsed.text;
    } else {
      const rep = extractReminderRepeat(raw);
      if (rep.repeat) {
        repeat = rep.repeat;
        text = rep.rest;
      }
      if (!when) when = smartReminderSlot().when;
    }
    const refined = refineContent(text, detailed, "reminders");
    const plan: AssistantEntryPlan = {
      action: "add",
      target: "reminder",
      detail_level: detailed ? "detailed" : "concise",
      reason: req.whenHint ? "沿用你指定的时间并梳理提醒内容" : "未指定具体时间，自动匹配最近合适时段",
      payload: { when, text: refined, repeat },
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

export function buildMockWebSteps(userText: string, allowWeb: boolean): ChatWebStep[] {
  if (!allowWeb) return [];
  const clean = userText.replace(/^\[联网\]\s*/, "").trim();
  const urls = clean.match(/https?:\/\/[^\s)>"'，。]+/gi);
  if (urls && urls.length > 0) {
    return urls.slice(0, 2).map((u) => ({
      kind: "fetch",
      target: u,
      title: "网页正文精读",
      url: u,
      snippet: "已抓取并清洗正文结构，过滤导航栏与脚本噪点。",
    }));
  }
  const wantsWeb =
    userText.startsWith("[联网]") ||
    /最新|搜索|查一下|联网|文档|官网|是什么|发布|对比|报错|tauri|rust|react|汇率|新闻|changelog|来龙去脉|解读/i.test(clean);
  if (!wantsWeb) return [];

  const q = clean.slice(0, 28);
  const fetchUrl = /tauri/i.test(clean)
    ? "https://v2.tauri.app/release/"
    : /react/i.test(clean)
      ? "https://react.dev/blog"
      : /rust/i.test(clean)
        ? "https://blog.rust-lang.org/"
        : /新闻|来龙去脉|解读/.test(clean)
          ? "https://www.ithome.com/"
          : "https://docs.rs/releases";
  return [
    {
      kind: "search",
      target: q,
      title: `WebSearch · ${q}`,
      snippet: "检索最近发布的官方文档、更新日志与社区实战讨论。",
    },
    {
      kind: "fetch",
      target: fetchUrl,
      title: "官方文档与更新要点",
      url: fetchUrl,
      snippet: "已提取关键版本变更、API 注意事项与迁移建议。",
    },
  ];
}

export function redactSecrets(text: string): string {
  return text
    .replace(/\b(sk-[A-Za-z0-9_-]{8,})\b/g, (m) => `${m.slice(0, 5)}***${m.slice(-3)}`)
    .replace(/\b(ghp_[A-Za-z0-9]{8,})\b/g, (m) => `${m.slice(0, 6)}***${m.slice(-3)}`)
    .replace(/\b(Bearer\s+)[A-Za-z0-9._-]{10,}/gi, "$1***");
}

export function buildMockClipboardPrompt(clipText: string): { kindLabel: string; prompt: string; needWeb: boolean } {
  const clean = clipText.trim();
  if (/^https?:\/\/\S+$/i.test(clean)) {
    return {
      kindLabel: "网页链接",
      prompt: `精读这个剪贴板链接并提炼核心结论：\n${clean}`,
      needWeb: true,
    };
  }
  if (/^(?:diff --git|@@\s*-\d+|\+\+\+\s+\S+|---\s+\S+)/m.test(clean)) {
    return {
      kindLabel: "Git Diff",
      prompt: `帮我快速 Review 这段 Git Diff，指出潜在风险、边界漏项与改进建议：\n\`\`\`diff\n${clean.slice(0, 1400)}\n\`\`\``,
      needWeb: false,
    };
  }
  if (
    (/^\s*[\[{][\s\S]*[\]}]\s*$/.test(clean) && /"[\w-]+"\s*:/.test(clean)) ||
    (/^\s*\[[\w.-]+\]/m.test(clean) && /^\s*[\w.-]+\s*=/m.test(clean))
  ) {
    return {
      kindLabel: "结构化配置",
      prompt: `检查这段配置的结构与关键参数，指出不合理或容易踩坑的字段：\n\`\`\`\n${clean.slice(0, 1400)}\n\`\`\``,
      needWeb: false,
    };
  }
  if (/error|exception|panic|failed|traceback|timeout|报错|at\s+\S+:\d+/i.test(clean)) {
    return {
      kindLabel: "报错堆栈",
      prompt: `帮我定位这段报错的根因并给出可直接执行的修复方案：\n\`\`\`\n${clean.slice(0, 1200)}\n\`\`\``,
      needWeb: false,
    };
  }
  const letters = (clean.match(/[a-zA-Z]/g) ?? []).length;
  const cjk = (clean.match(/[\u4e00-\u9fff]/g) ?? []).length;
  if (letters > 24 && cjk * 3 < letters) {
    return {
      kindLabel: "英文文档",
      prompt: `把这段剪贴板内容翻译成自然流畅的中文，并提炼 2-3 个重点：\n${clean.slice(0, 1200)}`,
      needWeb: false,
    };
  }
  return {
    kindLabel: "文本片段",
    prompt: `帮我整理这段剪贴板内容；若包含待办或日程请顺手记进随手记：\n${clean.slice(0, 1200)}`,
    needWeb: false,
  };
}

export function buildMockChatText(userText: string, webSteps: ChatWebStep[] = []): string {
  const clean = userText.replace(/^\[联网\]\s*/, "").trim();
  const lower = clean.toLowerCase();
  if (webSteps.length > 0) {
    const primary = webSteps.find((s) => s.url) ?? webSteps[0];
    const cite = primary?.url ? `[${primary.title ?? primary.target}](${primary.url})` : "检索摘要";
    return [
      `已为你实时联网检索并核对公开资料（来源：${cite}）：`,
      `- **直接检索+精读**：普通对话默认自带 \`WebSearch\` 与 \`WebFetch\`，先定位高相关来源，再清洗正文结构作答。`,
      `- **核心结论**：关键信息已对齐最新页面内容，需要继续深挖细节或写入随手记可直接点下面追问。`,
      "FOLLOWUP: 总结成 3 条要点 | 存入随手记",
    ].join("\n");
  }
  if (/天气|几度/.test(lower)) {
    return [
      "今天南京晴，现在 14°C（最高 18°C / 最低 6°C），空气良。早晚温差比较大，出门记得带件薄外套。",
      "FOLLOWUP: 穿什么外套合适 | 今晚有雨吗",
    ].join("\n");
  }
  if (/总结|汇总|今天/.test(lower)) {
    return [
      "今天你已经完成了「喝够八杯水」，工作区还留着一份改好的 `sync.toml` 副本。剩下的随手记和提醒都在「随手记」里帮你排好了。",
      "FOLLOWUP: 生成今日小结 | 看看明天提醒",
    ].join("\n");
  }
  if (/error|exception|panic|timeout|报错|agent|并行|read|edit|重构|sync\.toml|fts5|sqlite/i.test(lower)) {
    return [
      "已定位根因：`sync.toml` 的 `timeout_ms = 500` 在弱网下过早触发超时。建议调至 `5000`，同时如果需要在 SQLite FTS5 中兜底中文子串检索，可以用触发器保持索引同步：",
      "```sql\nCREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN\n  DELETE FROM messages_fts WHERE session_id = old.session_id AND content = old.content;\nEND;\nSELECT id, title FROM sessions WHERE title LIKE '%中文%' OR id IN (SELECT session_id FROM messages WHERE content LIKE '%中文%');\n```",
      "FOLLOWUP: 检查关联测试 | 记进随手记",
    ].join("\n");
  }
  const parsed = parseQuickEntry(clean);
  if (parsed.kind === "reminder") {
    return [
      `没问题，已经顺手记下这件事，到时候会提前叫你。`,
      `LIFE:reminder|${parsed.when}|${parsed.text}${parsed.repeat ? `|${parsed.repeat}` : ""}`,
      "FOLLOWUP: 查看待办提醒 | 再设一个时间",
    ].join("\n");
  }
  if (parsed.kind === "habit") {
    return [
      `听起来是个不错的小节奏，我已经帮你放进日常习惯打卡里。`,
      `LIFE:habit|${parsed.title}`,
      "FOLLOWUP: 打开随手记看看 | 开始专注 25 分钟",
    ].join("\n");
  }
  if (parsed.kind === "countdown") {
    return [
      `这个日子我帮你记着，接近的时候会在 Today 和随手记里浮出来。`,
      `LIFE:countdown|${parsed.targetDate}|${parsed.title}`,
      "FOLLOWUP: 查看重要日子 | 生成随手记提醒",
    ].join("\n");
  }
  if (/别忘了|记得|顺手记|去买|体检|预约|下周|周末|明天要/.test(clean)) {
    const noteText = clean.replace(/^(对了|顺便说下|帮我记住|别忘了|记得)[，, ]*/, "").trim() || clean;
    return [
      `好的，这条我顺手放进你的「随手记」了，聊完随时可以点开确认。`,
      `LIFE:note|${noteText}`,
      "FOLLOWUP: 转为定时提醒 | 查看随手记",
    ].join("\n");
  }
  return [
    `收到：「${clean.slice(0, 48)}」。现在对话默认支持实时联网检索，也可直接按 \`Ctrl+K\` 快速跳到历史会话、记忆或提醒，或用 \`/clip\` 诊断剪贴板。`,
    "FOLLOWUP: 联网查一下 Tauri v2 最近更新了什么 | 每天 09:30 提醒我站会",
  ].join("\n");
}

export interface MockAgentRunPlan {
  scopeNote: string;
  readCards: ToolCard[];
  pendingCard?: ToolCard;
  approvedCard?: ToolCard;
  approvedSummary?: string;
  deniedSummary?: string;
  finalSummary: string;
  changes?: FileChange[];
}

export function buildMockAgentRun(task: string, mode: AgentMode): MockAgentRunPlan {
  const scope = AGENT_SCOPE_SPEC[mode];
  const baseId = Date.now();
  const readCards: ToolCard[] = [
    {
      id: `mc-${baseId}-1`,
      tool: "Search",
      summary: "“timeout_ms” · src-tauri/src",
      detail: null,
      status: "done",
      output: redactSecrets(
        "  src-tauri/src/sync.toml:4: timeout_ms = 500\n  src-tauri/src/sync.toml:5: api_token = sk-live9988aabbcc1122\n  src-tauri/src/net.rs:28: req.timeout(cfg.timeout_ms)"
      ),
      note: null,
    },
    {
      id: `mc-${baseId}-2`,
      tool: "Read",
      summary: "sync.toml · 1-24 行",
      detail: null,
      status: "done",
      output: "1\t[network]\n2\tretries = 2\n3\t# default 500ms\n4\ttimeout_ms = 500",
      note: null,
    },
  ];

  if (mode === "ReadOnly") {
    return {
      scopeNote: `已同步 [${scope.label}] 权限边界：${scope.antiWaste}`,
      readCards,
      finalSummary: [
        `当前处于**只读模式**，未尝试任何写/命令工具（避免无效拦截浪费轮次）。排查结论：`,
        `- \`src-tauri/src/sync.toml\` 第 4 行 \`timeout_ms = 500\` 过小，建议改为 \`5000\`。`,
        `- 改完后可运行 \`cargo check\` 验证配置加载。`,
      ].join("\n"),
    };
  }

  if (mode === "Plan") {
    return {
      scopeNote: `已同步 [${scope.label}] 权限边界：${scope.antiWaste}`,
      readCards: [
        ...readCards,
        {
          id: `mc-${baseId}-3`,
          tool: "Todo",
          summary: "1/3 已完成",
          detail: JSON.stringify([
            { content: "定位 timeout_ms 配置位置", status: "done" },
            { content: "将 sync.toml timeout_ms 调整为 5000", status: "in_progress" },
            { content: "运行 cargo check 验证", status: "pending" },
          ]),
          status: "done",
          output: null,
          note: null,
        },
      ],
      finalSummary: [
        `已完成只读摸底（全程未触发额外 Command 审批），**执行计划**：`,
        `1. 修改 \`sync.toml\` 第 4 行 \`timeout_ms = 500\` → \`5000\``,
        `2. 运行 \`cargo check\` 验证无报错`,
        `\n切到「默认 / Auto」或发送「按计划执行」后我再逐条发起修改。`,
      ].join("\n"),
    };
  }

  if (mode === "Default") {
    return {
      scopeNote: `已同步 [${scope.label}] 权限边界：读类免批直行，不调用 Command 替代查看，写操作先请示。`,
      readCards,
      pendingCard: {
        id: `mc-${baseId}-edit`,
        tool: "Edit",
        summary: "sync.toml",
        detail: "- timeout_ms = 500\n+ timeout_ms = 5000",
        status: "pending",
        output: null,
        note: "默认模式：修改文件前请你确认",
      },
      approvedCard: {
        id: `mc-${baseId}-edit`,
        tool: "Edit",
        summary: "sync.toml",
        detail: "- timeout_ms = 500\n+ timeout_ms = 5000",
        status: "done",
        output: "已修改 src-tauri/src/sync.toml",
        note: "你批准了",
      },
      approvedSummary: "已按你的批准把 `sync.toml` 中的 `timeout_ms` 从 `500` 更新为 `5000`。",
      deniedSummary: "你拒绝了本次修改，工作区文件保持原样。需要调整方案请直接告诉我。",
      finalSummary: "",
      changes: [{ kind: "修改", path: "src-tauri/src/sync.toml", added: 1, removed: 1 }],
    };
  }

  return {
    scopeNote: `已同步 [${scope.label}] 权限边界：${scope.autoAllow}（任务：${task.slice(0, 24)}）`,
    readCards: [
      ...readCards,
      {
        id: `mc-${baseId}-edit`,
        tool: "Edit",
        summary: "sync.toml",
        detail: "- timeout_ms = 500\n+ timeout_ms = 5000",
        status: "done",
        output: "已修改 src-tauri/src/sync.toml（自动容错缩进差异 · 第 4 行）",
        note: mode === "Auto" ? "工作区内自动通过" : null,
      },
      {
        id: `mc-${baseId}-life`,
        tool: "Life",
        summary: "add_reminder · 明天 09:30 复查弱网超时",
        detail: null,
        status: "done",
        output: "已写入提醒列表（支持 Agent 直接读写提醒与记忆本）",
        note: null,
      },
      {
        id: `mc-${baseId}-cmd`,
        tool: "Command",
        summary: "cargo check --quiet",
        detail: null,
        status: "done",
        output: "Finished `dev` profile target(s) in 0.84s",
        note: mode === "Auto" ? "安全审查通过" : null,
      },
    ],
    finalSummary: `已在 **${scope.label} 模式**下直行完成：把 \`sync.toml\` 的 \`timeout_ms\` 更新为 \`5000\`，且 \`cargo check\` 验证通过。`,
    changes: [{ kind: "修改", path: "src-tauri/src/sync.toml", added: 1, removed: 1 }],
  };
}

export function simulateMockAutoTitle(sessionId: string, userText: string, replyText: string) {
  const raw = userText.replace(/\s+/g, " ").trim();
  const title = raw.length > 18 ? `${raw.slice(0, 18)}…` : raw || "新建对话";
  const preview = replyText.split("\n").find((l) => l.trim() && !/^(LIFE|FOLLOWUP):/.test(l.trim())) ?? "";
  upsertPreviewSession(sessionId, title, preview.slice(0, 48), inferScene(raw, "闲聊"));
}

export async function streamMockLookupReply(
  preText: string,
  finalReply: string,
  onDelta: (chunk: string) => void,
  onReset: () => void,
  signal?: AbortSignal
): Promise<void> {
  await streamMockReply(preText, onDelta, signal);
  if (signal?.aborted) return;
  await new Promise((r) => setTimeout(r, 220));
  if (signal?.aborted) return;
  onReset();
  await streamMockReply(finalReply, onDelta, signal);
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
): Promise<EntryReceipt> {
  const levelLabel = plan.detail_level === "detailed" ? "详细" : "简略";
  const p = plan.payload;
  switch (plan.target) {
    case "note": {
      const content = p.content || p.text || p.title || "";
      if (!content.trim()) return { summary: "内容为空，未写入随手记", targetTab: "life" };
      await api.addLifeNote(content.trim());
      return { summary: `已添加到随手记（${levelLabel}）· ${content.trim()}`, targetTab: "life" };
    }
    case "habit": {
      const title = p.title || p.content || p.text || "";
      if (!title.trim()) return { summary: "内容为空，未写入习惯", targetTab: "life" };
      await api.addHabit(title.trim());
      return { summary: `已添加到习惯（${levelLabel}）· ${title.trim()}`, targetTab: "life" };
    }
    case "countdown": {
      const title = p.title || p.content || p.text || "";
      const date = p.target_date && /^\d{4}-\d{2}-\d{2}$/.test(p.target_date.trim())
        ? p.target_date.trim()
        : addDaysKey(1);
      if (!title.trim()) return { summary: "内容为空，未写入日子", targetTab: "life" };
      await api.addCountdown(title.trim(), date);
      return { summary: `已添加到日子（${shortMonthDay(date)}）· ${title.trim()}`, targetTab: "life" };
    }
    case "reminder": {
      const when = normalizeReminderWhen(p.when || smartReminderSlot().when);
      const text = p.text || p.content || p.title || "";
      if (!text.trim()) return { summary: "内容为空，未创建提醒", targetTab: "reminders" };
      await api.addReminder(when, text.trim(), null, p.repeat ?? null);
      return { summary: `已创建提醒（${levelLabel}）· ${when} ${text.trim()}`, targetTab: "reminders" };
    }
    case "memory": {
      const content = p.content || p.text || p.title || "";
      if (!content.trim()) return { summary: "内容为空，未写入记忆本", targetTab: "memory" };
      const editId = plan.action === "edit" ? p.id || fallbackEditId : undefined;
      await api.upsertMemory({
        id: editId,
        category: p.category || "偏好",
        scene: p.scene || "通用",
        content: content.trim(),
      });
      return {
        summary: `${editId ? "已更新" : "已写入"}记忆本（${levelLabel}）· [${p.category || "偏好"}] ${content.trim()}`,
        targetTab: "memory",
      };
    }
  }
}

/** Parses and silently executes `LIFE:...` protocol lines embedded in chat replies. */
export async function extractAndRunSilentLife(replyText: string): Promise<EntryReceipt[]> {
  const receipts: EntryReceipt[] = [];
  for (const raw of replyText.split("\n")) {
    const clean = raw.trim().replace(/^`+|`+$/g, "");
    if (!clean.startsWith("LIFE:")) continue;
    const body = clean.slice("LIFE:".length).trim();
    const parts = body.split("|").map((s) => s.trim());
    const kind = parts[0]?.toLowerCase();
    if (kind === "note" && parts[1]) {
      await api.addLifeNote(parts[1]);
      receipts.push({ summary: `已顺手记入随手记 · ${parts[1]}`, targetTab: "life" });
    } else if (kind === "habit" && parts[1]) {
      await api.addHabit(parts[1]);
      receipts.push({ summary: `已顺手加入习惯 · ${parts[1]}`, targetTab: "life" });
    } else if (kind === "countdown" && parts[1] && parts[2]) {
      const date = /^\d{4}-\d{2}-\d{2}$/.test(parts[1]) ? parts[1] : addDaysKey(1);
      await api.addCountdown(parts[2], date);
      receipts.push({ summary: `已顺手记入日子（${shortMonthDay(date)}）· ${parts[2]}`, targetTab: "life" });
    } else if (kind === "reminder" && parts[1] && parts[2]) {
      const when = normalizeReminderWhen(parts[1]);
      const repRaw = parts[3]?.toLowerCase();
      const repeat =
        repRaw === "daily" || repRaw === "workdays" || repRaw === "weekly" || repRaw === "monthly"
          ? repRaw
          : null;
      await api.addReminder(when, parts[2], null, repeat);
      receipts.push({ summary: `已顺手创建提醒 · ${when} ${parts[2]}`, targetTab: "reminders" });
    }
  }
  return receipts;
}
