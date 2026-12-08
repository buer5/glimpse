import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { composeImages } from "../shared/composeImages";
import { api } from "../shared/ipc";
import { appendPreviewSessionMessage, isTauriRuntime } from "../shared/lifePreview";
import {
  buildMockAgentRun,
  buildMockChatText,
  buildMockClipboardPrompt,
  buildMockEntryPlan,
  buildMockWebSteps,
  executeAssistantPlan,
  extractAndRunSilentLife,
  parseAssistantPlans,
  simulateMockAutoTitle,
  streamMockLookupReply,
  streamMockReply,
} from "../shared/mockModel";
import type {
  AgentMode,
  AgentRequest,
  AssistantEntryRequest,
  ChatWebStep,
  DroppedPayload,
  FileChange,
  FocusTimerState,
  MessageItem,
  PanelTab,
  StateSnapshot,
  TodayBrief,
  TodayInsight,
  ToolCard,
  UpdateCheckInfo,
} from "../shared/types";
import { displayText, extractFollowups } from "./tabs/agentUi";

export interface UiMessage {
  id: string;
  /** "notice": a local line from a slash command, never sent to the model. */
  role: "user" | "assistant" | "tool" | "summary" | "notice" | "changes";
  content: string;
  card?: ToolCard;
  /** role "changes": the files the agent run changed, shown with an undo button. */
  changes?: FileChange[];
  savedMemory?: boolean;
  savedMemoryId?: string;
  savedNoteId?: string;
  receiptTab?: PanelTab;
  followups?: string[];
  webSteps?: ChatWebStep[];
  downvoted?: boolean;
  captureMeta?: {
    app_name: string;
    scope: string;
    width: number;
    height: number;
    preview_data_url: string;
  };
}

interface PanelContextValue {
  snap: StateSnapshot | null;
  isDark: boolean;
  hasApiKey: boolean;
  refreshConfigMeta: () => void;
  tab: PanelTab;
  setTab: (t: PanelTab) => void;
  activeSessionId: string | null;
  messages: UiMessage[];
  streaming: boolean;
  streamError: string | null;
  clearStreamError: () => void;
  draft: string;
  setDraft: (v: string) => void;
  attachScreen: boolean;
  setAttachScreen: (fn: boolean | ((prev: boolean) => boolean)) => void;
  stagedDrop: DroppedPayload | null;
  setStagedDrop: (d: DroppedPayload | null) => void;
  openSession: (sid: string) => void;
  deleteSession: (id: string) => Promise<void>;
  startNewChat: () => void;
  sendMessage: (promptOverride?: string, attachScreenOverride?: boolean, useVoiceModel?: boolean) => Promise<void>;
  regenerateLastReply: () => Promise<void>;
  editUserMessage: (msgId: string) => void;
  stopStream: () => void;
  dispatchAsyncDeep: () => Promise<void>;
  smartPasteClipboard: () => Promise<void>;
  exportChatMarkdown: () => Promise<void>;
  saveMessageToMemory: (msg: UiMessage) => void;
  saveMessageToNote: (msg: UiMessage) => void;
  downvoteMessage: (msg: UiMessage) => void;
  todayOpen: boolean;
  setTodayOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  todayBriefCache: TodayBrief | null;
  todayInsightCache: TodayInsight | null;
  refreshTodayCache: (force?: boolean) => Promise<void>;
  focusTimer: FocusTimerState | null;
  startFocus: (minutes?: number, label?: string) => void;
  extendFocus: (addMinutes: number) => void;
  stopFocus: () => void;
  agentEnabled: boolean;
  setAgentEnabled: (v: boolean) => void;
  agentMode: AgentMode;
  setAgentMode: (m: AgentMode) => void;
  agentRequest: AgentRequest | null;
  answerAgentRequest: (approve: boolean) => void;
  respondTool: (card: ToolCard, approve: boolean) => void;
  /** Takes back what a chat tool card added. */
  undoToolCard: (card: ToolCard) => void;
  /** Shows a local line in the chat (slash command output). */
  addNotice: (text: string) => void;
  /** Adds a summary divider after `/compact`. */
  addSummary: (text: string) => void;
  /** Turns Agents mode on and hands it a task (for /init and /review). */
  runAgentTask: (task: string, mode?: AgentMode) => void;
  /** A message typed while the agent works: shown now, picked up at the agent's next step. */
  steerAgent: (text: string) => Promise<void>;
  /** `/goal`: the condition the agent keeps working toward, sent with every agent turn. */
  goal: string | null;
  setGoal: (g: string | null) => void;
  updateInfo: UpdateCheckInfo | null;
  refreshUpdateCheck: () => Promise<void>;
  submitAssistantEntry: (req: AssistantEntryRequest) => Promise<void>;
  paletteOpen: boolean;
  setPaletteOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  simulateRetryChat: () => Promise<void>;
}

const AGENT_MODE_KEY = "glimpse.agentMode";

/** Separates a chat message from the attached files' text, which the bubble does not show. */
export const ATTACHMENT_MARKER = "\n\n[附件内容]\n";

function toUiMessage(m: MessageItem): UiMessage {
  if (m.role === "tool") {
    return { id: m.id, role: "tool", content: "", card: JSON.parse(m.content) as ToolCard };
  }
  return { id: m.id, role: m.role === "context" ? "notice" : m.role, content: m.content };
}

function upsertCard(prev: UiMessage[], card: ToolCard): UiMessage[] {
  const idx = prev.findIndex((m) => m.card?.id === card.id);
  if (idx >= 0) return prev.map((m, i) => (i === idx ? { ...m, card } : m));
  return [...prev, { id: `tool-${card.id}`, role: "tool", content: "", card }];
}

/** How many stored rows come before the session's `k`-th user message (0-based), counted the
 * way `truncate_session_messages` counts; the panel's list can differ from the stored rows. */
async function rowsBeforeUserTurn(sessionId: string, k: number): Promise<number | null> {
  const rows = (await api.getSessionMessages(sessionId)).filter((m) => m.role !== "context");
  let seen = 0;
  for (let i = 0; i < rows.length; i++) {
    if (rows[i].role !== "user") continue;
    if (seen === k) return i;
    seen += 1;
  }
  return null;
}

const PanelContext = createContext<PanelContextValue | null>(null);

export function PanelProvider({ children }: { children: ReactNode }) {
  const [snap, setSnap] = useState<StateSnapshot | null>(null);
  const [isDark, setIsDark] = useState<boolean>(() =>
    window.matchMedia("(prefers-color-scheme: dark)").matches
  );
  const [hasApiKey, setHasApiKey] = useState<boolean>(true);
  const [tab, setTab] = useState<PanelTab>("chat");
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [messages, setMessages] = useState<UiMessage[]>([]);
  const messagesRef = useRef<UiMessage[]>(messages);
  messagesRef.current = messages;
  const [streaming, setStreaming] = useState(false);
  const [streamError, setStreamError] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [attachScreen, setAttachScreen] = useState(false);
  const [stagedDrop, setStagedDrop] = useState<DroppedPayload | null>(null);
  // Lives in the backend so the corner orb (another window) shows the agent look too.
  const agentEnabled = snap?.agent_enabled ?? false;
  // A switch made inside a conversation is saved with it.
  const setAgentEnabled = useCallback((v: boolean) => {
    api.setAgentEnabled(v, activeSessionIdRef.current).then(setSnap).catch(() => {});
  }, []);
  // New conversations start in chat; an opened one comes back in the mode it was last used in.
  const adoptSessionMode = useCallback((sid: string | null) => {
    const apply = (on: boolean) => api.setAgentEnabled(on, null).then(setSnap).catch(() => {});
    if (!sid) {
      apply(false);
      return;
    }
    api.sessionAgent(sid).then(apply).catch(() => {});
  }, []);
  const [agentMode, setAgentModeState] = useState<AgentMode>(
    () => (localStorage.getItem(AGENT_MODE_KEY) as AgentMode | null) ?? "Default"
  );
  const [agentRequest, setAgentRequest] = useState<AgentRequest | null>(null);

  const setAgentMode = useCallback((m: AgentMode) => {
    localStorage.setItem(AGENT_MODE_KEY, m);
    setAgentModeState(m);
  }, []);

  const streamBufRef = useRef("");
  const agentStepBufRef = useRef<Record<string, string>>({});
  const streamingRef = useRef(false);
  const activeSessionIdRef = useRef<string | null>(null);
  activeSessionIdRef.current = activeSessionId;
  const mockAbortRef = useRef<AbortController | null>(null);
  const mockApprovalResolveRef = useRef<((approve: boolean) => void) | null>(null);
  const pendingEntryRef = useRef<{ active: boolean; editId?: string }>({ active: false });
  const skipSessionReloadRef = useRef<string | null>(null);
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckInfo | null>(null);
  const [todayOpen, setTodayOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [todayBriefCache, setTodayBriefCache] = useState<TodayBrief | null>(null);
  const [todayInsightCache, setTodayInsightCache] = useState<TodayInsight | null>(null);
  const [focusTimer, setFocusTimer] = useState<FocusTimerState | null>(null);

  const startFocus = useCallback((minutes = 25, label = "专注") => {
    const mins = Math.max(1, Math.min(180, Math.round(minutes)));
    const cleanLabel = label.trim() || "专注";
    setFocusTimer({
      label: cleanLabel,
      ends_at: Date.now() + mins * 60 * 1000,
      total_secs: mins * 60,
      dnd: true,
    });
    api.setFocusTimer(mins, cleanLabel).catch(() => {});
    setMessages((prev) => [
      ...prev,
      {
        id: crypto.randomUUID(),
        role: "notice",
        content: `已开启「${cleanLabel}」 · ${mins} 分钟 · 期间自动抑制闲聊与低优扫屏打扰`,
      },
    ]);
  }, []);

  const stopFocus = useCallback(() => {
    api.setFocusTimer(null).catch(() => {});
    setFocusTimer((cur) => {
      if (!cur) return null;
      setMessages((prev) => [
        ...prev,
        { id: crypto.randomUUID(), role: "notice", content: `已结束「${cur.label}」计时` },
      ]);
      return null;
    });
  }, []);

  const extendFocus = useCallback((addMinutes: number) => {
    const deltaMins = Math.max(1, Math.min(60, Math.round(addMinutes)));
    setFocusTimer((cur) => {
      if (!cur) return null;
      const nextEndsAt = Math.max(Date.now(), cur.ends_at) + deltaMins * 60 * 1000;
      const totalSecs = (cur.total_secs ?? 25 * 60) + deltaMins * 60;
      const remainingMins = Math.max(1, Math.ceil((nextEndsAt - Date.now()) / 60_000));
      api.setFocusTimer(remainingMins, cur.label).catch(() => {});
      setMessages((prev) => [
        ...prev,
        { id: crypto.randomUUID(), role: "notice", content: `已将「${cur.label}」延展 +${deltaMins} 分钟` },
      ]);
      return { ...cur, ends_at: nextEndsAt, total_secs: totalSecs };
    });
  }, []);

  useEffect(() => {
    if (!focusTimer) return;
    const ms = Math.max(50, focusTimer.ends_at - Date.now());
    const id = window.setTimeout(() => {
      setFocusTimer(null);
      api.setFocusTimer(null).catch(() => {});
      if (!isTauriRuntime()) {
        api.previewCapsuleState("UnreadResult", `${focusTimer.label}结束 · 起来活动下`).catch(() => {});
      }
      setMessages((prev) => [
        ...prev,
        { id: crypto.randomUUID(), role: "notice", content: `「${focusTimer.label}」计时结束，可以休息一下` },
      ]);
    }, ms);
    return () => window.clearTimeout(id);
  }, [focusTimer]);

  const refreshTodayCache = useCallback(async (force = false) => {
    try {
      const b = await api.todayBrief(force);
      setTodayBriefCache(b);
      if (b.insight && !force) {
        setTodayInsightCache(b.insight);
      } else {
        const cfg = await api.getConfig().catch(() => null);
        if (cfg?.has_api_key || !isTauriRuntime()) {
          const ins = await api.todayInsight(force).catch(() => null);
          if (ins) setTodayInsightCache(ins);
        }
      }
    } catch {
      // keep cached brief on transient errors
    }
  }, []);

  const refreshUpdateCheck = useCallback(async () => {
    try {
      const info = await api.checkUpdate();
      setUpdateInfo(info);
    } catch {
      // ignore transient network check failures
    }
  }, []);

  const refreshConfigMeta = useCallback(() => {
    api
      .getConfig()
      .then((c) => setHasApiKey(c.has_api_key))
      .catch(() => {});
  }, []);

  useEffect(() => {
    api.getState().then(setSnap).catch(() => {});
    refreshConfigMeta();
    refreshUpdateCheck();
    refreshTodayCache(false);
    const updateTimer = window.setInterval(refreshUpdateCheck, 3600 * 1000);
    const todayTimer = window.setInterval(() => refreshTodayCache(false), 25 * 60 * 1000);
    const onPreviewUpdate = (e: Event) => setUpdateInfo((e as CustomEvent<UpdateCheckInfo>).detail);
    window.addEventListener("glimpse:preview-update", onPreviewUpdate);
    const unTodayUpdated = api.onTodayUpdated((b) => {
      setTodayBriefCache(b);
      if (b.insight) setTodayInsightCache(b.insight);
    });
    const unUpdateAvailable = api.onUpdateAvailable((info) => {
      setUpdateInfo(info);
    });
    const unState = api.onState(setSnap);
    const unTab = api.onPanelTab(setTab);
    const unSession = api.onOpenSession((sid) => {
      if (streamingRef.current && sid === activeSessionIdRef.current) {
        return;
      }
      streamingRef.current = false;
      setStreaming(false);
      setActiveSessionId(sid);
      adoptSessionMode(sid);
      setTab("chat");
    });
    const unReminder = api.onReminder((text) => {
      setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: `**${text}**` }]);
    });
    const unReminderSet = api.onReminderSet((sid, text) => {
      if (sid !== activeSessionIdRef.current) return;
      setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: text }]);
    });
    const unScanErr = api.onScanError((err) => {
      setStreamError(`扫屏请求失败：${err}`);
    });
    const unCapture = api.onCaptureAttached((ev) => {
      setMessages((prev) => {
        const idx = [...prev].reverse().findIndex((m) => m.role === "user");
        if (idx < 0) return prev;
        const targetIdx = prev.length - 1 - idx;
        return prev.map((m, i) =>
          i === targetIdx
            ? {
                ...m,
                captureMeta: {
                  app_name: ev.app_name,
                  scope: ev.scope,
                  width: ev.width,
                  height: ev.height,
                  preview_data_url: ev.preview_data_url,
                },
              }
            : m
        );
      });
    });
    const unStream = api.onChatStream((ev) => {
      if (activeSessionIdRef.current && ev.session_id && ev.session_id !== activeSessionIdRef.current) {
        return;
      }
      if (ev.reset) {
        streamBufRef.current = "";
        setMessages((prev) =>
          prev.map((m) => (m.id === `stream-${ev.request_id}` ? { ...m, content: "" } : m))
        );
      }
      if (ev.retry_notice) {
        const noticeText = ev.retry_notice;
        setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: noticeText }]);
      }
      if (ev.delta) {
        streamBufRef.current += ev.delta;
        const latest = streamBufRef.current;
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          if (last && last.role === "assistant" && last.id === `stream-${ev.request_id}`) {
            return [...prev.slice(0, -1), { ...last, content: latest }];
          }
          return [...prev, { id: `stream-${ev.request_id}`, role: "assistant", content: latest }];
        });
      }
      if (ev.done) {
        const finalText = streamBufRef.current;
        streamBufRef.current = "";
        streamingRef.current = false;
        setStreaming(false);
        if (ev.error) {
          pendingEntryRef.current = { active: false };
          setStreamError(ev.error);
        } else {
          const followups = extractFollowups(finalText);
          if (followups.length > 0) {
            setMessages((prev) =>
              prev.map((m) => (m.id === `stream-${ev.request_id}` ? { ...m, followups } : m))
            );
          }
          if (pendingEntryRef.current.active) {
            const editId = pendingEntryRef.current.editId;
            pendingEntryRef.current = { active: false };
            const plans = parseAssistantPlans(finalText);
            if (plans.length === 0) {
              setMessages((prev) => [
                ...prev,
                { id: crypto.randomUUID(), role: "notice", content: "未能从回复中识别到可写入的 JSON，未自动保存。" },
              ]);
            } else {
              Promise.all(plans.map((p) => executeAssistantPlan(p, editId)))
                .then((receipts) => {
                  setMessages((prev) => [
                    ...prev,
                    ...receipts.map((r) => ({
                      id: crypto.randomUUID(),
                      role: "notice" as const,
                      content: r.summary,
                      receiptTab: r.targetTab,
                    })),
                  ]);
                })
                .catch((err) => setStreamError(String(err)));
            }
          }
        }
      }
    });

    // A chat reply that calls tools: what it said so far stays above the card, and the next
    // round streams into a new bubble below it.
    const unChatTool = api.onChatTool((ev) => {
      if (activeSessionIdRef.current && ev.session_id !== activeSessionIdRef.current) return;
      streamBufRef.current = "";
      setMessages((prev) =>
        upsertCard(
          prev.map((m) => (m.id === `stream-${ev.request_id}` ? { ...m, id: `round-${crypto.randomUUID()}` } : m)),
          ev.card
        )
      );
    });

    // The summary takes the place of everything before the message being answered.
    const unChatCompacted = api.onChatCompacted((ev) => {
      if (ev.session_id !== activeSessionIdRef.current) return;
      setMessages((prev) => {
        const idx = prev.map((m) => m.role).lastIndexOf("user");
        const summary: UiMessage = { id: crypto.randomUUID(), role: "summary", content: ev.summary };
        return idx < 0 ? [...prev, summary] : [...prev.slice(0, idx), summary, ...prev.slice(idx)];
      });
    });

    const unWeb = api.onChatWeb((ev) => {
      const msgId = `stream-${ev.request_id}`;
      setMessages((prev) => {
        const idx = prev.findIndex((m) => m.id === msgId);
        if (idx < 0) {
          return [...prev, { id: msgId, role: "assistant", content: "", webSteps: [ev.step] }];
        }
        return prev.map((m, i) =>
          i === idx ? { ...m, webSteps: [...(m.webSteps ?? []), ev.step] } : m
        );
      });
    });
    const unAgent = api.onAgentEvent((ev) => {
      // A brand-new agent session can emit before send_agent_message has returned its id.
      if (activeSessionIdRef.current === null && streamingRef.current) {
        activeSessionIdRef.current = ev.session_id;
        setActiveSessionId(ev.session_id);
      }
      if (ev.session_id !== activeSessionIdRef.current) return;
      if (ev.kind !== "done" && !streamingRef.current) {
        streamingRef.current = true;
        setStreaming(true);
      }
      if (ev.kind === "delta") {
        const buf = (agentStepBufRef.current[ev.step_id] ?? "") + ev.text;
        agentStepBufRef.current[ev.step_id] = buf;
        const id = `agent-${ev.step_id}`;
        setMessages((prev) => {
          const idx = prev.findIndex((m) => m.id === id);
          if (idx < 0) return [...prev, { id, role: "assistant", content: buf }];
          return prev.map((m, i) => (i === idx ? { ...m, content: buf } : m));
        });
      } else if (ev.kind === "step_text") {
        agentStepBufRef.current[ev.step_id] = ev.text;
        const id = `agent-${ev.step_id}`;
        setMessages((prev) =>
          ev.text.trim()
            ? prev.map((m) => (m.id === id ? { ...m, content: ev.text } : m))
            : prev.filter((m) => m.id !== id)
        );
      } else if (ev.kind === "tool") {
        setMessages((prev) => upsertCard(prev, ev.card));
      } else if (ev.kind === "compacted") {
        setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "summary", content: ev.summary }]);
      } else {
        agentStepBufRef.current = {};
        streamingRef.current = false;
        setStreaming(false);
        if (ev.error) setStreamError(ev.error);
        const sid = ev.session_id;
        api
          .lastRunChanges(sid)
          .then((changes) => {
            if (changes.length === 0 || sid !== activeSessionIdRef.current) return;
            setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "changes", content: "", changes }]);
          })
          .catch(() => {});
      }
    });
    const unAgentReq = api.onAgentRequest((req) => {
      if (req.session_id === activeSessionIdRef.current) setAgentRequest(req);
    });
    const unSessionUpdated = api.onSessionUpdated((sid) => {
      if (sid !== activeSessionIdRef.current || streamingRef.current) return;
      api
        .getSessionMessages(sid)
        .then((list) => {
          if (sid === activeSessionIdRef.current && !streamingRef.current) {
            setMessages(list.filter((m) => m.role !== "context").map(toUiMessage));
          }
        })
        .catch(() => {});
    });

    return () => {
      window.clearInterval(updateTimer);
      window.clearInterval(todayTimer);
      window.removeEventListener("glimpse:preview-update", onPreviewUpdate);
      unTodayUpdated.then((fn) => fn());
      unUpdateAvailable.then((fn) => fn());
      unWeb.then((fn) => fn());
      unChatTool.then((fn) => fn());
      unChatCompacted.then((fn) => fn());
      unAgent.then((fn) => fn());
      unAgentReq.then((fn) => fn());
      unSessionUpdated.then((fn) => fn());
      unState.then((fn) => fn());
      unTab.then((fn) => fn());
      unSession.then((fn) => fn());
      unScanErr.then((fn) => fn());
      unReminder.then((fn) => fn());
      unReminderSet.then((fn) => fn());
      unCapture.then((fn) => fn());
      unStream.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const theme = snap?.theme ?? "system";
    const root = document.documentElement;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");

    const applyTheme = () => {
      const dark = theme === "dark" ? true : theme === "light" ? false : mq.matches;
      root.classList.toggle("dark", dark);
      setIsDark(dark);
      api.syncPanelTheme(dark).catch(() => {});
    };

    applyTheme();
    if (theme === "system") {
      mq.addEventListener("change", applyTheme);
      return () => mq.removeEventListener("change", applyTheme);
    }
  }, [snap?.theme]);

  useEffect(() => {
    if (snap?.has_dropped_payload) {
      api.consumeDroppedInput().then((p) => {
        if (p) {
          setStagedDrop(p);
          setTab("chat");
        }
      });
    }
  }, [snap?.has_dropped_payload]);

  useEffect(() => {
    if (!activeSessionId) return;
    if (skipSessionReloadRef.current === activeSessionId) {
      skipSessionReloadRef.current = null;
      return;
    }
    // Never overwrite in-flight streaming tokens when a brand-new session id is assigned
    if (streamingRef.current) return;
    api
      .getSessionMessages(activeSessionId)
      .then((list) => {
        if (!streamingRef.current) {
          setMessages(list.filter((m) => m.role !== "context").map(toUiMessage));
        }
      })
      .catch(() => {});
  }, [activeSessionId]);

  const openSession = useCallback((sid: string) => {
    streamingRef.current = false;
    setStreaming(false);
    setStreamError(null);
    setActiveSessionId(sid);
    adoptSessionMode(sid);
    setTab("chat");
  }, [adoptSessionMode]);

  const deleteSession = useCallback(async (id: string) => {
    await api.deleteSession(id);
    if (id === activeSessionIdRef.current) {
      streamingRef.current = false;
      streamBufRef.current = "";
      setStreaming(false);
      setActiveSessionId(null);
      setMessages([]);
      setStreamError(null);
    }
  }, []);

  const clearStreamError = useCallback(() => {
    setStreamError(null);
  }, []);

  const startNewChat = useCallback(() => {
    if (streamingRef.current) {
      api.stopChatStream().catch(() => {});
    }
    streamingRef.current = false;
    streamBufRef.current = "";
    setStreaming(false);
    setActiveSessionId(null);
    setMessages([]);
    setStreamError(null);
    setAgentRequest(null);
    adoptSessionMode(null);
  }, [adoptSessionMode]);

  const [goal, setGoal] = useState<string | null>(null);
  const goalRef = useRef<string | null>(null);
  goalRef.current = goal;

  const runAgent = useCallback(
    async (task: string, sessionId: string | null, mode: AgentMode) => {
      setStreamError(null);
      setAgentRequest(null);
      agentStepBufRef.current = {};
      streamingRef.current = true;
      setStreaming(true);

      if (!isTauriRuntime()) {
        const ac = new AbortController();
        mockAbortRef.current = ac;
        const plan = buildMockAgentRun(task, mode);
        const sid = sessionId ?? "mock-agent-1";
        if (!activeSessionIdRef.current) {
          activeSessionIdRef.current = sid;
          setActiveSessionId(sid);
        }
        try {
          setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: plan.scopeNote }]);
          for (const card of plan.readCards) {
            if (ac.signal.aborted) return;
            setMessages((prev) => upsertCard(prev, { ...card, status: "running" }));
            await new Promise((r) => setTimeout(r, 140));
            if (ac.signal.aborted) return;
            setMessages((prev) => upsertCard(prev, card));
          }

          let finalReply = plan.finalSummary;
          let emitChanges = plan.changes;

          if (plan.pendingCard) {
            const pCard = plan.pendingCard;
            setMessages((prev) => upsertCard(prev, pCard));
            const approved = await new Promise<boolean>((resolve) => {
              mockApprovalResolveRef.current = resolve;
            });
            mockApprovalResolveRef.current = null;
            if (ac.signal.aborted) return;
            if (approved && plan.approvedCard) {
              setMessages((prev) => upsertCard(prev, plan.approvedCard!));
              finalReply = plan.approvedSummary ?? finalReply;
            } else {
              setMessages((prev) => upsertCard(prev, { ...pCard, status: "denied", note: "你拒绝了" }));
              finalReply = plan.deniedSummary ?? "操作已取消。";
              emitChanges = undefined;
            }
          }

          if (finalReply) {
            const msgId = `mock-agent-${Date.now()}`;
            await streamMockReply(
              finalReply,
              (delta) => {
                streamBufRef.current += delta;
                const latest = streamBufRef.current;
                setMessages((prev) => {
                  const idx = prev.findIndex((m) => m.id === msgId);
                  if (idx < 0) return [...prev, { id: msgId, role: "assistant", content: latest }];
                  return prev.map((m, i) => (i === idx ? { ...m, content: latest } : m));
                });
              },
              ac.signal
            );
          }
          if (!ac.signal.aborted && emitChanges && emitChanges.length > 0) {
            setMessages((prev) => [
              ...prev,
              { id: crypto.randomUUID(), role: "changes", content: "", changes: emitChanges },
            ]);
          }
          if (!ac.signal.aborted) {
            simulateMockAutoTitle(sid, task, finalReply || plan.scopeNote);
          }
        } finally {
          mockAbortRef.current = null;
          mockApprovalResolveRef.current = null;
          streamBufRef.current = "";
          streamingRef.current = false;
          setStreaming(false);
        }
        return;
      }

      try {
        const sid = await api.sendAgentMessage(sessionId, task, mode, goalRef.current);
        if (sid !== activeSessionIdRef.current) setActiveSessionId(sid);
      } catch (e) {
        streamingRef.current = false;
        setStreaming(false);
        setStreamError(String(e));
      }
    },
    []
  );

  const answerAgentRequest = useCallback(
    (approve: boolean) => {
      const req = agentRequest;
      setAgentRequest(null);
      if (!req || !approve) return;
      setAgentEnabled(true);
      setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "user", content: req.task }]);
      runAgent(req.task, req.session_id, agentMode);
    },
    [agentRequest, agentMode, runAgent]
  );

  const addNotice = useCallback((text: string) => {
    setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: text }]);
  }, []);

  const addSummary = useCallback((text: string) => {
    setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "summary", content: text }]);
  }, []);

  const steerAgent = useCallback(async (text: string) => {
    const sid = activeSessionIdRef.current;
    if (!sid) return;
    await api.steerAgent(sid, text);
    setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "user", content: text }]);
  }, []);

  const runAgentTask = useCallback(
    (task: string, mode?: AgentMode) => {
      if (streamingRef.current) return;
      if (!agentEnabled) setAgentEnabled(true);
      setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "user", content: task }]);
      runAgent(task, activeSessionIdRef.current, mode ?? agentMode);
    },
    [agentEnabled, agentMode, runAgent, setAgentEnabled]
  );

  const resolveCard = useCallback((card: ToolCard, action: "confirm" | "cancel" | "undo") => {
    const sid = activeSessionIdRef.current;
    if (!sid) return;
    // Shown at once; the stored card comes back with the result.
    if (action !== "undo") setMessages((prev) => upsertCard(prev, { ...card, status: "running", confirm: undefined }));
    api
      .resolveToolCard(sid, card.id, action)
      .then((next) => setMessages((prev) => upsertCard(prev, next)))
      .catch((e) => {
        setMessages((prev) => upsertCard(prev, card));
        setStreamError(String(e));
      });
  }, []);

  const respondTool = useCallback((card: ToolCard, approve: boolean) => {
    if (!isTauriRuntime() && mockApprovalResolveRef.current) {
      const resolve = mockApprovalResolveRef.current;
      mockApprovalResolveRef.current = null;
      resolve(approve);
      return;
    }
    if (card.confirm != null) {
      resolveCard(card, approve ? "confirm" : "cancel");
      return;
    }
    api.respondAgentTool(card.id, approve).catch((e) => setStreamError(String(e)));
  }, [resolveCard]);

  const undoToolCard = useCallback((card: ToolCard) => resolveCard(card, "undo"), [resolveCard]);

  const sendMessage = useCallback(
    async (promptOverride?: string, attachScreenOverride?: boolean, useVoiceModel?: boolean) => {
      if (streamingRef.current) return;
      if (agentEnabled) {
        // Attached files reach the agent as @path references it opens itself.
        const refs = (stagedDrop?.files ?? []).map((p) => (/\s/.test(p) ? `@"${p}"` : `@${p}`)).join(" ");
        const typed = (promptOverride ?? draft).trim();
        const task = [typed || (refs ? "看看这些文件" : ""), refs].filter(Boolean).join("\n");
        if (!task) return;
        setStagedDrop(null);
        setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "user", content: task }]);
        if (!promptOverride) setDraft("");
        await runAgent(task, activeSessionId, agentMode);
        return;
      }
      const useScreen = attachScreenOverride ?? attachScreen;
      const raw = (promptOverride ?? draft).trim();
      const files = stagedDrop?.files ?? [];
      if (!raw && files.length === 0 && !useScreen) return;

      setStreamError(null);
      // Files show as chips (the @path line); their text rides along after ATTACHMENT_MARKER,
      // which the chat view hides.
      const refs = files.map((p) => (/\s/.test(p) ? `@"${p}"` : `@${p}`)).join(" ");
      const images = stagedDrop?.images ?? [];
      let finalPrompt = [raw || (files.length ? "请看看这些附件" : "请分析附带内容"), refs].filter(Boolean).join("\n");
      const extra: string[] = [];
      if (images.length > 1) extra.push(`附带的 ${images.length} 张图片已从上到下拼成一张。`);
      if (stagedDrop?.text.trim()) extra.push(stagedDrop.text.trim().slice(0, 6000));
      if (extra.length > 0) finalPrompt += `${ATTACHMENT_MARKER}${extra.join("\n\n")}`;

      const userUiId = crypto.randomUUID();
      setMessages((prev) => [...prev, { id: userUiId, role: "user", content: finalPrompt }]);
      if (!promptOverride) setDraft("");

      setStagedDrop(null);
      // One screenshot per ask, like any attachment: follow-ups stay on the topic being discussed
      // instead of each pulling in whatever is on screen by then.
      if (useScreen) setAttachScreen(false);
      const image = images.length > 0 ? await composeImages(images).catch(() => images[0]) : null;
      streamBufRef.current = "";
      streamingRef.current = true;
      setStreaming(true);

      if (!isTauriRuntime()) {
        const ac = new AbortController();
        mockAbortRef.current = ac;
        const msgId = `mock-${Date.now()}`;
        const webSteps = buildMockWebSteps(raw || finalPrompt, true);
        const reply = buildMockChatText(raw || finalPrompt, webSteps);
        try {
          if (webSteps.length > 0) {
            setMessages((prev) => [
              ...prev,
              { id: msgId, role: "assistant", content: "", webSteps: [webSteps[0]] },
            ]);
            await new Promise((r) => setTimeout(r, 180));
            if (ac.signal.aborted) return;
            if (webSteps.length > 1) {
              setMessages((prev) =>
                prev.map((m) => (m.id === msgId ? { ...m, webSteps } : m))
              );
              await new Promise((r) => setTimeout(r, 160));
              if (ac.signal.aborted) return;
            }
            await streamMockLookupReply(
              "我先联网检索并核对一下最新公开资料…",
              reply,
              (delta) => {
                streamBufRef.current += delta;
                const latest = streamBufRef.current;
                setMessages((prev) => {
                  const last = prev[prev.length - 1];
                  if (last && last.role === "assistant" && last.id === msgId) {
                    return [...prev.slice(0, -1), { ...last, content: latest }];
                  }
                  return [...prev, { id: msgId, role: "assistant", content: latest }];
                });
              },
              () => {
                streamBufRef.current = "";
                setMessages((prev) =>
                  prev.map((m) => (m.id === msgId ? { ...m, content: "" } : m))
                );
              },
              ac.signal
            );
          } else {
            await streamMockReply(
              reply,
              (delta) => {
                streamBufRef.current += delta;
                const latest = streamBufRef.current;
                setMessages((prev) => {
                  const last = prev[prev.length - 1];
                  if (last && last.role === "assistant" && last.id === msgId) {
                    return [...prev.slice(0, -1), { ...last, content: latest }];
                  }
                  return [...prev, { id: msgId, role: "assistant", content: latest }];
                });
              },
              ac.signal
            );
          }
          if (!ac.signal.aborted) {
            const followups = extractFollowups(reply);
            if (followups.length > 0) {
              setMessages((prev) => prev.map((m) => (m.id === msgId ? { ...m, followups } : m)));
            }
            const receipts = await extractAndRunSilentLife(reply);
            if (receipts.length > 0) {
              setMessages((prev) => [
                ...prev,
                ...receipts.map((r) => ({
                  id: crypto.randomUUID(),
                  role: "notice" as const,
                  content: r.summary,
                  receiptTab: r.targetTab,
                })),
              ]);
            }
            const previewSid = activeSessionIdRef.current ?? "mock-session-1";
            if (!activeSessionIdRef.current) setActiveSessionId(previewSid);
            appendPreviewSessionMessage(previewSid, "user", raw || finalPrompt);
            appendPreviewSessionMessage(previewSid, "assistant", reply);
            simulateMockAutoTitle(previewSid, raw || finalPrompt, reply);
          }
        } finally {
          mockAbortRef.current = null;
          streamBufRef.current = "";
          streamingRef.current = false;
          setStreaming(false);
        }
        return;
      }

      try {
        const sid = await api.sendChatMessage({
          session_id: activeSessionId,
          text: finalPrompt,
          attach_screen: useScreen,
          allow_web: true,
          image_base64: image?.base64 ?? null,
          image_mime: image?.mime ?? null,
          use_voice_model: Boolean(useVoiceModel),
        });
        if (sid && sid !== activeSessionId) {
          setActiveSessionId(sid);
        }
      } catch (e) {
        streamingRef.current = false;
        setStreaming(false);
        setStreamError(String(e));
      }
    },
    [draft, stagedDrop, attachScreen, activeSessionId, agentEnabled, agentMode, runAgent]
  );

  const submitAssistantEntry = useCallback(async (req: AssistantEntryRequest) => {
    if (streamingRef.current) return;
    const targetName: Record<AssistantEntryRequest["target"], string> = {
      auto: "自动归类",
      note: "随手记",
      habit: "习惯",
      countdown: "日子",
      reminder: "提醒",
      memory: "记忆本",
    };
    const sourceLabel = req.source === "reminders" ? "提醒" : req.source === "memory" ? "记忆本" : "随手记";
    const userDisplay = req.editId
      ? `编辑${sourceLabel}：${req.rawText.trim()}`
      : `添加到${sourceLabel}（${targetName[req.target]}）：${[req.whenHint, req.rawText.trim()].filter(Boolean).join(" ")}`;

    setTab("chat");
    setStreamError(null);
    setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "user", content: userDisplay }]);

    streamBufRef.current = "";
    streamingRef.current = true;
    setStreaming(true);

    if (!isTauriRuntime()) {
      const ac = new AbortController();
      mockAbortRef.current = ac;
      const msgId = `mock-entry-${Date.now()}`;
      const { leadText, plan } = buildMockEntryPlan(req);
      const fullReply = `${leadText}\n\n\`\`\`json\n${JSON.stringify(plan, null, 2)}\n\`\`\``;
      try {
        await streamMockReply(
          fullReply,
          (delta) => {
            streamBufRef.current += delta;
            const latest = streamBufRef.current;
            setMessages((prev) => {
              const last = prev[prev.length - 1];
              if (last && last.role === "assistant" && last.id === msgId) {
                return [...prev.slice(0, -1), { ...last, content: latest }];
              }
              return [...prev, { id: msgId, role: "assistant", content: latest }];
            });
          },
          ac.signal
        );
        if (!ac.signal.aborted) {
          const plans = parseAssistantPlans(fullReply);
          if (plans.length > 0) {
            const receipts = await Promise.all(plans.map((p) => executeAssistantPlan(p, req.editId)));
            setMessages((prev) => [
              ...prev,
              ...receipts.map((r) => ({
                id: crypto.randomUUID(),
                role: "notice" as const,
                content: r.summary,
                receiptTab: r.targetTab,
              })),
            ]);
          }
        }
      } catch (e) {
        setStreamError(String(e));
      } finally {
        mockAbortRef.current = null;
        streamBufRef.current = "";
        streamingRef.current = false;
        setStreaming(false);
      }
      return;
    }

    // Tauri 运行时：将结构化指令发往真实模型，流结束后由 unStream 解析 JSON 并执行
    const now = new Date();
    const weekdays = ["日", "一", "二", "三", "四", "五", "六"];
    const nowLocal = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(
      now.getDate()
    ).padStart(2, "0")}（周${weekdays[now.getDay()]}）${String(now.getHours()).padStart(2, "0")}:${String(
      now.getMinutes()
    ).padStart(2, "0")}`;

    const modelPrompt = [
      `[系统录入请求 · 严格按格式返回]`,
      `当前本地时间：${nowLocal}`,
      `来源页面：${sourceLabel}`,
      `用户指定目标：${req.target === "auto" ? "auto（请根据内容自动判断最合适的唯一目标）" : req.target}`,
      req.editId ? `操作类型：edit（编辑已有记忆 id="${req.editId}"）` : "操作类型：add",
      req.category ? `分类参考：${req.category}` : "",
      req.scene ? `场景参考：${req.scene}` : "",
      req.whenHint ? `时间参考：${req.whenHint}` : "",
      `用户输入：${req.rawText.trim()}`,
      ``,
      `分类规则（当目标为 auto 时）：`,
      `- habit：每天/每日/定期坚持的日常习惯`,
      `- reminder：有具体时间点需要到点弹窗提醒的事项`,
      `- countdown：有明确将来日期的重要日子、账单、生日或截止日`,
      `- note：想法、买东西、待办备忘等普通随手记`,
      `详略规则：简单日常琐事用 concise 简略记录；包含背景/步骤/复杂内容时用 detailed 提炼整理要点。`,
      ``,
      `请先写 1 句简短自然的确认（不要输出 REMIND: 或 AGENT: 标签），然后必须输出一个 \`\`\`json 代码块（也可输出数组）：`,
      `- note: {"action":"add","target":"note","detail_level":"concise|detailed","reason":"...","payload":{"content":"..."}}`,
      `- habit: {"action":"add","target":"habit","detail_level":"concise","reason":"...","payload":{"title":"..."}}`,
      `- countdown: {"action":"add","target":"countdown","detail_level":"concise|detailed","reason":"...","payload":{"title":"...","target_date":"YYYY-MM-DD"}}`,
      `- reminder: {"action":"add","target":"reminder","detail_level":"concise|detailed","reason":"...","payload":{"when":"30m|2h|18:30|明天 09:00|YYYY-MM-DD HH:MM","text":"..."}}`,
      `- memory: {"action":"add|edit","target":"memory","detail_level":"concise|detailed","reason":"...","payload":{"id":"${req.editId ?? ""}","category":"习惯|进行中项目|偏好","scene":"开发|阅读|生活|通用","content":"..."}}`,
    ]
      .filter((line) => line !== "")
      .join("\n");

    pendingEntryRef.current = { active: true, editId: req.editId };
    try {
      const sid = await api.sendChatMessage({
        session_id: activeSessionIdRef.current,
        text: modelPrompt,
        attach_screen: false,
        image_base64: null,
        image_mime: null,
        display_text: userDisplay,
        suppress_auto_side_effects: true,
      });
      if (sid && sid !== activeSessionIdRef.current) {
        skipSessionReloadRef.current = sid;
        activeSessionIdRef.current = sid;
        setActiveSessionId(sid);
      }
    } catch (e) {
      pendingEntryRef.current = { active: false };
      streamingRef.current = false;
      setStreaming(false);
      setStreamError(String(e));
    }
  }, []);

  const stopStream = useCallback(() => {
    mockAbortRef.current?.abort();
    mockAbortRef.current = null;
    if (mockApprovalResolveRef.current) {
      const resolve = mockApprovalResolveRef.current;
      mockApprovalResolveRef.current = null;
      resolve(false);
    }
    pendingEntryRef.current = { active: false };
    if (isTauriRuntime()) {
      api.stopChatStream().catch(() => {});
    }
    streamingRef.current = false;
    streamBufRef.current = "";
    agentStepBufRef.current = {};
    setStreaming(false);
    // Approvals die with the run; show them as such instead of leaving live buttons.
    setMessages((prev) =>
      prev.map((m) =>
        m.card && (m.card.status === "pending" || m.card.status === "running")
          ? { ...m, card: { ...m.card, status: "denied", note: "已停止" } }
          : m
      )
    );
  }, []);

  const dispatchAsyncDeep = useCallback(async () => {
    const raw = draft.trim();
    if (!raw && !attachScreen) return;
    setStreamError(null);
    setDraft("");
    if (attachScreen) setAttachScreen(false);
    try {
      await api.dispatchAsyncDeepTask(raw || "深度分析当前屏幕上下文", attachScreen);
      setMessages((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          role: "assistant",
          content: "后台深度分析已开始。完成后对话顶部会出现提示；面板收起时，角落小球会亮起并轻响一声。",
        },
      ]);
    } catch (e) {
      setStreamError(String(e));
    }
  }, [draft, attachScreen]);

  const smartPasteClipboard = useCallback(async () => {
    if (streamingRef.current) return;
    let clipText = "";
    try {
      clipText = (await navigator.clipboard.readText()).trim();
    } catch {
      clipText = "";
    }
    if (!clipText) {
      addNotice("未读到系统剪贴板文本（可在输入框直接 Ctrl+V，或点右侧体验列表试看剪贴板诊断）。");
      return;
    }
    const parsed = buildMockClipboardPrompt(clipText);
    setTab("chat");
    addNotice(`已识别剪贴板内容类型：${parsed.kindLabel}`);
    await sendMessage(parsed.prompt, false);
  }, [addNotice, sendMessage]);

  const regenerateLastReply = useCallback(async () => {
    if (streamingRef.current) return;
    const list = messagesRef.current;
    const lastUserIdx = [...list].map((m) => m.role).lastIndexOf("user");
    if (lastUserIdx < 0) return;
    const lastUser = list[lastUserIdx];
    const cleanPrompt = lastUser.content.split(ATTACHMENT_MARKER)[0].trim();
    if (!cleanPrompt) return;
    const sid = activeSessionIdRef.current;
    if (sid) {
      const turn = list.slice(0, lastUserIdx).filter((m) => m.role === "user").length;
      const keepCount = await rowsBeforeUserTurn(sid, turn).catch(() => null);
      if (keepCount !== null) await api.truncateSessionFrom(sid, keepCount).catch(() => {});
    }
    setMessages((prev) => prev.slice(0, lastUserIdx));
    await sendMessage(cleanPrompt, Boolean(lastUser.captureMeta));
  }, [sendMessage]);

  const editUserMessage = useCallback((msgId: string) => {
    if (streamingRef.current) return;
    const list = messagesRef.current;
    const idx = list.findIndex((m) => m.id === msgId);
    if (idx < 0) return;
    const cleanPrompt = list[idx].content.split(ATTACHMENT_MARKER)[0].trim();
    const sid = activeSessionIdRef.current;
    if (sid) {
      const turn = list.slice(0, idx).filter((m) => m.role === "user").length;
      rowsBeforeUserTurn(sid, turn)
        .then((keepCount) => (keepCount === null ? undefined : api.truncateSessionFrom(sid, keepCount)))
        .catch(() => {});
    }
    setMessages((prev) => prev.slice(0, idx));
    setDraft(cleanPrompt);
  }, []);

  const exportChatMarkdown = useCallback(async () => {
    const lines: string[] = ["# Glimpse 对话纪要", ""];
    let exportedCount = 0;
    for (const m of messages) {
      if (m.role === "user") {
        const cleanUser = m.content.split(ATTACHMENT_MARKER)[0].trim();
        if (!cleanUser) continue;
        lines.push(`## 用户\n\n${cleanUser}\n`);
        exportedCount += 1;
      } else if (m.role === "assistant") {
        const body = displayText(m.content);
        if (!body) continue;
        lines.push(`## Glimpse\n\n${body}\n`);
        exportedCount += 1;
      } else if (m.role === "summary") {
        lines.push(`> 摘要：${m.content}\n`);
      }
    }
    if (exportedCount === 0) {
      addNotice("当前没有可导出的对话内容。");
      return;
    }
    const md = lines.join("\n").trim() + "\n";
    let copied = false;
    try {
      await navigator.clipboard.writeText(md);
      copied = true;
    } catch {
      copied = false;
    }
    const defaultName = `glimpse-chat-${new Date().toISOString().slice(0, 10)}.md`;
    const savedPath = await api.saveMarkdownExport(defaultName, md).catch(() => null);
    addNotice(
      savedPath
        ? `已导出到 \`${savedPath}\`${copied ? "，并复制到剪贴板" : ""}（${exportedCount} 条消息）`
        : copied
          ? `已复制对话 Markdown 到剪贴板（${exportedCount} 条消息）`
          : `已生成对话 Markdown（${exportedCount} 条消息）`
    );
  }, [addNotice, messages]);

  const simulateRetryChat = useCallback(async () => {
    if (streamingRef.current) return;
    setTab("chat");
    setMessages((prev) => [
      ...prev,
      { id: crypto.randomUUID(), role: "user", content: "总结一下刚才的 SQLite 索引修复方案" },
      { id: crypto.randomUUID(), role: "notice", content: "模型接口返回 429 限流，0.8s 后第 1 次自动退避重试…" },
    ]);
    streamingRef.current = true;
    setStreaming(true);
    const ac = new AbortController();
    mockAbortRef.current = ac;
    const msgId = `mock-retry-${Date.now()}`;
    const reply = "重连成功：已补充 `messages_ad` / `messages_au` 触发器，删除或截断消息时同步清理 `messages_fts`，并兼容中文 `LIKE` 子串查询。";
    try {
      await new Promise((r) => setTimeout(r, 420));
      if (ac.signal.aborted) return;
      await streamMockReply(
        reply,
        (delta) => {
          streamBufRef.current += delta;
          const latest = streamBufRef.current;
          setMessages((prev) => {
            const last = prev[prev.length - 1];
            if (last && last.role === "assistant" && last.id === msgId) {
              return [...prev.slice(0, -1), { ...last, content: latest }];
            }
            return [...prev, { id: msgId, role: "assistant", content: latest }];
          });
        },
        ac.signal
      );
    } finally {
      mockAbortRef.current = null;
      streamBufRef.current = "";
      streamingRef.current = false;
      setStreaming(false);
    }
  }, []);

  const saveMessageToMemory = useCallback((msg: UiMessage) => {
    if (msg.savedMemory && msg.savedMemoryId) {
      api
        .deleteMemory(msg.savedMemoryId)
        .then(() => {
          setMessages((prev) =>
            prev.map((m) => (m.id === msg.id ? { ...m, savedMemory: false, savedMemoryId: undefined } : m))
          );
        })
        .catch(() => {});
      return;
    }
    const snippet = displayText(msg.content).trim().slice(0, 200);
    if (!snippet) return;
    api
      .upsertMemory({ category: "偏好", scene: "对话沉淀", content: snippet })
      .then((item) => {
        setMessages((prev) =>
          prev.map((m) => (m.id === msg.id ? { ...m, savedMemory: true, savedMemoryId: item.id } : m))
        );
      })
      .catch(() => {});
  }, []);

  const saveMessageToNote = useCallback((msg: UiMessage) => {
    if (msg.savedNoteId) {
      api
        .deleteLifeNote(msg.savedNoteId)
        .then(() => {
          setMessages((prev) => prev.map((m) => (m.id === msg.id ? { ...m, savedNoteId: undefined } : m)));
        })
        .catch(() => {});
      return;
    }
    const snippet = displayText(msg.content).trim().slice(0, 120);
    if (!snippet) return;
    api
      .addLifeNote(snippet)
      .then((item) => {
        setMessages((prev) => prev.map((m) => (m.id === msg.id ? { ...m, savedNoteId: item.id } : m)));
      })
      .catch(() => {});
  }, []);

  const downvoteMessage = useCallback((msg: UiMessage) => {
    const summary = msg.content.trim().slice(0, 120);
    if (!summary) return;
    api
      .submitNegativeFeedback("对话", "Glimpse", summary)
      .then(() => {
        setMessages((prev) =>
          prev.map((m) => (m.id === msg.id ? { ...m, downvoted: true } : m))
        );
      })
      .catch(() => {});
  }, []);

  return (
    <PanelContext.Provider
      value={{
        snap,
        isDark,
        hasApiKey,
        refreshConfigMeta,
        tab,
        setTab,
        activeSessionId,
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
        openSession,
        deleteSession,
        startNewChat,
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
        todayOpen,
        setTodayOpen,
        todayBriefCache,
        todayInsightCache,
        refreshTodayCache,
        focusTimer,
        startFocus,
        extendFocus,
        stopFocus,
        agentEnabled,
        setAgentEnabled,
        agentMode,
        setAgentMode,
        agentRequest,
        answerAgentRequest,
        respondTool,
        undoToolCard,
        addNotice,
        addSummary,
        runAgentTask,
        steerAgent,
        goal,
        setGoal,
        updateInfo,
        refreshUpdateCheck,
        submitAssistantEntry,
        paletteOpen,
        setPaletteOpen,
        simulateRetryChat,
      }}
    >
      {children}
    </PanelContext.Provider>
  );
}

export function usePanelStore() {
  const ctx = useContext(PanelContext);
  if (!ctx) throw new Error("usePanelStore must be used inside PanelProvider");
  return ctx;
}
