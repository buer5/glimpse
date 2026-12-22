import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AskBar } from "../shared/AskBar";
import { BOT_STATE_LABEL, BotAvatar, type BotState } from "../shared/BotAvatar";
import { CustomSelect } from "../shared/CustomSelect";
import { MarkdownView } from "../shared/MarkdownView";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { ColumnsIcon, DownloadIcon, EditIcon, PlayIcon, PlusIcon, TrashIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type {
  ActivityPulse,
  Artifact,
  Bot,
  BotThread,
  MessageItem,
  PendingCard,
  Routine,
  ScanDecision,
  SkillPack,
  Team,
  ToolCard,
} from "../shared/types";
import { ArtifactsView } from "../panel/tabs/ArtifactsView";
import { RoutinesView } from "../panel/tabs/RoutinesView";
import { BOT_MODE_LABEL, BotForm, NEW_BOT } from "./BotForm";
import { ApprovalBar, displayText, ToolActivity, toolDoing, toolIcon } from "../panel/tabs/agentUi";
import { NewTeam, TEAM_STATUS_LABEL, TeamBoardView } from "./TeamView";
import { TemplatePackDialog } from "./TemplatePackDialog";

const DESKS = [
  { id: "inbox", label: "待你确认" },
  { id: "routines", label: "全部例行任务" },
  { id: "made", label: "全部成品" },
  { id: "pulse", label: "今日脉搏" },
] as const;
type DeskId = (typeof DESKS)[number]["id"];
/** `team: ""` starts a new one. */
type Selection = { bot: string } | { desk: DeskId } | { newBot: true } | { team: string };

const DECISION_LABEL: Record<ScanDecision["decision"], string> = {
  tip: "提醒",
  chat: "闲聊",
  silent: "安静",
  held: "想说但忍住了",
  privacy: "隐私内容，闭眼",
  error: "出错",
};

const REPEAT_OPTIONS = [
  { value: "daily", label: "每天" },
  { value: "workdays", label: "工作日" },
  { value: "weekly", label: "每周" },
  { value: "hourly", label: "每小时" },
  { value: "none", label: "只一次" },
];

const SUGGESTIONS: Record<string, string[]> = {
  lead: ["把我这周要做的事拆成计划", "看看工作区里有什么值得接手的", "每天早上 9 点汇总一下进展"],
  scout: ["查一下 Tauri 2 托盘图标的最新写法", "对比三个开源的 Markdown 编辑器", "总结这个仓库的目录结构"],
  builder: ["修一下最近一次构建的报错", "给改动最多的函数补上测试", "把重复的代码抽成一个函数"],
  critic: ["审查一下最近的改动", "找出这个模块漏掉的边界情况", "检查有没有没验证过的地方"],
};
const GENERIC_SUGGESTIONS = ["介绍一下你能帮我做什么", "先看看我手头的工作", "每个工作日下午 6 点给我一份小结"];

const SEEN_KEY = "glimpse.bots.seen";
const PANEL_KEY = "glimpse.bots.panel";

/** A run as it streams in: its tool cards, its text so far, and how it ended. */
interface Live {
  cards: ToolCard[];
  steps: string[];
  text: Record<string, string>;
  done: boolean;
  error: string | null;
}
const emptyLive = (): Live => ({ cards: [], steps: [], text: {}, done: false, error: null });

function readSeen(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(SEEN_KEY) ?? "{}") as Record<string, number>;
  } catch {
    return {};
  }
}

function duration(secs: number): string {
  const m = Math.round(secs / 60);
  return m >= 60 ? `${Math.floor(m / 60)} 小时${m % 60 ? ` ${m % 60} 分` : ""}` : `${m} 分`;
}

function botLine(b: Bot): string {
  return `${b.tier === "light" ? "轻量模型" : "深度模型"} · 权限上限 ${BOT_MODE_LABEL[b.mode]}`;
}

function parseCard(content: string): ToolCard | null {
  try {
    return JSON.parse(content) as ToolCard;
  } catch {
    return null;
  }
}

/** The colleague's own call at the start of a message is implied on its page; also strips any raw tool blocks. */
function withoutCall(text: string, handle: string): string {
  const cleaned = displayText(text);
  const call = `@${handle}`;
  return cleaned.toLowerCase().startsWith(call.toLowerCase()) ? cleaned.slice(call.length).trimStart() : cleaned;
}

interface BotStatus {
  state: BotState;
  /** What it is doing or last said, in one line. */
  line: string;
}

function statusOf(bot: Bot, thread: BotThread | undefined, live: Live | undefined, running: boolean, failed: Routine | undefined, seenAt: number): BotStatus {
  if (thread && running) {
    const pending = live?.cards.find((c) => c.status === "pending");
    if (pending) return { state: "waiting", line: `等你同意：${pending.summary}` };
    const busy = live?.cards.find((c) => c.status === "running");
    if (busy) return { state: "working", line: `${toolDoing(busy.tool)} ${busy.summary}` };
    return { state: "thinking", line: "在想下一步" };
  }
  if (live?.error) return { state: "blocked", line: live.error };
  if (failed) return { state: "blocked", line: `例行任务「${failed.name}」没做完${failed.last_note ? `：${failed.last_note}` : ""}` };
  const last = thread?.last_text ? withoutCall(thread.last_text, bot.handle) : null;
  if (thread && thread.last_role === "assistant" && thread.updated_at > seenAt) return { state: "done", line: last ?? "做完了" };
  return { state: "idle", line: last ?? bot.rules };
}

function Inbox() {
  const { openSession } = useHost();
  const [list, setList] = useState<PendingCard[] | null>(null);
  useEffect(() => {
    api.listPendingCards().then(setList).catch(() => setList([]));
  }, []);
  if (list === null) return null;
  if (list.length === 0) return <p className="text-[12.5px] text-[var(--text-muted)]">没有等你确认的事。</p>;
  return (
    <ul className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
      {list.map((c) => (
        <li key={c.card.id}>
          <button type="button" onClick={() => openSession(c.session_id)} className="w-full py-2.5 text-left hover:bg-[var(--bg-subtle)] cursor-pointer">
            <div className="text-[13px]">{c.card.summary}</div>
            <div className="text-[11.5px] text-[var(--text-muted)]">
              {c.session_title} · <span className="font-mono-num">{formatWhen(c.written_at)}</span>
            </div>
          </button>
        </li>
      ))}
    </ul>
  );
}

function Pulse() {
  const [pulse, setPulse] = useState<ActivityPulse | null>(null);
  const [scans, setScans] = useState<ScanDecision[]>([]);
  useEffect(() => {
    const midnight = new Date();
    midnight.setHours(0, 0, 0, 0);
    const from = Math.floor(midnight.getTime() / 1000);
    api.activityPulse(from, Math.floor(Date.now() / 1000)).then(setPulse).catch(() => {});
    api.scanDecisions(30).then(setScans).catch(() => {});
  }, []);
  const top = pulse?.apps.slice(0, 8) ?? [];
  const max = Math.max(1, ...top.map((a) => a.secs));
  return (
    <div className="grid grid-cols-2 gap-10">
      <section className="space-y-2">
        <h2 className="text-[13px] font-medium">
          今天在电脑前 <span className="font-mono-num">{pulse ? duration(pulse.active_secs) : "—"}</span>
        </h2>
        {top.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有记录。只记前台应用名和时长，不截图。</p>
        ) : (
          <ul className="space-y-1.5">
            {top.map((a) => (
              <li key={a.app} className="text-[12.5px]">
                <div className="flex justify-between gap-2">
                  <span className="truncate">{a.app}</span>
                  <span className="font-mono-num text-[var(--text-muted)] shrink-0">{duration(a.secs)}</span>
                </div>
                <div className="mt-1 h-1 rounded-full bg-[var(--bg-subtle)]">
                  <div className="h-1 rounded-full bg-[var(--accent)]" style={{ width: `${(a.secs / max) * 100}%` }} />
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
      <section className="space-y-2">
        <h2 className="text-[13px] font-medium">最近的扫屏判断</h2>
        {scans.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有扫屏记录。</p>
        ) : (
          <ul className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
            {scans.map((s) => (
              <li key={`${s.ts}-${s.app}`} className="py-1.5 text-[12.5px]">
                <div className="flex justify-between gap-2">
                  <span className="truncate">{s.app}</span>
                  <span className="text-[var(--text-muted)] shrink-0">
                    {DECISION_LABEL[s.decision]} · <span className="font-mono-num">{formatWhen(s.ts)}</span>
                  </span>
                </div>
                {s.note && <div className="text-[11.5px] text-[var(--text-muted)] truncate">{s.note}</div>}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

/** Aggregated timeline turns: each assistant turn groups all tool calls & replies under ONE BotAvatar. */
type Turn =
  | { kind: "user"; id: string; text: string }
  | { kind: "summary"; id: string }
  | { kind: "assistant_turn"; id: string; cards: ToolCard[]; texts: string[]; live: boolean };

function turnsOf(messages: MessageItem[], live: Live | undefined, running: boolean): Turn[] {
  const out: Turn[] = [];
  const ensureAssistantTurn = (id: string) => {
    const last = out[out.length - 1];
    if (last?.kind === "assistant_turn") return last;
    const created: Turn = { kind: "assistant_turn", id, cards: [], texts: [], live: false };
    out.push(created);
    return created;
  };

  const upsertCard = (turn: Extract<Turn, { kind: "assistant_turn" }>, card: ToolCard) => {
    const idx = turn.cards.findIndex((c) => c.id === card.id);
    if (idx < 0) turn.cards.push(card);
    else turn.cards[idx] = card;
  };

  for (const m of messages) {
    if (m.role === "context") continue;
    if (m.role === "user") {
      out.push({ kind: "user", id: m.id, text: m.content });
      continue;
    }
    if (m.role === "summary") {
      out.push({ kind: "summary", id: m.id });
      continue;
    }
    if (m.role === "tool") {
      const card = parseCard(m.content);
      if (!card) continue;
      upsertCard(ensureAssistantTurn(m.id), card);
      continue;
    }
    if (m.role === "assistant") {
      const text = displayText(m.content).trim();
      if (!text) continue;
      const turn = ensureAssistantTurn(m.id);
      // Avoid duplicating identical consecutive assistant messages from stream/DB races.
      if (turn.texts[turn.texts.length - 1] !== text) {
        turn.texts.push(text);
      }
    }
  }

  if (running) {
    const turn = ensureAssistantTurn("live-turn");
    turn.live = true;
    for (const c of live?.cards ?? []) {
      upsertCard(turn, c);
    }
    const rawLive = live ? live.steps.map((s) => live.text[s] ?? "").join("\n\n") : "";
    const cleanLive = displayText(rawLive).trim();
    if (cleanLive) {
      const alreadyPersisted = turn.texts.some((t) => t === cleanLive || t.endsWith(cleanLive));
      if (!alreadyPersisted) {
        turn.texts.push(cleanLive);
      }
    }
  }

  // Drop empty non-live assistant turns so orphan avatars never render.
  return out.filter((t) => t.kind !== "assistant_turn" || t.live || t.cards.length > 0 || t.texts.length > 0);
}

/** A colleague's room: its conversation, what it is doing now, and the box to give it work. */
function BotRoom({
  bot,
  thread,
  live,
  running,
  status,
  panelOpen,
  onTogglePanel,
  onEdit,
  onStartGroup,
  onStarted,
}: {
  bot: Bot;
  thread: BotThread | undefined;
  live: Live | undefined;
  running: boolean;
  status: BotStatus;
  panelOpen: boolean;
  onTogglePanel: () => void;
  onEdit: () => void;
  onStartGroup?: () => void;
  onStarted: (sid: string) => void;
}) {
  const sid = thread?.session_id ?? null;
  const [messages, setMessages] = useState<MessageItem[]>([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);
  const bottomRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  const load = useCallback(() => {
    if (!sid) {
      setMessages([]);
      return;
    }
    api.getSessionMessages(sid).then(setMessages).catch((e) => setError(String(e)));
  }, [sid]);
  useEffect(() => {
    setError("");
    setDraft("");
    load();
  }, [load, bot.id]);
  useEffect(() => {
    const un = api.onSessionUpdated((updated) => {
      if (updated === sid) load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [sid, load]);
  useEffect(() => {
    if (live?.done) load();
  }, [live?.done, load]);

  const [visibleLimit, setVisibleLimit] = useState(80);
  useEffect(() => {
    setVisibleLimit(80);
  }, [sid]);
  const turns = useMemo(() => turnsOf(messages, live, running), [messages, live, running]);
  const pending = running ? live?.cards.find((c) => c.status === "pending") : undefined;

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [turns.length, live?.cards.length, live?.steps.length]);

  const send = async () => {
    const text = draft.trim();
    if (!text || sending) return;
    setDraft("");
    setError("");
    setSending(true);
    try {
      if (running && sid) {
        await api.steerAgent(sid, text);
      } else {
        onStarted(await api.sendToBot(bot.id, text));
      }
    } catch (e) {
      setDraft(text);
      setError(String(e));
    } finally {
      setSending(false);
    }
  };

  const suggestions = SUGGESTIONS[bot.handle.toLowerCase()] ?? GENERIC_SUGGESTIONS;

  return (
    <section className="flex-1 min-w-0 min-h-0 flex flex-col overflow-hidden">
      <header className="h-14 shrink-0 px-5 flex items-center gap-3 border-b border-[var(--border-hairline)]">
        <BotAvatar bot={bot} state={status.state} size={30} title={status.line} />
        <div className="min-w-0 flex-1">
          <div className="text-[14px] font-semibold tracking-tight truncate">
            <span className="font-mono-num">{bot.handle}</span>
            <span className="ml-2 font-normal text-[var(--text-secondary)]">{bot.name}</span>
          </div>
          <div className={`text-[11.5px] truncate ${status.state === "waiting" ? "text-[var(--accent)]" : status.state === "blocked" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {BOT_STATE_LABEL[status.state]}
            {status.state !== "idle" && status.state !== "done" ? ` · ${status.line}` : ""}
          </div>
        </div>
        {onStartGroup && (
          <button
            type="button"
            onClick={onStartGroup}
            className="h-8 px-2.5 rounded-md text-[12px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            发起群聊
          </button>
        )}
        {sid && (
          <button
            type="button"
            onClick={() => api.openSessionInPanel(sid)}
            className="h-8 px-2.5 rounded-md text-[12px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            在小窗继续
          </button>
        )}
        <button type="button" title="编辑" onClick={onEdit} className="ui-icon-btn !w-8 !h-8">
          <EditIcon className="w-4 h-4" />
        </button>
        <button
          type="button"
          title={panelOpen ? "收起旁边的面板" : "展开旁边的面板"}
          data-active={panelOpen}
          onClick={onTogglePanel}
          className={`ui-icon-btn !w-8 !h-8 ${panelOpen ? "bg-[var(--bg-subtle)]" : ""}`}
        >
          <ColumnsIcon className="w-4 h-4" />
        </button>
      </header>

      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
        {turns.length === 0 && !running ? (
          <div className="h-full flex flex-col items-center justify-center px-8 text-center">
            <BotAvatar bot={bot} state="idle" size={76} />
            <h2 className="mt-4 text-[18px] font-semibold tracking-tight">
              <span className="font-mono-num">{bot.handle}</span>
              <span className="ml-2 font-normal text-[var(--text-secondary)]">{bot.name}</span>
            </h2>
            <p className="mt-2 max-w-[460px] text-[13px] leading-[1.75] text-[var(--text-secondary)] line-clamp-3">{bot.rules}</p>
            <div className="mt-6 w-full max-w-[460px] space-y-1.5">
              {suggestions.map((s) => (
                <button
                  key={s}
                  type="button"
                  onClick={() => {
                    setDraft(s);
                    inputRef.current?.focus();
                  }}
                  className="w-full h-10 px-4 rounded-lg border border-[var(--border-hairline)] text-left text-[13px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  {s}
                </button>
              ))}
            </div>
          </div>
        ) : (
          <div className="max-w-[760px] mx-auto px-6 py-6 space-y-4">
            {turns.length > visibleLimit && (
              <div className="flex justify-center pb-1">
                <button
                  type="button"
                  onClick={() => setVisibleLimit((n) => n + 80)}
                  className="h-7 px-3 rounded-full border border-[var(--border-hairline)] text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
                >
                  加载更早消息（还有 {turns.length - visibleLimit} 轮）
                </button>
              </div>
            )}
            {turns.slice(Math.max(0, turns.length - visibleLimit)).map((turn) =>
              turn.kind === "user" ? (
                <div key={turn.id} className="msg-cv flex justify-end">
                  <div className="max-w-[80%] px-3.5 py-2 rounded-lg bg-[var(--bg-subtle)] text-[13.5px] leading-relaxed whitespace-pre-wrap break-words">
                    {withoutCall(turn.text, bot.handle)}
                  </div>
                </div>
              ) : turn.kind === "summary" ? (
                <div key={turn.id} className="text-center text-[11.5px] text-[var(--text-muted)]">
                  前面的对话已压缩
                </div>
              ) : (
                <div key={turn.id} className="msg-cv flex items-start gap-3">
                  <BotAvatar bot={bot} state={turn.live ? status.state : "idle"} size={24} />
                  <div className="min-w-0 flex-1 space-y-2.5">
                    {turn.cards.length > 0 && <ToolActivity cards={turn.cards} />}
                    {turn.texts.map((text, idx) => (
                      <div key={idx} className="text-[13.5px] leading-[1.75]">
                        <MarkdownView content={text} />
                      </div>
                    ))}
                    {turn.live && turn.cards.length === 0 && turn.texts.length === 0 && (
                      <span className="text-[12.5px] text-[var(--text-muted)]">{status.line}</span>
                    )}
                  </div>
                </div>
              )
            )}
            {live?.error && !running && <p className="text-[12px] text-[var(--danger)]">{live.error}</p>}
            {error && <p className="text-[12px] text-[var(--danger)]">{error}</p>}
            <div ref={bottomRef} />
          </div>
        )}
      </div>

      <div className="shrink-0 px-6 pb-5">
        <div className="max-w-[760px] mx-auto">
          {pending?.tool === "Ask" && <AskBar key={pending.id} card={pending} who={`@${bot.handle}`} />}
          {pending && pending.tool !== "Ask" && (
            <ApprovalBar
              icon={toolIcon(pending.tool)}
              title={`@${bot.handle} 等你同意`}
              summary={pending.summary}
              detail={pending.detail}
              onRespond={(approve) => void api.respondAgentTool(pending.id, approve)}
            />
          )}
          <div className="flex items-end gap-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2">
            <textarea
              ref={inputRef}
              aria-label={`给 @${bot.handle} 的话`}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  void send();
                }
              }}
              rows={2}
              placeholder={running ? `补充给 @${bot.handle}，它会边做边看` : `给 @${bot.handle} 派活，Enter 发送`}
              className="flex-1 min-w-0 resize-none bg-transparent outline-none text-[13.5px] leading-relaxed placeholder:text-[var(--text-muted)]"
            />
            {running && sid && (
              <button type="button" onClick={() => void api.stopChatStream(sid)} className="h-8 px-3 win-btn text-[12.5px] cursor-pointer shrink-0">
                停止
              </button>
            )}
            <button type="button" onClick={() => void send()} disabled={!draft.trim() || sending} className="ui-btn-primary !h-8 shrink-0">
              {running ? "补充" : "派活"}
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}

/** Beside the room: the colleague's routines, installed skills, what they made, and its role. */
function BotSide({
  bot,
  routines,
  unowned,
  skills,
  made,
  onChanged,
  onEdit,
}: {
  bot: Bot;
  routines: Routine[];
  /** Routines no colleague runs yet, which can be handed to this one. */
  unowned: Routine[];
  skills: SkillPack[];
  made: Artifact[];
  onChanged: () => void;
  onEdit: () => void;
}) {
  const { openSession } = useHost();
  const [adding, setAdding] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [at, setAt] = useState("09:00");
  const [repeat, setRepeat] = useState("workdays");
  const [err, setErr] = useState("");
  useEffect(() => {
    setAdding(false);
    setErr("");
  }, [bot.id]);

  const add = () => {
    api
      .saveRoutine(null, { prompt: prompt.trim(), at: at.trim(), repeat, bot_id: bot.id })
      .then(() => {
        setPrompt("");
        setAdding(false);
        setErr("");
        onChanged();
      })
      .catch((e) => setErr(String(e)));
  };

  return (
    <aside className="w-[300px] shrink-0 min-h-0 border-l border-[var(--border-hairline)] overflow-y-auto glass-scroll px-4 py-4 space-y-6">
      <section className="space-y-2">
        <h3 className="flex items-center justify-between text-[11.5px] text-[var(--text-muted)]">
          例行任务
          <button type="button" title="给它加一个例行任务" onClick={() => setAdding((v) => !v)} className="ui-icon-btn !w-6 !h-6">
            <PlusIcon className="w-3.5 h-3.5" />
          </button>
        </h3>
        {adding && (
          <form
            className="space-y-1.5"
            onSubmit={(e) => {
              e.preventDefault();
              add();
            }}
          >
            <textarea
              autoFocus
              aria-label="每次做什么"
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              rows={2}
              placeholder="每次做什么，比如 汇总昨天的提交"
              className="ui-input !h-auto py-1.5 leading-relaxed resize-none block"
            />
            <div className="flex items-center gap-1.5">
              <input aria-label="时间" value={at} onChange={(e) => setAt(e.target.value)} placeholder="09:00" className="ui-input font-mono-num !w-[72px]" />
              <CustomSelect ariaLabel="重复" value={repeat} options={REPEAT_OPTIONS} onChange={setRepeat} className="flex-1" />
              <button type="submit" disabled={!prompt.trim()} className="ui-btn-primary">
                添加
              </button>
            </div>
            {unowned.length > 0 && (
              <CustomSelect
                ariaLabel="交给它一个现有的例行任务"
                value=""
                placeholder="或者交给它一个现有的"
                options={unowned.map((r) => ({ value: r.id, label: `${r.name} · ${r.when}` }))}
                onChange={(id) =>
                  api
                    .saveRoutine(id, { bot_id: bot.id })
                    .then(() => {
                      setAdding(false);
                      onChanged();
                    })
                    .catch((e) => setErr(String(e)))
                }
              />
            )}
            {err && <p className="text-[11px] text-[var(--danger)]">{err}</p>}
          </form>
        )}
        {routines.length === 0 && !adding ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有。加一个，它会按时自己干。</p>
        ) : (
          <ul className="space-y-0.5">
            {routines.map((r) => (
              <li key={r.id} className="group flex items-center gap-2 py-1">
                <div className="min-w-0 flex-1">
                  <div className={`text-[12.5px] truncate ${r.next_at === null ? "text-[var(--text-muted)]" : ""}`}>{r.name}</div>
                  <div className={`text-[11px] truncate ${r.last_failed ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
                    {r.when}
                    {r.next_at === null ? " · 已暂停" : ""}
                    {r.last_note ? ` · ${r.last_note}` : ""}
                  </div>
                </div>
                <button type="button" title="现在跑一次" onClick={() => api.runRoutine(r.id).then(onChanged)} className="ui-icon-btn !w-6 !h-6 opacity-0 group-hover:opacity-100">
                  <PlayIcon className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => api.setRoutineEnabled(r.id, r.next_at === null).then(onChanged)}
                  className="h-6 px-1.5 rounded text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
                >
                  {r.next_at === null ? "开启" : "暂停"}
                </button>
                <button type="button" title="删除" data-tone="danger" onClick={() => api.deleteRoutine(r.id).then(onChanged)} className="ui-icon-btn !w-6 !h-6 opacity-0 group-hover:opacity-100">
                  <TrashIcon className="w-3 h-3" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-2">
        <h3 className="flex items-center justify-between text-[11.5px] text-[var(--text-muted)]">
          已装技能
          <button type="button" title="配置技能" onClick={onEdit} className="ui-icon-btn !w-6 !h-6">
            <EditIcon className="w-3.5 h-3.5" />
          </button>
        </h3>
        {skills.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有单独安装的技能包。</p>
        ) : (
          <ul className="space-y-1">
            {skills.map((sk) => (
              <li key={sk.id} className="text-[12px]">
                <div className="text-[var(--text-primary)] truncate">{sk.name}</div>
                <div className="text-[11px] font-mono-num text-[var(--text-muted)] truncate">{sk.slug}</div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-2">
        <h3 className="text-[11.5px] text-[var(--text-muted)]">成品</h3>
        {made.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">例行任务交出来的东西会放在这里。</p>
        ) : (
          <ul className="space-y-0.5">
            {made.slice(0, 12).map((a) => (
              <li key={a.id}>
                <button
                  type="button"
                  disabled={!a.session_id}
                  onClick={() => a.session_id && openSession(a.session_id)}
                  className="w-full py-1 text-left cursor-pointer disabled:cursor-default"
                >
                  <div className="text-[12.5px] truncate hover:underline">{a.title}</div>
                  <div className="text-[11px] text-[var(--text-muted)] font-mono-num">{formatWhen(a.created_at)}</div>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-2">
        <h3 className="flex items-center justify-between text-[11.5px] text-[var(--text-muted)]">
          职责
          <button type="button" title="编辑" onClick={onEdit} className="ui-icon-btn !w-6 !h-6">
            <EditIcon className="w-3.5 h-3.5" />
          </button>
        </h3>
        <p className="text-[12.5px] leading-[1.75] text-[var(--text-secondary)] whitespace-pre-wrap">{bot.rules}</p>
        <p className="text-[11px] text-[var(--text-muted)]">{botLine(bot)}</p>
        <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
          在 Agents 模式里以 <span className="font-mono-num">@{bot.handle}</span> 开头也能点名它；回复最后一行写「@另一位 要做的事」会接着交给那位。
        </p>
      </section>
    </aside>
  );
}

function RosterRow({ active, onClick, avatar, title, meta, metaTone, time }: {
  active: boolean;
  onClick: () => void;
  avatar?: React.ReactNode;
  title: React.ReactNode;
  meta: string;
  metaTone?: "accent" | "danger";
  time?: number;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`w-full flex items-center gap-3 px-2.5 py-2 rounded-lg text-left cursor-pointer ${active ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"}`}
    >
      {avatar}
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline gap-2">
          <span className={`min-w-0 flex-1 truncate text-[13px] ${active ? "font-medium" : ""}`}>{title}</span>
          {time ? <span className="shrink-0 font-mono-num text-[10.5px] text-[var(--text-muted)]">{formatWhen(time)}</span> : null}
        </div>
        <div
          className={`text-[11.5px] truncate ${
            metaTone === "accent" ? "text-[var(--accent)]" : metaTone === "danger" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"
          }`}
        >
          {meta}
        </div>
      </div>
    </button>
  );
}

/** Bots: each colleague keeps its own conversation, works on its own, and can be watched or taken over. */
/** Opens a colleague, or a team with `team` (`id: ""` starts a new one, optionally bound to `projectId`). */
export type BotRequest = { id: string; team?: boolean; projectId?: string | null; n: number };

const selectionOf = (request: BotRequest): Selection => (request.team ? { team: request.id } : { bot: request.id });

export function BotsView({ request }: { request: BotRequest | null }) {
  const [sel, setSel] = useState<Selection | null>(() => (request ? selectionOf(request) : null));
  const [teamProjectId, setTeamProjectId] = useState<string | null>(() => request?.projectId ?? null);
  const [teamSeedBotId, setTeamSeedBotId] = useState<string | null>(null);
  const [packOpen, setPackOpen] = useState(false);
  useEffect(() => {
    if (request) {
      setSel(selectionOf(request));
      if (request.team && request.id === "") setTeamProjectId(request.projectId ?? null);
    }
  }, [request]);
  const [editing, setEditing] = useState(false);
  const [bots, setBots] = useState<Bot[]>([]);
  const [threads, setThreads] = useState<BotThread[]>([]);
  const [routines, setRoutines] = useState<Routine[]>([]);
  const [skills, setSkills] = useState<SkillPack[]>([]);
  const [made, setMade] = useState<Artifact[]>([]);
  const [pending, setPending] = useState<PendingCard[]>([]);
  const [teams, setTeams] = useState<Team[]>([]);
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [live, setLive] = useState<Record<string, Live>>({});
  const [seen, setSeen] = useState<Record<string, number>>(readSeen);
  const [panelOpen, setPanelOpen] = useState(() => (localStorage.getItem(PANEL_KEY) ?? (window.innerWidth >= 1280 ? "1" : "0")) === "1");

  const load = useCallback(() => {
    api.listBots().then(setBots).catch(() => {});
    api.listBotThreads().then(setThreads).catch(() => {});
    api.listRoutines().then(setRoutines).catch(() => {});
    api.listSkills().then(setSkills).catch(() => {});
    api.listArtifacts().then(setMade).catch(() => {});
    api.listPendingCards().then(setPending).catch(() => {});
    api.listTeams().then(setTeams).catch(() => {});
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    const unTeam = api.onTeamUpdated(() => api.listTeams().then(setTeams).catch(() => {}));
    const unLife = api.onLifeUpdated(load);
    return () => {
      unTeam.then((fn) => fn());
      unLife.then((fn) => fn());
    };
  }, [load]);

  useEffect(() => {
    api.getState().then((s) => setRunning(new Set(s.agent_running_sessions))).catch(() => {});
    const unState = api.onState((s) => setRunning(new Set(s.agent_running_sessions)));
    const unAgent = api.onAgentEvent((ev) => {
      setLive((prev) => {
        const cur = prev[ev.session_id] && !prev[ev.session_id].done ? prev[ev.session_id] : emptyLive();
        let next: Live = cur;
        if (ev.kind === "delta") {
          next = {
            ...cur,
            steps: cur.steps.includes(ev.step_id) ? cur.steps : [...cur.steps, ev.step_id],
            text: { ...cur.text, [ev.step_id]: (cur.text[ev.step_id] ?? "") + ev.text },
          };
        } else if (ev.kind === "step_text") {
          next = {
            ...cur,
            steps: cur.steps.includes(ev.step_id) ? cur.steps : [...cur.steps, ev.step_id],
            text: { ...cur.text, [ev.step_id]: ev.text },
          };
        } else if (ev.kind === "tool") {
          const idx = cur.cards.findIndex((c) => c.id === ev.card.id);
          next = { ...cur, cards: idx < 0 ? [...cur.cards, ev.card] : cur.cards.map((c, i) => (i === idx ? ev.card : c)) };
        } else if (ev.kind === "done") {
          next = { cards: [], steps: [], text: {}, done: true, error: ev.error };
        } else {
          return prev;
        }
        return { ...prev, [ev.session_id]: next };
      });
      if (ev.kind === "done") load();
    });
    return () => {
      unState.then((fn) => fn());
      unAgent.then((fn) => fn());
    };
  }, [load]);

  const threadOf = useMemo(() => new Map(threads.map((t) => [t.bot_id, t])), [threads]);
  const status = useMemo(() => {
    const out = new Map<string, BotStatus>();
    for (const b of bots) {
      const t = threadOf.get(b.id);
      const failed = routines.find((r) => r.bot_id === b.id && r.last_failed);
      out.set(b.id, statusOf(b, t, t ? live[t.session_id] : undefined, Boolean(t && running.has(t.session_id)), failed, seen[b.id] ?? 0));
    }
    return out;
  }, [bots, threadOf, routines, live, running, seen]);

  // Opens on the first colleague.
  useEffect(() => {
    if (!sel && bots.length > 0) setSel({ bot: bots[0].id });
  }, [sel, bots]);

  const bot = sel && "bot" in sel ? bots.find((b) => b.id === sel.bot) : undefined;
  const desk = sel && "desk" in sel ? sel.desk : null;
  const team = sel && "team" in sel ? sel.team : null;
  const markSeen = useCallback((id: string) => {
    setSeen((prev) => {
      const next = { ...prev, [id]: Math.floor(Date.now() / 1000) };
      localStorage.setItem(SEEN_KEY, JSON.stringify(next));
      return next;
    });
  }, []);
  // What it finished while being watched counts as seen.
  const botState = bot ? status.get(bot.id)?.state : undefined;
  useEffect(() => {
    if (bot && botState === "done") markSeen(bot.id);
  }, [bot, botState, markSeen]);

  const pick = (next: Selection) => {
    setSel(next);
    setEditing(false);
    if ("bot" in next) markSeen(next.bot);
  };
  const togglePanel = () => {
    setPanelOpen((v) => {
      localStorage.setItem(PANEL_KEY, v ? "0" : "1");
      return !v;
    });
  };

  const busy = bots.filter((b) => {
    const s = status.get(b.id)?.state;
    return s === "working" || s === "thinking";
  }).length;
  const waiting = bots.filter((b) => status.get(b.id)?.state === "waiting").length + pending.length;
  const botRoutines = bot ? routines.filter((r) => r.bot_id === bot.id) : [];
  const botSkills = bot ? skills.filter((s) => s.bot_ids.includes(bot.id)) : [];
  const botMade = bot ? made.filter((a) => a.routine_id && botRoutines.some((r) => r.id === a.routine_id)) : [];
  const deskMeta: Record<DeskId, string> = {
    inbox: pending.length ? `${pending.length} 件` : "没有",
    routines: `${routines.length} 项`,
    made: `${made.length} 件`,
    pulse: "前台应用与扫屏判断",
  };

  return (
    <div className="h-full min-h-0 flex overflow-hidden">
      <nav className="w-[288px] shrink-0 min-h-0 border-r border-[var(--border-hairline)] flex flex-col">
        <header className="h-14 shrink-0 px-4 flex items-center gap-2 border-b border-[var(--border-hairline)]">
          <div className="min-w-0 flex-1">
            <h1 className="text-[15px] font-semibold tracking-tight">Bots</h1>
            <p className="text-[11px] text-[var(--text-muted)] truncate">
              <span className="font-mono-num">{busy}</span> 个在干活 · <span className="font-mono-num">{waiting}</span> 件等你
            </p>
          </div>
          <button type="button" title="导入 / 导出模板包" onClick={() => setPackOpen(true)} className="ui-icon-btn !w-8 !h-8">
            <DownloadIcon className="w-4 h-4" />
          </button>
          <button type="button" title="新建 Bot" onClick={() => pick({ newBot: true })} className="ui-icon-btn !w-8 !h-8">
            <PlusIcon className="w-4 h-4" />
          </button>
        </header>
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-2 py-2 space-y-0.5">
          {bots.map((b) => {
            const st = status.get(b.id) ?? { state: "idle" as BotState, line: b.rules };
            return (
              <RosterRow
                key={b.id}
                active={bot?.id === b.id}
                onClick={() => pick({ bot: b.id })}
                avatar={<BotAvatar bot={b} state={st.state} size={36} title={`${BOT_STATE_LABEL[st.state]} · ${st.line}`} />}
                title={
                  <>
                    <span className="font-mono-num">{b.handle}</span>
                    <span className="ml-1.5 text-[var(--text-secondary)]">{b.name}</span>
                  </>
                }
                meta={st.line}
                metaTone={st.state === "waiting" ? "accent" : st.state === "blocked" ? "danger" : undefined}
                time={threadOf.get(b.id)?.updated_at}
              />
            );
          })}
          <div className="pt-4 pb-1 pl-2.5 pr-1 flex items-center text-[11px] text-[var(--text-muted)]">
            <span className="flex-1">群聊与团队</span>
            <button
              type="button"
              title="新建 Bot 群聊或团队任务"
              onClick={() => {
                setTeamSeedBotId(null);
                pick({ team: "" });
              }}
              className="ui-icon-btn !w-6 !h-6"
            >
              <PlusIcon className="w-3.5 h-3.5" />
            </button>
          </div>
          {teams.slice(0, 6).map((t) => (
            <RosterRow
              key={t.id}
              active={team === t.id}
              onClick={() => pick({ team: t.id })}
              title={t.goal}
              meta={TEAM_STATUS_LABEL[t.status]}
              metaTone={t.status === "failed" ? "danger" : t.status === "done" ? undefined : "accent"}
              time={t.updated_at}
            />
          ))}
          {teams.length === 0 && (
            <RosterRow active={team === ""} onClick={() => pick({ team: "" })} title="让几个 Bot 一起干" meta="总管拆任务，大家并行做" />
          )}
          <div className="pt-4 pb-1 px-2.5 text-[11px] text-[var(--text-muted)]">工作台</div>
          {DESKS.map((d) => (
            <RosterRow key={d.id} active={desk === d.id} onClick={() => pick({ desk: d.id })} title={d.label} meta={deskMeta[d.id]} />
          ))}
        </div>
      </nav>

      {sel && "newBot" in sel && (
        <main className="flex-1 min-w-0 overflow-y-auto glass-scroll px-10 py-8">
          <div className="max-w-[560px] space-y-4">
            <h2 className="text-[18px] font-semibold tracking-tight">新建 Bot</h2>
            <BotForm
              bot={NEW_BOT}
              onDone={(saved) => {
                if (!saved) {
                  setSel(null);
                  return;
                }
                api.listBots().then((list) => {
                  const added = list.find((b) => !bots.some((o) => o.id === b.id));
                  setBots(list);
                  setSel(added ? { bot: added.id } : null);
                });
              }}
            />
          </div>
        </main>
      )}

      {bot && editing && (
        <main className="flex-1 min-w-0 overflow-y-auto glass-scroll px-10 py-8">
          <div className="max-w-[560px] space-y-4">
            <h2 className="text-[18px] font-semibold tracking-tight">
              编辑 <span className="font-mono-num">@{bot.handle}</span>
            </h2>
            <BotForm
              bot={bot}
              onDone={(saved) => {
                setEditing(false);
                if (saved) load();
              }}
            />
            {!bot.builtin && (
              <button
                type="button"
                onClick={() =>
                  api.deleteBot(bot.id).then(() => {
                    setSel(null);
                    setEditing(false);
                    load();
                  })
                }
                className="h-8 px-3 rounded-md text-[12.5px] text-[var(--danger)] hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                删除这个 Bot
              </button>
            )}
          </div>
        </main>
      )}

      {bot && !editing && (
        <>
          <BotRoom
            bot={bot}
            thread={threadOf.get(bot.id)}
            live={threadOf.get(bot.id) ? live[threadOf.get(bot.id)!.session_id] : undefined}
            running={Boolean(threadOf.get(bot.id) && running.has(threadOf.get(bot.id)!.session_id))}
            status={status.get(bot.id) ?? { state: "idle", line: bot.rules }}
            panelOpen={panelOpen}
            onTogglePanel={togglePanel}
            onEdit={() => setEditing(true)}
            onStartGroup={() => {
              setTeamSeedBotId(bot.id);
              pick({ team: "" });
            }}
            onStarted={(sid) => {
              setLive((prev) => ({ ...prev, [sid]: emptyLive() }));
              setRunning((prev) => new Set(prev).add(sid));
              load();
            }}
          />
          {panelOpen && (
            <BotSide
              bot={bot}
              routines={botRoutines}
              unowned={routines.filter((r) => !r.bot_id)}
              skills={botSkills}
              made={botMade}
              onChanged={load}
              onEdit={() => setEditing(true)}
            />
          )}
        </>
      )}

      {team === "" && (
        <NewTeam
          bots={bots}
          initialProjectId={teamProjectId}
          initialBotId={teamSeedBotId}
          onStarted={(id) => {
            setTeamProjectId(null);
            setTeamSeedBotId(null);
            api.listTeams().then(setTeams).catch(() => {});
            setSel({ team: id });
          }}
        />
      )}
      {team && <TeamBoardView key={team} teamId={team} bots={bots} />}

      {desk && (
        <main className="flex-1 min-w-0 overflow-y-auto glass-scroll px-10 py-8">
          <h2 className="mb-5 text-[18px] font-semibold tracking-tight">{DESKS.find((d) => d.id === desk)?.label}</h2>
          {desk === "inbox" && (
            <div className="max-w-[720px]">
              <Inbox />
            </div>
          )}
          {desk === "routines" && (
            <div className="max-w-[640px]">
              <RoutinesView />
            </div>
          )}
          {desk === "made" && (
            <div className="max-w-[720px]">
              <ArtifactsView />
            </div>
          )}
          {desk === "pulse" && <Pulse />}
        </main>
      )}
      {packOpen && <TemplatePackDialog onClose={() => setPackOpen(false)} onImported={load} />}
    </div>
  );
}
