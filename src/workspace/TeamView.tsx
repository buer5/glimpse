import { useCallback, useEffect, useState } from "react";
import { BotAvatar, type BotState } from "../shared/BotAvatar";
import { MarkdownView } from "../shared/MarkdownView";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { api } from "../shared/ipc";
import type { Bot, Team, TeamBoard, TeamTask } from "../shared/types";

export const TEAM_STATUS_LABEL: Record<Team["status"], string> = {
  planning: "总管在拆任务",
  running: "进行中",
  summarizing: "总管在汇总",
  done: "已交付",
  stopped: "已停下",
  failed: "没能完成",
};

const COLUMNS: { id: string; label: string; has: (t: TeamTask) => boolean }[] = [
  { id: "pending", label: "待领取", has: (t) => t.status === "pending" },
  { id: "in_progress", label: "进行中", has: (t) => t.status === "in_progress" },
  { id: "done", label: "完成", has: (t) => t.status === "completed" || t.status === "failed" },
];

const TASK_STATE: Record<TeamTask["status"], BotState> = {
  pending: "idle",
  in_progress: "working",
  completed: "done",
  failed: "blocked",
};

/** Starts a team: the goal, and the colleagues who take the tasks. */
export function NewTeam({ bots, onStarted }: { bots: Bot[]; onStarted: (id: string) => void }) {
  const lead = bots.find((b) => b.handle.toLowerCase() === "lead") ?? bots[0];
  const [goal, setGoal] = useState("");
  const [members, setMembers] = useState<string[]>(() => bots.filter((b) => b.id !== lead?.id).map((b) => b.id));
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const start = () => {
    if (!goal.trim() || members.length === 0 || busy) return;
    setBusy(true);
    setError("");
    api
      .startTeam(goal.trim(), members)
      .then(onStarted)
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <main className="flex-1 min-w-0 overflow-y-auto glass-scroll px-10 py-8">
      <div className="max-w-[640px] space-y-6">
        <header>
          <h2 className="text-[18px] font-semibold tracking-tight">新团队任务</h2>
          <p className="mt-1 text-[12.5px] text-[var(--text-muted)]">
            {lead ? `@${lead.handle} 把目标拆成任务卡，空闲的 Bot 领了并行去做，最后由它汇总交付` : "先建一个 Bot"}
          </p>
        </header>
        <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3">
          <textarea
            aria-label="团队目标"
            value={goal}
            onChange={(e) => setGoal(e.target.value)}
            rows={4}
            autoFocus
            placeholder="要团队完成什么？写清目标、范围和做完的标准"
            className="w-full resize-none bg-transparent outline-none text-[13.5px] leading-relaxed placeholder:text-[var(--text-muted)]"
          />
        </div>
        <section className="space-y-2">
          <h3 className="text-[12px] text-[var(--text-muted)]">谁来干活</h3>
          <div className="flex flex-wrap gap-2">
            {bots
              .filter((b) => b.id !== lead?.id)
              .map((b) => {
                const on = members.includes(b.id);
                return (
                  <button
                    key={b.id}
                    type="button"
                    aria-pressed={on}
                    onClick={() => setMembers((m) => (on ? m.filter((x) => x !== b.id) : [...m, b.id]))}
                    className={`h-10 pl-1.5 pr-3 flex items-center gap-2 rounded-full border text-[12.5px] cursor-pointer ${
                      on ? "border-[var(--accent)] text-[var(--text-primary)]" : "border-[var(--border-hairline)] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    <BotAvatar bot={b} state="idle" size={26} frozen={!on} />
                    <span className="font-mono-num">@{b.handle}</span>
                    <span className="text-[var(--text-muted)]">{b.name}</span>
                  </button>
                );
              })}
          </div>
        </section>
        <div className="flex items-center gap-3">
          <button type="button" onClick={start} disabled={!goal.trim() || members.length === 0 || busy} className="ui-btn-primary !h-9">
            开始
          </button>
          {error && <span className="text-[12px] text-[var(--danger)]">{error}</span>}
        </div>
      </div>
    </main>
  );
}

function TaskCard({ task, bots }: { task: TeamTask; bots: Bot[] }) {
  const { openSession } = useHost();
  const owner = bots.find((b) => b.id === (task.owner ?? task.assignee));
  const failed = task.status === "failed";
  const body = (
    <>
      <div className="flex items-start gap-2">
        <span className="shrink-0 font-mono-num text-[11px] text-[var(--text-muted)] pt-0.5">#{task.seq}</span>
        <span className="min-w-0 flex-1 text-[13px] leading-snug font-medium">{task.subject}</span>
      </div>
      {task.description && task.status !== "completed" && (
        <p className="mt-1 text-[12px] leading-relaxed text-[var(--text-secondary)] line-clamp-3">{task.description}</p>
      )}
      {task.result && (
        <p className={`mt-1 text-[12px] leading-relaxed line-clamp-4 ${failed ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>{task.result}</p>
      )}
      <div className="mt-2 flex items-center gap-1.5 text-[11.5px] text-[var(--text-muted)]">
        {owner && <BotAvatar bot={owner} state={TASK_STATE[task.status]} size={20} frozen={task.status !== "in_progress"} />}
        <span className="min-w-0 truncate">
          {[
            owner ? `@${owner.handle}${task.owner ? "" : " 专属"}` : "谁有空谁领",
            task.blocked_by.length > 0 && task.status === "pending" ? `等 ${task.blocked_by.map((b) => `#${b}`).join(" ")}` : "",
            failed ? "没完成" : "",
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
    </>
  );
  const cls = "w-full block text-left px-3 py-2.5 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)]";
  return task.session_id ? (
    <button type="button" title="打开它的对话" onClick={() => openSession(task.session_id!)} className={`${cls} hover:border-[var(--text-muted)] cursor-pointer`}>
      {body}
    </button>
  ) : (
    <div className={cls}>{body}</div>
  );
}

/** One team: the lead's report once delivered, the task board, and the messages between Bots. */
export function TeamBoardView({ teamId, bots }: { teamId: string; bots: Bot[] }) {
  const { openSession } = useHost();
  const [board, setBoard] = useState<TeamBoard | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(() => {
    api.teamBoard(teamId).then(setBoard).catch((e) => setError(String(e)));
  }, [teamId]);
  useEffect(() => {
    setBoard(null);
    load();
    const un = api.onTeamUpdated((id) => {
      if (id === teamId) load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [teamId, load]);

  if (!board) return <main className="flex-1 min-w-0 px-10 py-8 text-[12.5px] text-[var(--text-muted)]">{error || "…"}</main>;
  const { team, tasks, messages } = board;
  const handle = (id: string | null) => (id === null ? "所有人" : `@${bots.find((b) => b.id === id)?.handle ?? "?"}`);
  const done = tasks.filter((t) => t.status === "completed").length;
  const live = team.status === "planning" || team.status === "running" || team.status === "summarizing";
  const lead = bots.find((b) => b.id === team.lead_id);

  return (
    <main className="flex-1 min-w-0 flex flex-col">
      <header className="shrink-0 px-6 py-3 border-b border-[var(--border-hairline)] flex items-center gap-3">
        {lead && <BotAvatar bot={lead} state={team.status === "planning" || team.status === "summarizing" ? "thinking" : live ? "working" : "idle"} size={34} />}
        <div className="min-w-0 flex-1">
          <h2 className="text-[14px] font-semibold truncate">{team.goal}</h2>
          <p className={`text-[11.5px] truncate ${team.status === "failed" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {[TEAM_STATUS_LABEL[team.status], tasks.length ? `${done}/${tasks.length} 张完成` : "", team.note, formatWhen(team.created_at)].filter(Boolean).join(" · ")}
          </p>
        </div>
        {team.summary_session && (
          <button type="button" onClick={() => openSession(team.summary_session!)} className="h-8 px-3 win-btn text-[12.5px] cursor-pointer">
            总管的汇总对话
          </button>
        )}
        {live && (
          <button type="button" onClick={() => void api.stopTeam(team.id).then(load)} className="h-8 px-3 win-btn text-[12.5px] cursor-pointer">
            停下
          </button>
        )}
      </header>
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-6 py-5 space-y-6">
        {team.summary && (
          <section className="max-w-[760px] text-[13.5px] leading-[1.75]">
            <MarkdownView content={team.summary} />
          </section>
        )}
        {tasks.length === 0 && team.status === "planning" && <p className="text-[12.5px] text-[var(--text-muted)]">@{lead?.handle} 正在把目标拆成任务卡…</p>}
        {tasks.length > 0 && (
          <div className="grid grid-cols-3 gap-4 items-start">
            {COLUMNS.map((col) => {
              const list = tasks.filter(col.has);
              return (
                <section key={col.id} className="min-w-0 space-y-2">
                  <h3 className="px-0.5 text-[12px] text-[var(--text-muted)]">
                    {col.label} <span className="font-mono-num">{list.length}</span>
                  </h3>
                  {list.map((t) => (
                    <TaskCard key={t.id} task={t} bots={bots} />
                  ))}
                </section>
              );
            })}
          </div>
        )}
        {messages.length > 0 && (
          <section className="max-w-[760px] space-y-2">
            <h3 className="text-[12px] text-[var(--text-muted)]">留言</h3>
            <ul className="space-y-1.5">
              {messages.map((m) => (
                <li key={m.id} className="text-[12.5px] leading-relaxed">
                  <span className="font-mono-num text-[var(--text-secondary)]">
                    {handle(m.sender)} → {handle(m.recipient)}
                  </span>
                  <span className="ml-2">{m.content}</span>
                  <span className="ml-2 font-mono-num text-[10.5px] text-[var(--text-muted)]">{formatWhen(m.created_at)}</span>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </main>
  );
}
