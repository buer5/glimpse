import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { MorphOrb } from "../shared/AgentCloud";
import { AskBar, askAnswer } from "../shared/AskBar";
import { BotAvatar } from "../shared/BotAvatar";
import { MarkdownView } from "../shared/MarkdownView";
import { formatWhen } from "../shared/format";
import { CloseIcon, ColumnsIcon, GlobeIcon, PlusIcon, SearchIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Bot, MessageItem, SessionItem, ToolCard } from "../shared/types";
import { ApprovalBar, displayText, toolIcon } from "../panel/tabs/agentUi";

/** A reply as it streams in, per conversation. */
interface LiveReply {
  requestId: string;
  text: string;
  done: boolean;
  error: string | null;
}

function dayLabel(unixSecs: number): string {
  const d = new Date(unixSecs * 1000);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "今天";
  if (d.toDateString() === yesterday.toDateString()) return "昨天";
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

function ConversationList({
  sessions,
  query,
  onQuery,
  current,
  onPick,
  onNew,
  split,
  onToggleSplit,
  browsing,
  onToggleBrowser,
}: {
  browsing: boolean;
  onToggleBrowser: () => void;
  sessions: SessionItem[];
  query: string;
  onQuery: (q: string) => void;
  current: (string | null)[];
  onPick: (sid: string) => void;
  onNew: () => void;
  split: boolean;
  onToggleSplit: () => void;
}) {
  const groups = useMemo(() => {
    const out: { label: string; items: SessionItem[] }[] = [];
    for (const s of [...sessions].sort((a, b) => b.updated_at - a.updated_at)) {
      const label = dayLabel(s.updated_at);
      const last = out[out.length - 1];
      if (last?.label === label) last.items.push(s);
      else out.push({ label, items: [s] });
    }
    return out;
  }, [sessions]);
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
      <div className="px-3 pt-3 pb-2">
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
      </div>
      <div className="flex-1 overflow-y-auto glass-scroll px-2 pb-3">
        {groups.map((g) => (
          <div key={g.label} className="pt-2">
            <div className="px-2.5 pb-1 text-[11px] text-[var(--text-muted)]">{g.label}</div>
            {g.items.map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => onPick(s.id)}
                className={`w-full px-2.5 py-1.5 rounded-md text-left cursor-pointer ${
                  current.includes(s.id) ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"
                }`}
              >
                <div className="text-[13px] truncate">{s.title}</div>
                <div className="text-[11px] text-[var(--text-muted)] truncate">
                  {[s.project, formatWhen(s.updated_at)].filter(Boolean).join(" · ")}
                </div>
              </button>
            ))}
          </div>
        ))}
        {groups.length === 0 && <p className="px-2.5 py-3 text-[12px] text-[var(--text-muted)]">{query ? "没有找到" : "还没有对话"}</p>}
      </div>
    </div>
  );
}

function parseCard(content: string): ToolCard | null {
  try {
    return JSON.parse(content) as ToolCard;
  } catch {
    return null;
  }
}

function Message({ m }: { m: MessageItem }) {
  if (m.role === "user") {
    return (
      <div className="flex justify-end">
        <div className="max-w-[80%] px-3.5 py-2 rounded-lg bg-[var(--bg-subtle)] text-[13.5px] leading-relaxed whitespace-pre-wrap break-words">
          {displayText(m.content)}
        </div>
      </div>
    );
  }
  if (m.role === "assistant") {
    return (
      <div className="text-[13.5px] leading-[1.75]">
        <MarkdownView content={displayText(m.content)} />
      </div>
    );
  }
  if (m.role === "tool") {
    const card = parseCard(m.content);
    if (card?.tool === "Ask" && card.status === "done") {
      return (
        <div className="text-[12.5px] leading-relaxed border-l border-[var(--border-hairline)] pl-3">
          <div className="text-[var(--text-muted)]">{card.summary}</div>
          <div>{askAnswer(card)}</div>
        </div>
      );
    }
    return card?.summary ? <div className="text-[12px] text-[var(--text-muted)] truncate">· {card.summary}</div> : null;
  }
  if (m.role === "summary") return <div className="text-center text-[11.5px] text-[var(--text-muted)]">前面的对话已压缩</div>;
  return null;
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
  title,
  reply,
  focused,
  closable,
  onFocus,
  onSession,
  onClose,
  onSettled,
  recent,
  onPick,
  onOpenBot,
  seed,
}: {
  /** Text to start the composer with. */
  seed: { text: string; n: number } | null;
  sessionId: string | null;
  title: string;
  reply: LiveReply | undefined;
  focused: boolean;
  closable: boolean;
  onFocus: () => void;
  onSession: (sid: string) => void;
  onClose: () => void;
  onSettled: (sid: string) => void;
  /** The latest conversations, offered on a new one's first screen. */
  recent: SessionItem[];
  onPick: (sid: string) => void;
  onOpenBot: (botId: string) => void;
}) {
  const [messages, setMessages] = useState<MessageItem[]>([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);
  const bottomRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!seed) return;
    setDraft(seed.text);
    window.setTimeout(() => inputRef.current?.focus(), 0);
  }, [seed]);
  const streaming = Boolean(reply && !reply.done);
  const fresh = !sessionId && messages.length === 0 && !reply;
  // A card the reply holds still at until the user answers: a question, or a change to confirm.
  const [waiting, setWaiting] = useState<ToolCard | null>(null);
  useEffect(() => {
    setWaiting(null);
    const un = api.onChatTool((ev) => {
      if (ev.session_id !== sessionId) return;
      setWaiting((cur) => (ev.card.status === "pending" ? ev.card : cur?.id === ev.card.id ? null : cur));
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [sessionId]);
  useEffect(() => {
    if (reply?.done) setWaiting(null);
  }, [reply?.done]);
  const [bots, setBots] = useState<Bot[]>([]);
  useEffect(() => {
    if (fresh) api.listBots().then(setBots).catch(() => {});
  }, [fresh]);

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
      if (sid === sessionId && !streaming) void load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [sessionId, streaming, load]);

  useEffect(() => {
    if (!sessionId || !reply?.done) return;
    if (reply.error) setError(reply.error);
    void load().then(() => onSettled(sessionId));
  }, [sessionId, reply?.done, reply?.error, load, onSettled]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [messages.length, reply?.text]);

  const send = async () => {
    const text = draft.trim();
    if (!text || streaming || sending) return;
    setDraft("");
    setError("");
    setSending(true);
    try {
      const sid = await api.sendChatMessage({
        session_id: sessionId,
        text,
        attach_screen: false,
        allow_web: true,
        image_base64: null,
        image_mime: null,
        window: "workspace",
      });
      if (sid !== sessionId) onSession(sid);
      else await load();
    } catch (e) {
      setDraft(text);
      setError(String(e));
    } finally {
      setSending(false);
    }
  };

  const stop = () => {
    if (!sessionId) return;
    void api.stopSideStream(sessionId).then(() => {
      onSettled(sessionId);
      void load();
    });
  };

  return (
    <section onMouseDown={onFocus} className="flex-1 min-w-0 flex flex-col">
      <header
        className={`h-14 shrink-0 flex items-center gap-2 px-5 border-b border-[var(--border-hairline)] ${focused ? "bg-[var(--bg-subtle)]" : ""}`}
      >
        <span className="flex-1 min-w-0 truncate text-[14px] font-semibold tracking-tight">{title}</span>
        {sessionId && (
          <button
            type="button"
            onClick={() => api.openSessionInPanel(sessionId)}
            className="text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            在小窗继续
          </button>
        )}
        {closable && (
          <button type="button" title="关闭这一栏" onClick={onClose} className="ui-icon-btn !w-7 !h-7">
            <CloseIcon className="w-3.5 h-3.5" />
          </button>
        )}
      </header>
      <div className="flex-1 overflow-y-auto glass-scroll">
        {fresh ? (
          <div className="min-h-full flex flex-col items-center justify-center px-8 py-10">
            <div className="w-11 h-11">
              <MorphOrb agent={null} />
            </div>
            <h2 className="mt-4 text-[24px] font-semibold tracking-tight">{greeting()}，想做点什么？</h2>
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
                      <span className="min-w-0 truncate text-[13px]">
                        <span className="font-mono-num font-medium">@{b.handle}</span>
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
          {messages.map((m) => (
            <Message key={m.id} m={m} />
          ))}
          {reply && !reply.done && (
            <div className="text-[13.5px] leading-[1.75]">
              {reply.text ? <MarkdownView content={displayText(reply.text)} /> : <span className="text-[var(--text-muted)]">正在想…</span>}
            </div>
          )}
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
      <div className="max-w-[760px] mx-auto">
        {waiting?.tool === "Ask" && <AskBar key={waiting.id} card={waiting} />}
        {waiting && waiting.tool !== "Ask" && sessionId && (
          <ApprovalBar
            key={waiting.id}
            icon={toolIcon(waiting.tool)}
            title="Glimpse 等你确认"
            summary={waiting.summary}
            detail={waiting.detail}
            reason={waiting.note}
            onRespond={(approve) =>
              void (waiting.confirm != null
                ? api.resolveToolCard(sessionId, waiting.id, approve ? "confirm" : "cancel").then(() => setWaiting(null))
                : api.respondAgentTool(waiting.id, approve)
              ).catch((e) => setError(String(e)))
            }
          />
        )}
        <div
          className={`flex items-end gap-2 border border-[var(--border-hairline)] bg-[var(--bg-surface)] ${
            big ? "rounded-xl px-4 py-3" : "rounded-lg px-3 py-2"
          }`}
        >
          <textarea
            ref={inputRef}
            aria-label="消息"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void send();
              }
            }}
            rows={big ? 3 : 2}
            autoFocus={big}
            placeholder={big ? "问点什么，或者交代一件事" : "发消息，Enter 发送，Shift+Enter 换行"}
            className="flex-1 min-w-0 resize-none bg-transparent outline-none text-[13.5px] leading-relaxed placeholder:text-[var(--text-muted)]"
          />
          {streaming ? (
            <button type="button" onClick={stop} className="h-8 px-3 win-btn text-[12.5px] cursor-pointer shrink-0">
              停止
            </button>
          ) : (
            <button type="button" onClick={() => void send()} disabled={!draft.trim() || sending} className="ui-btn-primary !h-8 shrink-0">
              发送
            </button>
          )}
        </div>
      </div>
    );
  }
}

/** Opens a conversation, or a new one (`sid: null`) with `draft` waiting in its composer. */
export type ChatRequest = { sid: string | null; draft?: string; n: number };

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
  const [query, setQuery] = useState("");
  const [panes, setPanes] = useState<(string | null)[]>([null]);
  const [focus, setFocus] = useState(0);
  const [live, setLive] = useState<Record<string, LiveReply>>({});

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
    const un = api.onSessionUpdated(() => loadSessions());
    return () => {
      un.then((fn) => fn());
    };
  }, [loadSessions]);

  useEffect(() => {
    const un = api.onChatStream((ev) => {
      setLive((cur) => {
        const prev = cur[ev.session_id];
        const base = prev && prev.requestId === ev.request_id && !ev.reset ? prev.text : "";
        return { ...cur, [ev.session_id]: { requestId: ev.request_id, text: base + (ev.delta ?? ""), done: ev.done, error: ev.error } };
      });
    });
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  const openIn = useCallback((index: number, sid: string | null) => {
    setPanes((cur) => cur.map((p, i) => (i === index ? sid : p)));
  }, []);

  const [seed, setSeed] = useState<{ text: string; n: number } | null>(null);
  useEffect(() => {
    if (request) openIn(focus, request.sid);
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

  const recent = useMemo(() => [...sessions].sort((a, b) => b.updated_at - a.updated_at).slice(0, 4), [sessions]);
  const titleOf = (sid: string | null) => (sid ? (sessions.find((s) => s.id === sid)?.title ?? "对话") : "新对话");

  return (
    <div className="h-full flex">
      <ConversationList
        sessions={sessions}
        query={query}
        onQuery={setQuery}
        current={panes}
        onPick={(sid) => openIn(focus, sid)}
        onNew={() => openIn(focus, null)}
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
              title={titleOf(sid)}
              reply={sid ? live[sid] : undefined}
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
              seed={focus === i ? seed : null}
              recent={recent}
              onPick={(sid) => openIn(i, sid)}
              onOpenBot={onOpenBot}
            />
          ))}
        </div>
      </div>
      {browser}
    </div>
  );
}
