import { usdToCny } from "../../shared/currency";
import { formatM } from "../../shared/format";
import { api } from "../../shared/ipc";
import { parseQuickEntry, shortMonthDay } from "../../shared/lifeParser";
import type { AgentMode, LedgerTally, PanelTab, ScanDecision, StateSnapshot, ThinkingLevel, TodoItem } from "../../shared/types";
import { MODE_LABEL } from "../status";

/** What a slash command may touch: the panel store plus a few view details. */
export interface SlashContext {
  snap: StateSnapshot | null;
  activeSessionId: string | null;
  agentEnabled: boolean;
  agentMode: AgentMode;
  latestTodos: TodoItem[] | null;
  addNotice: (text: string) => void;
  addSummary: (text: string) => void;
  startNewChat: () => void;
  setTab: (t: PanelTab) => void;
  setAgentEnabled: (v: boolean) => void;
  setAgentMode: (m: AgentMode) => void;
  runAgentTask: (task: string, mode?: AgentMode) => void;
  goal: string | null;
  setGoal: (g: string | null) => void;
  lastReply: string | null;
  lastUserText: string | null;
  resend: (text: string) => void;
  startFocus: (minutes?: number, label?: string) => void;
  stopFocus: () => void;
  runWebQuery: (query: string) => void;
  smartPasteClipboard: () => Promise<void>;
  exportChatMarkdown: () => Promise<void>;
  openToday: () => void;
}

export interface SlashCommand {
  name: string;
  /** Shown after the name in the menu, e.g. "<plan|auto…>". */
  args?: string;
  desc: string;
  run: (ctx: SlashContext, arg: string) => void | Promise<void>;
}

const MODES: Record<string, { mode: AgentMode; label: string }> = {
  plan: { mode: "Plan", label: "Plan" },
  readonly: { mode: "ReadOnly", label: "只读" },
  default: { mode: "Default", label: "默认" },
  auto: { mode: "Auto", label: "Auto" },
  turbo: { mode: "Turbo", label: "Turbo" },
};

const THINK: Record<string, ThinkingLevel | null> = { off: null, 默认: null, low: "low", 低: "low", medium: "medium", 中: "medium", high: "high", 高: "high" };

const INIT_TASK =
  "/init：分析当前工作区，在根目录写一份 AGENTS.md，给以后在这里工作的 Agent 看。先用 Glob / List / Read 了解项目：用途、目录结构、技术栈、怎么安装依赖、怎么构建 / 运行 / 测试、代码风格和约定。AGENTS.md 只写读代码不容易直接看出、但每次都用得上的信息，分条、简短（100 行以内）；已经有 AGENTS.md 就在保留原有内容的基础上补充更新。";

const SECURITY_REVIEW_TASK =
  "/security-review：从安全角度审查工作区里还没提交的改动。先运行 `git status` 和 `git diff`（不是 git 仓库就说明并结束），重点找：命令或 SQL 注入、路径穿越、密钥或令牌写进代码或日志、不安全的反序列化、权限检查缺失、把用户输入直接拼进 shell 或 HTML。每条写清文件、位置、风险和修法，按严重程度排序；没发现问题也直说。这次只做审查，不修改文件。";

const REVIEW_TASK =
  "/review：审查工作区里还没提交的改动。先运行 `git status` 和 `git diff`（工作区不是 git 仓库就说明一下并结束），然后逐个文件看改动，指出 bug、遗漏的边界情况、和周围代码不一致的写法，按严重程度排序，每条写清文件、位置和建议的改法。这次只做审查，不修改文件。";

const tokens = formatM;

const DECISION_LABEL: Record<ScanDecision["decision"], string> = {
  tip: "提醒",
  chat: "闲聊",
  silent: "安静",
  held: "想说但忍住了",
  privacy: "看到隐私内容，闭眼",
  error: "出错",
};

/** `2 小时 5 分`, `12 分`. */
function duration(secs: number): string {
  const m = Math.round(secs / 60);
  return m >= 60 ? `${Math.floor(m / 60)} 小时${m % 60 ? ` ${m % 60} 分` : ""}` : `${m} 分`;
}

const SOURCE_LABEL: Record<string, string> = {
  chat: "对话",
  agent: "Agent",
  scan: "扫屏",
  voice: "语音",
  routine: "例行任务",
  upkeep: "整理",
};

export const SLASH_COMMANDS: SlashCommand[] = [
  {
    name: "help",
    desc: "列出所有命令",
    run: (ctx) =>
      ctx.addNotice(
        ["**可用命令**", ...SLASH_COMMANDS.map((c) => `- \`/${c.name}${c.args ? ` ${c.args}` : ""}\`：${c.desc}`)].join("\n")
      ),
  },
  { name: "clear", desc: "开始新对话", run: (ctx) => ctx.startNewChat() },
  {
    name: "compact",
    desc: "把当前对话压缩成摘要，后面的请求更省 token",
    run: async (ctx) => {
      if (!ctx.activeSessionId) {
        ctx.addNotice("对话变长后，可以用 /compact 把前文压缩成摘要。");
        return;
      }
      ctx.addNotice("正在压缩对话…");
      try {
        ctx.addSummary(await api.compactSession(ctx.activeSessionId));
      } catch (e) {
        ctx.addNotice(`压缩没有完成：${String(e)}`);
      }
    },
  },
  {
    name: "goal",
    args: "<要达成的条件 | clear>",
    desc: "设定目标：Agent 持续工作直到达成",
    run: (ctx, arg) => {
      if (!arg) {
        ctx.addNotice(ctx.goal ? `当前目标：${ctx.goal}。\`/goal clear\` 取消。` : "用法：`/goal 所有测试通过`。设定后，Agent 会一直做到目标达成，或者说明卡在哪里。");
        return;
      }
      if (["clear", "stop", "off", "reset", "cancel", "取消", "清除"].includes(arg.toLowerCase())) {
        ctx.setGoal(null);
        ctx.addNotice("目标已取消。");
        return;
      }
      ctx.setGoal(arg);
      if (!ctx.agentEnabled) ctx.setAgentEnabled(true);
      ctx.addNotice(`目标已设定：${arg}。接下来的 Agent 任务会一直做到它达成；发一条任务开始吧。`);
    },
  },
  {
    name: "plan",
    args: "<任务>",
    desc: "切到 Plan 模式：先调研出计划，再逐步审批执行",
    run: (ctx, arg) => {
      ctx.setAgentMode("Plan");
      if (arg) ctx.runAgentTask(arg, "Plan");
      else ctx.addNotice("已切换到 Plan 模式，发一条任务开始。");
    },
  },
  {
    name: "subagents",
    args: "[任务]",
    desc: "用子代理并行调研：各自查、只回传结论，省主对话的 token",
    run: (ctx, arg) => {
      if (!arg) {
        ctx.addNotice(
          [
            "**子代理**",
            "Agent 可以用 `Task` 工具把一项调研交给只读子代理：子代理在自己的上下文里查文件、读日志、抓网页，只把结论汇报回来，主对话保持精简。几项互不相关的调研会同时进行。",
            "- 现有类型：调研（只读：Read / List / Glob / Search / WebFetch，最多 12 步）",
            "- 用法：`/subagents 对比 A 和 B 两个目录的配置差异`，或者直接在任务里说「用子代理分别查……」",
          ].join("\n")
        );
        return;
      }
      ctx.runAgentTask(`${arg}\n\n（把可以独立进行的调研拆给 Task 子代理并行完成，你负责汇总结论和后续操作。）`);
    },
  },
  {
    name: "update",
    desc: "检查 Glimpse 有没有新版本",
    run: async (ctx) => {
      try {
        const info = await api.checkUpdate();
        ctx.addNotice(
          info.newer
            ? `**新版本 ${info.latest}**（当前 ${info.current}）\n\n${info.notes}\n\n在 设置 → 外观与自测 里点「安装 ${info.latest}」。`
            : `已是最新版本 ${info.current}。`
        );
      } catch (e) {
        ctx.addNotice(`检查更新没有完成：${String(e)}`);
      }
    },
  },
  {
    name: "detail",
    desc: "看上一次答复的详细版本：只显示这一次，不记进对话",
    run: async (ctx) => {
      if (!ctx.activeSessionId) {
        ctx.addNotice("有答复后，用 /detail 查看详细版本。");
        return;
      }
      ctx.addNotice("正在整理详细版本…");
      try {
        ctx.addNotice(await api.detailAnswer(ctx.activeSessionId));
      } catch (e) {
        ctx.addNotice(`详细版本没有生成：${String(e)}`);
      }
    },
  },
  {
    name: "btw",
    args: "<问题>",
    desc: "顺口问一句：不打断当前任务，也不记进对话",
    run: async (ctx, arg) => {
      if (!arg) {
        ctx.addNotice("用法：`/btw 这个报错一般是什么原因`。");
        return;
      }
      ctx.addNotice(`> ${arg}`);
      try {
        ctx.addNotice(await api.sideQuestion(ctx.activeSessionId, arg));
      } catch (e) {
        ctx.addNotice(`没有得到回答：${String(e)}`);
      }
    },
  },
  {
    name: "context",
    desc: "看看这段对话占了多少上下文",
    run: async (ctx) => {
      const u = await api.contextUsage(ctx.activeSessionId, ctx.agentEnabled);
      const total = u.system_tokens + u.conversation_tokens + u.tool_tokens;
      const pct = (n: number) => (total ? Math.round((n / total) * 100) : 0);
      const tips: string[] = [];
      if (u.tool_tokens > u.conversation_tokens && u.tool_tokens > 5000) tips.push("工具输出占了大头：`/compact` 压缩一下，或者让 Agent 把大范围查找交给子代理。");
      if (total > u.compact_at_tokens * 0.7) tips.push("快到自动压缩的长度了，可以先 `/compact`，或者 `/clear` 开新对话。");
      ctx.addNotice(
        [
          `**下一次请求约 ${tokens(total)} token**（汉字约 1 token，英文和代码约 3 到 4 个字符 1 token）`,
          `- 系统提示词：${tokens(u.system_tokens)}（${pct(u.system_tokens)}%）`,
          `- 对话内容：${tokens(u.conversation_tokens)}（${pct(u.conversation_tokens)}%）`,
          `- 工具输出：${tokens(u.tool_tokens)}（${pct(u.tool_tokens)}%）`,
          `- 共 ${u.messages} 条消息；约 ${tokens(u.compact_at_tokens)} token 时自动压缩`,
          ...tips.map((t) => `- ${t}`),
        ].join("\n")
      );
    },
  },
  {
    name: "rewind",
    desc: "撤销上一轮 Agent 对文件的改动",
    run: async (ctx) => {
      if (!ctx.activeSessionId) {
        ctx.addNotice("Agent 在这段对话里改过文件后，可以用 /rewind 撤销。");
        return;
      }
      try {
        const done = await api.rewindSession(ctx.activeSessionId);
        ctx.addNotice(["**已撤销上一轮的文件改动**", ...done.map((d) => `- ${d}`), "/rewind 还原 Write / Edit 的改动；命令（Command）带来的变化需要手动处理。"].join("\n"));
      } catch (e) {
        ctx.addNotice(String(e));
      }
    },
  },
  {
    name: "remind",
    args: "<时间> <内容> | clear",
    desc: "到点在角落提醒你，例如 /remind 30m 喝水、/remind 明天 09:00 开会",
    run: async (ctx, arg) => {
      const a = arg.trim();
      if (a === "clear") {
        const n = await api.cancelReminders(null);
        ctx.addNotice(n ? `取消了 ${n} 条提醒。` : "目前没有待办提醒。");
        return;
      }
      if (!a) {
        const list = await api.listReminders();
        const fmt = (ts: number) => new Date(ts * 1000).toLocaleString("zh-CN", { month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
        ctx.addNotice(
          list.length
            ? ["**待办提醒**", ...list.map((r) => `- ${fmt(r.due_at)} · ${r.text}`), "`/remind clear` 全部取消。"].join("\n")
            : "用法：`/remind 30m 喝水`、`/remind 18:30 开会`、`/remind 明天 09:00 交周报`。"
        );
        return;
      }
      // "明天 09:00 开会" keeps its day word with the time.
      const m = a.match(/^((?:今天|明天|后天)\s*\d{1,2}[:：]\d{2}|\d{4}-\d{2}-\d{2}\s+\d{1,2}:\d{2}|\S+)\s+([\s\S]+)$/);
      if (!m) {
        ctx.addNotice("用法：`/remind 30m 喝水`、`/remind 18:30 开会`、`/remind 明天 09:00 交周报`。");
        return;
      }
      try {
        ctx.addNotice(await api.addReminder(m[1], m[2], ctx.activeSessionId));
      } catch (e) {
        ctx.addNotice(String(e));
      }
    },
  },
  {
    name: "diff",
    desc: "列出这段对话里 Agent 改过的文件",
    run: async (ctx) => {
      const changes = ctx.activeSessionId ? await api.sessionChanges(ctx.activeSessionId) : [];
      ctx.addNotice(
        changes.length
          ? ["**这段对话里 Agent 改过的文件**（和改动前相比）", ...changes.map((c) => `- ${c}`), "要撤销上一轮的改动，用 /rewind。"].join("\n")
          : "Agent 用 Write / Edit 改过文件后，这里会列出来（统计本次启动以来的改动）。"
      );
    },
  },
  { name: "init", desc: "分析工作区，写一份 AGENTS.md 项目说明", run: (ctx) => ctx.runAgentTask(INIT_TASK) },
  { name: "review", desc: "审查工作区里未提交的改动", run: (ctx) => ctx.runAgentTask(REVIEW_TASK) },
  { name: "security-review", desc: "从安全角度审查未提交的改动", run: (ctx) => ctx.runAgentTask(SECURITY_REVIEW_TASK) },
  {
    name: "permissions",
    desc: "查看当前权限规则",
    run: (ctx) =>
      ctx.addNotice(
        [
          `**权限模式：${ctx.agentMode}**`,
          "- 读取类工具（Read / List / Glob / Search / WebFetch / Todo / Task）在所有模式下都直接执行。",
          "- Plan / 默认：每次修改和命令都先问你；只读：修改和命令一律不执行。",
          "- Auto：工作区内直接执行，命令先过安全审查，删除、写到工作区外、改写 git 历史、改系统设置、装软件、下载后执行会先问你。",
          "- Turbo：全部直接执行。",
          "切换：`/mode auto` 等，或输入框右下角的模式菜单。",
        ].join("\n")
      ),
  },
  {
    name: "mode",
    args: "<plan|readonly|default|auto|turbo>",
    desc: "切换 Agents 权限模式",
    run: (ctx, arg) => {
      const m = MODES[arg.toLowerCase()];
      if (!m) {
        ctx.addNotice(`当前权限模式：${ctx.agentMode}。用法：\`/mode plan\`、\`/mode auto\` 等。`);
        return;
      }
      if (m.mode === "Turbo") {
        ctx.addNotice("Turbo 会不经询问执行所有操作，请在输入框右下角的模式菜单里确认后开启。");
        return;
      }
      ctx.setAgentMode(m.mode);
      ctx.addNotice(`权限模式已切换为 ${m.label}。`);
    },
  },
  {
    name: "think",
    args: "<off|low|medium|high>",
    desc: "切换思考深度",
    run: async (ctx, arg) => {
      if (!(arg in THINK)) {
        ctx.addNotice("用法：`/think low`、`/think high`，`/think off` 回到模型默认。");
        return;
      }
      await api.setThinkingLevel(THINK[arg]);
      ctx.addNotice(`思考深度：${THINK[arg] ?? "模型默认"}。`);
    },
  },
  {
    name: "model",
    desc: "在轻量档和深度档之间切换",
    run: async (ctx) => {
      const next = ctx.snap?.model_tier === "Light" ? "Deep" : "Light";
      await api.setModelTier(next);
      ctx.addNotice(`已切换到${next === "Light" ? "轻量档" : "深度档"}。`);
    },
  },
  {
    name: "agents",
    desc: "打开或关闭 Agents 模式",
    run: (ctx) => {
      ctx.setAgentEnabled(!ctx.agentEnabled);
      ctx.addNotice(ctx.agentEnabled ? "已退出 Agents 模式。" : "已进入 Agents 模式。");
    },
  },
  {
    name: "cost",
    desc: "今天的 token 明细、缓存命中率和花费",
    run: async (ctx) => {
      const midnight = new Date();
      midnight.setHours(0, 0, 0, 0);
      const from = Math.floor(midnight.getTime() / 1000);
      const now = Math.floor(Date.now() / 1000);
      const [u, cfg, stats, recent] = await Promise.all([
        api.getTodayUsage(),
        api.getConfig(),
        api.ledgerStatistics({ from, to: now + 1, step: 3600 }),
        api.ledgerRecentTokens(),
      ]);
      const pct = cfg.daily_token_limit > 0 ? Math.round((u.total_tokens / cfg.daily_token_limit) * 100) : 0;
      const k = stats.total.kinds;
      const hit = Math.round((k.cache_read / Math.max(1, k.input + k.cache_write + k.cache_read)) * 100);
      const lines = [
        `今天（${u.date}）用了 ${tokens(u.total_tokens)} token，每日额度 ${tokens(cfg.daily_token_limit)} 的 ${pct}%。`,
        `- 新输入 ${tokens(k.input)} · 缓存写 ${tokens(k.cache_write)} · 缓存命中 ${tokens(k.cache_read)} · 推理 ${tokens(k.reasoning)} · 输出 ${tokens(k.output)}`,
        `- 缓存命中率 ${hit}%（命中 ÷ 全部输入）`,
      ];
      const priced = stats.total.calls - stats.total.unpriced_calls;
      if (priced > 0) {
        const usd = stats.total.cost_micros / 1e6;
        const missing = stats.total.unpriced_calls > 0 ? `；另有 ${stats.total.unpriced_calls} 次调用的模型没设单价，没算进去` : "";
        lines.push(`- 花费约 $${usd.toFixed(usd < 1 ? 4 : 2)}（¥${(usd * usdToCny()).toFixed(2)}）· ${stats.total.calls} 次调用${missing}`);
      } else if (stats.total.calls > 0) {
        lines.push(`- ${stats.total.calls} 次调用；在 设置 → 模型 → 单价 里填上模型单价就能算花费`);
      }
      if (cfg.daily_token_limit > u.total_tokens && recent > 0) {
        const hoursLeft = (cfg.daily_token_limit - u.total_tokens) / (recent / 2);
        const at = new Date(Date.now() + hoursLeft * 3600_000);
        lines.push(
          at.toDateString() === new Date().toDateString()
            ? `- 按这两小时的速度，约 ${at.toTimeString().slice(0, 5)} 用完今天的额度`
            : "- 按这两小时的速度，今天的额度用不完"
        );
      }
      const sum = (t: LedgerTally) => t.kinds.input + t.kinds.cache_write + t.kinds.cache_read + t.kinds.reasoning + t.kinds.output;
      const top = stats.by_model.slice(0, 3).map(([m, t]) => `${m} ${tokens(sum(t))}`);
      if (top.length > 0) lines.push(`- 按模型：${top.join(" · ")}`);
      const bySource = stats.by_source.map(([s, t]) => `${SOURCE_LABEL[s] ?? s} ${t.calls} 次`);
      if (bySource.length > 0) lines.push(`- 按用途：${bySource.join(" · ")}`);
      ctx.addNotice(lines.join("\n"));
    },
  },
  {
    name: "project",
    args: "<项目名|->",
    desc: "把这段对话归进项目（没有就新建）；- 移出项目；不带参数列出项目",
    run: async (ctx, arg) => {
      const name = arg.trim();
      if (!name) {
        const list = (await api.listProjects()).filter((p) => !p.archived);
        ctx.addNotice(
          list.length === 0
            ? "还没有项目。输入 /project 项目名 把这段对话归进一个新项目。"
            : ["项目：", ...list.map((p) => `- ${p.name} · ${p.sessions} 段对话`), "", "输入 /project 项目名 把这段对话归进去。"].join("\n")
        );
        return;
      }
      if (!ctx.activeSessionId) {
        ctx.addNotice("先发一条消息开始这段对话，再归进项目。");
        return;
      }
      const project = await api.assignSessionProject(ctx.activeSessionId, name === "-" ? null : name);
      ctx.addNotice(
        project
          ? `这段对话已归进项目「${project.name}」：之后会用上项目说明和项目记忆，新记下的事只留在项目里。`
          : "这段对话已移出项目。"
      );
    },
  },
  {
    name: "team",
    desc: "列出可以用 @称呼 点名的 Agent 同事",
    run: async (ctx) => {
      const team = await api.listBots();
      ctx.addNotice(
        [
          "在 Agents 模式里用 @称呼 开头点名；同事回复最后一行写「@另一位 要做的事」就会接力。",
          ...team.map((b) => `- @${b.handle} · ${b.name} · ${b.tier === "light" ? "轻量" : "深度"} · ${b.rules.slice(0, 40)}`),
          "在 设置 → Agents → 同事 里修改或添加。",
        ].join("\n")
      );
    },
  },
  {
    name: "pulse",
    desc: "今天各个应用在前台的时间（只看窗口，不截图）",
    run: async (ctx) => {
      const midnight = new Date();
      midnight.setHours(0, 0, 0, 0);
      const p = await api.activityPulse(Math.floor(midnight.getTime() / 1000), Math.floor(Date.now() / 1000) + 1);
      if (p.apps.length === 0) {
        ctx.addNotice("今天还没有记录。Glimpse 在你用电脑时每 15 秒看一眼前台是哪个应用，离开、锁屏、闭眼和隐私黑名单里的窗口不记。");
        return;
      }
      const hm = (ts: number) => new Date(ts * 1000).toTimeString().slice(0, 5);
      const span = p.first !== null && p.last !== null ? ` · ${hm(p.first)}–${hm(p.last)}` : "";
      ctx.addNotice(
        [
          `今天在电脑前约 ${duration(p.active_secs)}${span}`,
          ...p.apps.slice(0, 8).map((a) => `- ${a.app.replace(/\.exe$/i, "")} ${duration(a.secs)}`),
        ].join("\n")
      );
    },
  },
  {
    name: "scans",
    desc: "最近几次后台扫屏的判断：为什么开口、为什么安静",
    run: async (ctx) => {
      const list = await api.scanDecisions(10);
      if (list.length === 0) {
        ctx.addNotice("还没有后台扫屏的记录。");
        return;
      }
      const hm = (ts: number) => new Date(ts * 1000).toTimeString().slice(0, 5);
      ctx.addNotice(
        [
          "最近的后台扫屏：",
          ...list.map((d) => `- ${hm(d.ts)} ${d.app.replace(/\.exe$/i, "")} · ${DECISION_LABEL[d.decision]}${d.note ? `：${d.note}` : ""}`),
          "",
          "某个应用总被打扰，可以在 设置 → 感知 → 隐私黑名单 里加上它。",
        ].join("\n")
      );
    },
  },
  {
    name: "status",
    desc: "查看当前状态",
    run: async (ctx) => {
      const [u, cfg] = await Promise.all([api.getTodayUsage(), api.getConfig()]);
      const s = ctx.snap;
      ctx.addNotice(
        [
          "**当前状态**",
          `- 运行模式：${s ? MODE_LABEL[s.mode] : "未知"} · 模型：${s?.model_tier === "Deep" ? "深度档" : "轻量档"} · 思考：${s?.thinking_level ?? "模型默认"}`,
          `- Agents：${ctx.agentEnabled ? `开启 · 权限模式 ${ctx.agentMode}` : "关闭"}`,
          `- 工作区：\`${cfg.agent_workspace}\``,
          `- 今日用量：${tokens(u.total_tokens)} / ${tokens(cfg.daily_token_limit)} token`,
        ].join("\n")
      );
    },
  },
  {
    name: "todos",
    desc: "查看 Agent 的任务清单",
    run: (ctx) => {
      if (!ctx.latestTodos?.length) {
        ctx.addNotice("Agent 列出任务清单后，可以在这里查看进度。");
        return;
      }
      const mark = { done: "[x]", in_progress: "[>]", pending: "[ ]" } as const;
      ctx.addNotice(["**任务清单**", ...ctx.latestTodos.map((t) => `- ${mark[t.status]} ${t.content}`)].join("\n"));
    },
  },
  {
    name: "search",
    desc: "打开全局快速搜索与跳转面板 (Ctrl+K)",
    run: () => {
      window.dispatchEvent(new Event("glimpse:open-palette"));
    },
  },
  {
    name: "retry",
    desc: "把上一条消息重新发一遍",
    run: (ctx) => {
      if (!ctx.lastUserText) ctx.addNotice("发过消息后，可以用 /retry 重新发送上一条。");
      else ctx.resend(ctx.lastUserText);
    },
  },
  {
    name: "copy",
    desc: "复制上一条回复",
    run: async (ctx) => {
      if (!ctx.lastReply) {
        ctx.addNotice("有回复后就能复制。");
        return;
      }
      await navigator.clipboard.writeText(ctx.lastReply);
      ctx.addNotice("上一条回复已复制到剪贴板。");
    },
  },
  {
    name: "remember",
    args: "<一条事实>",
    desc: "记进记忆本，以后每次回答都会参考",
    run: async (ctx, arg) => {
      if (!arg) {
        ctx.addNotice("用法：`/remember 我的项目都用 pnpm`。");
        return;
      }
      await api.upsertMemory({ category: "偏好", scene: "通用", content: arg });
      ctx.addNotice(`记住了：${arg}`);
    },
  },
  {
    name: "note",
    args: "[内容]",
    desc: "打开随手记，或直接记下一句",
    run: async (ctx, arg) => {
      if (!arg) {
        ctx.setTab("life");
        return;
      }
      const parsed = parseQuickEntry(arg);
      if (parsed.kind === "habit") {
        await api.addHabit(parsed.title);
        ctx.addNotice(`已加入习惯：${parsed.title}`);
      } else if (parsed.kind === "countdown") {
        await api.addCountdown(parsed.title, parsed.targetDate);
        ctx.addNotice(`已记入日子：${shortMonthDay(parsed.targetDate)} ${parsed.title}`);
      } else if (parsed.kind === "reminder") {
        await api.addReminder(parsed.when, parsed.text, ctx.activeSessionId);
        ctx.addNotice(`已设提醒：${parsed.when} · ${parsed.text}`);
      } else {
        await api.addLifeNote(parsed.content);
        ctx.addNotice(`已记入随手记：${parsed.content}`);
      }
    },
  },
  {
    name: "focus",
    args: "[分钟|off] [标签]",
    desc: "开启轻量番茄专注计时，顶栏显示倒计时",
    run: (ctx, arg) => {
      const clean = arg.trim();
      if (/^(off|stop|结束|停止|取消)$/i.test(clean)) {
        ctx.stopFocus();
        return;
      }
      const m = /^(\d+)(?:\s+([\s\S]+))?$/.exec(clean);
      if (m) {
        ctx.startFocus(Number(m[1]), m[2]?.trim() || "专注");
        return;
      }
      ctx.startFocus(25, clean || "专注");
    },
  },
  {
    name: "web",
    args: "<问题或链接>",
    desc: "在对话中联网检索或读取网页并总结（对话默认已支持联网）",
    run: (ctx, arg) => {
      if (!arg) {
        ctx.addNotice("对话已默认开启联网；也可以用 `/web 关键词` 或直接粘贴链接查询。");
        return;
      }
      ctx.runWebQuery(arg);
    },
  },
  {
    name: "clip",
    desc: "读取剪贴板并自动判断报错、链接或翻译来分析",
    run: (ctx) => ctx.smartPasteClipboard(),
  },
  {
    name: "export",
    desc: "导出并复制当前对话的纯净 Markdown 纪要",
    run: (ctx) => ctx.exportChatMarkdown(),
  },
  { name: "today", desc: "打开 Today 今日概览与天气", run: (ctx) => ctx.openToday() },
  { name: "calendar", desc: "打开日程", run: (ctx) => ctx.setTab("schedule") },
  { name: "memory", desc: "打开记忆本", run: (ctx) => ctx.setTab("memory") },
  { name: "resume", desc: "打开历史会话，接着之前的对话聊", run: (ctx) => ctx.setTab("history") },
  { name: "config", desc: "打开设置", run: (ctx) => ctx.setTab("settings") },
];

/** `/name arg` → the command and its argument, or null when the input is not a known command. */
export function parseSlash(input: string): { cmd: SlashCommand; arg: string } | null {
  const m = /^\/(\S+)\s*([\s\S]*)$/.exec(input.trim());
  if (!m) return null;
  const cmd = SLASH_COMMANDS.find((c) => c.name === m[1].toLowerCase());
  return cmd ? { cmd, arg: m[2].trim() } : null;
}

/** Commands whose name starts with what follows the slash, for the menu. */
export function matchSlash(input: string): SlashCommand[] {
  const m = /^\/(\S*)$/.exec(input);
  if (!m) return [];
  const q = m[1].toLowerCase();
  return SLASH_COMMANDS.filter((c) => c.name.startsWith(q));
}
