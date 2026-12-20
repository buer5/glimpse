import { useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent, type ReactNode } from "react";
import { api } from "../../shared/ipc";
import {
  AgentIcon,
  AlertIcon,
  ArrowUpIcon,
  BookIcon,
  ChatIcon,
  CheckIcon,
  ChevronDownIcon,
  ClockIcon,
  CloseIcon,
  CopyIcon,
  EditIcon,
  FileIcon,
  FolderIcon,
  ListIcon,
  MicIcon,
  NoteIcon,
  PinIcon,
  PlusIcon,
  QuoteIcon,
  RefreshIcon,
  ScanIcon,
  StopIcon,
  ThumbDownIcon,
} from "../../shared/icons";
import { AssistantAvatar } from "../../shared/AgentCloud";
import { AskBar } from "../../shared/AskBar";
import { MarkdownView } from "../../shared/MarkdownView";
import { useCopyFeedback } from "../../shared/useCopyFeedback";
import { daysUntil, formatDaysLeft, todayKey } from "../../shared/lifeParser";
import { isAllDay, useCalendarEvents } from "../../shared/schedule";
import type { InteractionMode, LifeOverview, PendingCard, ToolCard } from "../../shared/types";
import { AutoHeight } from "../../shared/Motion";
import { Attachments } from "./Attachments";
import { reminderTime, useReminders } from "./RemindersView";
import { matchSlash, parseSlash, type SlashCommand, type SlashContext } from "./slashCommands";
import {
  AgentModeMenu,
  ApprovalBar,
  ChatWebTrace,
  SummaryDivider,
  ThinkingMenu,
  TodoDock,
  ChangesCard,
  RunBar,
  ToolActivity,
  VoiceBriefFold,
  displayText,
  isConnectedTool,
  splitVoiceBrief,
  todoItems,
  toolIcon,
} from "./agentUi";
import { Switch } from "./settingsUi";
import { MODE_LABEL, NEXT_MODE, perceptionLabel } from "../status";
import { speechText, useVoice } from "../../shared/useVoice";
import { isTauriRuntime } from "../../shared/lifePreview";
import { classifyClipboardSnippet } from "../../shared/v180Preview";
import { ATTACHMENT_MARKER, usePanelStore, type UiMessage } from "../store";
import { VoiceCallBar } from "../VoiceCallBar";

const APPROVAL_TITLE: Record<string, string> = {
  Command: "Agent 想运行命令",
  Write: "Agent 想写入文件",
  Edit: "Agent 想修改文件",
  Calendar: "Glimpse 想改动你的日程",
  Todo: "Glimpse 想改动你的待办",
  Remind: "Glimpse 想改动你的提醒",
  Memory: "Glimpse 想改动你的记忆本",
  Life: "Glimpse 想改动习惯或日子",
};

/** A piece of an assistant turn: some text, or a run of tool calls folded into one line. */
type TurnPart = { kind: "text"; message: UiMessage } | { kind: "tools"; cards: ToolCard[]; key: string };

type Turn =
  | { kind: "user"; message: UiMessage }
  | { kind: "summary"; message: UiMessage }
  | { kind: "notice"; message: UiMessage }
  | { kind: "changes"; message: UiMessage }
  | { kind: "assistant"; key: string; parts: TurnPart[] };

/** Everything the assistant produces between two user messages is one turn under one avatar. */
/** Distance from the bottom within which the chat keeps following new output. */
const FOLLOW_RANGE_PX = 40;
/** Duration of the eased scroll that follows new output. */
const FOLLOW_SCROLL_MS = 240;

function groupTurns(messages: UiMessage[]): Turn[] {
  const turns: Turn[] = [];
  for (const m of messages) {
    if (m.role === "user" || m.role === "summary" || m.role === "notice" || m.role === "changes") {
      turns.push({ kind: m.role, message: m });
      continue;
    }
    let turn = turns[turns.length - 1];
    if (!turn || turn.kind !== "assistant") {
      turn = { kind: "assistant", key: m.id, parts: [] };
      turns.push(turn);
    }
    if (m.role === "tool" && m.card) {
      const prev = turn.parts[turn.parts.length - 1];
      if (prev && prev.kind === "tools") prev.cards.push(m.card);
      else turn.parts.push({ kind: "tools", cards: [m.card], key: m.id });
    } else if (displayText(m.content) || (m.webSteps && m.webSteps.length > 0)) {
      // A step that restates the previous step's text (a retry after a reply that carried no
      // tool call) replaces it, so each sentence shows once.
      const prev = turn.parts[turn.parts.length - 1];
      const norm = (x: UiMessage) => displayText(x.content).replace(/\s+/g, "");
      if (prev && prev.kind === "text" && norm(m).startsWith(norm(prev.message))) {
        turn.parts[turn.parts.length - 1] = { kind: "text", message: m };
      } else {
        turn.parts.push({ kind: "text", message: m });
      }
    }
  }
  return turns;
}

/** Absolute `@path` / `@"path"` file references in a message, shown as chips instead of text. */
function splitFileRefs(content: string): { text: string; files: string[] } {
  const files: string[] = [];
  const cut = content.indexOf(ATTACHMENT_MARKER);
  const text = (cut >= 0 ? content.slice(0, cut) : content)
    .replace(/(^|\s)@"([A-Za-z]:[\\/][^"]+|~[\\/][^"]+)"/g, (_, lead: string, p: string) => {
      files.push(p);
      return lead;
    })
    .replace(/(^|\s)@([A-Za-z]:[\\/]\S+|~[\\/]\S+)/g, (_, lead: string, p: string) => {
      files.push(p);
      return lead;
    })
    .trim();
  return { text, files };
}

const STARTER_PROMPTS: { title: string; desc: string; prompt: string; icon: ReactNode }[] = [
  {
    title: "解释当前报错",
    desc: "定位原因并给出修复步骤",
    prompt: "请结合当前屏幕内容，定位报错原因并给出修复步骤。",
    icon: <AlertIcon className="w-4 h-4" />,
  },
  {
    title: "总结当前内容",
    desc: "提炼窗口里的核心要点",
    prompt: "请提炼当前窗口的核心内容与关键要点。",
    icon: <BookIcon className="w-4 h-4" />,
  },
  {
    title: "整理待办事项",
    desc: "根据上下文梳理下一步",
    prompt: "请根据当前上下文帮我梳理接下来的可执行待办。",
    icon: <ListIcon className="w-4 h-4" />,
  },
];

const COMPOSER_MAX_HEIGHT = 140;

function greeting(): string {
  const h = new Date().getHours();
  if (h < 5) return "夜深了";
  if (h < 11) return "早上好";
  if (h < 13) return "中午好";
  if (h < 18) return "下午好";
  return "晚上好";
}

function AvatarOrb({ working = false }: { working?: boolean }) {
  const { agentEnabled } = usePanelStore();
  return (
    <span className="mt-0.5 shrink-0 inline-flex">
      <AssistantAvatar size={20} agent={agentEnabled ? (working ? "run" : "idle") : null} />
    </span>
  );
}

function PendingRow({ text }: { text: string }) {
  return (
    <div className="flex items-start gap-2.5">
      <AvatarOrb working />
      <div className="flex items-center gap-2 h-5 text-[12px] text-[var(--text-muted)]">
        <span className="typing-dots" aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
        <span>{text}</span>
      </div>
    </div>
  );
}

export function ChatTab() {
  const {
    snap,
    hasApiKey,
    setTab,
    messages,
    streaming,
    streamError,
    clearStreamError,
    draft,
    setDraft,
    attachScreen,
    setAttachScreen,
    stagedDrop,
    setStagedDrop,
    sendMessage,
    regenerateLastReply,
    editUserMessage,
    stopStream,
    dispatchAsyncDeep,
    smartPasteClipboard,
    exportChatMarkdown,
    saveMessageToMemory,
    saveMessageToNote,
    downvoteMessage,
    setTodayOpen,
    agentEnabled,
    agentMode,
    setAgentMode,
    agentRequest,
    answerAgentRequest,
    planReady,
    answerPlan,
    respondTool,
    alwaysAllowTool,
    undoToolCard,
    activeSessionId,
    startNewChat,
    setAgentEnabled,
    addNotice,
    addSummary,
    runAgentTask,
    steerAgent,
    goal,
    setGoal,
    startFocus,
    stopFocus,
    openSchedule,
    openSession,
  } = usePanelStore();

  // Slash commands: the menu while typing "/name", and running one instead of sending it.
  const [slashIdx, setSlashIdx] = useState(0);
  const [clipBanner, setClipBanner] = useState<{
    raw: string;
    label: string;
    actionLabel: string;
    prompt: string;
  } | null>(null);
  const dismissedClipRef = useRef<string>("");

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const checkClip = () => {
      api
        .readClipboardText()
        .then((txt) => {
          const raw = (txt ?? "").trim();
          if (!raw || raw === dismissedClipRef.current || raw.length > 4000) return;
          const res = classifyClipboardSnippet(raw);
          if (res.kind !== "plain") {
            const actionLabel =
              res.kind === "error" ? "分析报错" : res.kind === "url" ? "总结链接" : "翻译解释";
            setClipBanner({ raw, label: res.label, actionLabel, prompt: res.prompt });
          }
        })
        .catch(() => {});
    };
    checkClip();
    const un = api.onPanelAnim((kind) => {
      if (kind === "open") checkClip();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  const slashHits = matchSlash(draft);
  const slashContext = (): SlashContext => {
    const todoCard = [...messages].reverse().find((m) => m.card && todoItems(m.card))?.card;
    return {
      snap,
      activeSessionId,
      agentEnabled,
      agentMode,
      latestTodos: todoCard ? todoItems(todoCard) : null,
      addNotice,
      addSummary,
      startNewChat,
      setTab,
      setAgentEnabled,
      setAgentMode,
      runAgentTask,
      goal,
      setGoal,
      lastReply: (() => {
        const m = [...messages].reverse().find((x) => x.role === "assistant" && displayText(x.content));
        return m ? displayText(m.content) : null;
      })(),
      lastUserText: [...messages].reverse().find((m) => m.role === "user")?.content ?? null,
      resend: (text: string) => (agentEnabled ? runAgentTask(text) : void sendMessage(text, false)),
      startFocus,
      stopFocus,
      runWebQuery: (query: string) => void sendMessage(query, false),
      smartPasteClipboard,
      exportChatMarkdown,
      openToday: () => setTodayOpen(true),
    };
  };
  const runSlashCommand = (cmd: SlashCommand, arg: string) => {
    setDraft("");
    Promise.resolve(cmd.run(slashContext(), arg)).catch((e) => addNotice(`命令没有完成：${String(e)}`));
  };
  /** Enter on a "/…" draft runs the command; anything unknown gets a hint instead of being sent. */
  const trySlash = (): boolean => {
    if (!draft.trim().startsWith("/")) return false;
    const parsed = parseSlash(draft);
    if (parsed) runSlashCommand(parsed.cmd, parsed.arg);
    else addNotice(`没有 \`${draft.trim().split(/\s/)[0]}\` 这个命令，输入 \`/help\` 查看全部命令。`);
    if (!parsed) setDraft("");
    return true;
  };
  const pickSlash = (cmd: SlashCommand) => {
    if (cmd.args) {
      setDraft(`/${cmd.name} `);
      textareaRef.current?.focus();
    } else {
      runSlashCommand(cmd, "");
    }
  };

  const [copiedId, markCopied] = useCopyFeedback<string>();
  const [expandedPreviewId, setExpandedPreviewId] = useState<string | null>(null);
  const [starredIds, setStarredIds] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState(-1);
  const msgRefs = useRef<Record<string, HTMLDivElement | null>>({});

  useEffect(() => {
    setStarredIds([]);
  }, [activeSessionId]);

  // Reaching the parked result any other way (history, palette) also counts as reading it.
  useEffect(() => {
    if (activeSessionId && snap?.unread_session_id === activeSessionId) {
      api.dismissUnreadSession().catch(() => {});
    }
  }, [activeSessionId, snap?.unread_session_id]);

  const toggleStarMsg = (id: string) => {
    setStarredIds((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));
  };
  const draftStashRef = useRef("");
  const listEndRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const { list: upcoming, refresh: refreshUpcoming } = useReminders();
  const soon = useCalendarEvents(todayKey(), 2);
  const [life, setLife] = useState<LifeOverview | null>(null);
  const [pendingCards, setPendingCards] = useState<PendingCard[]>([]);
  useEffect(() => {
    if (messages.length > 0) return;
    const loadLife = () => api.getLifeOverview().then(setLife).catch(() => {});
    const loadPending = () => api.listPendingCards().then(setPendingCards).catch(() => {});
    loadLife();
    loadPending();
    const un = api.onLifeUpdated(loadLife);
    const unSession = api.onSessionUpdated(loadPending);
    return () => {
      un.then((fn) => fn());
      unSession.then((fn) => fn());
    };
  }, [messages.length]);
  // `@` file picker: where the token starts in the draft and what follows the @.
  const [mention, setMention] = useState<{ start: number; query: string } | null>(null);
  // null while the first lookup for this token is in flight.
  const [mentionHits, setMentionHits] = useState<string[] | null>(null);
  const [mentionIdx, setMentionIdx] = useState(0);
  const mentionQuery = mention ? mention.query : null;
  const [fileDragOver, setFileDragOver] = useState(false);

  // Dropped or pasted files: in Agents mode they become @path references the agent opens
  // itself; in chat they are staged like a drop on the orb (content, image, paths).
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const [modeSynced, setModeSynced] = useState<InteractionMode>(snap?.interaction_mode ?? "fast");
  const [plusOpen, setPlusOpen] = useState(false);
  const plusRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!plusOpen) return;
    const onDown = (e: MouseEvent) => {
      if (!plusRef.current?.contains(e.target as Node)) setPlusOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPlusOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [plusOpen]);
  useEffect(() => {
    if (snap?.interaction_mode) setModeSynced(snap.interaction_mode);
  }, [snap?.interaction_mode]);
  useEffect(() => {
    const un = api.onInteractionMode((m) => {
      setModeSynced(m);
      setAgentEnabled(m === "deep");
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [setAgentEnabled]);
  const pickPanelMode = (m: InteractionMode) => {
    setModeSynced(m);
    setAgentEnabled(m === "deep");
    if (m === "voice") void api.setVoiceDuplex(true).catch(() => {});
    void api.setInteractionMode(m).catch(() => {});
  };
  const agentEnabledRef = useRef(agentEnabled);
  agentEnabledRef.current = agentEnabled;
  const stagedFilesRef = useRef<string[]>([]);
  stagedFilesRef.current = stagedDrop?.files ?? [];
  const takeFiles = (paths: string[]) => {
    if (paths.length === 0) return;
    const all = [...stagedFilesRef.current, ...paths.filter((p) => !stagedFilesRef.current.includes(p))];
    api.stageDroppedPaths(all).catch(() => {});
    textareaRef.current?.focus();
  };
  const takeFilesRef = useRef(takeFiles);
  takeFilesRef.current = takeFiles;

  useEffect(() => {
    const unlisten = api.onFileDrag((ev) => {
      setFileDragOver(ev.kind === "enter");
      if (ev.kind === "drop") takeFilesRef.current(ev.paths);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const handlePaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    if (!e.clipboardData.types.includes("Files")) return;
    e.preventDefault();
    // Read synchronously: the clipboard event's data is gone after the first await.
    const images = Array.from(e.clipboardData.files).filter((f) => f.type.startsWith("image/"));
    api.clipboardFilePaths().then(async (paths) => {
      if (paths.length > 0) {
        takeFiles(paths);
        return;
      }
      // Screenshots have no file behind them: save each, then attach it by path.
      const saved = await Promise.all(
        images.map(
          (img) =>
            new Promise<string | null>((resolve) => {
              const reader = new FileReader();
              reader.onload = () => {
                const url = typeof reader.result === "string" ? reader.result : "";
                api.savePastedImage(url.slice(url.indexOf(",") + 1), img.type).then(resolve, () => resolve(null));
              };
              reader.onerror = () => resolve(null);
              reader.readAsDataURL(img);
            })
        )
      );
      takeFiles(saved.filter((p): p is string => p !== null));
    });
  };

  useEffect(() => {
    if (mentionQuery === null) {
      setMentionHits(null);
      return;
    }
    const t = window.setTimeout(() => {
      api
        .listWorkspaceFiles(mentionQuery)
        .then((hits) => {
          setMentionHits(hits.slice(0, 12));
          setMentionIdx(0);
        })
        .catch(() => setMentionHits([]));
    }, 120);
    return () => window.clearTimeout(t);
  }, [mentionQuery]);

  const detectMention = (value: string, caret: number) => {
    const m = agentEnabled ? /(^|\s)@([^\s@"]*)$/.exec(value.slice(0, caret)) : null;
    setMention(m ? { start: caret - m[2].length - 1, query: m[2] } : null);
  };

  const pickMention = (path: string) => {
    const el = textareaRef.current;
    if (!mention || !el) return;
    // A folder keeps the picker open one level deeper; a file closes the token.
    const isDir = path.endsWith("/") && !/\s/.test(path);
    const token = isDir ? `@${path}` : /\s/.test(path) ? `@"${path}" ` : `@${path} `;
    const caret = el.selectionStart;
    setDraft(draft.slice(0, mention.start) + token + draft.slice(caret));
    setMention(isDir ? { start: mention.start, query: path } : null);
    const pos = mention.start + token.length;
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(pos, pos);
    });
  };

  const lastMsgLen = messages[messages.length - 1]?.content.length ?? 0;

  // Follow new output only while the view is near the bottom; scrolling up to read stops the
  // follow, and coming back near the bottom (or sending a message) resumes it.
  const scrollRef = useRef<HTMLDivElement>(null);
  const followRef = useRef(true);
  const animRef = useRef<number | null>(null);
  const [showScrollBottom, setShowScrollBottom] = useState(false);
  const onListScroll = () => {
    // Positions passed through by our own eased scroll say nothing about where the user is.
    if (animRef.current !== null) return;
    const el = scrollRef.current;
    if (el) {
      const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
      followRef.current = dist < FOLLOW_RANGE_PX;
      setShowScrollBottom(dist > 140 && messages.length > 0);
    }
  };
  // A wheel turn or a drag on the list hands scrolling back to the user at once.
  const stopFollowAnim = () => {
    if (animRef.current !== null) {
      cancelAnimationFrame(animRef.current);
      animRef.current = null;
    }
  };
  const onUserScrollIntent = (deltaY?: number) => {
    stopFollowAnim();
    if (deltaY !== undefined && deltaY < 0) {
      followRef.current = false;
    }
  };
  const easeToBottom = () => {
    const el = scrollRef.current;
    if (!el) return;
    stopFollowAnim();
    const from = el.scrollTop;
    const t0 = performance.now();
    const frame = (now: number) => {
      const p = Math.min(1, (now - t0) / FOLLOW_SCROLL_MS);
      const eased = 1 - Math.pow(1 - p, 3);
      // The target is re-read each frame: streamed text keeps growing the list.
      el.scrollTop = from + (el.scrollHeight - el.clientHeight - from) * eased;
      animRef.current = p < 1 ? requestAnimationFrame(frame) : null;
    };
    animRef.current = requestAnimationFrame(frame);
  };
  useEffect(() => stopFollowAnim, []);
  const lastRole = messages[messages.length - 1]?.role;
  useEffect(() => {
    if (lastRole === "user") followRef.current = true;
  }, [messages.length, lastRole]);
  useEffect(() => {
    // The home screen (no messages yet) stays at the top.
    if (!followRef.current || messages.length === 0) return;
    const el = scrollRef.current;
    if (!el) return;
    if (streaming) {
      // Snap directly during streaming instead of restarting an eased rAF on every token.
      stopFollowAnim();
      el.scrollTop = el.scrollHeight - el.clientHeight;
    } else {
      easeToBottom();
    }
  }, [messages.length, lastMsgLen, streaming]);

  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, COMPOSER_MAX_HEIGHT)}px`;
  }, [draft]);

  const handleCopyMessage = (id: string, content: string) => {
    navigator.clipboard.writeText(content).then(() => markCopied(id));
  };

  const handleQuoteReply = (content: string) => {
    const firstLine =
      content
        .split("\n")
        .map((l) => l.trim())
        .find((l) => l.length > 0 && !l.startsWith("```")) ?? "";
    const snippet = firstLine.slice(0, 80);
    if (!snippet) return;
    setDraft(`> ${snippet}\n\n${draft}`);
    requestAnimationFrame(() => textareaRef.current?.focus());
  };

  const userPrompts = messages
    .filter((m) => m.role === "user")
    .map((m) => splitFileRefs(m.content).text)
    .filter(Boolean);

  const isScanning = snap?.visual_state === "Scanning";
  const canSend = agentEnabled
    ? Boolean(draft.trim() || stagedDrop?.files.length)
    : Boolean(draft.trim() || attachScreen || stagedDrop?.files.length);
  const canAsyncDeep = Boolean(draft.trim() || attachScreen);
  const last = messages[messages.length - 1];
  const pendingCard = messages.find((m) => m.card?.status === "pending")?.card ?? null;
  const latestTodo = [...messages].reverse().find((m) => m.card && todoItems(m.card))?.card ?? null;
  const showTodoDock =
    streaming && latestTodo !== null && (todoItems(latestTodo) ?? []).some((t) => t.status !== "done");
  // A chat reply also holds still at a connected tool's card until the user answers.
  const agentWaiting =
    snap?.agent_status === "WaitingApproval" ||
    messages.some((m) => m.card?.status === "pending" && m.card.confirm == null);
  // Tool calls of the run in progress: everything after the last user message.
  const lastUserIdx = messages.map((m) => m.role).lastIndexOf("user");
  const runCards = messages.slice(lastUserIdx + 1).flatMap((m) => (m.card ? [m.card] : []));
  const [runStartedAt, setRunStartedAt] = useState<number | null>(null);
  useEffect(() => {
    setRunStartedAt(streaming ? Date.now() : null);
  }, [streaming]);
  // Before the first token of a new turn; inside a running turn the dots sit under its tools.
  const waitingFirstToken = streaming && !agentWaiting && (!last || last.role === "user");
  const isEmpty = messages.length === 0 && !waitingFirstToken && !isScanning;
  // Reminders added by command or on the Reminders page show up when the home screen returns.
  useEffect(() => {
    if (isEmpty) refreshUpcoming();
  }, [isEmpty, refreshUpcoming]);
  // Seconds since the conversation last changed while a reply is pending; slow gateways can take
  // minutes before the first word, and a running count shows the request is still alive.
  const [idleSecs, setIdleSecs] = useState(0);
  // Voice: the mic button dictates into the composer; a spoken question (hotkey or wake word
  // while the panel is open) is sent here and its answer read aloud.
  const voice = useVoice();
  const [wakeInfo, setWakeInfo] = useState<{ on: boolean; label: string }>({ on: false, label: "" });
  const [voiceErrSeen, setVoiceErrSeen] = useState(0);
  const dictationBaseRef = useRef("");
  const voiceActive = voice.phase === "listening" || voice.phase === "thinking";
  const dictating = voiceActive && voice.target === "dictation";

  useEffect(() => {
    const refreshWake = () => {
      api
        .getVoiceStatus()
        .then((v) =>
          setWakeInfo({
            on: v.config.wake_enabled && v.kws_running,
            label: v.config.wake_phrases.split(/[,，;；、\n]/).map((s) => s.trim()).filter(Boolean).slice(0, 2).join(" / "),
          })
        )
        .catch(() => {});
    };
    refreshWake();
    window.addEventListener("focus", refreshWake);
    return () => window.removeEventListener("focus", refreshWake);
  }, []);

  useEffect(() => {
    if (voice.phase === "error") {
      const seq = voice.seq;
      const t = window.setTimeout(() => setVoiceErrSeen(seq), 4000);
      return () => window.clearTimeout(t);
    }
    if (voice.phase === "idle" || voice.phase === "final") {
      api
        .getVoiceStatus()
        .then((v) =>
          setWakeInfo({
            on: v.config.wake_enabled && v.kws_running,
            label: v.config.wake_phrases.split(/[,，;；、\n]/).map((s) => s.trim()).filter(Boolean).slice(0, 2).join(" / "),
          })
        )
        .catch(() => {});
    }
  }, [voice.phase, voice.seq]);

  useEffect(() => {
    if (voice.target === "dictation") {
      if ((voice.phase === "listening" && voice.text) || (voice.phase === "final" && voice.text)) {
        const base = dictationBaseRef.current;
        setDraft(base ? `${base} ${voice.text}` : voice.text);
        if (voice.phase === "final") textareaRef.current?.focus();
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voice.seq]);

  const toggleDictation = () => {
    if (dictating) {
      api.voiceFinish().catch(() => {});
      return;
    }
    dictationBaseRef.current = draft.trim();
    api.voiceStart("dictation").catch(() => {});
  };
  const cancelVoice = () => {
    api.voiceCancel().catch(() => {});
    if (voice.target === "dictation") setDraft(dictationBaseRef.current);
  };

  useEffect(() => {
    const onStartDictation = () => {
      dictationBaseRef.current = "";
      api.voiceStart("dictation").catch(() => {});
    };
    window.addEventListener("glimpse:start-dictation", onStartDictation);
    return () => window.removeEventListener("glimpse:start-dictation", onStartDictation);
  }, []);

  useEffect(() => {
    if (!voiceActive) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      cancelVoice();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voiceActive, voice.target]);

  useEffect(() => {
    setIdleSecs(0);
    if (!streaming) return;
    const t0 = Date.now();
    const id = window.setInterval(() => setIdleSecs(Math.floor((Date.now() - t0) / 1000)), 1000);
    return () => window.clearInterval(id);
  }, [streaming, messages]);
  const waitLabel = idleSecs >= 5 ? ` · ${idleSecs} 秒` : "";

  // Copy / downvote / save act on the turn's last piece of text, shown once the turn is done.
  const renderAssistantTurn = (turn: Extract<Turn, { kind: "assistant" }>, isLast: boolean) => {
    if (turn.parts.length === 0) return null;
    const live = streaming && isLast;
    const lastPart = turn.parts[turn.parts.length - 1];
    const answer = [...turn.parts].reverse().find((p) => p.kind === "text");
    const m = answer?.kind === "text" ? answer.message : null;
    return (
    <div
      key={turn.key}
      ref={(el) => {
        if (m) msgRefs.current[m.id] = el;
      }}
      className="ui-list-item ui-pop flex items-start gap-2.5"
      data-active={isLast && !streaming}
    >
      <AvatarOrb working={live} />
      <div className="min-w-0 flex-1 space-y-1.5">
        {turn.parts.map((p) =>
          p.kind === "tools" ? (
            <ToolActivity key={p.key} cards={p.cards} onUndo={undoToolCard} />
          ) : (() => {
            const { brief, pending, body } = splitVoiceBrief(p.message.content);
            const cleanBody = displayText(body);
            return (
              <div key={p.message.id} className="space-y-1">
                {p.message.webSteps && p.message.webSteps.length > 0 && (
                  <ChatWebTrace steps={p.message.webSteps} live={live && !displayText(p.message.content)} />
                )}
                {brief && <VoiceBriefFold brief={brief} />}
                {cleanBody ? (
                  <div className="text-[13px] leading-[1.75] text-[var(--text-primary)]">
                    <MarkdownView content={cleanBody} />
                  </div>
                ) : pending ? (
                  <div className="inline-flex items-center gap-1.5 text-[12px] text-[var(--text-muted)]">
                    <span>正在补全完整回答</span>
                    <span className="voice-dots" aria-hidden="true" />
                  </div>
                ) : null}
              </div>
            );
          })()
        )}
        {live && !agentWaiting && lastPart.kind === "tools" && (
          <span className="typing-dots block h-5 pt-1.5" aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
        )}
        {m && !live && (
          <div className="ui-list-actions mt-1 -ml-1.5 flex items-center gap-0.5">
            <button
              type="button"
              title={copiedId === m.id ? "已复制" : "复制"}
              onClick={() => handleCopyMessage(m.id, displayText(m.content))}
              className="ui-icon-btn !w-6 !h-6"
            >
              {copiedId === m.id ? (
                <CheckIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
              ) : (
                <CopyIcon className="w-3.5 h-3.5" />
              )}
            </button>
            <button
              type="button"
              title="引用追问"
              onClick={() => handleQuoteReply(displayText(m.content))}
              className="ui-icon-btn !w-6 !h-6"
            >
              <QuoteIcon className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              title={m.downvoted ? "已记下，以后少提这类" : "没帮助"}
              data-active={m.downvoted}
              disabled={m.downvoted}
              onClick={() => downvoteMessage(m)}
              className="ui-icon-btn !w-6 !h-6"
            >
              <ThumbDownIcon className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              title={m.savedMemory ? "点击从记忆本移除" : "存入记忆本"}
              data-active={m.savedMemory}
              onClick={() => saveMessageToMemory(m)}
              className="ui-icon-btn !w-6 !h-6"
            >
              <BookIcon className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              title={m.savedNoteId ? "点击从随手记移除" : "存入随手记"}
              data-active={!!m.savedNoteId}
              onClick={() => saveMessageToNote(m)}
              className="ui-icon-btn !w-6 !h-6"
            >
              <NoteIcon className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              title={starredIds.includes(m.id) ? "取消标星置顶" : "标星置顶"}
              data-active={starredIds.includes(m.id)}
              onClick={() => toggleStarMsg(m.id)}
              className="ui-icon-btn !w-6 !h-6"
            >
              <PinIcon className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              title="朗读这一条回复"
              onClick={() => void api.voiceSpeak(speechText(displayText(m.content), 90)).catch(() => {})}
              className="ui-icon-btn !w-6 !h-6"
            >
              <MicIcon className="w-3.5 h-3.5" />
            </button>
            {isLast && (
              <button
                type="button"
                title="重新生成"
                onClick={() => void regenerateLastReply()}
                className="ui-icon-btn !w-6 !h-6"
              >
                <RefreshIcon className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        )}
        {isLast && !streaming && m?.followups && m.followups.length > 0 && (
          <div className="pt-1 flex flex-wrap gap-1.5">
            {m.followups.map((q) => (
              <button
                key={q}
                type="button"
                onClick={() => void sendMessage(q, false)}
                className="ui-chip h-6 px-2.5 text-[11px] cursor-pointer"
              >
                {q}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
    );
  };

  const renderUser = (m: UiMessage) => {
    const { text, files } = splitFileRefs(m.content);
    return (
    <div key={m.id} className="group ui-pop flex flex-col items-end gap-1">
      {text && (
        <div className="max-w-[86%] flex items-start gap-1">
          {!streaming && (
            <button
              type="button"
              title="放回输入框修改并重发"
              onClick={() => {
                editUserMessage(m.id);
                textareaRef.current?.focus();
              }}
              className="mt-1.5 p-1 rounded-[6px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] opacity-0 group-hover:opacity-100 transition-opacity cursor-pointer"
            >
              <EditIcon className="w-3.5 h-3.5" />
            </button>
          )}
          <div className="min-w-0 px-3.5 py-2 rounded-[16px] rounded-br-[6px] bg-[var(--accent-soft)] text-[13px] leading-[1.7]">
            <MarkdownView content={text} />
          </div>
        </div>
      )}
      {files.length > 0 && (
        <div className="max-w-[86%] flex flex-wrap justify-end gap-1">
          {files.map((f) => (
            <span
              key={f}
              title={f}
              className="h-6 px-2 rounded-full flex items-center gap-1 text-[11px] text-[var(--text-secondary)] bg-[var(--bg-subtle)]"
            >
              <FileIcon className="w-3 h-3 shrink-0" />
              <span className="max-w-[160px] truncate">{f.split(/[\\/]/).pop()}</span>
            </span>
          ))}
        </div>
      )}
      {m.captureMeta && (
        <div className="max-w-[86%] flex flex-col items-end">
          <button
            type="button"
            onClick={() => setExpandedPreviewId((curr) => (curr === m.id ? null : m.id))}
            className="flex items-center gap-1 text-[10.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <ScanIcon className="w-3 h-3" />
            <span>
              附带画面 · {m.captureMeta.app_name} · {m.captureMeta.width}×{m.captureMeta.height}
            </span>
          </button>
          {expandedPreviewId === m.id && (
            <img
              src={m.captureMeta.preview_data_url}
              alt="本次附带的屏幕截图"
              className="mt-1.5 max-h-32 rounded-[8px] border border-[var(--border-hairline)] object-contain"
            />
          )}
        </div>
      )}
    </div>
    );
  };

  const showUnread = Boolean(snap?.unread_session_id) && snap?.unread_session_id !== activeSessionId;

  return (
    <div className="relative h-full flex flex-col">
      <VoiceCallBar />
      {showUnread && (
        <div className="mx-3 mt-1.5 pl-2.5 pr-1 h-7 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] flex items-center gap-2 text-[11.5px] shrink-0">
          <span className="text-[var(--text-muted)] shrink-0">小球刚提到</span>
          <span className="min-w-0 flex-1 truncate text-[var(--text-secondary)]">{snap?.unread_session_title}</span>
          <button
            type="button"
            onClick={() => api.openUnreadSession().catch(() => {})}
            className="shrink-0 px-1.5 text-[var(--accent)] hover:underline cursor-pointer"
          >
            查看
          </button>
          <button
            type="button"
            title="忽略"
            onClick={() => api.dismissUnreadSession().catch(() => {})}
            className="ui-icon-btn !w-6 !h-6 shrink-0"
          >
            <CloseIcon className="w-3 h-3" />
          </button>
        </div>
      )}
      {starredIds.length > 0 && (
        <div className="mx-3 mt-1.5 px-2.5 py-1 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] flex items-center justify-between gap-2 text-[11px] shrink-0">
          <span className="font-mono-num text-[var(--accent)] shrink-0">已标星 {starredIds.length} 条</span>
          <div className="flex items-center gap-1.5 min-w-0 overflow-x-auto">
            {starredIds.map((sid, i) => (
              <button
                key={sid}
                type="button"
                onClick={() => msgRefs.current[sid]?.scrollIntoView({ behavior: "smooth", block: "center" })}
                className="text-[var(--text-secondary)] hover:text-[var(--accent)] font-mono-num cursor-pointer shrink-0"
              >
                #{i + 1}
              </button>
            ))}
          </div>
        </div>
      )}
      {fileDragOver && (
        <div className="absolute inset-2 z-40 rounded-[14px] border border-dashed border-[var(--accent)] bg-[var(--bg-elevated)]/90 flex items-center justify-center text-[13px] text-[var(--accent)] pointer-events-none">
          松手，添加到这次对话
        </div>
      )}
      <div
        ref={scrollRef}
        onScroll={onListScroll}
        onWheel={(e) => onUserScrollIntent(e.deltaY)}
        onTouchStart={() => onUserScrollIntent(-1)}
        onPointerDown={() => onUserScrollIntent()}
        className="flex-1 min-h-0 overflow-x-hidden overflow-y-auto glass-scroll"
      >
        {isEmpty ? (
          <div className="min-h-full flex flex-col justify-between px-5 pt-3 pb-2.5">
            <div>
              <AssistantAvatar size={34} agent={agentEnabled ? "idle" : null} />
              <h1 className="mt-2.5 text-[20px] leading-tight font-semibold tracking-tight">{greeting()}</h1>
              <p className="mt-0.5 text-[13px] text-[var(--text-secondary)]">有什么可以帮你？</p>

              {(() => {
                const topCare = life?.auto_care[0] ?? null;
                const nearCountdown =
                  life?.countdowns
                    .map((c) => ({ ...c, days: daysUntil(c.target_date) }))
                    .filter((c) => c.days >= 0 && c.days <= 7)
                    .sort((a, b) => a.days - b.days)[0] ?? null;
                const nextHabit = life?.habits.find((h) => !h.done_today) ?? null;
                const rows: ReactNode[] = [];
                const waiting = pendingCards[0];
                if (waiting) {
                  rows.push(
                    <button
                      key={`wait-${waiting.card.id}`}
                      type="button"
                      title={`${waiting.session_title} · ${waiting.card.summary}`}
                      onClick={() => openSession(waiting.session_id)}
                      className="w-full grid grid-cols-[62px_minmax(0,1fr)] items-baseline gap-2 text-left text-[12px] cursor-pointer hover:text-[var(--accent)]"
                    >
                      <span className="text-[11px] text-[var(--accent)]">
                        待你确认{pendingCards.length > 1 ? ` ${pendingCards.length}` : ""}
                      </span>
                      <span className="min-w-0 truncate text-[var(--text-primary)]">{waiting.card.summary}</span>
                    </button>
                  );
                }
                if (topCare) {
                  rows.push(
                    <button
                      key={`care-${topCare.id}`}
                      type="button"
                      onClick={() => setTab("life")}
                      className="w-full grid grid-cols-[62px_minmax(0,1fr)] items-baseline gap-2 text-left text-[12px] cursor-pointer hover:text-[var(--accent)]"
                    >
                      <span className="text-[11px] text-[var(--accent)]">替你留心</span>
                      <span className="min-w-0 truncate text-[var(--text-primary)]">{topCare.title}</span>
                    </button>
                  );
                }
                const next = [
                  ...soon
                    .filter((e) => !isAllDay(e) && e.start_at * 1000 > Date.now())
                    .map((e) => ({ key: `${e.id}@${e.start}`, at: e.start_at, text: e.title, view: "events" as const })),
                  ...upcoming.map((r) => ({ key: r.id, at: r.due_at, text: r.text, view: "reminders" as const })),
                ].sort((a, b) => a.at - b.at);
                for (const n of next.slice(0, topCare ? 1 : 2)) {
                  rows.push(
                    <button
                      key={n.key}
                      type="button"
                      onClick={() => openSchedule(n.view)}
                      className="w-full grid grid-cols-[62px_minmax(0,1fr)] items-baseline gap-2 text-left text-[12px] cursor-pointer hover:text-[var(--accent)]"
                    >
                      <span className="font-mono-num text-[11px] text-[var(--text-secondary)]">{reminderTime(n.at)}</span>
                      <span className="min-w-0 truncate text-[var(--text-primary)]">{n.text}</span>
                    </button>
                  );
                }
                if (rows.length < 3 && nearCountdown) {
                  rows.push(
                    <button
                      key={`cd-${nearCountdown.id}`}
                      type="button"
                      onClick={() => setTab("life")}
                      className="w-full grid grid-cols-[62px_minmax(0,1fr)] items-baseline gap-2 text-left text-[12px] cursor-pointer hover:text-[var(--accent)]"
                    >
                      <span className="font-mono-num text-[11px] text-[var(--text-secondary)]">
                        {formatDaysLeft(nearCountdown.days)}
                      </span>
                      <span className="min-w-0 truncate text-[var(--text-primary)]">{nearCountdown.title}</span>
                    </button>
                  );
                }
                if (rows.length < 3 && nextHabit) {
                  rows.push(
                    <button
                      key={`hab-${nextHabit.id}`}
                      type="button"
                      onClick={async () => {
                        const next = await api.toggleHabit(nextHabit.id);
                        setLife((prev) => (prev ? { ...prev, habits: next } : prev));
                      }}
                      className="w-full grid grid-cols-[62px_minmax(0,1fr)_auto] items-center gap-2 text-left text-[12px] cursor-pointer hover:text-[var(--accent)]"
                    >
                      <span className="text-[11px] text-[var(--text-muted)]">打卡</span>
                      <span className="min-w-0 truncate text-[var(--text-secondary)]">{nextHabit.title}</span>
                      <CheckIcon className="w-3 h-3 text-[var(--text-muted)] shrink-0" />
                    </button>
                  );
                }
                if (rows.length === 0) return null;
                return (
                  <div className="mt-3 rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 space-y-0.5">
                    <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                      <span className="flex items-center gap-1.5">
                        <ClockIcon className="w-3 h-3" />
                        今天
                      </span>
                      <button
                        type="button"
                        onClick={() => setTab("life")}
                        className="hover:text-[var(--accent)] cursor-pointer"
                      >
                        随手记 ›
                      </button>
                    </div>
                    {rows.slice(0, 3)}
                  </div>
                );
              })()}

              {!hasApiKey && (
                <div className="mt-3 flex items-center justify-between gap-3 px-3 py-2 rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)]">
                  <div className="min-w-0">
                    <div className="text-[12px] font-medium">配置模型密钥</div>
                    <div className="text-[11px] text-[var(--text-muted)]">填好密钥就能对话和扫屏</div>
                  </div>
                  <button type="button" onClick={() => setTab("settings")} className="ui-btn-primary shrink-0">
                    去设置
                  </button>
                </div>
              )}

              <div className="mt-3 grid grid-cols-2 gap-2">
                <button
                  type="button"
                  disabled={isScanning}
                  onClick={() => api.triggerManualScan()}
                  className="starter-card !p-2.5"
                >
                  <span className="text-[var(--accent)] !mb-1">
                    <ScanIcon className="w-4 h-4" />
                  </span>
                  <span className="starter-title">扫一眼屏幕</span>
                  <span className="starter-desc truncate w-full">看看当前窗口有什么值得注意</span>
                </button>
                {STARTER_PROMPTS.map((item) => (
                  <button
                    key={item.title}
                    type="button"
                    onClick={() => {
                      setAttachScreen(true);
                      sendMessage(item.prompt, true);
                    }}
                    className="starter-card !p-2.5"
                  >
                    <span className="text-[var(--text-secondary)] !mb-1">{item.icon}</span>
                    <span className="starter-title">{item.title}</span>
                    <span className="starter-desc truncate w-full">{item.desc}</span>
                  </button>
                ))}
              </div>
            </div>

            <p className="text-[10.5px] text-[var(--text-muted)] truncate">
              Alt+Shift+G 扫屏 · 把文件拖到小球上投喂 · 截图用完即删
            </p>
          </div>
        ) : (
          <div className="px-4 py-4 space-y-5">
            {groupTurns(messages).map((t, i, all) =>
              t.kind === "user" ? (
                renderUser(t.message)
              ) : t.kind === "summary" ? (
                <SummaryDivider key={t.message.id} text={t.message.content} />
              ) : t.kind === "changes" ? (
                <ChangesCard
                  key={t.message.id}
                  changes={t.message.changes ?? []}
                  onUndo={() => api.rewindSession(activeSessionId ?? "")}
                />
              ) : t.kind === "notice" ? (
                <div
                  key={t.message.id}
                  className="ui-pop pl-[30px] flex items-baseline justify-between gap-2 text-[12px] leading-relaxed text-[var(--text-secondary)]"
                >
                  <div className="min-w-0 flex-1">
                    <MarkdownView content={t.message.content} />
                  </div>
                  {t.message.receiptTab && (
                    <button
                      type="button"
                      onClick={() => setTab(t.message.receiptTab!)}
                      className="shrink-0 text-[11px] text-[var(--accent)] hover:underline cursor-pointer"
                    >
                      查看 ›
                    </button>
                  )}
                </div>
              ) : (
                renderAssistantTurn(t, i === all.length - 1)
              )
            )}

            {isScanning && <PendingRow text="正在看你的屏幕…" />}
            {waitingFirstToken && !isScanning && (
              <PendingRow text={`${snap?.agent_status === "Running" ? "Agent 正在工作…" : "正在思考…"}${waitLabel}`} />
            )}
            {!waitingFirstToken && streaming && !agentWaiting && !isScanning && idleSecs >= 8 && (
              <PendingRow text={`等待模型响应${waitLabel}`} />
            )}


            {streamError && (
              <div className="flex items-start gap-2 px-3 py-2.5 rounded-[10px] bg-[var(--danger-soft)] text-[12px] text-[var(--danger)]">
                <AlertIcon className="w-4 h-4 shrink-0 mt-0.5" />
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="break-words">{streamError}</div>
                  {streamError.includes("API Key") && (
                    <button
                      type="button"
                      onClick={() => setTab("settings")}
                      className="underline font-medium hover:opacity-80 cursor-pointer"
                    >
                      前往设置填写密钥
                    </button>
                  )}
                  {agentEnabled && streamError.includes("「继续」") && (
                    <button
                      type="button"
                      onClick={() => {
                        clearStreamError();
                        runAgentTask("继续");
                      }}
                      className="underline font-medium hover:opacity-80 cursor-pointer"
                    >
                      继续
                    </button>
                  )}
                </div>
                <button
                  type="button"
                  title="关闭提示"
                  onClick={clearStreamError}
                  className="p-0.5 rounded-[4px] hover:bg-[var(--danger-soft)] shrink-0 cursor-pointer"
                >
                  <CloseIcon className="w-3.5 h-3.5" />
                </button>
              </div>
            )}
            <div ref={listEndRef} />
          </div>
        )}
      </div>

      <div className="relative px-3 pb-2 pt-1 shrink-0">
        {showScrollBottom && !isEmpty && (
          <button
            type="button"
            title="回到底部"
            onClick={() => {
              followRef.current = true;
              setShowScrollBottom(false);
              easeToBottom();
            }}
            className="absolute left-1/2 -translate-x-1/2 -top-8 z-10 h-6 px-2.5 rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[11px] text-[var(--text-secondary)] hover:text-[var(--accent)] flex items-center gap-1 cursor-pointer"
          >
            <ChevronDownIcon className="w-3 h-3" />
            <span>回到底部</span>
          </button>
        )}
        {streaming && snap?.agent_status !== "Off" && snap?.agent_status !== undefined && runStartedAt !== null && (
          <RunBar cards={runCards} startedAt={runStartedAt} waiting={agentWaiting} />
        )}
        {showTodoDock && latestTodo && <TodoDock card={latestTodo} />}

        <div className="relative">
        {slashHits.length > 0 && (
          <div
            role="listbox"
            className="menu-pop absolute left-0 right-0 bottom-full mb-1.5 p-1 max-h-72 overflow-y-auto glass-scroll rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.18)] z-20"
          >
            <div className="px-2 pt-0.5 pb-1 text-[10.5px] text-[var(--text-muted)]">命令 · ↑↓ 选择 · Enter 执行</div>
            {slashHits.map((c, i) => (
              <button
                key={c.name}
                type="button"
                role="option"
                aria-selected={i === Math.min(slashIdx, slashHits.length - 1)}
                onMouseDown={(e) => {
                  e.preventDefault();
                  pickSlash(c);
                }}
                onMouseEnter={() => setSlashIdx(i)}
                className={`w-full px-2 py-1.5 rounded-[6px] flex items-baseline gap-2 text-left cursor-pointer ${
                  i === Math.min(slashIdx, slashHits.length - 1) ? "bg-[var(--accent-soft)]" : ""
                }`}
              >
                <span className="shrink-0 font-mono-num text-[12px] text-[var(--text-primary)]">/{c.name}</span>
                {c.args && <span className="shrink-0 font-mono-num text-[10.5px] text-[var(--text-muted)]">{c.args}</span>}
                <span className="min-w-0 truncate text-[11.5px] text-[var(--text-secondary)]">{c.desc}</span>
              </button>
            ))}
          </div>
        )}
        {mention && mentionHits && (
          <div
            role="listbox"
            className="absolute left-0 right-0 bottom-full mb-1.5 p-1 max-h-72 overflow-y-auto glass-scroll rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.18)] z-20"
          >
            <div className="px-2 pt-0.5 pb-1 text-[10.5px] text-[var(--text-muted)]">
              {mentionHits.length === 0
                ? /^(~|\/|[a-zA-Z]:)/.test(mention.query)
                  ? "换个名字试试，或者往上一层找找"
                  : "换个关键词试试 · 输入 ~/ 或 D:/ 浏览其他位置"
                : /^(~|\/|[a-zA-Z]:)/.test(mention.query)
                  ? "浏览文件 · ↑↓ 选择 · Enter 确认"
                  : "工作区文件 · 输入 ~/ 或 D:/ 浏览其他位置 · Enter 确认"}
            </div>
            {mentionHits.map((h, i) => (
              <button
                key={h}
                type="button"
                role="option"
                aria-selected={i === mentionIdx}
                onMouseDown={(e) => {
                  e.preventDefault();
                  pickMention(h);
                }}
                onMouseEnter={() => setMentionIdx(i)}
                className={`w-full h-7 px-2 rounded-[6px] flex items-center gap-2 text-left text-[12px] cursor-pointer ${
                  i === mentionIdx ? "bg-[var(--accent-soft)]" : ""
                }`}
              >
                {h.endsWith("/") ? (
                  <FolderIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
                ) : (
                  <FileIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
                )}
                <span className="min-w-0 truncate font-mono-num text-[11.5px]">{h}</span>
              </button>
            ))}
          </div>
        )}
        {/* The composer itself turns into the approval prompt while the agent waits on you. */}
        <div className="composer" data-approval={Boolean(pendingCard || agentRequest)}>
          <AutoHeight>
          {pendingCard?.tool === "Ask" ? (
            <AskBar key={pendingCard.id} card={pendingCard} who={agentEnabled ? "Agent" : "Glimpse"} embedded />
          ) : pendingCard ? (
            <ApprovalBar
              key={pendingCard.id}
              embedded
              icon={toolIcon(pendingCard.tool)}
              title={
                isConnectedTool(pendingCard.tool)
                  ? `${agentEnabled ? "Agent" : "Glimpse"} 想调用外部工具`
                  : (APPROVAL_TITLE[pendingCard.tool] ?? `Agent 想执行 ${pendingCard.tool}`)
              }
              summary={pendingCard.summary}
              detail={pendingCard.detail}
              reason={pendingCard.note}
              onRespond={(ok) => respondTool(pendingCard, ok)}
              onAlways={isConnectedTool(pendingCard.tool) ? () => alwaysAllowTool(pendingCard) : undefined}
            />
          ) : agentRequest ? (
            <ApprovalBar
              key="agent-request"
              embedded
              icon={<AgentIcon className="w-3.5 h-3.5" />}
              title="Glimpse 想进入 Agents 模式来做这件事"
              summary={agentRequest.task}
              onRespond={answerAgentRequest}
            />
          ) : (
          <>
          {planReady && !streaming && (
            <div className="ui-pop px-3.5 pt-2.5 flex items-center gap-1.5 text-[11.5px] text-[var(--text-secondary)]">
              <span className="min-w-0 flex-1 truncate text-[var(--accent)] font-medium">计划已就绪</span>
              <button
                type="button"
                title="在输入框里说要怎么改"
                className="h-6 px-2.5 rounded-full text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)] cursor-pointer"
                onClick={() => {
                  answerPlan(null);
                  textareaRef.current?.focus();
                }}
              >
                修改计划
              </button>
              <button type="button" className="h-6 px-2.5 rounded-full text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)] cursor-pointer" onClick={() => answerPlan("Auto")}>
                Auto 执行
              </button>
              <button type="button" className="h-6 px-3 rounded-full text-[11.5px] font-medium bg-[var(--accent)] text-white hover:opacity-90 cursor-pointer" onClick={() => answerPlan("Default")}>
                执行 · 逐步审批
              </button>
            </div>
          )}
          {goal && agentEnabled && (
            <div className="ui-pop px-3.5 pt-2.5 flex items-center gap-1.5 text-[11.5px] text-[var(--text-secondary)]">
              <span className="shrink-0 text-[var(--accent)] font-medium">目标</span>
              <span className="min-w-0 flex-1 truncate">{goal}</span>
              <button type="button" title="取消目标" onClick={() => setGoal(null)} className="ui-icon-btn !w-5 !h-5">
                <CloseIcon className="w-3 h-3" />
              </button>
            </div>
          )}
          {stagedDrop && <Attachments drop={stagedDrop} onClear={() => setStagedDrop(null)} />}
          {clipBanner && (
            <div className="h-7 px-3.5 flex items-center justify-between gap-2 border-b border-[var(--border-hairline)] bg-[var(--bg-subtle)] text-[11px]">
              <span className="text-[var(--text-secondary)] truncate">
                剪贴板 · {clipBanner.label}
              </span>
              <span className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={() => {
                    const p = clipBanner.prompt;
                    dismissedClipRef.current = clipBanner.raw;
                    setClipBanner(null);
                    void sendMessage(p, false);
                  }}
                  className="text-[var(--accent)] font-medium hover:underline cursor-pointer"
                >
                  {clipBanner.actionLabel}
                </button>
                <button
                  type="button"
                  title="忽略"
                  onClick={() => {
                    dismissedClipRef.current = clipBanner.raw;
                    setClipBanner(null);
                  }}
                  className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  <CloseIcon className="w-3 h-3" />
                </button>
              </span>
            </div>
          )}
          {(voiceActive || (voice.phase === "error" && voiceErrSeen !== voice.seq)) && (
            <div className="h-8 px-3.5 flex items-center justify-between gap-2 border-b border-[var(--border-hairline)] text-[11.5px]">
              {voice.phase === "error" ? (
                <>
                  <span className="text-[var(--danger)] truncate">{voice.text}</span>
                  <button
                    type="button"
                    onClick={() => setVoiceErrSeen(voice.seq)}
                    className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer shrink-0"
                  >
                    关闭
                  </button>
                </>
              ) : (
                <>
                  <span className="flex items-center gap-2 min-w-0 text-[var(--text-secondary)]">
                    <MicIcon className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                    <span className="truncate">
                      {voice.phase === "thinking"
                        ? "正在识别…"
                        : voice.hold
                          ? "松开快捷键就发送"
                          : voice.target === "dictation"
                            ? "在听 · 说完停一下就填进输入框"
                            : `在听 · 说完停一下就发送${voice.text ? `：${voice.text}` : ""}`}
                    </span>
                  </span>
                  <span className="flex items-center gap-2.5 shrink-0">
                    {voice.phase === "listening" && (
                      <button
                        type="button"
                        onClick={() => api.voiceFinish().catch(() => {})}
                        className="text-[var(--accent)] font-medium hover:underline cursor-pointer"
                      >
                        完成
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={cancelVoice}
                      className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
                    >
                      取消
                    </button>
                  </span>
                </>
              )}
            </div>
          )}
          <textarea
            ref={textareaRef}
            rows={1}
            value={draft}
            onChange={(e) => {
              setHistoryIdx(-1);
              if (voice.phase === "error") setVoiceErrSeen(voice.seq);
              setDraft(e.target.value);
              detectMention(e.target.value, e.target.selectionStart);
            }}
            onBlur={() => setMention(null)}
            onPaste={handlePaste}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (mention && mentionHits && mentionHits.length > 0) {
                if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                  e.preventDefault();
                  const step = e.key === "ArrowDown" ? 1 : -1;
                  setMentionIdx((i) => (i + step + mentionHits.length) % mentionHits.length);
                  return;
                }
                if (e.key === "Enter" || e.key === "Tab") {
                  e.preventDefault();
                  pickMention(mentionHits[mentionIdx]);
                  return;
                }
                if (e.key === "Escape") {
                  // Keep Esc from also closing the panel.
                  e.preventDefault();
                  e.stopPropagation();
                  setMention(null);
                  return;
                }
              }
              if (slashHits.length > 0) {
                if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                  e.preventDefault();
                  const step = e.key === "ArrowDown" ? 1 : -1;
                  setSlashIdx((i) => (i + step + slashHits.length) % slashHits.length);
                  return;
                }
                if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
                  e.preventDefault();
                  pickSlash(slashHits[Math.min(slashIdx, slashHits.length - 1)]);
                  return;
                }
              }
              if (e.key === "ArrowUp" && userPrompts.length > 0 && !draft.includes("\n")) {
                const caretAtStart = e.currentTarget.selectionStart === 0 && e.currentTarget.selectionEnd === 0;
                if (caretAtStart || draft === "" || historyIdx >= 0) {
                  e.preventDefault();
                  if (historyIdx < 0) draftStashRef.current = draft;
                  const nextIdx = Math.min(userPrompts.length - 1, historyIdx + 1);
                  setHistoryIdx(nextIdx);
                  setDraft(userPrompts[userPrompts.length - 1 - nextIdx]);
                  return;
                }
              }
              if (e.key === "ArrowDown" && historyIdx >= 0 && !draft.includes("\n")) {
                e.preventDefault();
                const nextIdx = historyIdx - 1;
                setHistoryIdx(nextIdx);
                setDraft(nextIdx < 0 ? draftStashRef.current : userPrompts[userPrompts.length - 1 - nextIdx]);
                return;
              }
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                setHistoryIdx(-1);
                if (trySlash()) return;
                if (streaming && agentEnabled && draft.trim()) {
                  const text = draft.trim();
                  setDraft("");
                  steerAgent(text).catch((err) => {
                    setDraft(text);
                    addNotice(String(err));
                  });
                  return;
                }
                if (canSend && !streaming) sendMessage();
              }
            }}
            placeholder={streaming && agentEnabled ? "补充或纠正，Agent 下一步就会看到…" : agentEnabled ? "交给 Agent 做点什么… @ 引用文件 · / 命令" : attachScreen ? "针对当前屏幕问点什么…" : "问点什么… 输入 / 查看命令"}
            className="w-full px-3.5 pt-3 pb-1 bg-transparent text-[13px] leading-[1.6] resize-none focus:outline-none placeholder:text-[var(--text-muted)]"
          />
          <div className="flex items-center justify-between gap-2 px-2 pb-2">
            <div className="flex items-center gap-1 min-w-0">
              <div ref={plusRef} className="relative">
                <button
                  type="button"
                  disabled={streaming}
                  aria-haspopup="menu"
                  aria-expanded={plusOpen}
                  title="模式切换、附带屏幕与更多操作"
                  onClick={() => setPlusOpen((v) => !v)}
                  className={`ui-icon-btn !w-7 !h-7 !rounded-full disabled:opacity-40 ${
                    plusOpen || agentEnabled || modeSynced === "voice" || attachScreen
                      ? "bg-[var(--bg-subtle)] text-[var(--text-primary)]"
                      : ""
                  }`}
                >
                  <PlusIcon className={`w-3.5 h-3.5 transition-transform duration-150 ${plusOpen ? "rotate-45" : ""}`} />
                </button>
                {plusOpen && (
                  <div
                    role="menu"
                    className="menu-pop absolute left-0 bottom-full mb-1.5 w-[236px] p-1.5 rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.2)] z-30 space-y-1.5"
                  >
                    <div className="px-1 pt-0.5">
                      <div className="px-0.5 pb-1 text-[10.5px] text-[var(--text-muted)]">模式</div>
                      <div className="ui-seg ui-seg-fill w-full">
                        <button
                          type="button"
                          data-active={modeSynced === "fast" && !agentEnabled}
                          onClick={() => {
                            pickPanelMode("fast");
                            setPlusOpen(false);
                          }}
                        >
                          对话
                        </button>
                        <button
                          type="button"
                          data-active={agentEnabled}
                          onClick={() => {
                            pickPanelMode("deep");
                            setPlusOpen(false);
                          }}
                        >
                          Agents
                        </button>
                        <button
                          type="button"
                          data-active={modeSynced === "voice" && !agentEnabled}
                          onClick={() => {
                            pickPanelMode("voice");
                            setPlusOpen(false);
                          }}
                        >
                          语音
                        </button>
                        <button
                          type="button"
                          data-active={modeSynced === "control" && !agentEnabled}
                          onClick={() => {
                            pickPanelMode("control");
                            setPlusOpen(false);
                          }}
                        >
                          操控
                        </button>
                      </div>
                    </div>

                    {!agentEnabled && (
                      <div className="border-t border-[var(--border-hairline)] pt-1.5 px-1 space-y-1">
                        <div className="flex items-center justify-between gap-2 py-1">
                          <span className="flex items-center gap-1.5 text-[12px] text-[var(--text-primary)]">
                            <ScanIcon className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
                            <span>附带当前屏幕</span>
                          </span>
                          <Switch label="附带当前屏幕" checked={attachScreen} onChange={setAttachScreen} />
                        </div>
                        <button
                          type="button"
                          disabled={!canAsyncDeep || streaming}
                          onClick={() => {
                            setPlusOpen(false);
                            dispatchAsyncDeep();
                          }}
                          className="w-full h-7 px-1.5 rounded-[7px] flex items-center gap-1.5 text-[12px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-40 disabled:pointer-events-none"
                        >
                          <ClockIcon className="w-3.5 h-3.5" />
                          <span>交给后台深度分析</span>
                        </button>
                      </div>
                    )}
                  </div>
                )}
              </div>

              <span className="inline-flex items-center gap-1 px-2 h-6 rounded-full bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] shrink-0">
                {agentEnabled ? (
                  <>
                    <AgentIcon className="w-3 h-3 text-[var(--accent)]" />
                    <span>Agents</span>
                  </>
                ) : modeSynced === "voice" ? (
                  <>
                    <MicIcon className="w-3 h-3 text-[var(--accent)]" />
                    <span>语音</span>
                  </>
                ) : (
                  <>
                    <ChatIcon className="w-3 h-3" />
                    <span>对话</span>
                  </>
                )}
                {!agentEnabled && attachScreen && (
                  <span title="已开启附带当前屏幕" className="inline-flex ml-0.5 text-[var(--accent)]">
                    <ScanIcon className="w-3 h-3" />
                  </span>
                )}
              </span>
            </div>
            <div className="flex items-center gap-0.5 shrink-0">
            <ThinkingMenu
              level={snap?.thinking_level ?? null}
              disabled={streaming}
              onChange={(l) => api.setThinkingLevel(l).catch(() => {})}
              tier={snap?.model_tier === "Deep" ? "Deep" : "Light"}
              onChangeTier={(t) => api.setModelTier(t).catch(() => {})}
            />
            {agentEnabled && <AgentModeMenu mode={agentMode} disabled={streaming} onChange={setAgentMode} />}
            <button
              type="button"
              disabled={voice.phase === "thinking"}
              aria-pressed={dictating}
              title={dictating ? "完成，填进输入框" : "说话输入，说完停一下就填进输入框"}
              onClick={toggleDictation}
              className={`ui-icon-btn !w-7 !h-7 !rounded-full disabled:opacity-40 ${
                dictating ? "bg-[var(--accent-soft)] text-[var(--accent)]" : ""
              }`}
            >
              <MicIcon className="w-3.5 h-3.5" />
            </button>
            {streaming ? (
              <button type="button" title="停止生成" onClick={stopStream} className="send-btn">
                <StopIcon className="w-3.5 h-3.5" />
              </button>
            ) : (
              <button
                type="button"
                title="发送 (Enter)"
                disabled={!canSend}
                onClick={() => {
                  if (!trySlash()) sendMessage();
                }}
                className="send-btn"
              >
                <ArrowUpIcon className="w-4 h-4" />
              </button>
            )}
            </div>
          </div>
          </>
          )}
          </AutoHeight>
        </div>
        </div>

        {snap && (
          <div className="mt-1.5 px-1.5 flex items-center justify-between gap-2 text-[10.5px] text-[var(--text-muted)]">
            <div className="flex items-center gap-1 min-w-0">
              <button
                type="button"
                title="切换运行模式"
                onClick={() => api.setMode(NEXT_MODE[snap.mode])}
                className="hover:text-[var(--text-primary)] cursor-pointer"
              >
                {MODE_LABEL[snap.mode]}
              </button>
              <span aria-hidden="true">·</span>
              <button
                type="button"
                title="切换快速 / 深度"
                onClick={() => api.setModelTier(snap.model_tier === "Light" ? "Deep" : "Light")}
                className="hover:text-[var(--text-primary)] cursor-pointer"
              >
                {snap.model_tier === "Light" ? "快速" : "深度"}
              </button>
              <span aria-hidden="true">·</span>
              <span className="truncate">
                {perceptionLabel(snap)}
              </span>
              {wakeInfo.on && (
                <>
                  <span aria-hidden="true">·</span>
                  <button
                    type="button"
                    title={wakeInfo.label ? `说「${wakeInfo.label}」，或点这里直接开始说` : "说唤醒词，或点这里直接开始说"}
                    onClick={() => api.voiceStart("assistant").catch(() => {})}
                    className="shrink-0 text-[var(--accent)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    语音待命
                  </button>
                </>
              )}
            </div>
            <span className="shrink-0">Shift+Enter 换行</span>
          </div>
        )}
      </div>
    </div>
  );
}
