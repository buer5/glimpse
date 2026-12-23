import { useEffect, useState } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { ArrowUpIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Bot, Project } from "../../shared/types";
import { Choice } from "../../shared/menu";
import { groupChatGoal } from "./status";

type Kind = "split" | "talk";

const isLead = (b: Bot) => b.handle.toLowerCase() === "lead";

/** Starts something several bots do together: a goal the lead splits into tasks, or a topic they talk over. */
export function NewTeam({
  bots,
  projectId: startProject = null,
  botId = null,
  onStarted,
}: {
  bots: Bot[];
  projectId?: string | null;
  /** The bot this was started from. */
  botId?: string | null;
  onStarted: (teamId: string) => void;
}) {
  const lead = bots.find(isLead) ?? bots[0];
  const [kind, setKind] = useState<Kind>(botId ? "talk" : "split");
  const [goal, setGoal] = useState("");
  const [left, setLeft] = useState<string[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [projectId, setProjectId] = useState(startProject ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.listProjects().then((list) => setProjects(list.filter((p) => !p.archived))).catch(() => {});
  }, []);

  // The lead splits and sums up the work; it takes tasks of its own only in a discussion.
  const candidates = kind === "talk" ? bots : bots.filter((b) => b !== lead);
  const members = candidates.filter((b) => !left.includes(b.id));
  const project = projects.find((p) => p.id === projectId);
  const text = goal.trim();
  const ready = text !== "" && members.length > 0 && !busy;

  const start = () => {
    if (!ready) return;
    setBusy(true);
    setError("");
    api
      .startTeam(kind === "talk" ? groupChatGoal(text) : text, members.map((b) => b.id), projectId || null)
      .then(onStarted)
      .catch((e) => {
        setError(String(e));
        setBusy(false);
      });
  };

  return (
    <section aria-label="让几个 Bot 一起做" className="ui-panel flex-1 overflow-y-auto glass-scroll">
      <div className="mx-auto max-w-[640px] px-8 pt-[12vh] pb-8">
        <h1 className="mb-6 text-center text-display font-semibold tracking-tight">让几个 Bot 一起做</h1>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            start();
          }}
          data-big="true"
          className="composer"
        >
          <div className="composer-line">
            <textarea
              autoFocus
              aria-label={kind === "talk" ? "聊什么" : "要做成什么"}
              value={goal}
              onChange={(e) => setGoal(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                start();
              }}
              placeholder={kind === "talk" ? "抛一个话题，大家会互相补充、点名接着说" : "写清目标、范围，和做到什么样算完"}
            />
            <div className="col-span-2 flex items-center min-w-0">
              <Choice
                label="怎么配合"
                value={kind}
                options={[
                  { id: "split", label: "分工去做", hint: `${lead.handle} 拆开再汇总` },
                  { id: "talk", label: "一起讨论", hint: "互相补充" },
                ]}
                onChange={setKind}
              />
              <Choice
                label="在哪个项目里"
                value={projectId}
                options={[{ id: "", label: "不放进项目", hint: "用默认工作区" }, ...projects.map((p) => ({ id: p.id, label: p.name }))]}
                onChange={setProjectId}
              />
            </div>
            <div className="composer-end">
              <button type="submit" aria-label="开始" disabled={!ready} className="send-btn">
                <ArrowUpIcon className="w-[18px] h-[18px]" />
              </button>
            </div>
          </div>
        </form>
        {error && <p className="mt-2 text-ui text-[var(--danger)]">{error}</p>}
        <div role="group" aria-label="谁参加" className="mt-5 flex flex-wrap justify-center gap-1.5">
          {candidates.map((b) => {
            const on = !left.includes(b.id);
            return (
              <button
                key={b.id}
                type="button"
                title={b.name}
                aria-pressed={on}
                data-active={on}
                onClick={() => setLeft((cur) => (on ? [...cur, b.id] : cur.filter((x) => x !== b.id)))}
                className="ui-pick !h-10 !pl-2"
              >
                <BotAvatar bot={b} state="idle" size={24} frozen={!on} />
                {b.handle}
              </button>
            );
          })}
        </div>
        {project && (
          <p className="mt-5 text-center text-ui text-[var(--text-muted)]">
            会带上“{project.name}”的说明和记忆{project.workspace && `，在 ${project.workspace} 里做`}
          </p>
        )}
      </div>
    </section>
  );
}
