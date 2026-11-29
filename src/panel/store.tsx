import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { composeImages } from "../shared/composeImages";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import {
  buildMockChatText,
  buildMockEntryPlan,
  executeAssistantPlan,
  parseAssistantPlan,
  streamMockReply,
} from "../shared/mockModel";
import type {
  AgentMode,
  AgentRequest,
  AssistantEntryRequest,
  DroppedPayload,
  FileChange,
  MessageItem,
  PanelTab,
  StateSnapshot,
  ToolCard,
  UpdateCheckInfo,
} from "../shared/types";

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
  sendMessage: (promptOverride?: string, attachScreenOverride?: boolean) => Promise<void>;
  stopStream: () => void;
  dispatchAsyncDeep: () => Promise<void>;
  saveMessageToMemory: (msg: UiMessage) => void;
  downvoteMessage: (msg: UiMessage) => void;
  agentEnabled: boolean;
  setAgentEnabled: (v: boolean) => void;
  agentMode: AgentMode;
  setAgentMode: (m: AgentMode) => void;
  agentRequest: AgentRequest | null;
  answerAgentRequest: (approve: boolean) => void;
  respondTool: (card: ToolCard, approve: boolean) => void;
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
  const id = `tool-${card.id}`;
  const idx = prev.findIndex((m) => m.id === id);
  const next: UiMessage = { id, role: "tool", content: "", card };
  return idx < 0 ? [...prev, next] : prev.map((m, i) => (i === idx ? next : m));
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
  const pendingEntryRef = useRef(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckInfo | null>(null);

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
    const updateTimer = window.setInterval(refreshUpdateCheck, 3600 * 1000);
    const onPreviewUpdate = (e: Event) => setUpdateInfo((e as CustomEvent<UpdateCheckInfo>).detail);
    window.addEventListener("glimpse:preview-update", onPreviewUpdate);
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
          pendingEntryRef.current = false;
          setStreamError(ev.error);
        } else if (pendingEntryRef.current) {
          pendingEntryRef.current = false;
          const plan = parseAssistantPlan(finalText);
          if (plan) {
            executeAssistantPlan(plan)
              .then((summary) => {
                setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: summary }]);
              })
              .catch((err) => setStreamError(String(err)));
          }
        }
      }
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

    return () => {
      window.clearInterval(updateTimer);
      window.removeEventListener("glimpse:preview-update", onPreviewUpdate);
      unAgent.then((fn) => fn());
      unAgentReq.then((fn) => fn());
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

  const respondTool = useCallback((card: ToolCard, approve: boolean) => {
    api.respondAgentTool(card.id, approve).catch((e) => setStreamError(String(e)));
  }, []);

  const sendMessage = useCallback(
    async (promptOverride?: string, attachScreenOverride?: boolean) => {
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
      const image = images.length > 0 ? await composeImages(images).catch(() => images[0]) : null;
      streamBufRef.current = "";
      streamingRef.current = true;
      setStreaming(true);

      if (!isTauriRuntime()) {
        const ac = new AbortController();
        mockAbortRef.current = ac;
        const msgId = `mock-${Date.now()}`;
        const reply = buildMockChatText(raw || finalPrompt);
        try {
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
        return;
      }

      try {
        const sid = await api.sendChatMessage({
          session_id: activeSessionId,
          text: finalPrompt,
          attach_screen: useScreen,
          image_base64: image?.base64 ?? null,
          image_mime: image?.mime ?? null,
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
          const parsed = parseAssistantPlan(fullReply);
          if (parsed) {
            const summary = await executeAssistantPlan(parsed);
            setMessages((prev) => [...prev, { id: crypto.randomUUID(), role: "notice", content: summary }]);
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
    const modelPrompt = [
      `请把以下来自「${sourceLabel}」的输入整理成 JSON 操作并简短确认：`,
      `目标倾向：${req.target}`,
      req.editId ? `操作：编辑（id=${req.editId}）` : "操作：添加",
      req.category ? `分类参考：${req.category}` : "",
      req.scene ? `场景参考：${req.scene}` : "",
      req.whenHint ? `时间参考：${req.whenHint}` : "",
      `内容：${req.rawText.trim()}`,
      `请先写一句自然简短的确认，再附带一个 \`\`\`json 代码块：{"action":"add|edit","target":"note|habit|countdown|reminder|memory","detail_level":"concise|detailed","reason":"...","payload":{...}}。`,
    ]
      .filter(Boolean)
      .join("\n");

    pendingEntryRef.current = true;
    try {
      const sid = await api.sendChatMessage({
        session_id: activeSessionIdRef.current,
        text: modelPrompt,
        attach_screen: false,
        image_base64: null,
        image_mime: null,
      });
      if (sid && sid !== activeSessionIdRef.current) {
        setActiveSessionId(sid);
      }
    } catch (e) {
      pendingEntryRef.current = false;
      streamingRef.current = false;
      setStreaming(false);
      setStreamError(String(e));
    }
  }, []);

  const stopStream = useCallback(() => {
    mockAbortRef.current?.abort();
    mockAbortRef.current = null;
    pendingEntryRef.current = false;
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
    try {
      await api.dispatchAsyncDeepTask(raw || "深度分析当前屏幕上下文", attachScreen);
      setMessages((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          role: "assistant",
          content: "后台深度分析已开始，完成后角落小球会亮起并轻响一声。",
        },
      ]);
    } catch (e) {
      setStreamError(String(e));
    }
  }, [draft, attachScreen]);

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
    const snippet = msg.content.trim().slice(0, 200);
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
        stopStream,
        dispatchAsyncDeep,
        saveMessageToMemory,
        downvoteMessage,
        agentEnabled,
        setAgentEnabled,
        agentMode,
        setAgentMode,
        agentRequest,
        answerAgentRequest,
        respondTool,
        addNotice,
        addSummary,
        runAgentTask,
        steerAgent,
        goal,
        setGoal,
        updateInfo,
        refreshUpdateCheck,
        submitAssistantEntry,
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
