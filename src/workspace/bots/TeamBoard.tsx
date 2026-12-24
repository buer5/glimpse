import { useCallback, useEffect, useState } from "react";
import { BotAvatar, type BotState } from "../../shared/BotAvatar";
import { CustomSelect } from "../../shared/CustomSelect";
import { formatWhen } from "../../shared/format";
import { useHost } from "../../shared/host";
import { ArrowUpIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MarkdownView } from "../../shared/MarkdownView";
import type { Bot, Project, TeamBoard as Board, TeamTask } from "../../shared/types";
import { ConfirmDelete, MoreButton } from "../../shared/menu";
import { Fold, PanelHead } from "../../shared/panels";
import { GroupRoom } from "./GroupRoom";
import { TEAM_STATUS_LABEL, nextGoal, teamLive, teamTitle } from "./status";

const COLUMNS: { label: string; has: (t: TeamTask) => boolean }[] = [
  { label: "等人领", has: (t) => t.status === "pending" },
  { label: "在做", has: (t) => t.status === "in_progress" },
  { label: "做完了", has: (t) => t.status === "completed" || t.status === "failed" },
];

const TASK_STATE: Record<TeamTask["status"], BotState> = {
  pending: "idle",
  in_progress: "working",
  completed: "done",
  failed: "blocked",
};

/** Puts a failed task back on the board, for the same bot, another one, or whoever is free. */
function Retry({ members, onRetry }: { members: Bot[]; onRetry: (assignee: string | undefined) => Promise<void> }) {
  const [to, setTo] = useState("same");
  const [busy, setBusy] = useState(false);
  return (
    <div className="mt-2.5 flex items-center gap-1.5">
      <CustomSelect
        ariaLabel="交给谁重做"
        value={to}
        onChange={setTo}
        options={[
          { value: "same", label: "还是它来" },
          { value: "", label: "谁有空谁来" },
          ...members.map((b) => ({ value: b.id, label: `交给 ${b.handle}` })),
        ]}
        className="flex-1 min-w-0"
      />
      <button
        type="button"
        disabled={busy}
        onClick={() => {
          setBusy(true);
          void onRetry(to === "same" ? undefined : to).finally(() => setBusy(false));
        }}
        className="ui-btn"
      >
        重做
      </button>
    </div>
  );
}

function Task({
  task: t,
  bots,
  members,
  onRetry,
}: {
  task: TeamTask;
  bots: Bot[];
  members: Bot[];
  onRetry: (assignee: string | undefined) => Promise<void>;
}) {
  const { openSession } = useHost();
  const who = bots.find((b) => b.id === (t.owner ?? t.assignee));
  const failed = t.status === "failed";
  const text = t.result || (t.status === "completed" ? "" : t.description);
  const facts = [
    who ? `${who.handle}${t.owner ? "" : " 来做"}` : "谁有空谁领",
    t.status === "pending" && t.blocked_by.length > 0 && `等 ${t.blocked_by.map((n) => `#${n}`).join("、")} 做完`,
    failed && "没做成",
  ];
  const body = (
    <>
      <div className="flex gap-2">
        <span className="shrink-0 font-mono-num text-[var(--text-muted)]">{t.seq}</span>
        <span className="min-w-0 font-semibold">{t.subject}</span>
      </div>
      {text && <p className={`mt-1 text-ui line-clamp-4 ${failed ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>{text}</p>}
      <div className="mt-2 flex items-center gap-2 text-ui text-[var(--text-muted)]">
        {who && <BotAvatar bot={who} state={TASK_STATE[t.status]} size={20} frozen={t.status !== "in_progress"} />}
        <span className="min-w-0 truncate">{facts.filter(Boolean).join(" · ")}</span>
      </div>
    </>
  );
  return (
    <div className="msg-in ui-inset px-3.5 py-3">
      {t.session_id ? (
        <button type="button" title="看它是怎么做的" onClick={() => openSession(t.session_id!)} className="block w-full text-left cursor-pointer">
          {body}
        </button>
      ) : (
        body
      )}
      {failed && <Retry members={members} onRetry={onRetry} />}
    </div>
  );
}

/** Tells a team at work something more: everyone, or one of them. */
function Steer({ members, onSend }: { members: Bot[]; onSend: (text: string, to: string | null) => Promise<boolean> }) {
  const [text, setText] = useState("");
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (!text.trim() || busy) return;
        setBusy(true);
        void onSend(text.trim(), to || null).then((sent) => {
          setBusy(false);
          if (sent) setText("");
        });
      }}
      className="ui-entry mx-[20px] mb-[20px] mt-1 shrink-0"
    >
      <input aria-label="补充给团队的话" value={text} onChange={(e) => setText(e.target.value)} placeholder="做的过程中想到什么，随时补充" />
      <CustomSelect
        ariaLabel="说给谁"
        value={to}
        onChange={setTo}
        options={[{ value: "", label: "给所有人" }, ...members.map((b) => ({ value: b.id, label: `给 ${b.handle}` }))]}
        className="!w-[132px]"
      />
      <button type="submit" aria-label="发送" disabled={!text.trim() || busy} className="send-btn !ml-0">
        <ArrowUpIcon className="w-[18px] h-[18px]" />
      </button>
    </form>
  );
}

/** Gives a team that is through something more to do. It goes on from what it delivered. */
function Next({ onSend }: { onSend: (text: string) => Promise<boolean> }) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (!text.trim() || busy) return;
        setBusy(true);
        void onSend(text.trim()).then((sent) => !sent && setBusy(false));
      }}
      className="ui-entry mx-[20px] mb-[20px] mt-1 shrink-0"
    >
      <input aria-label="再给这个 Team 的活" value={text} onChange={(e) => setText(e.target.value)} placeholder="接着让这个 Team 做什么" />
      <button type="submit" aria-label="发送" disabled={!text.trim() || busy} className="send-btn !ml-0">
        <ArrowUpIcon className="w-[18px] h-[18px]" />
      </button>
    </form>
  );
}

/** Several bots together: a group, or one thing they do: what came of it, who does what, and what they told each other. */
export function TeamBoard({
  teamId,
  bots,
  onStarted,
  onDeleted,
}: {
  teamId: string;
  bots: Bot[];
  onStarted: (teamId: string) => void;
  onDeleted: () => void;
}) {
  const { openSession, setScheduleView } = useHost();
  const [board, setBoard] = useState<Board | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [kept, setKept] = useState(false);

  const load = useCallback(() => {
    api.teamBoard(teamId).then(setBoard).catch((e) => setError(String(e)));
  }, [teamId]);
  useEffect(() => {
    load();
    api.listProjects().then(setProjects).catch(() => {});
    const un = api.onTeamUpdated((id) => {
      if (id === teamId) load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [teamId, load]);

  const attempt = async (work: () => Promise<string>): Promise<boolean> => {
    setError("");
    setNotice("");
    try {
      setNotice(await work());
      load();
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    }
  };

  if (!board) {
    return <section className="ui-panel flex-1 p-6 text-[var(--text-muted)]">{error || "正在打开"}</section>;
  }
  if (board.team.kind === "chat") return <GroupRoom board={board} bots={bots} onChanged={load} onStarted={onStarted} onDeleted={onDeleted} />;
  const { team, tasks, messages } = board;
  const live = teamLive(team);
  const lead = bots.find((b) => b.id === team.lead_id);
  const members = bots.filter((b) => team.members.includes(b.id));
  const project = projects.find((p) => p.id === team.project_id);
  const done = tasks.filter((t) => t.status === "completed").length;
  const nameOf = (id: string | null) =>
    id === null ? "所有人" : id === "user" ? "你" : ` ${bots.find((b) => b.id === id)?.handle ?? "已删除的 Bot"} `;

  const failed = tasks.filter((t) => t.status === "failed").length;
  const card = (t: TeamTask) => (
    <Task
      key={t.id}
      task={t}
      bots={bots}
      members={members}
      onRetry={async (assignee) => {
        await attempt(() => api.retryTeamTask(team.id, t.id, assignee).then(() => `第 ${t.seq} 件放回去重做了`));
      }}
    />
  );
  const talk = (
    <ul className="max-w-[784px] px-row pt-1 pb-3 space-y-2">
      {messages.map((m) => (
        <li key={m.id} title={formatWhen(m.created_at)} className="flex gap-3">
          <span className="w-[132px] shrink-0 truncate text-ui leading-[1.65] text-[var(--text-muted)]">{`${nameOf(m.sender)}对${nameOf(m.recipient)}`.trim()}</span>
          <span className="min-w-0 flex-1 leading-[1.65]">{m.content}</span>
        </li>
      ))}
    </ul>
  );

  const exportSummary = () =>
    attempt(async () => {
      const title = teamTitle(team);
      const file = title.replace(/[<>:"/\\|?*\s]+/g, "-").slice(0, 32) || "team-report";
      const saved = await api.saveMarkdownExport(`${file}.md`, `# ${title}\n\n${team.summary}\n`);
      return saved ? `已导出到 ${saved}` : "";
    });

  return (
    <section aria-label={teamTitle(team)} className="ui-panel flex-1 flex flex-col">
      <PanelHead
        lead={
          lead && (
            <BotAvatar bot={lead} state={team.status === "planning" || team.status === "summarizing" ? "thinking" : live ? "working" : "idle"} size={42} />
          )
        }
        title={teamTitle(team)}
        meta={[TEAM_STATUS_LABEL[team.status], live && tasks.length > 0 && `${tasks.length} 件里做完 ${done} 件`, team.note, project?.name, formatWhen(team.created_at)]
          .filter(Boolean)
          .join(" · ")}
        tone={team.status === "failed" ? "danger" : "muted"}
      >
        {live && (
          <button type="button" onClick={() => void attempt(() => api.stopTeam(team.id).then(() => "已经停下"))} className="ui-btn">
            停下
          </button>
        )}
        {(team.summary_session || team.summary) && (
          <MoreButton
            size="md"
            items={[
              team.summary !== "" && {
                label: "存为成品",
                onPick: () => void attempt(() => api.saveTeamArtifact(team.id).then(() => "已经存为成品")).then((ok) => setKept(ok)),
              },
              team.summary !== "" && { label: "导出 Markdown", onPick: () => void exportSummary().then(() => setKept(false)) },
              team.summary_session !== null && { label: "看汇总的过程", apart: team.summary !== "", onPick: () => openSession(team.summary_session!) },
            ]}
          />
        )}
        <ConfirmDelete
          label="删除 Team"
          note="任务板和交付说明会删掉，各个 Bot 的对话和存下的成品还在"
          onConfirm={() => void api.deleteTeam(team.id).then(onDeleted, (e) => setError(String(e)))}
        />
      </PanelHead>

      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-[19px] pb-6 pt-1 space-y-7">
        {(error || notice) && (
          <p role={error ? "alert" : "status"} className={`text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>
            {error || notice}
            {kept && !error && (
              <button type="button" onClick={() => setScheduleView("made")} className="ui-link ml-2" data-tone="accent">
                去看
              </button>
            )}
          </p>
        )}
        {team.summary && (
          <section aria-label="交付" className="max-w-[760px] text-title leading-[1.75]">
            <MarkdownView content={team.summary} />
          </section>
        )}

        {tasks.length === 0 && team.status === "planning" && (
          <p className="text-[var(--text-muted)]">{lead?.handle ?? "总管"} 正在把目标拆成任务</p>
        )}
        {tasks.length > 0 &&
          (team.summary ? (
            <div className="-mx-row max-w-[784px]">
              <Fold title="谁做了什么" value={failed > 0 ? `${failed} 件没做成` : `${tasks.length} 件`} tone={failed > 0 ? "danger" : "muted"}>
                <div className="grid grid-cols-2 gap-2 px-row pt-1 pb-3 items-start">{tasks.map(card)}</div>
              </Fold>
              {messages.length > 0 && <Fold title="互相说的话" value={`${messages.length} 句`}>{talk}</Fold>}
            </div>
          ) : (
            <>
              <div className="grid grid-flow-col auto-cols-fr gap-4 items-start">
                {COLUMNS.map((col) => ({ ...col, list: tasks.filter(col.has) }))
                  .filter((col) => col.list.length > 0)
                  .map((col) => (
                    <section key={col.label} className="min-w-0 space-y-2">
                      <h2 className="font-semibold">
                        {col.label}
                        <span className="ml-2 font-normal font-mono-num text-[var(--text-muted)]">{col.list.length}</span>
                      </h2>
                      {col.list.map(card)}
                    </section>
                  ))}
              </div>
              {messages.length > 0 && (
                <div className="-mx-row">
                  <Fold title="互相说的话" value={messages[messages.length - 1].content}>
                    {talk}
                  </Fold>
                </div>
              )}
            </>
          ))}
      </div>

      {live ? (
        <Steer members={members} onSend={(text, to) => attempt(() => api.steerTeam(team.id, text, to))} />
      ) : (
        members.length > 0 && (
          <Next
            onSend={(text) =>
              api.startTeam(nextGoal(text, team), members.map((b) => b.id), team.project_id).then(
                (id) => {
                  onStarted(id);
                  return true;
                },
                (e) => {
                  setError(String(e));
                  return false;
                }
              )
            }
          />
        )
      )}
    </section>
  );
}
