import { useEffect, useMemo, useState } from "react";
import { displayText } from "../shared/agent/protocol";
import { CommandList, type Command } from "../shared/CommandList";
import { formatWhen } from "../shared/format";
import {
  AgentIcon,
  ArrowUpIcon,
  BookIcon,
  CaptionsIcon,
  ChatIcon,
  CheckIcon,
  ClockIcon,
  DownloadIcon,
  FileIcon,
  HistoryIcon,
  MicIcon,
  MoonIcon,
  NoteIcon,
  PlusIcon,
  RepeatIcon,
  SettingsIcon,
  SunIcon,
  TodayIcon,
  VoiceWaveIcon,
} from "../shared/icons";
import { api } from "../shared/ipc";
import { REPEAT_LABEL, shortMonthDay, todayKey } from "../shared/lifeParser";
import { Choice } from "../shared/menu";
import { reminderTime } from "../shared/planner/reminders";
import { eventPlace, isAllDay, useCalendarEvents } from "../shared/schedule";
import type { LifeOverview, MemoryItem, ReminderItem, SessionItem } from "../shared/types";
import { evaluatePaletteMath, evaluatePaletteUnitOrCurrency } from "../shared/v180Preview";
import { useLayer } from "./shell/frame";
import { useVoiceSetup } from "./shell/useVoiceSetup";
import { usePanelStore } from "./store";

const RECENT_KEY = "glimpse.palette.mru";
const RECENT = 3;

function recentIds(): string[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(stored) ? stored.filter((x): x is string => typeof x === "string").slice(0, RECENT) : [];
  } catch {
    return [];
  }
}

const SCOPES = [
  { id: "", label: "全部" },
  { id: "对话", label: "对话" },
  { id: "安排", label: "安排" },
  { id: "记忆", label: "记忆" },
  { id: "动作", label: "动作" },
] as const;
type Scope = (typeof SCOPES)[number]["id"];

const icon = (Glyph: typeof ChatIcon) => <Glyph className="w-4 h-4" />;
const join = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(" · ");

/** Ctrl+K: everything by typing, a sum worked out on the way, or a question asked straight away. Until something is
 *  typed it offers what is wanted most. */
export function QuickPalette({ onClose }: { onClose: () => void }) {
  const {
    snap,
    isDark,
    toggleTheme,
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
    openSettings,
    addNotice,
  } = usePanelStore();
  useLayer(onClose);
  const keys = useVoiceSetup();
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState<Scope>("");
  const [recent] = useState(recentIds);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [memories, setMemories] = useState<MemoryItem[]>([]);
  const [life, setLife] = useState<LifeOverview | null>(null);
  const [reminders, setReminders] = useState<ReminderItem[]>([]);
  const events = useCalendarEvents(todayKey(), 14);

  useEffect(() => {
    api.listMemories().then(setMemories).catch(() => {});
    api.getLifeOverview().then(setLife).catch(() => {});
    api.listReminders().then(setReminders).catch(() => {});
  }, []);
  // Conversations are searched by their text too, so the list follows the query.
  useEffect(() => {
    const q = query.trim();
    const timer = window.setTimeout(
      () => void api.listSessions(undefined, q || undefined, "user").then(setSessions).catch(() => {}),
      q ? 120 : 0
    );
    return () => window.clearTimeout(timer);
  }, [query]);

  const typed = query.trim();
  const commands = useMemo<Command[]>(() => {
    const q = typed.toLowerCase();
    const has = (...texts: (string | undefined)[]) => !q || texts.some((t) => t?.toLowerCase().includes(q));
    const toChat = () => {
      setTodayOpen(false);
      setTab("chat");
    };

    const actions: Command[] = [
      {
        id: "act-new",
        group: "动作",
        label: "新对话",
        keywords: "新建对话 new",
        hint: "Ctrl N",
        icon: icon(PlusIcon),
        run: () => {
          toChat();
          startNewChat();
        },
      },
      { id: "act-today", group: "动作", label: "Today", keywords: "今天 天气 新闻 概览", quick: true, icon: icon(TodayIcon), run: () => setTodayOpen(true) },
      {
        id: "act-voice-duplex",
        group: "动作",
        label: "语音对话",
        keywords: "实时 对讲 说话",
        quick: true,
        hint: keys.call,
        icon: icon(VoiceWaveIcon),
        run: () => window.dispatchEvent(new CustomEvent("glimpse:toggle-duplex", { detail: { active: true } })),
      },
      {
        id: "act-voice-wake",
        group: "动作",
        label: "说一句，说完就发送",
        keywords: "语音输入 按住说话",
        hint: keys.talk,
        icon: icon(MicIcon),
        run: () => window.dispatchEvent(new Event("glimpse:trigger-voice")),
      },
      {
        id: "act-voice-transcript",
        group: "动作",
        label: "实时转录",
        keywords: "会议 视频 字幕 纪要",
        quick: true,
        hint: keys.transcript,
        icon: icon(CaptionsIcon),
        run: () => window.dispatchEvent(new Event("glimpse:open-transcript")),
      },
      {
        id: "act-focus",
        group: "动作",
        label: "专注 25 分钟",
        keywords: "免打扰 番茄 focus",
        quick: true,
        icon: icon(ClockIcon),
        run: () => {
          toChat();
          startFocus(25, "专注");
        },
      },
      {
        id: "act-agent",
        group: "动作",
        label: agentEnabled ? "退出 Agents 模式" : "进入 Agents 模式",
        keywords: "切换快速模式 对话",
        quick: true,
        icon: icon(AgentIcon),
        run: () => {
          toChat();
          setAgentEnabled(!agentEnabled);
          void api.setInteractionMode(agentEnabled ? "fast" : "deep").catch(() => {});
        },
      },
      {
        id: "act-tier",
        group: "动作",
        label: snap?.model_tier === "Deep" ? "换成轻量模型" : "换成深度模型",
        keywords: "切换模型 model",
        icon: icon(RepeatIcon),
        run: () => void api.setModelTier(snap?.model_tier === "Deep" ? "Light" : "Deep").catch(() => {}),
      },
      {
        id: "act-export",
        group: "动作",
        label: "导出这段对话",
        keywords: "markdown export",
        icon: icon(DownloadIcon),
        run: () => void exportChatMarkdown(),
      },
      {
        id: "act-theme",
        group: "动作",
        label: isDark ? "换成浅色" : "换成深色",
        keywords: "外观 主题",
        icon: icon(isDark ? SunIcon : MoonIcon),
        run: toggleTheme,
      },
      { id: "act-voice-settings", group: "动作", label: "语音设置", keywords: "唤醒 本地模型", icon: icon(SettingsIcon), run: () => openSettings("voice") },
      { id: "go-history", group: "动作", label: "全部对话", keywords: "历史 会话", icon: icon(HistoryIcon), run: () => setTab("history") },
      { id: "go-life", group: "动作", label: "随手记", keywords: "待办 习惯 日子", icon: icon(NoteIcon), run: () => setTab("life") },
      { id: "go-events", group: "动作", label: "日程", keywords: "日历", icon: icon(TodayIcon), run: () => openSchedule("events") },
      { id: "go-reminders", group: "动作", label: "提醒", icon: icon(ClockIcon), run: () => openSchedule("reminders") },
      { id: "go-routines", group: "动作", label: "例行任务", icon: icon(RepeatIcon), run: () => openSchedule("routines") },
      { id: "go-made", group: "动作", label: "成品", keywords: "周报 纪要 文稿", icon: icon(FileIcon), run: () => openSchedule("made") },
      { id: "go-memory", group: "动作", label: "记忆本", icon: icon(BookIcon), run: () => setTab("memory") },
      { id: "go-settings", group: "动作", label: "设置", icon: icon(SettingsIcon), run: () => openSettings("model") },
    ];

    const out: Command[] = [];
    const sum = evaluatePaletteMath(typed);
    const unit = evaluatePaletteUnitOrCurrency(typed);
    const worked = sum.valid && sum.result !== sum.expression ? { text: sum.expression, result: sum.result } : unit.valid && { text: unit.label, result: unit.result };
    if (worked && worked.result) {
      const { text, result } = worked;
      out.push({
        id: "sum",
        group: "算好了",
        label: `= ${result}`,
        detail: text,
        hint: "复制",
        icon: icon(CheckIcon),
        run: () => void navigator.clipboard.writeText(result).then(() => addNotice(`已复制：${text} = ${result}`)),
      });
    }
    if (!typed && !scope) {
      for (const id of recent) {
        const used = actions.find((a) => a.id === id);
        if (used) out.push({ ...used, group: "刚用过" });
      }
    }
    const on = (s: Scope) => scope === s || (!scope && q !== "");

    if (on("对话") || !scope) {
      for (const s of sessions.slice(0, on("对话") ? 8 : 4)) {
        const told = q !== "" && !s.title.toLowerCase().includes(q) && s.matched_snippet;
        out.push({
          id: `ses-${s.id}`,
          group: "对话",
          label: s.title,
          detail: told ? displayText(told) : undefined,
          hint: formatWhen(s.updated_at),
          icon: icon(ChatIcon),
          run: () => openSession(s.id),
        });
      }
    }
    if (on("安排")) {
      for (const r of reminders.filter((r) => has(r.text)).slice(0, 6)) {
        out.push({
          id: `rem-${r.id}`,
          group: "安排",
          label: r.text,
          hint: join(r.repeat && REPEAT_LABEL[r.repeat], reminderTime(r.due_at)),
          icon: icon(ClockIcon),
          run: () => openSchedule("reminders"),
        });
      }
      for (const e of events.filter((e) => has(e.title)).slice(0, 6)) {
        out.push({
          id: `event-${e.id}@${e.start}`,
          group: "安排",
          label: join(e.title, eventPlace(e)),
          hint: isAllDay(e) ? shortMonthDay(e.start) : reminderTime(e.start_at),
          icon: icon(TodayIcon),
          run: () => openSchedule("events"),
        });
      }
      for (const n of (life?.notes ?? []).filter((n) => has(n.content)).slice(0, 5)) {
        out.push({
          id: `note-${n.id}`,
          group: "安排",
          label: n.content,
          hint: n.done ? "已完成" : (n.reminder_label ?? "待办"),
          icon: icon(NoteIcon),
          run: () => setTab("life"),
        });
      }
      for (const c of (life?.countdowns ?? []).filter((c) => has(c.title)).slice(0, 3)) {
        out.push({ id: `date-${c.id}`, group: "安排", label: c.title, hint: shortMonthDay(c.target_date), icon: icon(TodayIcon), run: () => setTab("life") });
      }
    }
    if (on("记忆")) {
      for (const m of memories.filter((m) => has(m.content, m.category, m.scene)).slice(0, 7)) {
        out.push({ id: `mem-${m.id}`, group: "记忆", label: m.content, hint: m.category, icon: icon(BookIcon), run: () => setTab("memory") });
      }
    }
    if (on("动作")) out.push(...actions.filter((a) => has(a.label, a.keywords)));
    else if (!scope) out.push(...actions.filter((a) => a.quick && !recent.includes(a.id)));

    if (typed.length >= 2) {
      out.push(
        {
          id: "ask",
          group: "直接说",
          label: `问 Glimpse：${typed}`,
          icon: icon(ArrowUpIcon),
          run: () => {
            toChat();
            void sendMessage(typed, false);
          },
        },
        { id: "note", group: "直接说", label: `记到随手记：${typed}`, icon: icon(NoteIcon), run: () => void submitAssistantEntry({ target: "auto", rawText: typed }) }
      );
    }
    return out;
  }, [
    typed,
    scope,
    recent,
    sessions,
    memories,
    reminders,
    events,
    life,
    keys.call,
    keys.talk,
    keys.transcript,
    agentEnabled,
    snap?.model_tier,
    isDark,
    toggleTheme,
    startNewChat,
    setTab,
    setTodayOpen,
    startFocus,
    exportChatMarkdown,
    setAgentEnabled,
    openSession,
    sendMessage,
    submitAssistantEntry,
    openSchedule,
    openSettings,
    addNotice,
  ]);

  const run = (c: Command) => {
    if (c.group === "动作" || c.group === "刚用过") {
      localStorage.setItem(RECENT_KEY, JSON.stringify([c.id, ...recent.filter((id) => id !== c.id)].slice(0, RECENT)));
    }
    onClose();
    c.run();
  };
  const turn = (back: boolean) => {
    const at = SCOPES.findIndex((s) => s.id === scope);
    setScope(SCOPES[(at + (back ? SCOPES.length - 1 : 1)) % SCOPES.length].id);
  };

  return (
    <div className="absolute inset-0 z-[35]">
      <div className="panel-scrim" onClick={onClose} />
      <div role="dialog" aria-modal="true" aria-label="搜索" className="panel-find">
        <CommandList
          key={scope}
          label="搜索，或者直接问"
          placeholder="搜索，或者直接问"
          query={query}
          onQuery={setQuery}
          commands={commands}
          onRun={run}
          onTab={turn}
          className="flex-1 min-h-0"
        >
          <Choice label="只看哪一类，Tab 切换" value={scope} options={SCOPES} onChange={setScope} />
        </CommandList>
      </div>
    </div>
  );
}
