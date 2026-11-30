import { useEffect, useState, type ReactNode } from "react";
import { ChevronRightIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { patchPreviewState, togglePreviewUpdate } from "../shared/lifePreview";
import { buildDynamicMemoryXml, scoreMemoriesForContext } from "../shared/memoryRecall";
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
    setPaletteOpen,
    submitAssistantEntry,
    sendMessage,
    startFocus,
    setAgentEnabled,
    setAgentMode,
    runAgentTask,
    exportChatMarkdown,
    simulateRetryChat,
  } = usePanelStore();
  const [filter, setFilter] = useState<ShowcaseKind>("all");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [memoryOpen, setMemoryOpen] = useState(false);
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
      area: "可见升级 · 快速面板重做",
      title: "`Ctrl+K` 分组快搜面板（Tab 切类 · 命中高亮 · 直接提问/录入）",
      desc: "重做快速面板 UI：按「会话 / 生活 / 记忆 / 动作」分组与 Tab 过滤，带 SVG 图标、关键词高亮、键盘滚屏，并支持直接发起对话或 AI 归类。",
      actionLabel: "打开快速面板",
      run: () => {
        setTodayOpen(false);
        setPaletteOpen(true);
      },
    },
    {
      id: "02",
      kind: "visible",
      area: "可见升级 · Today 闭环",
      title: "Today 均衡排布 + 页内勾选习惯/提醒 + 一键安排今天",
      desc: "主屏智能混排今日提醒、未打卡习惯与临近日子，支持页内直接勾选；抽屉内新增「让 Glimpse 帮我安排今天」。",
      actionLabel: "打开 Today",
      run: () => {
        setTodayOpen(true);
      },
    },
    {
      id: "03",
      kind: "visible",
      area: "可见升级 · 周期提醒",
      title: "周期循环提醒（每天 / 工作日 / 每周 / 每月）与自然时间解析",
      desc: "支持「每天 09:30 站会」「半小时后」「今晚 8点」「周五 17:00」等表达，列表中可一键切换循环周期。",
      actionLabel: "打开提醒",
      run: () => {
        setTodayOpen(false);
        setTab("reminders");
      },
    },
    {
      id: "04",
      kind: "visible",
      area: "可见升级 · AI 录入",
      title: "自然时间与周期语句直达 AI 录入流",
      desc: "随手记输入「工作日 18:00 提醒我提交日报」即可自动识别 cycle=workdays 与时间，无需手填格式。",
      actionLabel: "试录周期",
      run: () => {
        setTodayOpen(false);
        void submitAssistantEntry({
          source: "reminders",
          target: "reminder",
          rawText: "工作日 18:00 提交日报",
        });
      },
    },
    {
      id: "05",
      kind: "visible",
      area: "可见升级 · 专注免打扰",
      title: "真·专注免打扰联动（自动抑制闲聊与低优扫屏）",
      desc: "开启 `/focus` 后状态栏切换为「专注免打扰」，倒计时归零自动通过角落小球轻响提示，结束期间保持静默。",
      actionLabel: "开启专注",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        startFocus(25, "深度编码");
      },
    },
    {
      id: "06",
      kind: "visible",
      area: "可见升级 · 代码块",
      title: "代码块行数统计、窄面板一键换行与复制优化",
      desc: "在 420px 窄面板中支持一键切换「换行 / 不换行」，并显示语言与行数方便核对。",
      actionLabel: "看代码块",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("给我看一段 SQLite FTS5 同步触发器和中文兜底 SQL", false);
      },
    },
    {
      id: "07",
      kind: "visible",
      area: "可见升级 · 原生导出",
      title: "`/export` 原生另存为 Markdown 文件与剪贴板双通道",
      desc: "执行 `/export` 时同时复制到剪贴板并弹出系统保存对话框（浏览器预览下直接触发 .md 下载）。",
      actionLabel: "立即导出",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        void exportChatMarkdown();
      },
    },
    {
      id: "08",
      kind: "visible",
      area: "可见升级 · 中文检索与细节",
      title: "历史标题/片段双高亮、习惯进度条、Chat 回到底部与 `Ctrl+N`",
      desc: "历史搜索同时高亮标题与命中正文；随手记新增习惯进度条；长对话上滑浮现「回到底部」按钮，支持 `Ctrl+N` 新建对话。",
      actionLabel: "去搜历史",
      run: () => {
        setTodayOpen(false);
        setTab("history");
      },
    },
    {
      id: "09",
      kind: "silent",
      area: "后端 · 历史一致性",
      title: "重生成 / 撤回重编同步截断 SQLite 历史",
      desc: "悬停撤回用户消息或点击重生成时，同步调用 `truncate_session_messages_cmd` 裁掉后续旧消息，重开会话不残留重复记录。",
      actionLabel: "实测重发",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("总结一下今天，还差哪些没做", false);
      },
    },
    {
      id: "10",
      kind: "silent",
      area: "后端 · 流式平滑",
      title: "联网续答两阶段 `StreamEvent.reset` 平滑替换",
      desc: "触发 `INFO:` / `WEB:` 查询后前端收到 `reset: true` 信号清空探测过渡句，避免新旧两段流式文字拼接黏连。",
      actionLabel: "实测联网",
      run: () => {
        setTodayOpen(false);
        setAgentEnabled(false);
        setTab("chat");
        void sendMessage("Tauri v2 最近发布了什么新特性，帮我查一下", false);
      },
    },
    {
      id: "11",
      kind: "silent",
      area: "提示词 · 记忆召回",
      title: "动态场景 + 关键词记忆召回引擎",
      desc: "不再固定截取前 12 条，而是按当前场景、问题关键词命中与近期活跃度评分动态筛选注入 `<user_memory>`。",
      actionLabel: "展开评分",
      hasMemoryDrawer: true,
      run: () => {
        setMemoryOpen(true);
      },
    },
    {
      id: "12",
      kind: "silent",
      area: "Agents · 容错与工具",
      title: "Agent `Edit` 近似缩进容错 + `Life` 工具全量打通",
      desc: "`Edit` 支持剥离行号及空白缩进差异匹配，多处命中时返回具体行号；`Life` 工具可直接写入循环提醒与记忆。",
      actionLabel: "试跑 Auto",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAgentMode("Auto");
        runAgentTask("修复 sync.toml 超时并记录一条明日 09:30 复查提醒", "Auto");
      },
    },
    {
      id: "13",
      kind: "silent",
      area: "后端 · 索引健壮",
      title: "SQLite `messages_fts` 删改触发器同步防膨胀",
      desc: "新增 `messages_ad` / `messages_au` 触发器，删除、截断或清理 3 天前旧会话时同步维护 FTS5 索引。",
      actionLabel: "看版本说明",
      run: () => {
        if (!updateInfo?.newer) togglePreviewUpdate();
        onOpenSettingsLab();
      },
    },
    {
      id: "14",
      kind: "silent",
      area: "后端 · 链路韧性",
      title: "模型流式接口 `429 / 5xx` 指数退避自动重试",
      desc: "请求在首字输出前遇到 429 限流或 5xx 网关抖动时自动退避重试最多 2 次，并发送温和提示。",
      actionLabel: "模拟重试",
      run: () => {
        setTodayOpen(false);
        void simulateRetryChat();
      },
    },
  ];

  const visibleItems = items.filter((item) => filter === "all" || item.kind === filter);
  const visibleCount = items.filter((i) => i.kind === "visible").length;
  const silentCount = items.filter((i) => i.kind === "silent").length;
  const scoredMemories = scoreMemoriesForContext(memories, recallScene, recallQuery, 5);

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
                Glimpse 1.4.0 更新项目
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
                      </div>
                      <div className="text-[13px] font-medium text-[var(--text-primary)] leading-snug">
                        {item.title}
                      </div>
                      <p className="text-[11.5px] leading-relaxed text-[var(--text-secondary)]">
                        {item.desc}
                      </p>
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
