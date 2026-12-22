import { useCallback, useEffect, useState } from "react";
import { BotAvatar, type BotState } from "../shared/BotAvatar";
import { CustomSelect } from "../shared/CustomSelect";
import { MarkdownView } from "../shared/MarkdownView";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { BookIcon, DownloadIcon, FolderIcon, RefreshIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Bot, Project, Team, TeamBoard, TeamTask } from "../shared/types";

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

/** Starts a team: the goal, optional bound Project, and the colleagues who take the tasks. */
export function NewTeam({
  bots,
  initialProjectId = null,
  initialKind = "group",
  initialBotId = null,
  onStarted,
}: {
  bots: Bot[];
  initialProjectId?: string | null;
  initialKind?: "group" | "team";
  initialBotId?: string | null;
  onStarted: (id: string) => void;
}) {
  const lead = bots.find((b) => b.handle.toLowerCase() === "lead") ?? bots[0];
  const [kind, setKind] = useState<"group" | "team">(initialKind);
  const [goal, setGoal] = useState("");
  const [members, setMembers] = useState<string[]>(() => {
    if (initialKind === "group") {
      return initialBotId
        ? [initialBotId, ...bots.filter((b) => b.id !== initialBotId).slice(0, 2).map((b) => b.id)]
        : bots.slice(0, 3).map((b) => b.id);
    }
    return bots.filter((b) => b.id !== lead?.id).map((b) => b.id);
  });
  const [projects, setProjects] = useState<Project[]>([]);
  const [projectId, setProjectId] = useState<string>(initialProjectId ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setProjectId(initialProjectId ?? "");
  }, [initialProjectId]);

  useEffect(() => {
    api
      .listProjects()
      .then((ps) => setProjects(ps.filter((p) => !p.archived)))
      .catch(() => {});
  }, []);

  const selectedProject = projects.find((p) => p.id === projectId);

  const start = () => {
    if (!goal.trim() || members.length === 0 || busy) return;
    setBusy(true);
    setError("");
    const payloadGoal =
      kind === "group"
        ? `[自由群聊] 请各位参与的 Bot 围绕以下话题自由讨论并互相补充，可用 @handle 互相点名回应：\n${goal.trim()}`
        : goal.trim();
    api
      .startTeam(payloadGoal, members, projectId || null)
      .then(onStarted)
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };

  const candidateBots = kind === "group" ? bots : bots.filter((b) => b.id !== lead?.id);

  return (
    <main className="flex-1 min-w-0 overflow-y-auto glass-scroll px-10 py-8">
      <div className="max-w-[640px] space-y-6">
        <header className="flex items-start justify-between gap-4">
          <div>
            <h2 className="text-[18px] font-semibold tracking-tight">
              {kind === "group" ? "新建 Bot 群聊" : "新团队任务"}
            </h2>
            <p className="mt-1 text-[12.5px] text-[var(--text-muted)]">
              {kind === "group"
                ? "像 GrokBot 一样拉多个 Bot 进同一个群聊，随时用 @handle 点名接力"
                : lead
                  ? `@${lead.handle} 把目标拆成任务卡，空闲的 Bot 领了并行去做，最后由它汇总交付`
                  : "先建一个 Bot"}
            </p>
          </div>
          <div className="ui-seg shrink-0">
            <button type="button" data-active={kind === "group"} onClick={() => setKind("group")}>
              自由群聊
            </button>
            <button type="button" data-active={kind === "team"} onClick={() => setKind("team")}>
              团队任务
            </button>
          </div>
        </header>

        <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3">
          <textarea
            aria-label={kind === "group" ? "群聊开场话题" : "团队目标"}
            value={goal}
            onChange={(e) => setGoal(e.target.value)}
            rows={4}
            autoFocus
            placeholder={
              kind === "group"
                ? "输入群聊话题或第一句话，选中的 Bot 会在群里一起讨论、互相 @ 回应"
                : "要团队完成什么？写清目标、范围和做完的标准"
            }
            className="w-full resize-none bg-transparent outline-none text-[13.5px] leading-relaxed placeholder:text-[var(--text-muted)]"
          />
        </div>

        <section className="space-y-2">
          <h3 className="text-[12px] text-[var(--text-muted)]">绑定项目（可选）</h3>
          <div className="max-w-[320px]">
            <CustomSelect
              value={projectId}
              onChange={setProjectId}
              options={[
                { value: "", label: "不绑定项目（使用默认工作区）" },
                ...projects.map((p) => ({ value: p.id, label: p.name })),
              ]}
            />
          </div>
          {selectedProject && (
            <p className="text-[11.5px] text-[var(--text-muted)]">
              团队将自动继承「{selectedProject.name}」的项目说明与项目记忆
              {selectedProject.workspace ? `，并在 ${selectedProject.workspace} 中协作` : ""}。
            </p>
          )}
        </section>

        <section className="space-y-2">
          <h3 className="text-[12px] text-[var(--text-muted)]">
            {kind === "group" ? "拉谁进群" : "谁来干活"}
          </h3>
          <div className="flex flex-wrap gap-2">
            {candidateBots.map((b) => {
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

function TaskCard({
  task,
  bots,
  teamMembers,
  onRetry,
}: {
  task: TeamTask;
  bots: Bot[];
  teamMembers: Bot[];
  onRetry: (taskId: string, assignee: string | undefined) => Promise<void>;
}) {
  const { openSession } = useHost();
  const [reassign, setReassign] = useState<string>("__keep__");
  const [retrying, setRetrying] = useState(false);

  const owner = bots.find((b) => b.id === (task.owner ?? task.assignee));
  const failed = task.status === "failed";

  const handleRetry = async () => {
    if (retrying) return;
    setRetrying(true);
    try {
      const target = reassign === "__keep__" ? undefined : reassign === "__any__" ? "" : reassign;
      await onRetry(task.id, target);
    } finally {
      setRetrying(false);
    }
  };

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

  return (
    <div className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] overflow-hidden">
      {task.session_id ? (
        <button
          type="button"
          title="打开它的对话"
          onClick={() => openSession(task.session_id!)}
          className="w-full block text-left px-3 py-2.5 hover:bg-[var(--bg-subtle)]/60 cursor-pointer"
        >
          {body}
        </button>
      ) : (
        <div className="px-3 py-2.5">{body}</div>
      )}
      {failed && (
        <div className="px-3 py-2 border-t border-[var(--border-hairline)] bg-[var(--bg-subtle)]/40 flex items-center gap-1.5">
          <div className="flex-1 min-w-0">
            <CustomSelect
              value={reassign}
              onChange={setReassign}
              options={[
                { value: "__keep__", label: "原指派" },
                { value: "__any__", label: "任意空闲 Bot" },
                ...teamMembers.map((b) => ({ value: b.id, label: `@${b.handle}` })),
              ]}
            />
          </div>
          <button
            type="button"
            disabled={retrying}
            onClick={() => void handleRetry()}
            className="h-7 px-2.5 win-btn inline-flex items-center gap-1 text-[11.5px] shrink-0 cursor-pointer disabled:opacity-50"
          >
            <RefreshIcon className={`w-3 h-3 ${retrying ? "animate-spin" : ""}`} />
            重试
          </button>
        </div>
      )}
    </div>
  );
}

/** One team: the lead's report once delivered, the task board, mid-flight steering, and messages. */
export function TeamBoardView({ teamId, bots }: { teamId: string; bots: Bot[] }) {
  const { openSession } = useHost();
  const [board, setBoard] = useState<TeamBoard | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [error, setError] = useState("");
  const [toast, setToast] = useState("");
  const [steerText, setSteerText] = useState("");
  const [steerTo, setSteerTo] = useState("");
  const [steering, setSteering] = useState(false);
  const [savingArt, setSavingArt] = useState(false);

  const flash = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 3200);
  }, []);

  const load = useCallback(() => {
    api.teamBoard(teamId).then(setBoard).catch((e) => setError(String(e)));
  }, [teamId]);

  useEffect(() => {
    setBoard(null);
    setError("");
    load();
    api.listProjects().then(setProjects).catch(() => {});
    const un = api.onTeamUpdated((id) => {
      if (id === teamId) load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [teamId, load]);

  if (!board) return <main className="flex-1 min-w-0 px-10 py-8 text-[12.5px] text-[var(--text-muted)]">{error || "…"}</main>;
  const { team, tasks, messages } = board;
  const handle = (id: string | null) => {
    if (id === null) return "所有人";
    if (id === "user") return "你";
    return `@${bots.find((b) => b.id === id)?.handle ?? "?"}`;
  };
  const done = tasks.filter((t) => t.status === "completed").length;
  const live = team.status === "planning" || team.status === "running" || team.status === "summarizing";
  const lead = bots.find((b) => b.id === team.lead_id);
  const teamMembers = bots.filter((b) => team.members.includes(b.id));
  const project = team.project_id ? projects.find((p) => p.id === team.project_id) : undefined;

  const sendSteer = async () => {
    const content = steerText.trim();
    if (!content || steering) return;
    setSteering(true);
    setError("");
    try {
      const msg = await api.steerTeam(team.id, content, steerTo || null);
      setSteerText("");
      flash(msg);
      load();
    } catch (e) {
      setError(String(e));
    } finally {
      setSteering(false);
    }
  };

  const retryTask = async (taskId: string, assignee: string | undefined) => {
    setError("");
    try {
      await api.retryTeamTask(team.id, taskId, assignee);
      flash("已重新放回任务板");
      load();
    } catch (e) {
      setError(String(e));
    }
  };

  const saveArtifact = async () => {
    if (savingArt) return;
    setSavingArt(true);
    setError("");
    try {
      await api.saveTeamArtifact(team.id);
      flash("已存为成品（可在「全部成品」中查看与编辑）");
    } catch (e) {
      setError(String(e));
    } finally {
      setSavingArt(false);
    }
  };

  const exportMarkdown = async () => {
    if (!team.summary) return;
    const safeName = team.goal.replace(/[<>:"/\\|?*]+/g, "-").slice(0, 32).trim() || "team-report";
    const content = `# 团队交付 · ${team.goal}\n\n${team.summary}\n`;
    const saved = await api.saveMarkdownExport(`${safeName}.md`, content).catch((e) => {
      setError(String(e));
      return null;
    });
    if (saved) flash(`已导出：${saved}`);
  };

  return (
    <main className="flex-1 min-w-0 flex flex-col">
      <header className="shrink-0 px-6 py-3 border-b border-[var(--border-hairline)] flex items-center gap-3">
        {lead && <BotAvatar bot={lead} state={team.status === "planning" || team.status === "summarizing" ? "thinking" : live ? "working" : "idle"} size={34} />}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 min-w-0">
            <h2 className="text-[14px] font-semibold truncate">{team.goal}</h2>
            {project && (
              <span className="shrink-0 inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)]">
                <FolderIcon className="w-3 h-3" />
                {project.name}
              </span>
            )}
          </div>
          <p className={`text-[11.5px] truncate ${team.status === "failed" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {[TEAM_STATUS_LABEL[team.status], tasks.length ? `${done}/${tasks.length} 张完成` : "", team.note, formatWhen(team.created_at)].filter(Boolean).join(" · ")}
          </p>
        </div>
        {team.summary_session && (
          <button type="button" onClick={() => openSession(team.summary_session!)} className="h-8 px-3 win-btn text-[12.5px] cursor-pointer shrink-0">
            总管的汇总对话
          </button>
        )}
        {live && (
          <button type="button" onClick={() => void api.stopTeam(team.id).then(load)} className="h-8 px-3 win-btn text-[12.5px] cursor-pointer shrink-0">
            停下
          </button>
        )}
      </header>

      {(toast || error) && (
        <div
          className={`shrink-0 px-6 py-1.5 border-b border-[var(--border-hairline)] text-[12px] ${
            error ? "text-[var(--danger)] bg-[var(--danger-soft)]" : "text-[var(--accent)] bg-[var(--accent-soft)]"
          }`}
        >
          {error || toast}
        </div>
      )}

      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-6 py-5 space-y-6">
        {team.summary && (
          <section className="max-w-[760px] space-y-3">
            <div className="flex items-center justify-between gap-2 pb-2 border-b border-[var(--border-hairline)]">
              <h3 className="text-[12.5px] font-medium text-[var(--text-secondary)]">交付说明</h3>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={savingArt}
                  onClick={() => void saveArtifact()}
                  className="h-7 px-2.5 win-btn inline-flex items-center gap-1.5 text-[11.5px] cursor-pointer disabled:opacity-50"
                >
                  <BookIcon className="w-3.5 h-3.5" />
                  存为成品
                </button>
                <button
                  type="button"
                  onClick={() => void exportMarkdown()}
                  className="h-7 px-2.5 win-btn inline-flex items-center gap-1.5 text-[11.5px] cursor-pointer"
                >
                  <DownloadIcon className="w-3.5 h-3.5" />
                  导出 Markdown
                </button>
              </div>
            </div>
            <div className="text-[13.5px] leading-[1.75]">
              <MarkdownView content={team.summary} />
            </div>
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
                    <TaskCard key={t.id} task={t} bots={bots} teamMembers={teamMembers} onRetry={retryTask} />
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

      {live && (
        <div className="shrink-0 px-6 py-3 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)]">
          <form
            className="max-w-[760px] flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              void sendSteer();
            }}
          >
            <div className="w-[128px] shrink-0">
              <CustomSelect
                value={steerTo}
                onChange={setSteerTo}
                options={[
                  { value: "", label: "给所有人" },
                  ...teamMembers.map((b) => ({ value: b.id, label: `@${b.handle}` })),
                ]}
              />
            </div>
            <input
              aria-label="向团队补充指示"
              value={steerText}
              onChange={(e) => setSteerText(e.target.value)}
              placeholder="运行中随时补充说明或纠偏，Enter 发送给正在工作的 Bot"
              className="flex-1 min-w-0 h-8 px-3 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-canvas)] outline-none text-[12.5px] focus:border-[var(--accent)] placeholder:text-[var(--text-muted)]"
            />
            <button type="submit" disabled={!steerText.trim() || steering} className="ui-btn-primary !h-8 shrink-0">
              补充
            </button>
          </form>
        </div>
      )}
    </main>
  );
}
