import { useCallback, useEffect, useState, type ReactNode } from "react";
import { waitingFor } from "../shared/agent/tools";
import { itemsOn, useAgenda } from "../shared/planner/agenda";
import { dueLabel } from "../shared/planner/life";
import { BotAvatar } from "../shared/BotAvatar";
import { formatDuration, formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { ArrowUpIcon, ChevronRightIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { todayKey } from "../shared/lifeParser";
import { WEEKDAY } from "../shared/schedule";
import type { ActivityPulse, AgentCheckpoint, Bot, BotThread, PendingCard, SessionItem, Team, ToolCard } from "../shared/types";
import { Checkbox, IconButton, Pivot, Segmented } from "../shared/ui";
import { TEAM_STATUS_LABEL, teamLive, teamTitle } from "./bots/status";
import { useAsked, useRunning } from "./chat/live";
import { DayTimeline, wholeDay } from "./home/DayTimeline";
import { MoreButton } from "../shared/menu";
import { Page } from "./shell/Page";
import type { PageId } from "./shell/routes";

const SHOWN = 6;

const MODES = [
  { id: "chat", label: "对话" },
  { id: "agent", label: "Agents" },
] as const;

/** One line to start from. Whether it is a question or a task comes up once there is something to send. */
function Ask() {
  const { chatAbout, runAgentTask } = useHost();
  const [text, setText] = useState("");
  const [mode, setMode] = useState<"chat" | "agent">("chat");
  const task = text.trim();
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (!task) return;
        if (mode === "chat") chatAbout(task, true);
        else runAgentTask(task, "");
      }}
      className="ui-entry"
    >
      <input
        autoFocus
        aria-label="问一句，或者交代一件事"
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder="问一句，或者交代一件事"
        className="text-title"
      />
      {task && <Segmented label="交给谁" value={mode} options={MODES} onChange={setMode} />}
      <button type="submit" aria-label="发送" disabled={!task} className="send-btn shrink-0">
        <ArrowUpIcon className="w-[18px] h-[18px]" />
      </button>
    </form>
  );
}

interface Asking {
  card: ToolCard;
  /** Who asks: a Bot, or the conversation it comes up in. */
  from: string;
  open: () => void;
}

/** What cannot go on without you: agents and changes that wait for a word, and tasks a restart or a budget stopped. */
function Waiting({ asks, checkpoints, onChanged }: { asks: Asking[]; checkpoints: AgentCheckpoint[]; onChanged: () => void }) {
  const { openSession } = useHost();
  const [all, setAll] = useState(false);
  const rows = [
    ...asks.map(({ card, from, open }) => ({
      key: card.id,
      open,
      title: card.summary,
      meta: `${waitingFor(card)} · ${from}`,
      action: (
        <button type="button" onClick={open} className="ui-btn ui-btn-sm">
          去看看
        </button>
      ),
    })),
    ...checkpoints.map((cp) => ({
      key: cp.session_id,
      open: () => openSession(cp.session_id),
      title: cp.session_title,
      meta: [
        cp.status === "budget_paused" ? "到了预算上限" : "上次没做完",
        cp.step > 0 && `做到第 ${cp.step} 步`,
        cp.cost_micros > 0 && `花了 $${(cp.cost_micros / 1_000_000).toFixed(3)}`,
      ]
        .filter(Boolean)
        .join(" · "),
      action: (
        <>
          <button
            type="button"
            onClick={() =>
              void api
                .resumeAgentCheckpoint(cp.session_id)
                .then(() => openSession(cp.session_id))
                .catch(() => {})
            }
            className="ui-btn ui-btn-sm"
          >
            接着做
          </button>
          <MoreButton items={[{ label: "放弃这个任务", tone: "danger", onPick: () => void api.dismissAgentCheckpoint(cp.session_id).then(onChanged).catch(() => {}) }]} />
        </>
      ),
    })),
  ];
  if (rows.length === 0) return null;
  const more = rows.length - 2;
  return (
    <section aria-label="等你处理" className="ui-panel ui-panel-rows">
      {(all ? rows : rows.slice(0, 2)).map((r) => (
        <div key={r.key} data-row className="ui-line ui-list-item relative flex items-center gap-1">
          <button
            type="button"
            onClick={r.open}
            className="min-w-0 flex-1 flex items-baseline gap-3 text-left cursor-pointer after:absolute after:inset-0"
          >
            <span className="min-w-0 truncate font-semibold">{r.title}</span>
            <span className="min-w-0 shrink-[4] truncate text-ui text-[var(--text-muted)]">{r.meta}</span>
          </button>
          <span className="relative z-[1] -my-1 -mr-1 flex items-center gap-0.5">{r.action}</span>
        </div>
      ))}
      {more > 0 && (
        <button type="button" onClick={() => setAll((v) => !v)} className="ui-link px-row py-1.5 text-ui">
          {all ? "收起" : `还有 ${more} 件等你处理`}
        </button>
      )}
    </section>
  );
}

/** The heading of a part of the page. It opens the page that part is from. */
function Heading({ title, count, onOpen, children }: { title: string; count?: number; onOpen: () => void; children?: ReactNode }) {
  return (
    <header className="flex items-center min-h-[34px] pb-1">
      <h2 className="shrink-0">
        <button type="button" onClick={onOpen} className="head-link">
          {title}
          {count !== undefined && <span className="font-mono-num font-normal text-[var(--text-muted)]">{count}</span>}
          <ChevronRightIcon />
        </button>
      </h2>
      {children}
    </header>
  );
}

/** The big window's first page: a line to start from, what waits for you, today, what is open, and one more list of
 *  your choice beside it. */
export function HomeView({
  onGo,
  onOpenBot,
  onOpenTeam,
}: {
  onGo: (page: PageId) => void;
  onOpenBot: (botId: string) => void;
  onOpenTeam: (teamId: string) => void;
}) {
  const { openSession } = useHost();
  const today = todayKey();
  const agenda = useAgenda(today, 1);
  const [bots, setBots] = useState<Bot[]>([]);
  const [threads, setThreads] = useState<BotThread[]>([]);
  const running = useRunning();
  const asked = useAsked();
  const [pending, setPending] = useState<PendingCard[]>([]);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [teams, setTeams] = useState<Team[]>([]);
  const [checkpoints, setCheckpoints] = useState<AgentCheckpoint[]>([]);
  const [pulse, setPulse] = useState<ActivityPulse | null>(null);
  const [picked, setPicked] = useState<"chats" | "bots" | "apps" | null>(null);

  const load = useCallback(() => {
    api.listBots().then(setBots).catch(() => {});
    api.listBotThreads().then(setThreads).catch(() => {});
    api.listPendingCards().then(setPending).catch(() => {});
    api.listSessions().then(setSessions).catch(() => {});
    api.listTeams().then(setTeams).catch(() => {});
    api.listAgentCheckpoints().then(setCheckpoints).catch(() => {});
    const midnight = new Date().setHours(0, 0, 0, 0);
    api.activityPulse(Math.floor(midnight / 1000), Math.floor(Date.now() / 1000)).then(setPulse).catch(() => {});
  }, []);
  useEffect(() => {
    load();
    const subs = [
      api.onLifeUpdated(load),
      api.onTeamUpdated(load),
      api.onSessionUpdated(load),
    ];
    return () => {
      subs.forEach((un) => un.then((fn) => fn()));
    };
  }, [load]);

  const todos = agenda.notes
    .filter((n) => !n.done)
    .sort((a, b) => b.priority - a.priority || (a.due_date ?? "9999").localeCompare(b.due_date ?? "9999"));
  const recent = [...sessions].sort((a, b) => b.updated_at - a.updated_at).slice(0, SHOWN);
  const liveTeams = teams.filter(teamLive);
  const crew = bots
    .map((bot) => {
      const thread = threads.find((t) => t.bot_id === bot.id);
      return { bot, thread, working: thread !== undefined && running.has(thread.session_id), ask: thread && asked[thread.session_id] };
    })
    .sort((a, b) => Number(b.working) - Number(a.working));

  const now = new Date();
  const hour = now.getHours();
  const greeting = hour < 6 ? "夜深了" : hour < 12 ? "早上好" : hour < 18 ? "下午好" : "晚上好";
  const whole = wholeDay(agenda, today);
  const planned = itemsOn(agenda, today).length > whole.length;

  const apps = pulse?.apps.slice(0, 5) ?? [];
  const lists = [
    { id: "chats" as const, label: "最近对话", page: "chat" as const },
    { id: "bots" as const, label: "Bots", page: "bots" as const },
    ...(apps.length > 0 ? [{ id: "apps" as const, label: "用过的程序", page: null }] : []),
  ];
  // Whoever is at work comes first, until you look at something else.
  const busy = liveTeams.length > 0 || crew.some((c) => c.working);
  const list = picked ?? (busy ? "bots" : "chats");
  const source = lists.find((l) => l.id === list)?.page;

  return (
    <Page width={1120}>
      <header className="px-4 pt-6 pb-5 flex items-baseline gap-3">
        <h1 className="text-display font-semibold tracking-tight">{greeting}</h1>
        <span className="text-[var(--text-muted)]">
          {now.getMonth() + 1} 月 {now.getDate()} 日，周{WEEKDAY[now.getDay()]}
        </span>
      </header>

      <div className="space-y-3">
        <Ask />
        <Waiting
          asks={[
            ...Object.entries(asked).map(([sid, card]) => {
              const bot = crew.find((c) => c.thread?.session_id === sid)?.bot;
              return bot
                ? { card, from: bot.handle, open: () => onOpenBot(bot.id) }
                : { card, from: sessions.find((s) => s.id === sid)?.title ?? "对话", open: () => openSession(sid) };
            }),
            ...pending.map((p) => ({ card: p.card, from: p.session_title, open: () => openSession(p.session_id) })),
          ]}
          checkpoints={checkpoints}
          onChanged={load}
        />
      </div>

      <section className="px-4 pt-7">
        <Heading title="今天" onOpen={() => onGo("calendar")}>
          <span className="min-w-0 flex-1 truncate pl-3 text-ui text-[var(--text-muted)]">{planned || whole.length > 0 ? whole.join("、") : "没有安排"}</span>
        </Heading>
        {planned && <DayTimeline agenda={agenda} day={today} />}
      </section>

      <div className="px-1 pt-7 grid grid-cols-2 gap-x-10 items-start">
        <section>
          <div className="px-row">
            <Heading title="待办" count={todos.length > SHOWN ? todos.length : undefined} onOpen={() => onGo("todo")} />
          </div>
          {todos.length === 0 && <p className="px-row py-2 text-[var(--text-muted)]">没有要做的事</p>}
          {todos.slice(0, SHOWN).map((n) => {
            const due = n.due_date ? dueLabel(n.due_date, n.due_time) : null;
            return (
              <div key={n.id} className="ui-line flex items-center gap-3">
                <Checkbox checked={false} label={`完成：${n.content}`} onChange={() => agenda.finishTodo(n.id)} />
                <span className="min-w-0 flex-1 truncate">{n.content}</span>
                <span className={`shrink-0 text-ui ${due?.overdue ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
                  {[n.priority === 2 ? "紧急" : n.priority === 1 ? "重要" : null, due?.text].filter(Boolean).join(" · ")}
                </span>
              </div>
            );
          })}
        </section>

        <section>
          <header className="pl-1 pr-1.5 pb-1 flex items-center justify-between">
            <Pivot label="看什么" items={lists} active={list} onChange={setPicked} />
            {source ? (
              <IconButton label={list === "bots" ? "去 Bots，派个活" : "全部对话"} size="sm" onClick={() => onGo(source)}>
                <ChevronRightIcon />
              </IconButton>
            ) : (
              <span className="pr-1.5 text-ui text-[var(--text-muted)]">{pulse && formatDuration(pulse.active_secs)}</span>
            )}
          </header>
          {list === "chats" && (
            <>
              {recent.length === 0 && <p className="px-row py-2 text-[var(--text-muted)]">还没有对话</p>}
              {recent.map((s) => (
                <button key={s.id} type="button" onClick={() => openSession(s.id)} className="ui-line w-full flex items-center gap-3 text-left cursor-pointer">
                  <span className="min-w-0 flex-1 truncate">{s.title}</span>
                  <span className="shrink-0 text-ui text-[var(--text-muted)]">{formatWhen(s.updated_at)}</span>
                </button>
              ))}
            </>
          )}
          {list === "bots" && (
            <>
              {bots.length === 0 && <p className="px-row py-2 text-[var(--text-muted)]">还没有 Bot</p>}
              {liveTeams.map((t) => (
                <button key={t.id} type="button" onClick={() => onOpenTeam(t.id)} className="ui-line w-full flex items-center gap-3 text-left cursor-pointer">
                  <span className="min-w-0 flex-1 truncate">{teamTitle(t)}</span>
                  <span className="shrink-0 text-ui text-[var(--accent-text)]">{TEAM_STATUS_LABEL[t.status]}</span>
                </button>
              ))}
              {crew.slice(0, SHOWN).map(({ bot, thread, working, ask }) => (
                <button key={bot.id} type="button" onClick={() => onOpenBot(bot.id)} className="ui-line !py-1.5 w-full flex items-center gap-3 text-left cursor-pointer">
                  <BotAvatar bot={bot} state={ask ? "waiting" : working ? "working" : "idle"} size={28} />
                  <span className="min-w-0 flex-1 truncate">
                    <span className="font-semibold">{bot.handle}</span>
                    <span className="ml-2 text-[var(--text-muted)]">{(working && thread?.last_text) || bot.name}</span>
                  </span>
                  {working && <span className="shrink-0 text-ui text-[var(--accent-text)]">{ask ? waitingFor(ask) : "在做"}</span>}
                </button>
              ))}
            </>
          )}
          {list === "apps" &&
            apps.map((a) => (
              <div key={a.app} className="ui-line grid grid-cols-[minmax(0,1fr)_120px_92px] items-center gap-3">
                <span className="truncate">{a.app.replace(/\.exe$/i, "")}</span>
                <span className="ui-meter">
                  <span style={{ width: `${(a.secs / apps[0].secs) * 100}%` }} />
                </span>
                <span className="text-right text-ui text-[var(--text-muted)]">{formatDuration(a.secs)}</span>
              </div>
            ))}
        </section>
      </div>
    </Page>
  );
}
