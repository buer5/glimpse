import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../shared/ipc";
import {
  AgentIcon,
  ArrowUpIcon,
  BookIcon,
  ChatIcon,
  ClockIcon,
  CloseIcon,
  DownloadIcon,
  MicIcon,
  MoonIcon,
  NoteIcon,
  PlusIcon,
  SearchIcon,
  SettingsIcon,
  SunIcon,
  TodayIcon,
} from "../shared/icons";
import { REPEAT_LABEL, shortMonthDay, todayKey } from "../shared/lifeParser";
import { eventPlace, isAllDay, useCalendarEvents } from "../shared/schedule";
import type { LifeOverview, MemoryItem, ReminderItem, SessionItem } from "../shared/types";
import {
  evaluatePaletteMath,
  evaluatePaletteUnitOrCurrency,
  patchV180State,
} from "../shared/v180Preview";
import { usePanelStore } from "./store";
import { reminderTime } from "./tabs/RemindersView";

const MRU_STORAGE_KEY = "glimpse.palette.mru";

function loadMruIds(): string[] {
  try {
    const raw = window.localStorage.getItem(MRU_STORAGE_KEY);
    const parsed = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string").slice(0, 3) : [];
  } catch {
    return [];
  }
}

function recordMruId(id: string) {
  if (!id.startsWith("act-")) return;
  try {
    const next = [id, ...loadMruIds().filter((x) => x !== id)].slice(0, 3);
    window.localStorage.setItem(MRU_STORAGE_KEY, JSON.stringify(next));
    patchV180State({ mruActions: next });
  } catch {
    // ignore
  }
}

type PaletteScope = "all" | "sessions" | "life" | "memory" | "actions";

interface PaletteItem {
  id: string;
  group: string;
  scope: Exclude<PaletteScope, "all">;
  icon: ReactNode;
  title: string;
  meta?: string;
  hint?: string;
  run: () => void;
}

const SCOPES: { id: PaletteScope; label: string }[] = [
  { id: "all", label: "全部" },
  { id: "sessions", label: "会话" },
  { id: "life", label: "生活" },
  { id: "memory", label: "记忆" },
  { id: "actions", label: "动作" },
];

function HighlightText({ text, query }: { text: string; query: string }) {
  const clean = query.trim();
  if (!clean) return <>{text}</>;
  const idx = text.toLowerCase().indexOf(clean.toLowerCase());
  if (idx < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, idx)}
      <span className="text-[var(--accent)] font-medium">{text.slice(idx, idx + clean.length)}</span>
      {text.slice(idx + clean.length)}
    </>
  );
}

export function QuickPalette({ onClose }: { onClose: () => void }) {
  const {
    snap,
    isDark,
    agentEnabled,
    setAgentEnabled,
    setTab,
    openSession,
    startNewChat,
    setTodayOpen,
    startFocus,
    exportChatMarkdown,
    sendMessage,
    submitAssistantEntry,
    openSchedule,
    addNotice,
  } = usePanelStore();

  const [query, setQuery] = useState("");
  const [scope, setScope] = useState<PaletteScope>("all");
  const [idx, setIdx] = useState(0);
  const [mruIds] = useState<string[]>(loadMruIds);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [memories, setMemories] = useState<MemoryItem[]>([]);
  const [life, setLife] = useState<LifeOverview | null>(null);
  const [reminders, setReminders] = useState<ReminderItem[]>([]);
  const events = useCalendarEvents(todayKey(), 14);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);

  useEffect(() => {
    inputRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  useEffect(() => {
    let cancelled = false;
    Promise.all([
      api.listMemories().catch(() => []),
      api.getLifeOverview().catch(() => null),
      api.listReminders().catch(() => []),
    ]).then(([m, l, r]) => {
      if (cancelled) return;
      setMemories(m);
      setLife(l);
      setReminders(r);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const q = query.trim();
    let cancelled = false;
    const run = () => {
      api
        .listSessions(undefined, q || undefined, "user")
        .then((s) => {
          if (!cancelled) setSessions(s);
        })
        .catch(() => {});
    };
    if (!q) {
      run();
      return () => {
        cancelled = true;
      };
    }
    const t = window.setTimeout(run, 140);
    return () => {
      cancelled = true;
      window.clearTimeout(t);
    };
  }, [query]);

  const items = useMemo<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const out: PaletteItem[] = [];
    const want = (s: Exclude<PaletteScope, "all">) => scope === "all" || scope === s;

    // Inline math & unit/currency evaluation at the very top when query matches.
    const mathHit = evaluatePaletteMath(query);
    const unitHit = !mathHit.valid ? evaluatePaletteUnitOrCurrency(query) : { valid: false, label: "", result: null };
    if (mathHit.valid && mathHit.result !== null) {
      const res = mathHit.result;
      out.push({
        id: "calc-math",
        group: "行内即算",
        scope: "actions",
        icon: <ArrowUpIcon className="w-3.5 h-3.5" />,
        title: `= ${res}`,
        meta: mathHit.expression,
        hint: "Enter 复制结果",
        run: () => {
          navigator.clipboard?.writeText(res).catch(() => {});
          addNotice(`已复制计算结果：${mathHit.expression} = ${res}`);
          onClose();
        },
      });
    } else if (unitHit.valid && unitHit.result !== null) {
      const res = unitHit.result;
      out.push({
        id: "calc-unit",
        group: "行内即算",
        scope: "actions",
        icon: <ArrowUpIcon className="w-3.5 h-3.5" />,
        title: `= ${res}`,
        meta: unitHit.label,
        hint: "Enter 复制结果",
        run: () => {
          navigator.clipboard?.writeText(res).catch(() => {});
          addNotice(`已复制换算结果：${res}`);
          onClose();
        },
      });
    }

    if (want("sessions")) {
      const cap = scope === "sessions" || q ? 8 : 3;
      for (const s of sessions.slice(0, cap)) {
        out.push({
          id: `ses-${s.id}`,
          group: "最近会话",
          scope: "sessions",
          icon: <ChatIcon className="w-3.5 h-3.5" />,
          title: s.title,
          meta: s.matched_snippet || s.preview || undefined,
          hint: s.scene_tag,
          run: () => {
            openSession(s.id);
            onClose();
          },
        });
      }
    }

    if (want("life")) {
      const remHits = reminders.filter((r) => !q || r.text.toLowerCase().includes(q));
      for (const r of remHits.slice(0, scope === "life" || q ? 6 : 2)) {
        out.push({
          id: `rem-${r.id}`,
          group: "提醒与生活",
          scope: "life",
          icon: <ClockIcon className="w-3.5 h-3.5" />,
          title: r.text,
          meta: `${r.repeat ? `${REPEAT_LABEL[r.repeat]} · ` : ""}${reminderTime(r.due_at)}`,
          hint: "提醒",
          run: () => {
            openSchedule("reminders");
            onClose();
          },
        });
      }
      const eventHits = events.filter((e) => !q || e.title.toLowerCase().includes(q));
      for (const e of eventHits.slice(0, scope === "life" || q ? 6 : 2)) {
        out.push({
          id: `event-${e.id}@${e.start}`,
          group: "提醒与生活",
          scope: "life",
          icon: <TodayIcon className="w-3.5 h-3.5" />,
          title: e.title,
          meta: [isAllDay(e) ? shortMonthDay(e.start) : reminderTime(e.start_at), eventPlace(e)].filter(Boolean).join(" · "),
          hint: "日程",
          run: () => {
            openSchedule("events");
            onClose();
          },
        });
      }
      if (life) {
        const noteHits = life.notes.filter((n) => !q || n.content.toLowerCase().includes(q));
        for (const n of noteHits.slice(0, scope === "life" || q ? 5 : 2)) {
          out.push({
            id: `note-${n.id}`,
            group: "提醒与生活",
            scope: "life",
            icon: <NoteIcon className="w-3.5 h-3.5" />,
            title: n.content,
            meta: n.done ? "已完成" : n.reminder_label ? `已设 ${n.reminder_label}` : undefined,
            hint: "随手记",
            run: () => {
              setTab("life");
              onClose();
            },
          });
        }
        const cdHits = life.countdowns.filter((c) => !q || c.title.toLowerCase().includes(q));
        for (const c of cdHits.slice(0, scope === "life" || q ? 3 : 1)) {
          out.push({
            id: `cd-${c.id}`,
            group: "提醒与生活",
            scope: "life",
            icon: <TodayIcon className="w-3.5 h-3.5" />,
            title: c.title,
            hint: shortMonthDay(c.target_date),
            run: () => {
              setTab("life");
              onClose();
            },
          });
        }
      }
    }

    if (want("memory")) {
      const memHits = memories.filter(
        (m) => !q || m.content.toLowerCase().includes(q) || m.category.includes(q) || m.scene.includes(q)
      );
      for (const m of memHits.slice(0, scope === "memory" || q ? 7 : 2)) {
        out.push({
          id: `mem-${m.id}`,
          group: "记忆本",
          scope: "memory",
          icon: <BookIcon className="w-3.5 h-3.5" />,
          title: m.content,
          meta: `${m.category} · ${m.scene}`,
          run: () => {
            setTab("memory");
            onClose();
          },
        });
      }
    }

    if (want("actions")) {
      const actions: PaletteItem[] = [
        {
          id: "act-new",
          group: "快捷指令",
          scope: "actions",
          icon: <PlusIcon className="w-3.5 h-3.5" />,
          title: "新建对话",
          hint: "Ctrl+N",
          run: () => {
            startNewChat();
            setTab("chat");
            onClose();
          },
        },
        {
          id: "act-today",
          group: "快捷指令",
          scope: "actions",
          icon: <TodayIcon className="w-3.5 h-3.5" />,
          title: "打开 Today 今日概览",
          hint: "/today",
          run: () => {
            setTodayOpen(true);
            onClose();
          },
        },
        {
          id: "act-focus",
          group: "快捷指令",
          scope: "actions",
          icon: <ClockIcon className="w-3.5 h-3.5" />,
          title: "开启 25 分钟专注免打扰",
          hint: "/focus",
          run: () => {
            setTab("chat");
            startFocus(25, "专注");
            onClose();
          },
        },
        {
          id: "act-export",
          group: "快捷指令",
          scope: "actions",
          icon: <DownloadIcon className="w-3.5 h-3.5" />,
          title: "导出当前对话 Markdown",
          hint: "/export",
          run: () => {
            onClose();
            void exportChatMarkdown();
          },
        },
        {
          id: "act-voice-wake",
          group: "快捷指令",
          scope: "actions",
          icon: <MicIcon className="w-3.5 h-3.5" />,
          title: "语音输入 / 按住说话",
          hint: "Alt+V",
          run: () => {
            onClose();
            window.dispatchEvent(new CustomEvent("glimpse:trigger-voice", { detail: { mode: "wake" } }));
          },
        },
        {
          id: "act-voice-duplex",
          group: "快捷指令",
          scope: "actions",
          icon: <MicIcon className="w-3.5 h-3.5" />,
          title: "进入自由语音对讲（免唤醒多轮）",
          hint: "Alt+C",
          run: () => {
            onClose();
            window.dispatchEvent(new CustomEvent("glimpse:toggle-duplex", { detail: { active: true } }));
          },
        },
        {
          id: "act-voice-transcript",
          group: "快捷指令",
          scope: "actions",
          icon: <NoteIcon className="w-3.5 h-3.5" />,
          title: "开启会议 / 视频双路实时转录",
          hint: "Alt+M",
          run: () => {
            onClose();
            window.dispatchEvent(new CustomEvent("glimpse:open-transcript"));
          },
        },
        {
          id: "act-voice-rewrite",
          group: "快捷指令",
          scope: "actions",
          icon: <MicIcon className="w-3.5 h-3.5" />,
          title: "全系统选中即说 · 语音改写",
          hint: "Alt+D",
          run: () => {
            onClose();
            patchV180State({
              islandCard: {
                kind: "rewrite",
                title: "选区语音改写",
                appName: "微信",
                before: "这个需求今天做不完，明天再说",
                after: "收到，这个需求我今天先把核心链路联调完，细节明天上午一早同步给你。",
                meta: "口令：帮我回得委婉一点",
              },
            });
          },
        },
        {
          id: "act-voice-settings",
          group: "快捷指令",
          scope: "actions",
          icon: <SettingsIcon className="w-3.5 h-3.5" />,
          title: "打开语音唤醒与本地模型设置",
          run: () => {
            onClose();
            window.dispatchEvent(new CustomEvent("glimpse:open-voice-settings"));
          },
        },
        {
          id: "act-agent",
          group: "快捷指令",
          scope: "actions",
          icon: <AgentIcon className="w-3.5 h-3.5" />,
          title: agentEnabled ? "退出 Agents 模式" : "进入 Agents 模式",
          hint: agentEnabled ? "已开启" : "对话模式",
          run: () => {
            setAgentEnabled(!agentEnabled);
            setTab("chat");
            onClose();
          },
        },
        {
          id: "act-mode-fast",
          group: "快捷指令",
          scope: "actions",
          icon: <ArrowUpIcon className="w-3.5 h-3.5" />,
          title: "切换为快速模式",
          hint: "低延迟直答",
          run: () => {
            setAgentEnabled(false);
            void api.setInteractionMode("fast").catch(() => {});
            setTab("chat");
            onClose();
          },
        },
        {
          id: "act-mode-control",
          group: "快捷指令",
          scope: "actions",
          icon: <AgentIcon className="w-3.5 h-3.5" />,
          title: "进入操控模式（Skydive 控制栏）",
          hint: "Alt+Shift+C",
          run: () => {
            void api.setInteractionMode("control").catch(() => {});
            onClose();
          },
        },
        {
          id: "act-tier",
          group: "快捷指令",
          scope: "actions",
          icon: <ArrowUpIcon className="w-3.5 h-3.5" />,
          title: `切换模型（当前 ${snap?.model_tier === "Deep" ? "深度" : "轻量"}）`,
          hint: "/model",
          run: () => {
            void api.setModelTier(snap?.model_tier === "Light" ? "Deep" : "Light");
            onClose();
          },
        },
        {
          id: "act-theme",
          group: "快捷指令",
          scope: "actions",
          icon: isDark ? <SunIcon className="w-3.5 h-3.5" /> : <MoonIcon className="w-3.5 h-3.5" />,
          title: `切换为${isDark ? "浅色" : "深色"}外观`,
          run: () => {
            void api.getConfig().then((cfg) =>
              api.saveConfig({ ...cfg, api_key: null, theme: isDark ? "light" : "dark" })
            );
            onClose();
          },
        },
      ];
      if (!q && scope === "all") {
        const mruItems = mruIds
          .map((id) => actions.find((a) => a.id === id))
          .filter((a): a is PaletteItem => Boolean(a))
          .map((a) => ({ ...a, group: "最近常用" }));
        out.unshift(...mruItems);
      }
      for (const a of actions) {
        if (!q || a.title.toLowerCase().includes(q) || (a.hint?.toLowerCase().includes(q) ?? false)) {
          out.push(a);
        }
      }
    }

    if (query.trim().length >= 2) {
      const rawText = query.trim();
      out.push(
        {
          id: "direct-ask",
          group: "直接发起",
          scope: "actions",
          icon: <ChatIcon className="w-3.5 h-3.5" />,
          title: `问 Glimpse：${rawText}`,
          hint: "发送对话",
          run: () => {
            setTodayOpen(false);
            setTab("chat");
            onClose();
            void sendMessage(rawText, false);
          },
        },
        {
          id: "direct-life",
          group: "直接发起",
          scope: "actions",
          icon: <NoteIcon className="w-3.5 h-3.5" />,
          title: `AI 整理并记入随手记：${rawText}`,
          hint: "自动归类",
          run: () => {
            setTodayOpen(false);
            onClose();
            void submitAssistantEntry({ target: "auto", rawText });
          },
        }
      );
    }

    return out;
  }, [
    query,
    scope,
    sessions,
    memories,
    reminders,
    events,
    life,
    agentEnabled,
    snap?.model_tier,
    isDark,
    startNewChat,
    setTab,
    onClose,
    setTodayOpen,
    startFocus,
    exportChatMarkdown,
    setAgentEnabled,
    openSession,
    sendMessage,
    submitAssistantEntry,
    openSchedule,
    addNotice,
    mruIds,
  ]);

  useEffect(() => {
    setIdx(0);
  }, [query, scope]);

  const activeIdx = Math.min(idx, Math.max(0, items.length - 1));

  useEffect(() => {
    itemRefs.current[activeIdx]?.scrollIntoView({ block: "nearest" });
  }, [activeIdx]);

  const grouped = useMemo(() => {
    const groups: { title: string; entries: { item: PaletteItem; flatIdx: number }[] }[] = [];
    const map = new Map<string, { item: PaletteItem; flatIdx: number }[]>();
    items.forEach((item, flatIdx) => {
      let arr = map.get(item.group);
      if (!arr) {
        arr = [];
        map.set(item.group, arr);
        groups.push({ title: item.group, entries: arr });
      }
      arr.push({ item, flatIdx });
    });
    return groups;
  }, [items]);

  const cycleScope = (dir: 1 | -1) => {
    const pos = SCOPES.findIndex((s) => s.id === scope);
    const next = SCOPES[(pos + dir + SCOPES.length) % SCOPES.length];
    setScope(next.id);
  };

  return (
    <div className="absolute inset-0 z-40 flex items-start justify-center pt-11 px-3">
      <button
        type="button"
        aria-label="关闭快速跳转"
        onClick={onClose}
        className="drawer-scrim absolute inset-0 cursor-default"
      />
      <div className="ui-pop relative w-full max-w-[396px] rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] overflow-hidden flex flex-col max-h-[490px]">
        <div className="h-11 px-3 border-b border-[var(--border-hairline)] flex items-center gap-2 shrink-0">
          <SearchIcon className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                if (items.length > 0) setIdx((i) => (i + 1) % items.length);
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                if (items.length > 0) setIdx((i) => (i - 1 + items.length) % items.length);
              } else if (e.key === "Tab") {
                e.preventDefault();
                cycleScope(e.shiftKey ? -1 : 1);
              } else if (e.key === "Enter") {
                e.preventDefault();
                const hit = items[activeIdx];
                if (hit) {
                  recordMruId(hit.id);
                  hit.run();
                }
              }
            }}
            placeholder="搜索会话、记忆、生活，或直接输入想法…"
            className="flex-1 min-w-0 bg-transparent text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
          />
          {query && (
            <button
              type="button"
              title="清除"
              onClick={() => setQuery("")}
              className="ui-icon-btn !w-6 !h-6"
            >
              <CloseIcon className="w-3 h-3" />
            </button>
          )}
        </div>

        <div className="px-2.5 py-1.5 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-0.5">
            {SCOPES.map((s) => (
              <button
                key={s.id}
                type="button"
                data-active={scope === s.id}
                onClick={() => setScope(s.id)}
                className="ui-chip !h-6 !px-2 text-[11px]"
              >
                {s.label}
              </button>
            ))}
          </div>
          <span className="text-[10.5px] font-mono-num text-[var(--text-muted)] shrink-0">
            {items.length} 项
          </span>
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll py-1.5">
          {grouped.length === 0 ? (
            <div className="py-12 text-center text-[12px] text-[var(--text-muted)]">没有找到匹配条目</div>
          ) : (
            grouped.map((g, gIdx) => (
              <div key={g.title} className={gIdx > 0 ? "mt-2 pt-2 border-t border-[var(--border-hairline)]" : ""}>
                <div className="px-3 pb-1 flex items-center justify-between text-[10.5px] font-medium text-[var(--text-muted)]">
                  <span>{g.title}</span>
                  <span className="font-mono-num">{g.entries.length}</span>
                </div>
                <div className="px-1.5 space-y-0.5">
                  {g.entries.map(({ item, flatIdx }) => {
                    const selected = flatIdx === activeIdx;
                    return (
                      <button
                        key={item.id}
                        ref={(el) => {
                          itemRefs.current[flatIdx] = el;
                        }}
                        type="button"
                        onMouseEnter={() => setIdx(flatIdx)}
                        onClick={() => {
                          recordMruId(item.id);
                          item.run();
                        }}
                        className={`w-full px-2 py-1.5 rounded-[6px] text-left flex items-center gap-2.5 cursor-pointer transition-colors ${
                          selected ? "bg-[var(--accent-soft)]" : "hover:bg-[var(--bg-subtle)]"
                        }`}
                      >
                        <span
                          className={`w-6 h-6 rounded-[5px] flex items-center justify-center shrink-0 ${
                            selected
                              ? "text-[var(--accent)] bg-[var(--bg-surface)]"
                              : "text-[var(--text-muted)] bg-[var(--bg-subtle)]"
                          }`}
                        >
                          {item.icon}
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="text-[12.5px] text-[var(--text-primary)] truncate">
                            <HighlightText text={item.title} query={query} />
                          </div>
                          {item.meta && (
                            <div className="text-[10.5px] text-[var(--text-muted)] truncate">
                              <HighlightText text={item.meta} query={query} />
                            </div>
                          )}
                        </div>
                        {(item.hint || selected) && (
                          <span
                            className={`shrink-0 text-[10.5px] font-mono-num ${
                              selected ? "text-[var(--accent)]" : "text-[var(--text-muted)]"
                            }`}
                          >
                            {selected ? `${item.hint ? `${item.hint} · ` : ""}↵` : item.hint}
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>
            ))
          )}
        </div>

        <div className="h-7 px-3 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between text-[10.5px] text-[var(--text-muted)] shrink-0">
          <span>↑↓ 选择 · Enter 执行</span>
          <span>Tab 切分组 · Esc 关闭</span>
        </div>
      </div>
    </div>
  );
}
