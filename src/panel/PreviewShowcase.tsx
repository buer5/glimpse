import { useEffect, useState, type ReactNode } from "react";
import { computeContextBudget } from "../shared/contextBudget";
import { ChevronRightIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { patchPreviewState, togglePreviewUpdate } from "../shared/lifePreview";
import { buildDynamicMemoryXml, scoreMemoriesForContext } from "../shared/memoryRecall";
import { buildMockClipboardPrompt } from "../shared/mockModel";
import type { MemoryItem } from "../shared/types";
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
  hasMemoryDrawer?: boolean;
  hasBudgetDrawer?: boolean;
}

const BUDGET_PRESETS = {
  light: {
    label: "轻量对话",
    systemChars: 2400,
    memoryChars: 580,
    todayChars: 310,
    conversationChars: 1650,
    toolChars: 0,
  },
  tools: {
    label: "多轮工具",
    systemChars: 3800,
    memoryChars: 640,
    todayChars: 0,
    conversationChars: 4200,
    toolChars: 24500,
  },
  compact: {
    label: "逼近压缩",
    systemChars: 3800,
    memoryChars: 640,
    todayChars: 0,
    conversationChars: 14200,
    toolChars: 38400,
  },
} as const;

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
    setPaletteOpen,
    sendMessage,
    startFocus,
    setAgentEnabled,
    setAgentMode,
    runAgentTask,
    addNotice,
  } = usePanelStore();
  const [filter, setFilter] = useState<ShowcaseKind>("all");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [memoryOpen, setMemoryOpen] = useState(false);
  const [budgetOpen, setBudgetOpen] = useState(false);
  const [budgetPreset, setBudgetPreset] = useState<keyof typeof BUDGET_PRESETS>("tools");
  const [recallScene, setRecallScene] = useState<"开发" | "阅读" | "生活">("开发");
  const [recallQuery, setRecallQuery] = useState("SQLite FTS5 搜索");
  const [memories, setMemories] = useState<MemoryItem[]>([]);

  useEffect(() => {
    api.listMemories().then(setMemories).catch(() => {});
  }, []);

  const items: UpdateFeatureItem[] = [
    {
      id: "01",
      kind: "visible",
      area: "可见修复 · 更新抽屉",
      title: "设置页「更新详情」底部抽屉 + Markdown 渲染",
      desc: "修复更新详情直接平铺的问题：默认只显示「详情」与「更新到 1.5.0」，点击详情以 Today 同款底部抽屉弹出并支持完整 Markdown 排版。",
      actionLabel: "看更新抽屉",
      run: () => {
        if (!updateInfo?.newer) togglePreviewUpdate();
        onOpenSettingsLab();
      },
    },
    {
      id: "02",
      kind: "visible",
      area: "可见升级 · 专注弹出",
      title: "专注徽章弹出面板（+5 分钟延展 · 进度条 · 防误触结束）",
      desc: "点击顶栏专注倒计时不再直接取消，而是展开紧凑弹出卡：展示进度条，支持一键 +5 分钟延展或确认结束。",
      actionLabel: "开启专注",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        startFocus(25, "深度编码");
      },
    },
    {
      id: "03",
      kind: "visible",
      area: "可见升级 · 对话效率",
      title: "输入框 `↑ / ↓` 历史指令回溯 + AI 回复「引用追问」",
      desc: "空输入框按 ↑/↓ 回溯本轮历史提问并暂存未发草稿；AI 回复工具栏新增引号按钮，一键引用摘要到输入框追问。",
      actionLabel: "实测对话",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("总结一下今天，还差哪些没做", false);
      },
    },
    {
      id: "04",
      kind: "visible",
      area: "可见升级 · 审批视图",
      title: "Agent 审批栏彩色 Diff 视图 + `Life`/`Task` 工具语义归类",
      desc: "默认模式下请求改文件时，审批栏展开直接显示红绿增删 Diff；工具摘要与图标同步识别 Life 与 Task 子代理。",
      actionLabel: "试跑默认",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("Default");
        runAgentTask("排查 sync.toml 超时并改为 5000", "Default");
      },
    },
    {
      id: "05",
      kind: "visible",
      area: "可见升级 · 随手记",
      title: "习惯 7 日连续点阵 + 未完成筛选 + 一键问 Glimpse 拆步骤",
      desc: "习惯右侧新增 7 日连续打卡点阵；随手记支持切换「仅未完成」，悬停可让 Glimpse 拆解可执行步骤。",
      actionLabel: "打开随手记",
      run: () => {
        setTodayOpen(false);
        setTab("life");
      },
    },
    {
      id: "06",
      kind: "visible",
      area: "可见升级 · 提醒分组",
      title: "提醒按「今天 / 之后」分组 + 剩余时间倒数",
      desc: "今日提醒与后续排期自动分组并统计数量，当天提醒额外附带 `45 分钟后` 等直观剩余时长。",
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
      title: "记忆本来源筛选（自动 / 手动）+ 引用到对话 + 一键复制快照",
      desc: "支持按自动提炼/手动录入筛选记忆、导出当前列表为 Markdown，或一键引用到对话背景中。",
      actionLabel: "打开记忆本",
      run: () => {
        setTodayOpen(false);
        setTab("memory");
      },
    },
    {
      id: "08",
      kind: "visible",
      area: "可见升级 · 快速面板与快捷键",
      title: "`Ctrl+K` 分组快搜面板 + 设置页快捷键速查抽屉",
      desc: "快搜面板按会话/生活/记忆/动作分组，支持 Tab 切类与直接发起提问；设置页新增快捷键速查底部抽屉。",
      actionLabel: "打开 Ctrl+K",
      run: () => {
        setTodayOpen(false);
        setPaletteOpen(true);
      },
    },
    {
      id: "09",
      kind: "silent",
      area: "静默 · 上下文预算",
      title: "Prompt 缓存前缀保护与上下文分段预算守卫",
      desc: "将稳定系统指令与动态记忆固定在前部，按 30k 自动裁剪旧工具输出、60k 自动摘要压缩并估算缓存命中率。",
      actionLabel: "看预算模型",
      hasBudgetDrawer: true,
      run: () => {
        setBudgetOpen(true);
      },
    },
    {
      id: "10",
      kind: "silent",
      area: "静默 · 剪贴板 v2",
      title: "剪贴板 6 类意图识别（Git Diff / JSON-TOML / 报错 / 链接 / 英文 / 待办）",
      desc: "`/clip` 升级结构化识别，面对 Git Diff 或配置文件直接发起对应 Review 与排坑建议。",
      actionLabel: "试识别 Diff",
      run: () => {
        const sample = [
          "diff --git a/src/sync.toml b/src/sync.toml",
          "@@ -2,4 +2,4 @@",
          " retries = 2",
          "-timeout_ms = 500",
          "+timeout_ms = 5000",
        ].join("\n");
        const parsed = buildMockClipboardPrompt(sample);
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        addNotice(`已识别剪贴板内容类型：${parsed.kindLabel}`);
        void sendMessage(parsed.prompt, false);
      },
    },
    {
      id: "11",
      kind: "silent",
      area: "静默 · 安全脱敏",
      title: "工具输出密钥自动脱敏 + `Life` 全量工具闭环",
      desc: "在工具结果回传展示前自动掩码 `sk-` / `ghp_` / `Bearer` 等凭证，同时打通 Agent 写入循环提醒与记忆。",
      actionLabel: "试跑 Auto",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("Auto");
        runAgentTask("排查 sync.toml 超时并记录明日复查提醒", "Auto");
      },
    },
    {
      id: "12",
      kind: "silent",
      area: "静默 · 记忆召回",
      title: "动态场景 + 关键词记忆召回评分引擎",
      desc: "按当前场景、问题关键词命中与近期活跃度评分动态筛选注入 `<user_memory>`，不浪费 Token。",
      actionLabel: "看召回评分",
      hasMemoryDrawer: true,
      run: () => {
        setMemoryOpen(true);
      },
    },
  ];

  const visibleItems = items.filter((item) => filter === "all" || item.kind === filter);
  const visibleCount = items.filter((i) => i.kind === "visible").length;
  const silentCount = items.filter((i) => i.kind === "silent").length;
  const scoredMemories = scoreMemoriesForContext(memories, recallScene, recallQuery, 5);
  const budgetReport = computeContextBudget(BUDGET_PRESETS[budgetPreset]);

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
                onClick={() => setPaletteOpen((v) => !v)}
                className="hover:text-[var(--text-primary)] font-mono-num cursor-pointer"
              >
                Ctrl+K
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
                Glimpse 1.5.0 更新项目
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
                        {item.hasMemoryDrawer && (
                          <button
                            type="button"
                            onClick={() => setMemoryOpen((v) => !v)}
                            className="ml-1 text-[var(--accent)] hover:underline cursor-pointer"
                          >
                            {memoryOpen ? "收起评分" : "查看召回评分"}
                          </button>
                        )}
                        {item.hasBudgetDrawer && (
                          <button
                            type="button"
                            onClick={() => setBudgetOpen((v) => !v)}
                            className="ml-1 text-[var(--accent)] hover:underline cursor-pointer"
                          >
                            {budgetOpen ? "收起预算" : "查看预算模型"}
                          </button>
                        )}
                      </div>
                      <div className="text-[13px] font-medium text-[var(--text-primary)] leading-snug">
                        {item.title}
                      </div>
                      <p className="text-[11.5px] leading-relaxed text-[var(--text-secondary)]">
                        {item.desc}
                      </p>
                      {item.hasBudgetDrawer && budgetOpen && (
                        <div className="mt-2 pt-2 border-t border-[var(--border-hairline)] space-y-2">
                          <div className="flex items-center justify-between gap-2">
                            <div className="flex gap-1">
                              {(Object.keys(BUDGET_PRESETS) as (keyof typeof BUDGET_PRESETS)[]).map((k) => (
                                <button
                                  key={k}
                                  type="button"
                                  data-active={budgetPreset === k}
                                  onClick={() => setBudgetPreset(k)}
                                  className="ui-chip text-[10.5px] h-6 px-2"
                                >
                                  {BUDGET_PRESETS[k].label}
                                </button>
                              ))}
                            </div>
                            <span className="font-mono-num text-[10.5px] text-[var(--accent)]">
                              占用 {budgetReport.usagePct}% · 可缓存 {budgetReport.cacheablePct}%
                            </span>
                          </div>
                          <div className="ui-meter" data-level={budgetReport.status === "compact" ? "danger" : budgetReport.status === "prune" ? "warn" : undefined}>
                            <span style={{ width: `${budgetReport.usagePct}%` }} />
                          </div>
                          <div className="grid grid-cols-5 gap-1.5 text-[10.5px]">
                            {budgetReport.segments.map((seg) => (
                              <div key={seg.label} className="min-w-0">
                                <div className="text-[var(--text-muted)] truncate">{seg.label}</div>
                                <div className="font-mono-num text-[var(--text-primary)]">
                                  {seg.chars} ({seg.pct}%)
                                </div>
                              </div>
                            ))}
                          </div>
                          <div className="text-[10.5px] text-[var(--text-secondary)]">
                            策略：{budgetReport.recommendation}
                          </div>
                        </div>
                      )}
                      {item.hasMemoryDrawer && memoryOpen && (
                        <div className="mt-2 pt-2 border-t border-[var(--border-hairline)] space-y-2">
                          <div className="flex flex-wrap items-center gap-1.5">
                            {(["开发", "阅读", "生活"] as const).map((sc) => (
                              <button
                                key={sc}
                                type="button"
                                data-active={recallScene === sc}
                                onClick={() => setRecallScene(sc)}
                                className="ui-chip text-[10.5px] h-6 px-2"
                              >
                                {sc}
                              </button>
                            ))}
                            <input
                              value={recallQuery}
                              onChange={(e) => setRecallQuery(e.target.value)}
                              placeholder="输入问题测试召回关键词…"
                              className="ui-input !h-6 !text-[11px] flex-1 min-w-[140px]"
                            />
                          </div>
                          <div className="space-y-1 text-[11px]">
                            {scoredMemories.map((s) => (
                              <div
                                key={s.item.id}
                                className="flex items-baseline justify-between gap-2 text-[var(--text-secondary)]"
                              >
                                <span className="truncate">{s.item.content}</span>
                                <span className="shrink-0 font-mono-num text-[10.5px] text-[var(--accent)]">
                                  {s.score} 分 · {s.reasons[0] ?? "基础"}
                                </span>
                              </div>
                            ))}
                          </div>
                          <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] leading-relaxed font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
                            {buildDynamicMemoryXml(memories, recallScene, recallQuery)}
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
