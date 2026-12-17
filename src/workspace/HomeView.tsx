import { useCallback, useEffect, useState, type ReactNode } from "react";
import { BotAvatar } from "../shared/BotAvatar";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { CheckIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { todayKey } from "../shared/lifeParser";
import { eventLead, useCalendarEvents } from "../shared/schedule";
import type { AgentCheckpoint, Bot, BotThread, LifeNote, PendingCard, SessionItem, Team } from "../shared/types";
import { TEAM_STATUS_LABEL } from "./TeamView";

export type HomeTarget = "chat" | "schedule" | "life" | "bots";

const WEEK = ["日", "一", "二", "三", "四", "五", "六"];

function Section({ title, more, onMore, children }: { title: string; more?: string; onMore?: () => void; children: ReactNode }) {
  return (
    <section className="min-w-0">
      <header className="h-8 flex items-center justify-between border-b border-[var(--border-hairline)]">
        <h2 className="text-[12.5px] font-medium text-[var(--text-secondary)]">{title}</h2>
        {more && onMore && (
          <button type="button" onClick={onMore} className="text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer">
            {more}
          </button>
        )}
      </header>
      <div className="pt-1">{children}</div>
    </section>
  );
}

const Empty = ({ children }: { children: ReactNode }) => <p className="py-2 text-[12.5px] text-[var(--text-muted)]">{children}</p>;

function Line({ lead, title, meta, onClick }: { lead?: ReactNode; title: ReactNode; meta?: string; onClick?: () => void }) {
  const inner = (
    <>
      {lead}
      <span className="min-w-0 flex-1 truncate text-[13px]">{title}</span>
      {meta && <span className="shrink-0 font-mono-num text-[11px] text-[var(--text-muted)]">{meta}</span>}
    </>
  );
  const cls = "w-full min-h-9 py-1.5 flex items-center gap-2.5 text-left";
  return onClick ? (
    <button type="button" onClick={onClick} className={`${cls} rounded-md -mx-1.5 px-1.5 w-[calc(100%+12px)] hover:bg-[var(--bg-subtle)] cursor-pointer`}>
      {inner}
    </button>
  ) : (
    <div className={cls}>{inner}</div>
  );
}

/** The big window's first page: today, what is open, who is working, what waits on you. */
export function HomeView({
  onGo,
  onOpenBot,
  onOpenTeam,
}: {
  onGo: (target: HomeTarget) => void;
  onOpenBot: (botId: string) => void;
  onOpenTeam: (teamId: string) => void;
}) {
  const { openSession } = useHost();
  const today = todayKey();
  const events = useCalendarEvents(today, 1);
  const [todos, setTodos] = useState<LifeNote[]>([]);
  const [bots, setBots] = useState<Bot[]>([]);
  const [threads, setThreads] = useState<BotThread[]>([]);
  const [running, setRunning] = useState<string[]>([]);
  const [pending, setPending] = useState<PendingCard[]>([]);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [teams, setTeams] = useState<Team[]>([]);
  const [checkpoints, setCheckpoints] = useState<AgentCheckpoint[]>([]);

  const load = useCallback(() => {
    api.getLifeOverview().then((o) => setTodos(o.notes)).catch(() => {});
    api.listBots().then(setBots).catch(() => {});
    api.listBotThreads().then(setThreads).catch(() => {});
    api.listPendingCards().then(setPending).catch(() => {});
    api.listSessions().then(setSessions).catch(() => {});
    api.listTeams().then(setTeams).catch(() => {});
    api.listAgentCheckpoints().then(setCheckpoints).catch(() => {});
  }, []);
  useEffect(() => {
    load();
    api.getState().then((s) => setRunning(s.agent_running_sessions)).catch(() => {});
    const subs = [
      api.onState((s) => setRunning(s.agent_running_sessions)),
      api.onLifeUpdated(load),
      api.onTeamUpdated(load),
      api.onSessionUpdated(load),
    ];
    return () => {
      subs.forEach((un) => un.then((fn) => fn()));
    };
  }, [load]);

  const open = todos
    .filter((n) => !n.done)
    .sort((a, b) => b.priority - a.priority || (a.due_date ?? "9999").localeCompare(b.due_date ?? "9999"))
    .slice(0, 6);
  const working = bots
    .map((b) => ({ bot: b, thread: threads.find((t) => t.bot_id === b.id) }))
    .filter(({ thread }) => thread && running.includes(thread.session_id));
  const liveTeams = teams.filter((t) => t.status === "planning" || t.status === "running" || t.status === "summarizing");
  const recent = [...sessions].sort((a, b) => b.updated_at - a.updated_at).slice(0, 6);
  const now = new Date();
  const hour = now.getHours();
  const greeting = hour < 6 ? "夜深了" : hour < 12 ? "早上好" : hour < 18 ? "下午好" : "晚上好";

  const toggle = (id: string) => {
    api.toggleLifeNote(id).then(setTodos).catch(() => {});
  };

  const resumeCp = (sessionId: string) => {
    api
      .resumeAgentCheckpoint(sessionId)
      .then(() => {
        load();
        openSession(sessionId);
      })
      .catch(() => {});
  };

  const dismissCp = (sessionId: string) => {
    api.dismissAgentCheckpoint(sessionId).then(load).catch(() => {});
  };

  return (
    <div className="h-full overflow-y-auto glass-scroll">
      <div className="max-w-[1040px] mx-auto px-10 py-9">
        <header className="mb-8">
          <h1 className="text-[22px] font-semibold tracking-tight">{greeting}</h1>
          <p className="mt-1 text-[12.5px] text-[var(--text-muted)] font-mono-num">
            {[
              `${now.getMonth() + 1} 月 ${now.getDate()} 日 · 周${WEEK[now.getDay()]}`,
              `${events.length} 个日程`,
              `${open.length} 件待办`,
              pending.length ? `${pending.length} 件等你确认` : "",
              checkpoints.length ? `${checkpoints.length} 个断点可续跑` : "",
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </header>

        <div className="grid grid-cols-2 gap-x-10 gap-y-8">
          {checkpoints.length > 0 && (
            <div className="col-span-2">
              <Section title="未完成任务 · 断点续跑">
                <div className="divide-y divide-[var(--border-hairline)]">
                  {checkpoints.map((cp) => {
                    const meta = [
                      cp.status === "budget_paused" ? "预算暂停" : "已中断",
                      `第 ${cp.step} 步`,
                      cp.tokens_used > 0 ? `${Math.round(cp.tokens_used / 1000)}k tok` : "",
                      cp.cost_micros > 0 ? `$${(cp.cost_micros / 1_000_000).toFixed(3)}` : "",
                      cp.worktree_branch ? cp.worktree_branch : "",
                    ]
                      .filter(Boolean)
                      .join(" · ");
                    return (
                      <div key={cp.session_id} className="py-2 flex items-center gap-3">
                        <button
                          type="button"
                          onClick={() => openSession(cp.session_id)}
                          className="min-w-0 flex-1 text-left hover:text-[var(--accent)] cursor-pointer"
                        >
                          <div className="text-[13px] truncate">{cp.session_title}</div>
                          <div className="text-[11px] font-mono-num text-[var(--text-muted)] truncate">{meta}</div>
                        </button>
                        <button
                          type="button"
                          onClick={() => resumeCp(cp.session_id)}
                          className="h-7 px-3 rounded-md bg-[var(--accent)] text-white text-[12px] font-medium hover:opacity-90 cursor-pointer"
                        >
                          接着跑
                        </button>
                        <button
                          type="button"
                          onClick={() => dismissCp(cp.session_id)}
                          className="h-7 px-2.5 rounded-md border border-[var(--border-hairline)] text-[12px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                        >
                          放弃
                        </button>
                      </div>
                    );
                  })}
                </div>
              </Section>
            </div>
          )}
          <Section title="今天的日程" more="日程" onMore={() => onGo("schedule")}>
            {events.length === 0 ? (
              <Empty>今天没有安排</Empty>
            ) : (
              events.map((e) => (
                <Line
                  key={e.id + e.start}
                  lead={<span className="w-11 shrink-0 font-mono-num text-[12px] text-[var(--text-secondary)]">{eventLead(e, today)}</span>}
                  title={e.title}
                  meta={e.location ?? undefined}
                />
              ))
            )}
          </Section>

          <Section title="待办" more="全部待办" onMore={() => onGo("life")}>
            {open.length === 0 ? (
              <Empty>没有没做完的事</Empty>
            ) : (
              open.map((n) => (
                <Line
                  key={n.id}
                  lead={
                    <button
                      type="button"
                      title="标为完成"
                      onClick={() => toggle(n.id)}
                      className="w-4 h-4 shrink-0 rounded-[4px] border border-[var(--border-strong,var(--text-muted))] flex items-center justify-center text-transparent hover:text-[var(--accent)] cursor-pointer"
                    >
                      <CheckIcon className="w-3 h-3" />
                    </button>
                  }
                  title={
                    <>
                      {n.priority > 0 && <span className="mr-1 text-[var(--danger)]">{n.priority > 1 ? "!!" : "!"}</span>}
                      {n.content}
                    </>
                  }
                  meta={[n.due_date?.slice(5), n.due_time].filter(Boolean).join(" ") || undefined}
                />
              ))
            )}
          </Section>

          <Section title="在干活" more="Bots" onMore={() => onGo("bots")}>
            {working.length === 0 && liveTeams.length === 0 ? (
              <Empty>Bot 们都闲着</Empty>
            ) : (
              <>
                {liveTeams.map((t) => (
                  <Line key={t.id} title={t.goal} meta={TEAM_STATUS_LABEL[t.status]} onClick={() => onOpenTeam(t.id)} />
                ))}
                {working.map(({ bot, thread }) => (
                  <Line
                    key={bot.id}
                    lead={<BotAvatar bot={bot} state="working" size={24} />}
                    title={
                      <>
                        <span className="font-mono-num">@{bot.handle}</span>
                        <span className="ml-2 text-[var(--text-secondary)]">{thread?.last_text}</span>
                      </>
                    }
                    onClick={() => onOpenBot(bot.id)}
                  />
                ))}
              </>
            )}
          </Section>

          <Section title="等你确认">
            {pending.length === 0 ? (
              <Empty>没有等你处理的事</Empty>
            ) : (
              pending.slice(0, 6).map((p) => (
                <Line key={p.card.id} title={p.card.summary} meta={p.session_title} onClick={() => openSession(p.session_id)} />
              ))
            )}
          </Section>

          <div className="col-span-2">
            <Section title="最近对话" more="全部对话" onMore={() => onGo("chat")}>
              {recent.length === 0 ? (
                <Empty>还没有对话</Empty>
              ) : (
                <div className="grid grid-cols-2 gap-x-10">
                  {recent.map((s) => (
                    <Line key={s.id} title={s.title} meta={formatWhen(s.updated_at)} onClick={() => openSession(s.id)} />
                  ))}
                </div>
              )}
            </Section>
          </div>
        </div>
      </div>
    </div>
  );
}
