import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import { AskBar, askAnswer } from "../shared/AskBar";
import { AssistantAvatar } from "../shared/AgentCloud";
import { BotAvatar } from "../shared/BotAvatar";
import { composeImages, type EncodedImage } from "../shared/composeImages";
import { MarkdownView } from "../shared/MarkdownView";
import { formatWhen } from "../shared/format";
import {
  AgentIcon,
  ChatIcon,
  CheckIcon,
  CloseIcon,
  ColumnsIcon,
  EditIcon,
  FileImageIcon,
  FolderIcon,
  GlobeIcon,
  PinIcon,
  PlusIcon,
  ScanIcon,
  SearchIcon,
  TrashIcon,
} from "../shared/icons";
import { api } from "../shared/ipc";
import type { AgentCheckpoint, AgentMode, Bot, ControlAuditEntry, FileChange, InteractionMode, MessageItem, Project, SessionItem, ThinkingLevel, ToolCard } from "../shared/types";
import {
  AgentModeMenu,
  ApprovalBar,
  ChangesCard,
  displayText,
  isConnectedTool,
  RunBar,
  SummaryDivider,
  ThinkingMenu,
  TodoDock,
  todoItems,
  ToolActivity,
  toolIcon,
} from "../panel/tabs/agentUi";

/** A chat reply as it streams in, per conversation. */
interface LiveReply {
  requestId: string;
  text: string;
  cards: ToolCard[];
  done: boolean;
  error: string | null;
}

/** An agent run as it streams in, per conversation. */
interface AgentLive {
  startedAt: number;
  cards: ToolCard[];
  steps: string[];
  text: Record<string, string>;
  done: boolean;
  error: string | null;
  budget?: {
    tokens_used: number;
    max_tokens: number;
    cost_micros: number;
    max_cost_micros: number;
    step: number;
    worktree_branch: string | null;
  };
}

const emptyAgentLive = (): AgentLive => ({
  startedAt: Date.now(),
  cards: [],
  steps: [],
  text: {},
  done: false,
  error: null,
});

interface SlashItem {
  cmd: string;
  hint: string;
  insert: string;
  immediate?: boolean;
}

const SLASH_ITEMS: SlashItem[] = [
  { cmd: "/plan", hint: "切到 Plan 模式先出计划再执行", insert: "/plan " },
  { cmd: "/budget", hint: "为本次运行设预算上限（如 /budget 50k 或 /budget $0.5）", insert: "/budget " },
  { cmd: "/project", hint: "把当前对话归入项目（/project - 移出）", insert: "/project " },
  { cmd: "/compact", hint: "立即压缩前文节省上下文", insert: "/compact", immediate: true },
  { cmd: "/detail", hint: "展开上一轮答复的详细版本", insert: "/detail", immediate: true },
  { cmd: "/btw", hint: "顺口问一个不进上下文的旁支问题", insert: "/btw " },
  { cmd: "/rewind", hint: "撤销 Agent 上一轮的文件改动", insert: "/rewind", immediate: true },
  { cmd: "/new", hint: "开启一段新对话", insert: "/new", immediate: true },
];

function dayLabel(unixSecs: number): string {
  const d = new Date(unixSecs * 1000);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "今天";
  if (d.toDateString() === yesterday.toDateString()) return "昨天";
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

function parseCard(content: string): ToolCard | null {
  try {
    return JSON.parse(content) as ToolCard;
  } catch {
    return null;
  }
}

function fileToImage(file: File): Promise<EncodedImage> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = String(reader.result ?? "");
      const idx = dataUrl.indexOf(",");
      if (idx < 0) return reject(new Error("无法读取图片"));
      resolve({ mime: file.type || "image/png", base64: dataUrl.slice(idx + 1) });
    };
    reader.onerror = () => reject(new Error("无法读取图片"));
    reader.readAsDataURL(file);
  });
}

type TurnPart =
  | { kind: "assistant"; m: MessageItem }
  | { kind: "ask"; id: string; card: ToolCard }
  | { kind: "tools"; id: string; cards: ToolCard[] };

type TimelineItem =
  | { kind: "user"; index: number; m: MessageItem }
  | { kind: "summary"; m: MessageItem }
  | { kind: "turn"; id: string; parts: TurnPart[] };

function buildTimeline(messages: MessageItem[]): TimelineItem[] {
  const raw: (
    | { kind: "user"; index: number; m: MessageItem }
    | { kind: "summary"; m: MessageItem }
    | TurnPart
  )[] = [];
  let pendingTools: ToolCard[] = [];
  const flushTools = () => {
    if (pendingTools.length === 0) return;
    raw.push({ kind: "tools", id: pendingTools[0].id, cards: pendingTools });
    pendingTools = [];
  };
  for (let i = 0; i < messages.length; i++) {
    const m = messages[i];
    if (m.role === "context") continue;
    if (m.role === "tool") {
      const card = parseCard(m.content);
      if (!card) continue;
      if (card.tool === "Ask" && card.status === "done") {
        flushTools();
        raw.push({ kind: "ask", id: card.id, card });
      } else {
        pendingTools.push(card);
      }
      continue;
    }
    flushTools();
    if (m.role === "user") raw.push({ kind: "user", index: i, m });
    else if (m.role === "assistant") raw.push({ kind: "assistant", m });
    else if (m.role === "summary") raw.push({ kind: "summary", m });
  }
  flushTools();

  const out: TimelineItem[] = [];
  for (const item of raw) {
    if (item.kind === "user" || item.kind === "summary") {
      out.push(item);
      continue;
    }
    const prev = out[out.length - 1];
    if (prev && prev.kind === "turn") {
      prev.parts.push(item);
    } else {
      const id = item.kind === "assistant" ? item.m.id : item.id;
      out.push({ kind: "turn", id, parts: [item] });
    }
  }
  return out;
}

function ConversationList({
  sessions,
  running,
  query,
  onQuery,
  current,
  onPick,
  onNew,
  onPin,
  onRename,
  onDelete,
  split,
  onToggleSplit,
  browsing,
  onToggleBrowser,
}: {
  sessions: SessionItem[];
  running: Set<string>;
  query: string;
  onQuery: (q: string) => void;
  current: (string | null)[];
  onPick: (sid: string) => void;
  onNew: () => void;
  onPin: (sid: string) => void;
  onRename: (sid: string, title: string) => void;
  onDelete: (sid: string, title: string) => void;
  split: boolean;
  onToggleSplit: () => void;
  browsing: boolean;
  onToggleBrowser: () => void;
}) {
  const [renaming, setRenaming] = useState<string | null>(null);
  const [renameText, setRenameText] = useState("");
  const [sessionFilter, setSessionFilter] = useState<"all" | "manual" | "auto">("all");
  const [autoExpanded, setAutoExpanded] = useState(false);

  const isAutoSession = (s: SessionItem) => s.origin === "auto" || s.title.startsWith("闲聊·");

  const { groups, autoSessions } = useMemo(() => {
    const sorted = [...sessions].sort((a, b) => b.updated_at - a.updated_at);
    const autoList = sorted.filter(isAutoSession);
    const visible =
      sessionFilter === "manual"
        ? sorted.filter((s) => !isAutoSession(s))
        : sessionFilter === "auto"
          ? autoList
          : sorted.filter((s) => !isAutoSession(s));
    const pinned = visible.filter((s) => s.pinned);
    const rest = visible.filter((s) => !s.pinned);
    const out: { label: string; items: SessionItem[] }[] = [];
    if (pinned.length > 0) out.push({ label: "置顶", items: pinned });
    for (const s of rest) {
      const label = dayLabel(s.updated_at);
      const last = out[out.length - 1];
      if (last && last.label === label) last.items.push(s);
      else out.push({ label, items: [s] });
    }
    return { groups: out, autoSessions: autoList };
  }, [sessions, sessionFilter]);

  const commitRename = () => {
    if (!renaming) return;
    const next = renameText.trim();
    const id = renaming;
    setRenaming(null);
    if (next) onRename(id, next);
  };

  return (
    <div className="w-[280px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col">
      <header className="h-14 shrink-0 px-4 flex items-center gap-1 border-b border-[var(--border-hairline)]">
        <h1 className="flex-1 text-[15px] font-semibold tracking-tight">对话</h1>
        <button
          type="button"
          title={split ? "收起并排" : "并排打开两段对话"}
          data-active={split}
          onClick={onToggleSplit}
          className={`ui-icon-btn !w-8 !h-8 ${split ? "bg-[var(--accent-soft)]" : ""}`}
        >
          <ColumnsIcon className="w-4 h-4" />
        </button>
        <button
          type="button"
          title={browsing ? "收起浏览器" : "打开浏览器"}
          data-active={browsing}
          onClick={onToggleBrowser}
          className={`ui-icon-btn !w-8 !h-8 ${browsing ? "bg-[var(--accent-soft)]" : ""}`}
        >
          <GlobeIcon className="w-4 h-4" />
        </button>
        <button type="button" title="新对话" onClick={onNew} className="ui-icon-btn !w-8 !h-8">
          <PlusIcon className="w-4 h-4" />
        </button>
      </header>
      <div className="px-3 pt-3 pb-2 space-y-2">
        <label className="flex items-center gap-2 h-8 px-2.5 rounded-md bg-[var(--bg-subtle)]">
          <SearchIcon className="w-3.5 h-3.5 text-[var(--text-muted)] shrink-0" />
          <input
            aria-label="搜索对话"
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            placeholder="搜索对话"
            className="flex-1 min-w-0 bg-transparent outline-none text-[12.5px] placeholder:text-[var(--text-muted)]"
          />
        </label>
        <div className="ui-seg ui-seg-fill w-full">
          {[
            { id: "all" as const, label: "全部" },
            { id: "manual" as const, label: "手动对话" },
            { id: "auto" as const, label: `后台闲聊${autoSessions.length ? ` (${autoSessions.length})` : ""}` },
          ].map((opt) => (
            <button
              key={opt.id}
              type="button"
              data-active={sessionFilter === opt.id}
              onClick={() => setSessionFilter(opt.id)}
              className="whitespace-nowrap"
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-2 pb-3">
        {groups.map((g) => (
          <div key={g.label} className="pt-2">
            <div className="px-2.5 pb-1 text-[11px] text-[var(--text-muted)]">{g.label}</div>
            {g.items.map((s) => {
              const active = current.includes(s.id);
              const isRunning = running.has(s.id);
              if (renaming === s.id) {
                return (
                  <div key={s.id} className="px-2 py-1">
                    <input
                      autoFocus
                      value={renameText}
                      onChange={(e) => setRenameText(e.target.value)}
                      onBlur={commitRename}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") commitRename();
                        if (e.key === "Escape") setRenaming(null);
                      }}
                      className="w-full h-7 px-2 rounded-md border border-[var(--accent)] bg-[var(--bg-surface)] text-[12.5px] outline-none"
                    />
                  </div>
                );
              }
              return (
                <div
                  key={s.id}
                  className={`group relative rounded-md ${active ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"}`}
                >
                  <button
                    type="button"
                    onClick={() => onPick(s.id)}
                    className="w-full px-2.5 py-1.5 text-left cursor-pointer"
                  >
                    <div className="flex items-center gap-1.5">
                      {s.pinned && <PinIcon className="w-3 h-3 shrink-0 text-[var(--text-muted)]" />}
                      <span className="min-w-0 flex-1 text-[13px] truncate">{s.title}</span>
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] truncate pr-16">
                      {[isRunning ? "运行中" : null, s.project, formatWhen(s.updated_at)].filter(Boolean).join(" · ")}
                    </div>
                  </button>
                  <div className="absolute right-1.5 bottom-1 flex items-center gap-0.5 opacity-0 pointer-events-none group-hover:opacity-100 group-hover:pointer-events-auto group-focus-within:opacity-100 group-focus-within:pointer-events-auto transition-opacity duration-150">
                    <button
                      type="button"
                      title={s.pinned ? "取消置顶" : "置顶"}
                      onClick={(e) => {
                        e.stopPropagation();
                        onPin(s.id);
                      }}
                      className={`w-5 h-5 rounded flex items-center justify-center cursor-pointer transition-colors ${
                        s.pinned ? "text-[var(--accent)]" : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      <PinIcon className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      title="重命名"
                      onClick={(e) => {
                        e.stopPropagation();
                        setRenaming(s.id);
                        setRenameText(s.title);
                      }}
                      className="w-5 h-5 rounded flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer transition-colors"
                    >
                      <EditIcon className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      title="删除对话"
                      onClick={(e) => {
                        e.stopPropagation();
                        onDelete(s.id, s.title);
                      }}
                      className="w-5 h-5 rounded flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer transition-colors"
                    >
                      <TrashIcon className="w-3 h-3" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        ))}
        {groups.length === 0 && <p className="px-2.5 py-3 text-[12px] text-[var(--text-muted)]">{query ? "没有找到" : "还没有对话"}</p>}
        {sessionFilter === "all" && autoSessions.length > 0 && (
          <div className="pt-3 mt-2 border-t border-[var(--border-hairline)]">
            <button
              type="button"
              onClick={() => setAutoExpanded((v) => !v)}
              className="w-full px-2.5 py-1.5 rounded-md flex items-center justify-between text-[11.5px] text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <span>后台闲聊与自动扫屏</span>
              <span className="font-mono-num">
                {autoSessions.length} · {autoExpanded ? "收起" : "展开"}
              </span>
            </button>
            {autoExpanded && (
              <div className="mt-1 space-y-0.5">
                {autoSessions.map((s) => {
                  const active = current.includes(s.id);
                  return (
                    <button
                      key={s.id}
                      type="button"
                      onClick={() => onPick(s.id)}
                      className={`w-full px-2.5 py-1.5 rounded-md text-left cursor-pointer ${
                        active ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"
                      }`}
                    >
                      <div className="text-[12.5px] truncate text-[var(--text-secondary)]">{s.title}</div>
                      <div className="text-[11px] font-mono-num text-[var(--text-muted)]">{formatWhen(s.updated_at)}</div>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function ProjectPicker({
  current,
  projects,
  onSelect,
}: {
  current: string | null | undefined;
  projects: Project[];
  onSelect: (name: string | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open]);

  const activeProjects = projects.filter((p) => !p.archived);
  return (
    <div ref={ref} className="relative shrink-0">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        title="设置对话所属项目"
        className={`h-7 px-2 rounded-md flex items-center gap-1.5 text-[11.5px] cursor-pointer transition-colors ${
          current
            ? "bg-[var(--bg-subtle)] text-[var(--text-primary)] hover:bg-[var(--bg-elevated)]"
            : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
        }`}
      >
        <FolderIcon className="w-3.5 h-3.5 shrink-0" />
        <span className="max-w-[120px] truncate">{current || "归入项目"}</span>
      </button>
      {open && (
        <div
          role="menu"
          className="menu-pop absolute right-0 top-full mt-1 w-[200px] p-1 rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.16)] z-30"
        >
          {activeProjects.length === 0 ? (
            <div className="px-2.5 py-2 text-[11.5px] text-[var(--text-muted)]">还没有项目，先在「项目」页新建</div>
          ) : (
            activeProjects.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => {
                  onSelect(p.name);
                  setOpen(false);
                }}
                className="w-full px-2 py-1.5 rounded-[7px] flex items-center gap-2 text-left text-[12px] hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                <span className="flex-1 min-w-0 truncate">{p.name}</span>
                {current === p.name && <CheckIcon className="w-3.5 h-3.5 shrink-0 text-[var(--accent)]" />}
              </button>
            ))
          )}
          {current && (
            <button
              type="button"
              onClick={() => {
                onSelect(null);
                setOpen(false);
              }}
              className="mt-1 pt-1.5 border-t border-[var(--border-hairline)] w-full px-2 py-1 rounded-[7px] text-left text-[11.5px] text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-[var(--bg-subtle)] cursor-pointer"
            >
              移出当前项目
            </button>
          )}
        </div>
      )}
    </div>
  );
}

const AGENT_MODE_KEY = "glimpse.workspace.agentMode";
const VALID_AGENT_MODES: AgentMode[] = ["Plan", "ReadOnly", "Default", "Auto", "Turbo"];

function readStoredAgentMode(): AgentMode {
  try {
    const raw = localStorage.getItem(AGENT_MODE_KEY) as AgentMode | null;
    return raw && VALID_AGENT_MODES.includes(raw) ? raw : "Default";
  } catch {
    return "Default";
  }
}

const STARTERS = ["把今天的待办排个先后", "解释一下我刚复制的报错", "帮我写一封请假邮件", "总结最近没做完的事"];

function greeting(): string {
  const h = new Date().getHours();
  if (h < 5) return "夜深了";
  if (h < 11) return "早上好";
  if (h < 13) return "中午好";
  if (h < 18) return "下午好";
  return "晚上好";
}

function ChatPane({
  sessionId,
  session,
  title,
  reply,
  agentLive,
  agentRunning,
  thinkingLevel,
  onThinkingChange,
  defaultAgentMode,
  bots,
  projects,
  focused,
  closable,
  onFocus,
  onSession,
  onClose,
  onSettled,
  onAgentSettled,
  onSessionsChanged,
  recent,
  onPick,
  onOpenBot,
  seed,
  checkpoint,
  onResumeCheckpoint,
  onDismissCheckpoint,
}: {
  seed: { text: string; n: number } | null;
  sessionId: string | null;
  session: SessionItem | undefined;
  title: string;
  reply: LiveReply | undefined;
  agentLive: AgentLive | undefined;
  agentRunning: boolean;
  thinkingLevel: ThinkingLevel | null;
  onThinkingChange: (l: ThinkingLevel | null) => void;
  defaultAgentMode: AgentMode;
  bots: Bot[];
  projects: Project[];
  focused: boolean;
  closable: boolean;
  onFocus: () => void;
  onSession: (sid: string | null) => void;
  onClose: () => void;
  onSettled: (sid: string) => void;
  onAgentSettled: (sid: string) => void;
  onSessionsChanged: () => void;
  recent: SessionItem[];
  onPick: (sid: string) => void;
  onOpenBot: (botId: string) => void;
  checkpoint?: AgentCheckpoint;
  onResumeCheckpoint: (sid: string) => void;
  onDismissCheckpoint: (sid: string) => void;
}) {
  const [messages, setMessages] = useState<MessageItem[]>([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [sending, setSending] = useState(false);
  const [useAgent, setUseAgent] = useState(false);
  const [interactionMode, setInteractionModeState] = useState<InteractionMode>("fast");
  const [modelTier, setModelTier] = useState<"Light" | "Deep">("Light");
  const [auditLogs, setAuditLogs] = useState<ControlAuditEntry[]>([]);
  const [auditOpen, setAuditOpen] = useState(false);
  const selectMode = useCallback((mode: InteractionMode) => {
    setInteractionModeState(mode);
    setUseAgent(mode === "deep");
    if (mode === "voice") {
      void api.setVoiceDuplex(true).catch(() => {});
    }
    void api.setInteractionMode(mode).catch(() => {});
  }, []);
  const selectTier = useCallback((tier: "Light" | "Deep") => {
    setModelTier(tier);
    void api.setModelTier(tier).catch(() => {});
  }, []);
  useEffect(() => {
    api
      .getState()
      .then((s) => {
        if (s.interaction_mode) {
          setInteractionModeState(s.interaction_mode);
          setUseAgent(s.interaction_mode === "deep");
        }
        setModelTier(s.model_tier === "Deep" ? "Deep" : "Light");
      })
      .catch(() => {});
    const unState = api.onState((s) => {
      setModelTier(s.model_tier === "Deep" ? "Deep" : "Light");
    });
    const unMode = api.onInteractionMode((m) => {
      setInteractionModeState(m);
      setUseAgent(m === "deep");
    });
    const refreshAudit = () => {
      api
        .listControlAuditLogs(undefined, sessionId ?? undefined, 25)
        .then(setAuditLogs)
        .catch(() => {});
    };
    refreshAudit();
    const unCtrl = api.onComputerUse((snap) => {
      if (snap.status === "completed" || snap.status === "aborted_kill_switch" || snap.status === "blocked_privacy" || snap.status === "failed") {
        refreshAudit();
      }
    });
    return () => {
      unState.then((fn) => fn());
      unMode.then((fn) => fn());
      unCtrl.then((fn) => fn());
    };
  }, [sessionId]);
  const [agentMode, setAgentModeState] = useState<AgentMode>(defaultAgentMode);
  const setAgentMode = useCallback((m: AgentMode) => {
    setAgentModeState(m);
    try {
      localStorage.setItem(AGENT_MODE_KEY, m);
    } catch {
      // ignore storage errors
    }
  }, []);
  const [attachScreen, setAttachScreen] = useState(false);
  const [visibleLimit, setVisibleLimit] = useState(80);
  const [images, setImages] = useState<EncodedImage[]>([]);
  const [editingIndex, setEditingIndex] = useState<number | null>(null);
  const [changes, setChanges] = useState<FileChange[]>([]);
  const [ephemeral, setEphemeral] = useState<{ label: string; text: string } | null>(null);
  const [planReady, setPlanReady] = useState(false);
  const [menuIdx, setMenuIdx] = useState(0);

  const lastAgentModeRef = useRef<AgentMode>(defaultAgentMode);
  const bottomRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setAgentMode(defaultAgentMode);
  }, [defaultAgentMode]);

  useEffect(() => {
    if (!seed) return;
    setDraft(seed.text);
    window.setTimeout(() => inputRef.current?.focus(), 0);
  }, [seed]);

  const chatStreaming = Boolean(reply && !reply.done);
  const busy = chatStreaming || agentRunning;
  const fresh = !sessionId && messages.length === 0 && !reply && !agentLive;

  // Sync whether the opened conversation belongs to Agents mode, and fetch its last file changes.
  useEffect(() => {
    setVisibleLimit(80);
    setEditingIndex(null);
    setEphemeral(null);
    setPlanReady(false);
    setNotice("");
    if (!sessionId) {
      setMessages([]);
      setChanges([]);
      return;
    }
    api.sessionAgent(sessionId).then(setUseAgent).catch(() => {});
    api.lastRunChanges(sessionId).then(setChanges).catch(() => setChanges([]));
  }, [sessionId]);

  const load = useCallback(() => {
    if (!sessionId) {
      setMessages([]);
      return Promise.resolve();
    }
    return api
      .getSessionMessages(sessionId)
      .then(setMessages)
      .catch((e) => setError(String(e)));
  }, [sessionId]);

  useEffect(() => {
    setError("");
    void load();
  }, [load]);

  // Another window (or an agent run) wrote to this conversation.
  useEffect(() => {
    const un = api.onSessionUpdated((sid) => {
      if (sid === sessionId && !busy) {
        void load();
        api.lastRunChanges(sid).then(setChanges).catch(() => {});
      }
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [sessionId, busy, load]);

  useEffect(() => {
    if (!sessionId || !reply?.done) return;
    if (reply.error) setError(reply.error);
    void load().then(() => onSettled(sessionId));
  }, [sessionId, reply?.done, reply?.error, load, onSettled]);

  useEffect(() => {
    if (!sessionId || !agentLive?.done) return;
    if (agentLive.error) setError(agentLive.error);
    else if (lastAgentModeRef.current === "Plan") setPlanReady(true);
    void load().then(() => {
      api.lastRunChanges(sessionId).then(setChanges).catch(() => {});
      onAgentSettled(sessionId);
    });
  }, [sessionId, agentLive?.done, agentLive?.error, load, onAgentSettled]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [messages.length, reply?.text, agentLive?.steps.length, agentLive?.cards.length]);

  const timeline = useMemo(() => buildTimeline(messages), [messages]);

  // Pending card from either live Chat tools or live Agent tools.
  const waiting: ToolCard | null = useMemo(() => {
    const fromAgent = agentLive?.cards.find((c) => c.status === "pending");
    if (fromAgent) return fromAgent;
    const fromChat = reply?.cards.find((c) => c.status === "pending");
    if (fromChat) return fromChat;
    for (let i = messages.length - 1; i >= 0; i--) {
      if (messages[i].role !== "tool") continue;
      const c = parseCard(messages[i].content);
      if (c?.status === "pending") return c;
    }
    return null;
  }, [agentLive?.cards, reply?.cards, messages]);

  const latestTodoCard = useMemo(() => {
    if (!agentRunning || !agentLive) return null;
    for (let i = agentLive.cards.length - 1; i >= 0; i--) {
      const c = agentLive.cards[i];
      if ((c.tool === "Checklist" || c.tool === "Todo") && todoItems(c)?.length) return c;
    }
    return null;
  }, [agentRunning, agentLive]);

  // Completion menu: `/` at start of draft, or `@query` at end of draft.
  const completion = useMemo(() => {
    if (draft.startsWith("/") && !draft.includes(" ") && !draft.includes("\n")) {
      const q = draft.toLowerCase();
      const items = SLASH_ITEMS.filter((s) => s.cmd.startsWith(q));
      return items.length > 0 ? { kind: "slash" as const, items } : null;
    }
    const m = draft.match(/(?:^|\s)@([^\s@]*)$/);
    if (m && bots.length > 0) {
      const q = m[1].toLowerCase();
      const items = bots.filter((b) => b.handle.toLowerCase().startsWith(q) || b.name.toLowerCase().includes(q));
      return items.length > 0 ? { kind: "bot" as const, items, prefixLen: m[1].length + 1 } : null;
    }
    return null;
  }, [draft, bots]);

  useEffect(() => {
    setMenuIdx(0);
  }, [completion?.kind, completion?.items.length]);

  const applySlash = (item: SlashItem) => {
    if (item.immediate) {
      setDraft("");
      void runCommand(item.cmd);
      return;
    }
    setDraft(item.insert);
    inputRef.current?.focus();
  };

  const applyBot = (bot: Bot, prefixLen: number) => {
    const before = draft.slice(0, draft.length - prefixLen);
    const atStart = before.trim().length === 0;
    setDraft(`${before}@${bot.handle} `);
    if (atStart) setUseAgent(true);
    inputRef.current?.focus();
  };

  const runCommand = async (raw: string): Promise<boolean> => {
    const trimmed = raw.trim();
    if (trimmed === "/new") {
      onSession(null);
      setNotice("");
      setError("");
      return true;
    }
    if (trimmed === "/compact") {
      if (!sessionId) {
        setError("先发一条消息再压缩上下文");
        return true;
      }
      setSending(true);
      try {
        await api.compactSession(sessionId);
        await load();
        setNotice("已压缩前文上下文");
      } catch (e) {
        setError(String(e));
      } finally {
        setSending(false);
      }
      return true;
    }
    if (trimmed === "/detail") {
      if (!sessionId) {
        setError("当前还没有可展开的答复");
        return true;
      }
      setSending(true);
      try {
        const text = await api.detailAnswer(sessionId);
        setEphemeral({ label: "详细说明（仅本次展示）", text });
      } catch (e) {
        setError(String(e));
      } finally {
        setSending(false);
      }
      return true;
    }
    if (trimmed.startsWith("/btw ")) {
      const q = trimmed.slice(5).trim();
      if (!q) return true;
      setSending(true);
      try {
        const text = await api.sideQuestion(sessionId, q);
        setEphemeral({ label: `顺口一问 · ${q}`, text });
      } catch (e) {
        setError(String(e));
      } finally {
        setSending(false);
      }
      return true;
    }
    if (trimmed === "/rewind") {
      if (!sessionId) return true;
      const ok = await confirm("确定撤销这一轮 Agent 对文件的改动吗？", { title: "确认撤销改动", kind: "warning" });
      if (!ok) return true;
      try {
        const res = await api.rewindSession(sessionId);
        setNotice(res.length ? `已撤销：${res.join("、")}` : "没有可撤销的文件改动");
        setChanges([]);
      } catch (e) {
        setError(String(e));
      }
      return true;
    }
    if (trimmed === "/project" || trimmed.startsWith("/project ")) {
      if (!sessionId) {
        setError("先开启对话再归入项目");
        return true;
      }
      const arg = trimmed.slice("/project".length).trim();
      if (!arg) {
        setNotice(projects.length ? `可用项目：${projects.map((p) => p.name).join(" · ")}` : "还没有项目");
        return true;
      }
      try {
        const target = arg === "-" ? null : arg;
        await api.assignSessionProject(sessionId, target);
        onSessionsChanged();
        setNotice(target ? `已归入项目「${target}」` : "已移出项目");
      } catch (e) {
        setError(String(e));
      }
      return true;
    }
    if (trimmed.startsWith("/plan ")) {
      const task = trimmed.slice(6).trim();
      if (!task) return true;
      setUseAgent(true);
      setAgentMode("Plan");
      await dispatchAgent(task, "Plan");
      return true;
    }
    return false;
  };

  const dispatchAgent = async (text: string, mode: AgentMode) => {
    setError("");
    setNotice("");
    setPlanReady(false);
    setSending(true);
    lastAgentModeRef.current = mode;
    try {
      if (editingIndex !== null && sessionId) {
        await api.truncateSessionFrom(sessionId, editingIndex);
        setEditingIndex(null);
      }
      const sid = await api.sendAgentMessage(sessionId, text, mode, null);
      if (sid !== sessionId) onSession(sid);
      else await load();
    } catch (e) {
      setDraft(text);
      setError(String(e));
    } finally {
      setSending(false);
    }
  };

  const send = async () => {
    const text = draft.trim();
    if ((!text && images.length === 0) || sending) return;

    // Mid-flight steer for a running agent in this pane.
    if (agentRunning && sessionId) {
      if (!text) return;
      setDraft("");
      setError("");
      try {
        await api.steerAgent(sessionId, text);
        setNotice("已补充给正在运行的 Agent");
      } catch (e) {
        setDraft(text);
        setError(String(e));
      }
      return;
    }
    if (chatStreaming) return;

    setDraft("");
    setError("");
    setNotice("");

    if (text.startsWith("/") && images.length === 0) {
      const handled = await runCommand(text);
      if (handled) return;
    }

    // Starting with `@bot` routes directly to Agents mode.
    const mentionBot = /^@([^\s]+)/.exec(text);
    const goAgent = useAgent || Boolean(mentionBot && bots.some((b) => b.handle.toLowerCase() === mentionBot[1].toLowerCase()));
    if (goAgent) {
      if (!useAgent) setUseAgent(true);
      await dispatchAgent(text, agentMode);
      return;
    }

    setSending(true);
    const attachedImages = images;
    const withScreen = attachScreen;
    setImages([]);
    setAttachScreen(false);
    try {
      if (editingIndex !== null && sessionId) {
        await api.truncateSessionFrom(sessionId, editingIndex);
        setEditingIndex(null);
      }
      const merged = attachedImages.length > 0 ? await composeImages(attachedImages) : null;
      const sid = await api.sendChatMessage({
        session_id: sessionId,
        text: text || "看看这张图",
        attach_screen: withScreen,
        allow_web: true,
        image_base64: merged?.base64 ?? null,
        image_mime: merged?.mime ?? null,
        window: "workspace",
      });
      if (sid !== sessionId) onSession(sid);
      else await load();
    } catch (e) {
      setDraft(text);
      setImages(attachedImages);
      setAttachScreen(withScreen);
      setError(String(e));
    } finally {
      setSending(false);
    }
  };

  const stop = () => {
    if (!sessionId) return;
    void api.stopSideStream(sessionId).then(() => {
      onSettled(sessionId);
      onAgentSettled(sessionId);
      void load();
    });
  };

  const handlePaste = async (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    const items = Array.from(e.clipboardData.items).filter((i) => i.type.startsWith("image/"));
    if (items.length === 0) return;
    e.preventDefault();
    const added: EncodedImage[] = [];
    for (const item of items) {
      const file = item.getAsFile();
      if (!file) continue;
      try {
        added.push(await fileToImage(file));
      } catch {
        // skip unreadable clipboard image
      }
    }
    if (added.length > 0) setImages((cur) => [...cur, ...added].slice(0, 6));
  };

  const handlePickFiles = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    const added: EncodedImage[] = [];
    for (const f of Array.from(files)) {
      if (!f.type.startsWith("image/")) continue;
      try {
        added.push(await fileToImage(f));
      } catch {
        // skip unreadable file
      }
    }
    if (added.length > 0) setImages((cur) => [...cur, ...added].slice(0, 6));
  };

  const executePlan = (mode: AgentMode) => {
    setAgentMode(mode);
    setPlanReady(false);
    void dispatchAgent("按上面的计划开始执行", mode);
  };

  const onUndoCard = (card: ToolCard) => {
    if (!sessionId) return;
    api
      .resolveToolCard(sessionId, card.id, "undo")
      .then(() => load())
      .catch((e) => setError(String(e)));
  };

  const liveAgentText = agentLive ? agentLive.steps.map((id) => agentLive.text[id] ?? "").filter(Boolean).join("\n\n") : "";

  return (
    <section onMouseDown={onFocus} className="flex-1 min-w-0 flex flex-col">
      <header
        className={`h-14 shrink-0 flex items-center gap-2 px-5 border-b border-[var(--border-hairline)] ${focused ? "bg-[var(--bg-subtle)]" : ""}`}
      >
        <span className="flex-1 min-w-0 truncate text-[14px] font-semibold tracking-tight">{title}</span>
        {sessionId && (
          <ProjectPicker
            current={session?.project}
            projects={projects}
            onSelect={(name) => {
              api
                .assignSessionProject(sessionId, name)
                .then(() => {
                  onSessionsChanged();
                  setNotice(name ? `已归入项目「${name}」` : "已移出项目");
                })
                .catch((e) => setError(String(e)));
            }}
          />
        )}
        {auditLogs.length > 0 && (
          <button
            type="button"
            onClick={() => setAuditOpen((v) => !v)}
            className="text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer shrink-0 font-mono-num"
          >
            {auditOpen ? "收起轨迹" : `操控轨迹 (${auditLogs.length})`}
          </button>
        )}
        {sessionId && (
          <button
            type="button"
            onClick={() => api.openSessionInPanel(sessionId)}
            className="text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer shrink-0"
          >
            在小窗继续
          </button>
        )}
        {closable && (
          <button type="button" title="关闭这一栏" onClick={onClose} className="ui-icon-btn !w-7 !h-7 shrink-0">
            <CloseIcon className="w-3.5 h-3.5" />
          </button>
        )}
      </header>
      {auditOpen && auditLogs.length > 0 && (
        <div className="shrink-0 border-b border-[var(--border-hairline)] bg-[var(--bg-subtle)] px-5 py-2.5">
          <div className="max-w-[760px] mx-auto space-y-1 max-h-48 overflow-y-auto glass-scroll">
            <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)] pb-1">
              <span>{sessionId ? "本对话操控脱敏审计日志" : "最近桌面操控脱敏审计日志"}</span>
              <span className="font-mono-num">{auditLogs.length} 条</span>
            </div>
            {auditLogs.map((row) => (
              <div
                key={row.id}
                className="flex items-center justify-between gap-3 py-1 border-t border-[var(--border-hairline)] text-[11px] font-mono-num"
              >
                <span className="text-[var(--text-primary)] truncate">
                  #{row.step} [{row.action_kind}] {row.coordinates || ""} · {row.target_window || row.target_label || "桌面"}
                  {row.redacted_input ? ` · ${row.redacted_input}` : ""}
                </span>
                <span className="text-[var(--text-muted)] shrink-0">
                  {row.router_tier} · {row.outcome} · {row.duration_ms}ms
                </span>
              </div>
            ))}
          </div>
        </div>
      )}
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
        {fresh ? (
          <div className="min-h-full flex flex-col items-center justify-center px-8 py-10">
            <h2 className="text-[24px] font-semibold tracking-tight">{greeting()}，想做点什么？</h2>
            <div className="mt-6 w-full max-w-[680px]">{composer(true)}</div>
            <div className="mt-3 w-full max-w-[680px] flex flex-wrap justify-center gap-2">
              {STARTERS.map((s) => (
                <button
                  key={s}
                  type="button"
                  onClick={() => {
                    setDraft(s);
                    inputRef.current?.focus();
                  }}
                  className="h-8 px-3 rounded-full border border-[var(--border-hairline)] text-[12.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  {s}
                </button>
              ))}
            </div>
            {(recent.length > 0 || bots.length > 0) && (
              <div className="mt-12 w-full max-w-[680px] grid grid-cols-2 gap-8">
                <section className="min-w-0">
                  <h3 className="px-2 pb-1.5 text-[12px] text-[var(--text-muted)]">接着聊</h3>
                  {recent.map((s) => (
                    <button
                      key={s.id}
                      type="button"
                      onClick={() => onPick(s.id)}
                      className="w-full flex items-baseline gap-3 px-2 py-2 rounded-md text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
                    >
                      <span className="flex-1 min-w-0 truncate text-[13px]">{s.title}</span>
                      <span className="shrink-0 text-[11.5px] text-[var(--text-muted)] font-mono-num">{formatWhen(s.updated_at)}</span>
                    </button>
                  ))}
                </section>
                <section className="min-w-0">
                  <h3 className="px-2 pb-1.5 text-[12px] text-[var(--text-muted)]">交给 Bot</h3>
                  {bots.slice(0, 4).map((b) => (
                    <button
                      key={b.id}
                      type="button"
                      onClick={() => onOpenBot(b.id)}
                      className="w-full flex items-center gap-2.5 px-2 py-1.5 rounded-md text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
                    >
                      <BotAvatar bot={b} size={26} />
                      <span className="min-w-0 flex-1 truncate text-[13px]">
                        <span className="font-mono-num font-medium">{b.handle}</span>
                        <span className="ml-1.5 text-[var(--text-secondary)]">{b.name}</span>
                      </span>
                    </button>
                  ))}
                </section>
              </div>
            )}
          </div>
        ) : (
          <div className="max-w-[760px] mx-auto px-6 py-5 space-y-4">
            {timeline.length > visibleLimit && (
              <div className="flex justify-center pb-1">
                <button
                  type="button"
                  onClick={() => setVisibleLimit((n) => n + 80)}
                  className="h-7 px-3 rounded-full border border-[var(--border-hairline)] text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
                >
                  加载更早消息（还有 {timeline.length - visibleLimit} 条）
                </button>
              </div>
            )}
            {timeline.slice(Math.max(0, timeline.length - visibleLimit)).map((item) => {
              if (item.kind === "user") {
                const text = displayText(item.m.content);
                return (
                  <div key={item.m.id} className="msg-cv group flex items-start justify-end gap-1.5">
                    {!busy && (
                      <button
                        type="button"
                        title="编辑并重发"
                        onClick={() => {
                          setEditingIndex(item.index);
                          setDraft(text);
                          inputRef.current?.focus();
                        }}
                        className="mt-1.5 w-6 h-6 rounded opacity-0 group-hover:opacity-100 flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer transition-opacity"
                      >
                        <EditIcon className="w-3.5 h-3.5" />
                      </button>
                    )}
                    <div className="max-w-[80%] px-3.5 py-2 rounded-lg bg-[var(--bg-subtle)] text-[13.5px] leading-relaxed whitespace-pre-wrap break-words">
                      {text}
                    </div>
                  </div>
                );
              }
              if (item.kind === "summary") {
                return <SummaryDivider key={item.m.id} text={item.m.content} />;
              }
              const hasVisiblePart = item.parts.some(
                (p) => p.kind !== "assistant" || Boolean(displayText(p.m.content)),
              );
              if (!hasVisiblePart) return null;
              return (
                <div key={item.id} className="msg-cv flex items-start gap-2.5">
                  <span className="mt-0.5 shrink-0 inline-flex">
                    <AssistantAvatar size={20} agent={interactionMode === "deep" ? "idle" : null} />
                  </span>
                  <div className="min-w-0 flex-1 space-y-1.5">
                    {item.parts.map((p) => {
                      if (p.kind === "assistant") {
                        const text = displayText(p.m.content);
                        if (!text) return null;
                        return (
                          <div key={p.m.id} className="text-[13.5px] leading-[1.75]">
                            <MarkdownView content={text} />
                          </div>
                        );
                      }
                      if (p.kind === "ask") {
                        return (
                          <div key={p.id} className="text-[12.5px] leading-relaxed border-l border-[var(--border-hairline)] pl-3">
                            <div className="text-[var(--text-muted)]">{p.card.summary}</div>
                            <div>{askAnswer(p.card)}</div>
                          </div>
                        );
                      }
                      return <ToolActivity key={p.id} cards={p.cards} onUndo={onUndoCard} />;
                    })}
                  </div>
                </div>
              );
            })}

            {reply && !reply.done && (
              <div className="flex items-start gap-2.5">
                <span className="mt-0.5 shrink-0 inline-flex">
                  <AssistantAvatar size={20} agent={interactionMode === "deep" ? "run" : null} />
                </span>
                <div className="min-w-0 flex-1 space-y-1.5">
                  {reply.cards.length > 0 && <ToolActivity cards={reply.cards} onUndo={onUndoCard} />}
                  <div className="text-[13.5px] leading-[1.75]">
                    {reply.text ? <MarkdownView content={displayText(reply.text)} /> : <span className="text-[var(--text-muted)]">正在想…</span>}
                  </div>
                </div>
              </div>
            )}

            {(agentRunning || (agentLive && !agentLive.done)) && (
              <div className="flex items-start gap-2.5">
                <span className="mt-0.5 shrink-0 inline-flex">
                  <AssistantAvatar size={20} agent="run" />
                </span>
                <div className="min-w-0 flex-1 space-y-1.5">
                  {agentLive && agentLive.cards.length > 0 && <ToolActivity cards={agentLive.cards} />}
                  <div className="text-[13.5px] leading-[1.75]">
                    {liveAgentText ? <MarkdownView content={displayText(liveAgentText)} /> : <span className="text-[var(--text-muted)]">Agent 正在处理…</span>}
                  </div>
                </div>
              </div>
            )}

            {changes.length > 0 && !busy && sessionId && (
              <div className="-ml-[30px]">
                <ChangesCard
                  changes={changes}
                  onUndo={async () => {
                    const res = await api.rewindSession(sessionId);
                    setChanges([]);
                    return res;
                  }}
                />
              </div>
            )}

            {ephemeral && (
              <div className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)] px-4 py-3 space-y-2">
                <div className="flex items-center justify-between gap-2 text-[11.5px] text-[var(--text-muted)]">
                  <span>{ephemeral.label}</span>
                  <button
                    type="button"
                    onClick={() => setEphemeral(null)}
                    className="ui-icon-btn !w-6 !h-6"
                    title="收起"
                  >
                    <CloseIcon className="w-3.5 h-3.5" />
                  </button>
                </div>
                <div className="text-[13px] leading-[1.7]">
                  <MarkdownView content={ephemeral.text} />
                </div>
              </div>
            )}

            {notice && <p className="text-[12px] text-[var(--text-muted)]">{notice}</p>}
            {error && <p className="text-[12px] text-[var(--danger)]">{error}</p>}
            <div ref={bottomRef} />
          </div>
        )}
      </div>
      {!fresh && <div className="shrink-0 px-6 pb-5">{composer(false)}</div>}
    </section>
  );

  function composer(big: boolean) {
    return (
      <div className="max-w-[760px] mx-auto relative">
        {editingIndex !== null && (
          <div className="mb-2 px-3 py-1.5 rounded-lg bg-[var(--bg-subtle)] flex items-center justify-between gap-2 text-[12px]">
            <span className="text-[var(--text-secondary)]">正在编辑历史消息，发送后将从此处重新生成</span>
            <button
              type="button"
              onClick={() => {
                setEditingIndex(null);
                setDraft("");
              }}
              className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              取消
            </button>
          </div>
        )}

        {agentRunning && (
          <>
            <RunBar
              cards={agentLive?.cards ?? []}
              startedAt={agentLive?.startedAt ?? Date.now()}
              waiting={Boolean(waiting)}
            />
            {agentLive?.budget && (
              <div className="mb-1.5 px-3 py-1 rounded-md bg-[var(--bg-subtle)] text-[11px] font-mono-num text-[var(--text-muted)] flex items-center gap-2 flex-wrap">
                <span>第 {agentLive.budget.step} 步</span>
                <span>·</span>
                <span>
                  {Math.round(agentLive.budget.tokens_used / 1000)}k
                  {agentLive.budget.max_tokens > 0 ? ` / ${Math.round(agentLive.budget.max_tokens / 1000)}k` : ""} tok
                </span>
                {(agentLive.budget.cost_micros > 0 || agentLive.budget.max_cost_micros > 0) && (
                  <>
                    <span>·</span>
                    <span>
                      ${(agentLive.budget.cost_micros / 1_000_000).toFixed(3)}
                      {agentLive.budget.max_cost_micros > 0 ? ` / $${(agentLive.budget.max_cost_micros / 1_000_000).toFixed(2)}` : ""}
                    </span>
                  </>
                )}
                {agentLive.budget.worktree_branch && (
                  <>
                    <span>·</span>
                    <span className="text-[var(--accent)]">隔离分支 {agentLive.budget.worktree_branch}</span>
                  </>
                )}
              </div>
            )}
          </>
        )}
        {checkpoint && !agentRunning && (
          <div className="mb-2 px-3 py-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center gap-2.5 text-[12px]">
            <div className="min-w-0 flex-1">
              <div className="font-medium text-[var(--text-primary)]">
                {checkpoint.status === "budget_paused" ? "任务已达预算上限并保存断点" : "上次任务未完成，已保存断点"}
              </div>
              <div className="text-[11px] font-mono-num text-[var(--text-muted)] truncate">
                {[
                  `第 ${checkpoint.step} 步`,
                  checkpoint.tokens_used > 0 ? `${Math.round(checkpoint.tokens_used / 1000)}k tok` : "",
                  checkpoint.cost_micros > 0 ? `$${(checkpoint.cost_micros / 1_000_000).toFixed(3)}` : "",
                  checkpoint.worktree_branch ? `分支 ${checkpoint.worktree_branch}` : "",
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </div>
            </div>
            <button
              type="button"
              onClick={() => onResumeCheckpoint(checkpoint.session_id)}
              className="h-7 px-3 rounded-md bg-[var(--accent)] text-white text-[12px] font-medium hover:opacity-90 cursor-pointer shrink-0"
            >
              接着跑
            </button>
            <button
              type="button"
              onClick={() => onDismissCheckpoint(checkpoint.session_id)}
              className="h-7 px-2.5 rounded-md border border-[var(--border-hairline)] text-[12px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer shrink-0"
            >
              放弃
            </button>
          </div>
        )}
        {latestTodoCard && <TodoDock card={latestTodoCard} />}

        {waiting?.tool === "Ask" && <AskBar key={waiting.id} card={waiting} />}
        {waiting && waiting.tool !== "Ask" && sessionId && (
          <ApprovalBar
            key={waiting.id}
            icon={toolIcon(waiting.tool)}
            title={isConnectedTool(waiting.tool) ? `${useAgent ? "Agent" : "Glimpse"} 想调用外部工具` : "Glimpse 等你确认"}
            summary={waiting.summary}
            detail={waiting.detail}
            reason={waiting.note}
            onRespond={(approve) =>
              void (waiting.confirm != null
                ? api.resolveToolCard(sessionId, waiting.id, approve ? "confirm" : "cancel").then(() => load())
                : api.respondAgentTool(waiting.id, approve)
              ).catch((e) => setError(String(e)))
            }
            onAlways={
              isConnectedTool(waiting.tool)
                ? () =>
                    void api
                      .alwaysAllowTool(waiting.tool)
                      .then(() => api.respondAgentTool(waiting.id, true))
                      .catch((e) => setError(String(e)))
                : undefined
            }
          />
        )}

        {planReady && !busy && (
          <div className="mb-2 px-3.5 py-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)] flex items-center gap-2 text-[12px]">
            <span className="min-w-0 flex-1 font-medium text-[var(--accent)]">计划已就绪</span>
            <button
              type="button"
              onClick={() => {
                setPlanReady(false);
                inputRef.current?.focus();
              }}
              className="h-6 px-2.5 rounded-full text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              修改计划
            </button>
            <button
              type="button"
              onClick={() => executePlan("Auto")}
              className="h-6 px-2.5 rounded-full text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              Auto 执行
            </button>
            <button
              type="button"
              onClick={() => executePlan("Default")}
              className="h-6 px-3 rounded-full font-medium bg-[var(--accent)] text-white hover:opacity-90 cursor-pointer"
            >
              执行 · 逐步审批
            </button>
          </div>
        )}

        {completion && (
          <div className="menu-pop absolute left-0 right-0 bottom-full mb-1.5 p-1 rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.16)] z-30 max-h-[240px] overflow-y-auto glass-scroll">
            {completion.kind === "slash"
              ? completion.items.map((item, idx) => (
                  <button
                    key={item.cmd}
                    type="button"
                    onMouseDown={(e) => {
                      e.preventDefault();
                      applySlash(item);
                    }}
                    className={`w-full px-2.5 py-1.5 rounded-[8px] flex items-center gap-3 text-left text-[12.5px] cursor-pointer ${
                      idx === menuIdx ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"
                    }`}
                  >
                    <span className="font-mono-num font-medium text-[var(--accent)]">{item.cmd}</span>
                    <span className="flex-1 min-w-0 truncate text-[var(--text-secondary)]">{item.hint}</span>
                  </button>
                ))
              : completion.items.map((bot, idx) => (
                  <button
                    key={bot.id}
                    type="button"
                    onMouseDown={(e) => {
                      e.preventDefault();
                      applyBot(bot, completion.prefixLen);
                    }}
                    className={`w-full px-2.5 py-1.5 rounded-[8px] flex items-center gap-2.5 text-left text-[12.5px] cursor-pointer ${
                      idx === menuIdx ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"
                    }`}
                  >
                    <BotAvatar bot={bot} size={22} frozen />
                    <span className="font-mono-num font-medium">@{bot.handle}</span>
                    <span className="text-[var(--text-secondary)] truncate">{bot.name}</span>
                  </button>
                ))}
          </div>
        )}

        <div
          className={`border border-[var(--border-hairline)] bg-[var(--bg-surface)] ${
            big ? "rounded-xl px-4 pt-3 pb-2.5" : "rounded-lg px-3 pt-2.5 pb-2"
          }`}
        >
          {images.length > 0 && (
            <div className="mb-2 flex flex-wrap gap-2">
              {images.map((img, i) => (
                <div key={i} className="relative group w-14 h-14 rounded-md overflow-hidden border border-[var(--border-hairline)]">
                  <img src={`data:${img.mime};base64,${img.base64}`} alt={`附件 ${i + 1}`} className="w-full h-full object-cover" />
                  <button
                    type="button"
                    title="移除图片"
                    onClick={() => setImages((cur) => cur.filter((_, j) => j !== i))}
                    className="absolute top-0.5 right-0.5 w-4 h-4 rounded-full bg-black/70 text-white flex items-center justify-center cursor-pointer"
                  >
                    <CloseIcon className="w-2.5 h-2.5" />
                  </button>
                </div>
              ))}
            </div>
          )}

          <textarea
            ref={inputRef}
            aria-label="消息"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onPaste={(e) => void handlePaste(e)}
            onKeyDown={(e) => {
              if (completion) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setMenuIdx((i) => (i + 1) % completion.items.length);
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setMenuIdx((i) => (i - 1 + completion.items.length) % completion.items.length);
                  return;
                }
                if ((e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  if (completion.kind === "slash") applySlash(completion.items[menuIdx] ?? completion.items[0]);
                  else applyBot(completion.items[menuIdx] ?? completion.items[0], completion.prefixLen);
                  return;
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  setDraft((d) => d + " ");
                  return;
                }
              }
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void send();
              }
            }}
            rows={big ? 3 : 2}
            autoFocus={big}
            placeholder={
              agentRunning
                ? "补充给正在运行的 Agent，Enter 发送"
                : useAgent
                  ? "交代任务给 Agent，可用 @同事 指定角色，或输入 /plan"
                  : big
                    ? "问点什么，或者输入 / 使用命令、@ 呼叫 Bot、粘贴图片"
                    : "发消息，Enter 发送，Shift+Enter 换行"
            }
            className="w-full resize-none bg-transparent outline-none text-[13.5px] leading-relaxed placeholder:text-[var(--text-muted)]"
          />

          <div className="mt-2 pt-2 border-t border-[var(--border-hairline)] flex items-center justify-between gap-2">
            <div className="flex items-center gap-1 flex-wrap">
              <div className="inline-flex items-center rounded-full bg-[var(--bg-subtle)] p-0.5 text-[11.5px]">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => selectMode("fast")}
                  title="对话模式"
                  className={`h-6 px-2.5 rounded-full flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-50 ${
                    interactionMode === "fast" ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs" : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <ChatIcon className="w-3 h-3" />
                  对话
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => selectMode("deep")}
                  title="Agents 模式：原生工具 + Worktree + 子代理"
                  className={`h-6 px-2.5 rounded-full flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-50 ${
                    interactionMode === "deep" ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs" : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <AgentIcon className="w-3 h-3" />
                  Agents
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => selectMode("voice")}
                  title="语音模式：实时可打断全双工语音"
                  className={`h-6 px-2.5 rounded-full flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-50 ${
                    interactionMode === "voice" ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs" : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  语音
                </button>
              </div>

              {useAgent ? (
                <AgentModeMenu mode={agentMode} disabled={busy} onChange={setAgentMode} />
              ) : (
                <>
                  <input
                    ref={fileInputRef}
                    type="file"
                    accept="image/*"
                    multiple
                    className="hidden"
                    onChange={(e) => {
                      void handlePickFiles(e.target.files);
                      e.target.value = "";
                    }}
                  />
                  <button
                    type="button"
                    disabled={busy}
                    title="添加图片（也可直接粘贴截图）"
                    onClick={() => fileInputRef.current?.click()}
                    className={`h-7 px-2 rounded-full flex items-center gap-1 text-[11.5px] cursor-pointer disabled:opacity-50 ${
                      images.length > 0
                        ? "text-[var(--accent)] bg-[var(--accent-soft)]"
                        : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    <FileImageIcon className="w-3.5 h-3.5" />
                    <span>{images.length > 0 ? `图片 ${images.length}` : "图片"}</span>
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    title="发送时附带当前屏幕画面"
                    aria-pressed={attachScreen}
                    onClick={() => setAttachScreen((v) => !v)}
                    className={`h-7 px-2 rounded-full flex items-center gap-1 text-[11.5px] cursor-pointer disabled:opacity-50 ${
                      attachScreen
                        ? "text-[var(--accent)] bg-[var(--accent-soft)]"
                        : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    <ScanIcon className="w-3.5 h-3.5" />
                    <span>看屏幕</span>
                  </button>
                </>
              )}
            </div>

            <div className="flex items-center gap-1.5 shrink-0">
              <ThinkingMenu
                level={thinkingLevel}
                disabled={busy}
                onChange={onThinkingChange}
                tier={modelTier}
                onChangeTier={selectTier}
              />
              {busy ? (
                <>
                  <button type="button" onClick={stop} className="h-7 px-3 win-btn text-[12px] cursor-pointer shrink-0">
                    停止
                  </button>
                  {agentRunning && (
                    <button
                      type="button"
                      onClick={() => void send()}
                      disabled={!draft.trim() || sending}
                      className="ui-btn-primary !h-7 shrink-0"
                    >
                      补充
                    </button>
                  )}
                </>
              ) : (
                <button
                  type="button"
                  onClick={() => void send()}
                  disabled={(!draft.trim() && images.length === 0) || sending}
                  className="ui-btn-primary !h-7 shrink-0"
                >
                  发送
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    );
  }
}

/** Opens a conversation (`sid`), starts a new one (`sid: null`), or seeds the active pane (`sid: undefined`). */
export type ChatRequest = { sid?: string | null; draft?: string; n: number };

/** Conversations: the list, and one or two of them open side by side. */
export function ChatModule({
  request,
  onOpenBot,
  browser,
  onToggleBrowser,
}: {
  request: ChatRequest | null;
  onOpenBot: (botId: string) => void;
  /** The built-in browser panel, beside the conversations when open. */
  browser: React.ReactNode;
  onToggleBrowser: () => void;
}) {
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [bots, setBots] = useState<Bot[]>([]);
  const [checkpoints, setCheckpoints] = useState<AgentCheckpoint[]>([]);
  const [query, setQuery] = useState("");
  const [panes, setPanes] = useState<(string | null)[]>([null]);
  const [focus, setFocus] = useState(0);
  const [live, setLive] = useState<Record<string, LiveReply>>({});
  const [agentLive, setAgentLive] = useState<Record<string, AgentLive>>({});
  const [runningSessions, setRunningSessions] = useState<Set<string>>(new Set());
  const [thinkingLevel, setThinkingLevel] = useState<ThinkingLevel | null>(null);
  const defaultAgentMode = useMemo(() => readStoredAgentMode(), []);

  const loadSessions = useCallback(() => {
    api
      .listSessions(undefined, query.trim() || undefined)
      .then(setSessions)
      .catch(() => {});
  }, [query]);

  useEffect(() => {
    const t = window.setTimeout(loadSessions, 200);
    return () => window.clearTimeout(t);
  }, [loadSessions]);

  useEffect(() => {
    api.listBots().then(setBots).catch(() => {});
    api.listProjects().then(setProjects).catch(() => {});
    api.listAgentCheckpoints().then(setCheckpoints).catch(() => {});
    api
      .getState()
      .then((s) => {
        setRunningSessions(new Set(s.agent_running_sessions));
        setThinkingLevel(s.thinking_level);
      })
      .catch(() => {});
    const subs = [
      api.onState((s) => {
        setRunningSessions(new Set(s.agent_running_sessions));
        setThinkingLevel(s.thinking_level);
        api.listAgentCheckpoints().then(setCheckpoints).catch(() => {});
      }),
      api.onSessionUpdated(() => {
        loadSessions();
        api.listProjects().then(setProjects).catch(() => {});
        api.listAgentCheckpoints().then(setCheckpoints).catch(() => {});
      }),
    ];
    return () => {
      subs.forEach((u) => u.then((fn) => fn()));
    };
  }, [loadSessions]);

  useEffect(() => {
    const subs = [
      api.onChatStream((ev) => {
        setLive((cur) => {
          const prev = cur[ev.session_id];
          const same = prev && prev.requestId === ev.request_id && !ev.reset;
          return {
            ...cur,
            [ev.session_id]: {
              requestId: ev.request_id,
              text: (same ? prev.text : "") + (ev.delta ?? ""),
              cards: same ? prev.cards : [],
              done: ev.done,
              error: ev.error,
            },
          };
        });
      }),
      api.onChatTool((ev) => {
        setLive((cur) => {
          const prev = cur[ev.session_id] ?? { requestId: ev.request_id, text: "", cards: [], done: false, error: null };
          const idx = prev.cards.findIndex((c) => c.id === ev.card.id);
          const cards = idx < 0 ? [...prev.cards, ev.card] : prev.cards.map((c, i) => (i === idx ? ev.card : c));
          return { ...cur, [ev.session_id]: { ...prev, cards } };
        });
      }),
      api.onAgentEvent((ev) => {
        setAgentLive((prev) => {
          const cur = prev[ev.session_id] && !prev[ev.session_id].done ? prev[ev.session_id] : emptyAgentLive();
          let next: AgentLive;
          if (ev.kind === "delta") {
            const existing = cur.text[ev.step_id] ?? "";
            next = {
              ...cur,
              steps: cur.steps.includes(ev.step_id) ? cur.steps : [...cur.steps, ev.step_id],
              text: { ...cur.text, [ev.step_id]: existing + ev.text },
            };
          } else if (ev.kind === "step_text") {
            next = {
              ...cur,
              steps: cur.steps.includes(ev.step_id) ? cur.steps : [...cur.steps, ev.step_id],
              text: { ...cur.text, [ev.step_id]: ev.text },
            };
          } else if (ev.kind === "tool") {
            const idx = cur.cards.findIndex((c) => c.id === ev.card.id);
            next = {
              ...cur,
              cards: idx < 0 ? [...cur.cards, ev.card] : cur.cards.map((c, i) => (i === idx ? ev.card : c)),
            };
          } else if (ev.kind === "done") {
            next = { ...cur, done: true, error: ev.error };
          } else if (ev.kind === "budget") {
            next = {
              ...cur,
              budget: {
                tokens_used: ev.tokens_used,
                max_tokens: ev.max_tokens,
                cost_micros: ev.cost_micros,
                max_cost_micros: ev.max_cost_micros,
                step: ev.step,
                worktree_branch: ev.worktree_branch,
              },
            };
          } else {
            return prev;
          }
          return { ...prev, [ev.session_id]: next };
        });
      }),
    ];
    return () => {
      subs.forEach((u) => u.then((fn) => fn()));
    };
  }, []);

  const openIn = useCallback((index: number, sid: string | null) => {
    setPanes((cur) => cur.map((p, i) => (i === index ? sid : p)));
  }, []);

  // Keep the built-in browser aware of the focused conversation so downloads save into its Project folder.
  const focusedSessionId = panes[focus] ?? null;
  useEffect(() => {
    void api.browserSetContext(focusedSessionId);
  }, [focusedSessionId]);

  const [seed, setSeed] = useState<{ text: string; n: number } | null>(null);
  useEffect(() => {
    if (request && request.sid !== undefined) openIn(focus, request.sid);
    if (request?.draft) setSeed({ text: request.draft, n: request.n });
    // Only a new request opens a conversation; the focused pane is read at that moment.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request]);

  const settle = useCallback((sid: string) => {
    setLive((cur) => {
      const { [sid]: _, ...rest } = cur;
      return rest;
    });
  }, []);

  const settleAgent = useCallback((sid: string) => {
    setAgentLive((cur) => {
      const { [sid]: _, ...rest } = cur;
      return rest;
    });
  }, []);

  const handlePin = (sid: string) => {
    api.toggleSessionPin(sid).then(loadSessions).catch(() => {});
  };

  const handleRename = (sid: string, nextTitle: string) => {
    api.renameSession(sid, nextTitle).then(loadSessions).catch(() => {});
  };

  const handleDelete = async (sid: string, sessionTitle: string) => {
    const ok = await confirm(`确定删除对话「${sessionTitle}」吗？`, { title: "删除对话", kind: "warning" });
    if (!ok) return;
    await api.deleteSession(sid).catch(() => {});
    setPanes((cur) => cur.map((p) => (p === sid ? null : p)));
    loadSessions();
  };

  const handleThinkingChange = (level: ThinkingLevel | null) => {
    setThinkingLevel(level);
    api.setThinkingLevel(level).catch(() => {});
  };

  const recent = useMemo(() => [...sessions].sort((a, b) => b.updated_at - a.updated_at).slice(0, 4), [sessions]);
  const sessionOf = (sid: string | null) => (sid ? sessions.find((s) => s.id === sid) : undefined);
  const titleOf = (sid: string | null) => (sid ? (sessionOf(sid)?.title ?? "对话") : "新对话");

  return (
    <div className="h-full flex">
      <ConversationList
        sessions={sessions}
        running={runningSessions}
        query={query}
        onQuery={setQuery}
        current={panes}
        onPick={(sid) => openIn(focus, sid)}
        onNew={() => openIn(focus, null)}
        onPin={handlePin}
        onRename={handleRename}
        onDelete={(sid, t) => void handleDelete(sid, t)}
        split={panes.length > 1}
        onToggleSplit={() => {
          setPanes((cur) => (cur.length > 1 ? [cur[focus] ?? null] : [...cur, null]));
          setFocus(panes.length > 1 ? 0 : 1);
        }}
        browsing={Boolean(browser)}
        onToggleBrowser={onToggleBrowser}
      />
      <div className="flex-1 min-w-0 flex flex-col">
        <div className="flex-1 min-h-0 flex divide-x divide-[var(--border-hairline)]">
          {panes.map((sid, i) => (
            <ChatPane
              key={i}
              sessionId={sid}
              session={sessionOf(sid)}
              title={titleOf(sid)}
              reply={sid ? live[sid] : undefined}
              agentLive={sid ? agentLive[sid] : undefined}
              agentRunning={Boolean(sid && runningSessions.has(sid))}
              thinkingLevel={thinkingLevel}
              onThinkingChange={handleThinkingChange}
              defaultAgentMode={defaultAgentMode}
              bots={bots}
              projects={projects}
              focused={panes.length > 1 && focus === i}
              closable={panes.length > 1}
              onFocus={() => setFocus(i)}
              onSession={(newSid) => {
                openIn(i, newSid);
                loadSessions();
              }}
              onClose={() => {
                setPanes((cur) => cur.filter((_, j) => j !== i));
                setFocus(0);
              }}
              onSettled={settle}
              onAgentSettled={settleAgent}
              onSessionsChanged={loadSessions}
              seed={focus === i ? seed : null}
              recent={recent}
              onPick={(nextSid) => openIn(i, nextSid)}
              onOpenBot={onOpenBot}
              checkpoint={sid ? checkpoints.find((c) => c.session_id === sid) : undefined}
              onResumeCheckpoint={(targetSid) => {
                api
                  .resumeAgentCheckpoint(targetSid)
                  .then(() => api.listAgentCheckpoints().then(setCheckpoints))
                  .catch(() => {});
              }}
              onDismissCheckpoint={(targetSid) => {
                api
                  .dismissAgentCheckpoint(targetSid)
                  .then(() => api.listAgentCheckpoints().then(setCheckpoints))
                  .catch(() => {});
              }}
            />
          ))}
        </div>
      </div>
      {browser}
    </div>
  );
}
