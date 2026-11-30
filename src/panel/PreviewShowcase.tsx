import { useState, type ReactNode } from "react";
import { AGENT_SCOPE_SPEC, buildAgentScopePrompt } from "../shared/agentScope";
import { ChevronRightIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { patchPreviewState, simulateScanCare, togglePreviewUpdate } from "../shared/lifePreview";
import type { AgentMode } from "../shared/types";
import { usePanelStore } from "./store";

type ShowcaseKind = "all" | "visible" | "silent";

interface UpdateFeatureItem {
  id: string;
  kind: "visible" | "silent";
  area: string;
  title: string;
  desc: string;
  actionLabel: string;
  run: () => void;
  hasScopeDrawer?: boolean;
}

export function PreviewShowcase({
  children,
  onOpenSettingsLab,
}: {
  children: ReactNode;
  onOpenSettingsLab: () => void;
}) {
  const {
    isDark,
    tab,
    setTab,
    todayOpen,
    setTodayOpen,
    updateInfo,
    refreshTodayCache,
    submitAssistantEntry,
    sendMessage,
    startFocus,
    startNewChat,
    setAgentEnabled,
    setAgentMode,
    runAgentTask,
    exportChatMarkdown,
  } = usePanelStore();
  const [filter, setFilter] = useState<ShowcaseKind>("all");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [scopeOpen, setScopeOpen] = useState(false);
  const [scopePreviewMode, setScopePreviewMode] = useState<AgentMode>("ReadOnly");

  const items: UpdateFeatureItem[] = [
    {
      id: "01",
      kind: "visible",
      area: "可见升级 · Today 联动",
      title: "Today 常驻顶栏实时气温 · 新闻与待办可点直达",
      desc: "对话顶栏保留天气与实时气温，启动后台预热秒开；点任意新闻头条直接进对话联网解读。",
      actionLabel: "打开 Today",
      run: () => {
        void refreshTodayCache(false);
        setTodayOpen(true);
      },
    },
    {
      id: "02",
      kind: "visible",
      area: "可见升级 · 对话联网",
      title: "Chat 默认自带 WebSearch + WebFetch 与溯源折叠",
      desc: "普通对话默认开启联网能力，提问最新资料或粘贴链接自动检索抓取，回复顶部可展开核对来源。",
      actionLabel: "实测联网",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("Tauri v2 最近发布了什么新特性，帮我查一下", false);
      },
    },
    {
      id: "03",
      kind: "silent",
      area: "提示词 · 权限边界",
      title: "Agent 五档权限能力边界同步（防浪费）",
      desc: "每轮向 <permission_scope> 注入当前模式的免批范围、拦截红线与省轮次铁律（只读零写调用、默认禁 Command 代读）。",
      actionLabel: "试跑只读",
      hasScopeDrawer: true,
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("ReadOnly");
        runAgentTask("检查 sync.toml 超时原因并给出修复方案", "ReadOnly");
      },
    },
    {
      id: "04",
      kind: "visible",
      area: "可见升级 · 极简顶栏",
      title: "顶栏收束 · Agents 下沉输入栏且空态隐藏新对话",
      desc: "顶栏只留菜单、历史、（有更新时）升级箭头、Today 气温与固定/关闭；Agents 开关与输入工具对齐。",
      actionLabel: "看清爽首页",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        startNewChat();
        setTab("chat");
      },
    },
    {
      id: "05",
      kind: "visible",
      area: "可见升级 · 对话操控",
      title: "消息原地重发重编辑 · 回复一键重新生成与收放",
      desc: "用户消息悬停可收回输入框原地重编，末尾 AI 回复支持一键重试与随手记/记忆本切换收放。",
      actionLabel: "实测对话",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("总结一下今天，还差哪些没做", false);
      },
    },
    {
      id: "06",
      kind: "visible",
      area: "可见升级 · 提醒优化",
      title: "提醒一键推迟（+15m / +1h / 明早）与双击改字",
      desc: "悬停待办提醒可直接顺延 15 分钟、1 小时或明早 09:00，双击文案即可就地修改无需重录。",
      actionLabel: "打开提醒",
      run: () => {
        setTodayOpen(false);
        setTab("reminders");
      },
    },
    {
      id: "07",
      kind: "visible",
      area: "可见升级 · 记忆本",
      title: "记忆本实时快搜 + 双击原地秒改（免跳页）",
      desc: "顶部新增关键词快搜框，双击任意记忆文本即可就地修改并回车保存，保留底部 AI 整理输入框。",
      actionLabel: "打开记忆本",
      run: () => {
        setTodayOpen(false);
        setTab("memory");
      },
    },
    {
      id: "08",
      kind: "visible",
      area: "可见升级 · 重要日子",
      title: "倒数日就地改期 + 周期账单「+1月」一键顺延",
      desc: "房租、账单等每月固定日期点一下「+1月」直接推进到下个月同一天；双击可同时改名称与日期。",
      actionLabel: "打开随手记",
      run: () => {
        setTodayOpen(false);
        setTab("life");
      },
    },
    {
      id: "09",
      kind: "visible",
      area: "可见升级 · 就地编辑",
      title: "历史会话、习惯与随手记全支持双击就地编辑",
      desc: "会话标题、习惯条目与随手记悬停或双击即可原地改字，回车保存。",
      actionLabel: "查看历史",
      run: () => {
        setTodayOpen(false);
        setTab("history");
      },
    },
    {
      id: "10",
      kind: "visible",
      area: "可见升级 · 回执与追问",
      title: "隐藏内部 JSON 块 · `[查看 ›]` 直达与句末追问",
      desc: "自动录入时隐藏技术 JSON 结构并给出跳转链接；对话结尾附上最多 3 个低打扰追问建议。",
      actionLabel: "试一次录入",
      run: () => {
        setTodayOpen(false);
        void submitAssistantEntry({
          source: "life",
          target: "auto",
          rawText: "下周五前整理完 1.3.0 更新日志并归档",
        });
      },
    },
    {
      id: "11",
      kind: "visible",
      area: "可见升级 · 命令与更新",
      title: "`/focus` 专注计时、`/clip`、`/export` 与更新摘要",
      desc: "顶栏安静等宽 MM:SS 倒计时；支持 `/clip` 剪贴板分析、`/export` 导出 Markdown 与新版更新摘要。",
      actionLabel: "开启专注",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        startFocus(25, "专注开发");
      },
    },
    {
      id: "12",
      kind: "silent",
      area: "后端 · 常驻预热",
      title: "常驻后台 `spawn_today_loop` 与事件推送",
      desc: "Rust 端启动后即预拉天气/简报并按时段自动刷新，通过 `glimpse://today-updated` 同步前端。",
      actionLabel: "触发强刷",
      run: () => {
        void refreshTodayCache(true);
        setTodayOpen(true);
      },
    },
    {
      id: "13",
      kind: "silent",
      area: "后端 · 联网工具",
      title: "Chat 后端 `WebSearch` / `WebFetch` 代理穿透与续答",
      desc: "复用系统代理（Clash 等）完成关键词搜索与 HTML 正文清洗，流式回传溯源后生成完整回答。",
      actionLabel: "直抓链接",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("帮我读一下 https://v2.tauri.app/release/", false);
      },
    },
    {
      id: "14",
      kind: "silent",
      area: "Agents · 护栏",
      title: "重复调用与连续报错熔断（Tool Loop Guard）",
      desc: "同一参数连续重复执行或连续同错达到阈值自动拦截提醒换路，防止模型死循环空烧额度。",
      actionLabel: "看更新摘要",
      run: () => {
        if (!updateInfo?.newer) togglePreviewUpdate();
        onOpenSettingsLab();
      },
    },
    {
      id: "15",
      kind: "silent",
      area: "Agents · 子代理",
      title: "`Task` 子代理继承只读联网边界与并发限流",
      desc: "子代理通过 Semaphore(3) 控制并行数量上限并注入只读权限说明，多路调研不撞 API 限速。",
      actionLabel: "试跑 Auto",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("Auto");
        runAgentTask("并行调研 sync.toml 并完成超时修复", "Auto");
      },
    },
    {
      id: "16",
      kind: "silent",
      area: "Agents · 并发工具",
      title: "只读工具批次 `join_all` 并行执行",
      desc: "同一回合内的 Read / Search / Glob / WebSearch / WebFetch 并发执行，显著缩短往返耗时。",
      actionLabel: "试跑并行",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("Auto");
        runAgentTask("并行检查并更新 sync.toml 超时配置", "Auto");
      },
    },
    {
      id: "17",
      kind: "silent",
      area: "Agents · 审批体验",
      title: "默认模式禁 `Command` 代读 · 写入单次精准审批",
      desc: "查代码与目录一律走免批只读工具，仅在正式修改文件时弹出清晰 Diff 请求确认。",
      actionLabel: "试跑默认",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("Default");
        runAgentTask("排查 sync.toml 超时并改为 5000", "Default");
      },
    },
    {
      id: "18",
      kind: "silent",
      area: "Agents · 原生工具",
      title: "新增原生 `Life` 工具与 `Edit.old` 行号自剥离",
      desc: "Agents 可直接读写随手记/习惯，且 `Edit.old` 误带 `123\\t` 行号前缀时自动剥离匹配。",
      actionLabel: "模拟写入",
      run: () => {
        simulateScanCare();
        setTodayOpen(false);
        setTab("life");
      },
    },
    {
      id: "19",
      kind: "silent",
      area: "提示词 · 聊天感知",
      title: "闲聊自然语言静默提炼 `LIFE:`",
      desc: "日常对话提及待买、预约或习惯时，回复附带静默 `LIFE:` 指令自动写进随手记或提醒。",
      actionLabel: "模拟闲聊",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("对了，别忘了明天下午去楼下买咖啡豆", false);
      },
    },
    {
      id: "20",
      kind: "silent",
      area: "提示词 · 上下文",
      title: "轻量化 `<today_context>` 日常状态注入",
      desc: "常规对话轻量附带当日待完成习惯与临近日子摘要，不浪费 Token 却让回答更贴近今天。",
      actionLabel: "立即导出",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        void exportChatMarkdown();
      },
    },
    {
      id: "21",
      kind: "silent",
      area: "提示词 · 会话整理",
      title: "首轮对话结束后静默 `Auto-Title`",
      desc: "空白对话首轮完成后后台异步提炼 10 字以内短标题，历史列表清爽易扫。",
      actionLabel: "看历史标题",
      run: () => {
        setTodayOpen(false);
        setTab("history");
      },
    },
    {
      id: "22",
      kind: "silent",
      area: "后端 · 收尾通知",
      title: "20:30 晚间小结预生成 + 每小时静默更新推送",
      desc: "傍晚提前生成当日习惯与随手记小结；更新检查转为事件推送，前端零多余轮询。",
      actionLabel: "生成小结",
      run: () => {
        void api.generateEveningSummary().then(() => {
          setTodayOpen(false);
          setTab("life");
        });
      },
    },
  ];

  const visibleItems = items.filter((item) => filter === "all" || item.kind === filter);
  const visibleCount = items.filter((i) => i.kind === "visible").length;
  const silentCount = items.filter((i) => i.kind === "silent").length;

  return (
    <div
      className={`min-h-screen w-full flex items-center justify-center px-4 py-6 lg:px-8 ${
        isDark ? "bg-[#09090b] text-[#f4f4f5]" : "bg-[#e9e9e7] text-[#18181b]"
      }`}
    >
      <div className="w-full max-w-[1040px] grid grid-cols-1 lg:grid-cols-[420px_minmax(0,1fr)] gap-6 items-start justify-items-center lg:justify-items-stretch">
        <div className="w-[420px] flex flex-col">
          <div className="h-[27px] pb-1.5 flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
            <span className="font-mono-num">420 × 620 面板预览</span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => {
                  setTodayOpen(false);
                  setTab("chat");
                }}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  !todayOpen && tab === "chat" ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                对话
              </button>
              <button
                type="button"
                onClick={() => {
                  setTodayOpen(false);
                  setTab("life");
                }}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  !todayOpen && tab === "life" ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                随手记
              </button>
              <button
                type="button"
                onClick={() => setTodayOpen(true)}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  todayOpen ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                Today
              </button>
              <button
                type="button"
                onClick={() => togglePreviewUpdate()}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  updateInfo?.newer ? "text-[var(--accent)]" : ""
                }`}
              >
                {updateInfo?.newer ? "有更新" : "已最新"}
              </button>
              <button
                type="button"
                onClick={() => patchPreviewState({ theme: isDark ? "light" : "dark" })}
                className="hover:text-[var(--text-primary)] cursor-pointer"
              >
                {isDark ? "浅色" : "深色"}
              </button>
            </div>
          </div>
          <div className="relative w-[420px] h-[620px] rounded-[12px] border border-[var(--border-hairline)] shadow-[0_24px_64px_rgba(0,0,0,0.48)] overflow-hidden">
            {children}
          </div>
        </div>

        <aside className="w-full max-w-[420px] lg:max-w-none lg:mt-[27px] h-[540px] lg:h-[620px] rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] flex flex-col overflow-hidden">
          <div className="h-12 px-4 shrink-0 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2">
            <div className="min-w-0 flex items-baseline gap-2">
              <h2 className="text-[13.5px] font-semibold tracking-tight text-[var(--text-primary)] truncate">
                Glimpse 1.3.0 更新项目
              </h2>
              <span className="text-[11px] font-mono-num text-[var(--text-muted)] shrink-0">
                {items.length} 项演进 · 内置假模型
              </span>
            </div>
            <div className="ui-seg shrink-0">
              <button type="button" data-active={filter === "all"} onClick={() => setFilter("all")}>
                全部 <span className="font-mono-num">{items.length}</span>
              </button>
              <button type="button" data-active={filter === "visible"} onClick={() => setFilter("visible")}>
                可见 <span className="font-mono-num">{visibleCount}</span>
              </button>
              <button type="button" data-active={filter === "silent"} onClick={() => setFilter("silent")}>
                静默 <span className="font-mono-num">{silentCount}</span>
              </button>
            </div>
          </div>

          <ul className="flex-1 min-h-0 overflow-y-auto glass-scroll divide-y divide-[var(--border-hairline)]">
            {visibleItems.map((item) => {
              const active = activeId === item.id;
              return (
                <li
                  key={item.id}
                  className={`px-4 py-3 transition-colors ${
                    active ? "bg-[var(--accent-soft)]" : "hover:bg-[var(--bg-subtle)]"
                  }`}
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex items-center gap-2 text-[11px] text-[var(--text-muted)]">
                        <span className="font-mono-num">{item.id}</span>
                        <span>·</span>
                        <span>{item.area}</span>
                        {item.hasScopeDrawer && (
                          <button
                            type="button"
                            onClick={() => setScopeOpen((v) => !v)}
                            className="ml-1 text-[var(--accent)] hover:underline cursor-pointer"
                          >
                            {scopeOpen ? "收起边界规则" : "查看五档注入规则"}
                          </button>
                        )}
                      </div>
                      <div className="text-[13px] font-medium text-[var(--text-primary)] leading-snug">
                        {item.title}
                      </div>
                      <p className="text-[11.5px] leading-relaxed text-[var(--text-secondary)]">
                        {item.desc}
                      </p>
                      {item.hasScopeDrawer && scopeOpen && (
                        <div className="mt-2 pt-2 border-t border-[var(--border-hairline)] space-y-1.5">
                          <div className="flex flex-wrap gap-1">
                            {(Object.keys(AGENT_SCOPE_SPEC) as AgentMode[]).map((m) => (
                              <button
                                key={m}
                                type="button"
                                data-active={scopePreviewMode === m}
                                onClick={() => setScopePreviewMode(m)}
                                className="ui-chip text-[10.5px] h-6 px-2"
                              >
                                {AGENT_SCOPE_SPEC[m].label}
                              </button>
                            ))}
                          </div>
                          <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] leading-relaxed font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
                            {buildAgentScopePrompt(scopePreviewMode)}
                          </pre>
                        </div>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        setActiveId(item.id);
                        item.run();
                      }}
                      className="mt-1 h-7 px-2.5 shrink-0 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11.5px] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] flex items-center gap-1 transition-colors cursor-pointer"
                    >
                      <span>{item.actionLabel}</span>
                      <ChevronRightIcon className="w-3 h-3" />
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </aside>
      </div>
    </div>
  );
}
