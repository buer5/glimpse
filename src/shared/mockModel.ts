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

/** `明天 09:00`, `14:00` or a full time, as the calendar writes it. */
function previewEventTime(when: string): string {
  if (/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/.test(when)) return when;
  const [first, second] = when.split(" ");
  if (second) return `${addDaysKey(first === "后天" ? 2 : 1)} ${second}`;
  return /^\d{2}:\d{2}$/.test(first) ? `${addDaysKey(0)} ${first}` : `${addDaysKey(1)} 10:00`;
}

/** What the preview answers to an entry, and how it files it. */
export function buildMockEntry(req: AssistantEntryRequest): { reply: string; run: () => Promise<EntryReceipt> } {
  const raw = req.rawText.trim();
  const parsed = parseQuickEntry(raw);
  const target = req.target === "auto" ? parsed.kind : req.target;

  if (target === "event") {
    const title = parsed.kind === "reminder" ? parsed.text : raw;
    const start = previewEventTime(parsed.kind === "reminder" ? parsed.when : "");
    const hour = String((Number(start.slice(11, 13)) + 1) % 24).padStart(2, "0");
    const fields = { title, start, end: `${start.slice(0, 11)}${hour}${start.slice(13)}`, repeat: null, until: null, location: null, notes: null };
    return {
      reply: `记好了：${shortMonthDay(start.slice(0, 10))} ${start.slice(11)} ${title}，开始前 10 分钟我会叫你。`,
      run: async () => {
        await api.saveCalendarEvent(null, fields);
        return { summary: `已加入日程 · ${start} ${title}`, targetTab: "schedule" };
      },
    };
  }
  if (target === "reminder") {
    const repeat = parsed.kind === "reminder" ? parsed.repeat ?? null : extractReminderRepeat(raw).repeat;
    const text = parsed.kind === "reminder" ? parsed.text : extractReminderRepeat(raw).rest;
    const when = normalizeReminderWhen(
      req.whenHint?.trim() || (parsed.kind === "reminder" ? parsed.when : smartReminderSlot().when)
    );
    return {
      reply: `好，${when} 提醒你${text}。`,
      run: async () => {
        await api.addReminder(when, text, null, repeat);
        return { summary: `已设提醒 · ${when} ${text}`, targetTab: "schedule" };
      },
    };
  }
  if (target === "routine") {
    return {
      reply: `好，每天 08:30 替你做这件事：${raw}。有结果时角落小球会告诉你。`,
      run: async () => {
        const routine = await api.saveRoutine(null, { prompt: raw, at: "08:30", repeat: "daily" });
        return { summary: `已加入例行任务 · ${routine.when} ${routine.name}`, targetTab: "schedule" };
      },
    };
  }
  if (target === "habit") {
    const title = parsed.kind === "habit" ? parsed.title : raw;
    return {
      reply: `已加入每天的习惯：${title}。`,
      run: async () => {
        await api.addHabit(title);
        return { summary: `已加入习惯 · ${title}`, targetTab: "life" };
      },
    };
  }
  if (target === "countdown") {
    const date = parsed.kind === "countdown" ? parsed.targetDate : addDaysKey(3);
    const title = parsed.kind === "countdown" ? parsed.title : raw;
    return {
      reply: `记下了这个日子：${shortMonthDay(date)} ${title}。`,
      run: async () => {
        await api.addCountdown(title, date);
        return { summary: `已加入重要日子 · ${shortMonthDay(date)} ${title}`, targetTab: "life" };
      },
    };
  }
  return {
    reply: `记进待办了：${raw}。`,
    run: async () => {
      await api.addLifeNote(raw);
      return { summary: `已加入待办 · ${raw}`, targetTab: "life" };
    },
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
      receipts.push({ summary: `已顺手创建提醒 · ${when} ${parts[2]}`, targetTab: "schedule" });
    }
  }
  return receipts;
}
