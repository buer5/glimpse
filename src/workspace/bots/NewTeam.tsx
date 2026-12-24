import { useEffect, useState } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { ArrowUpIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Bot, Project } from "../../shared/types";
import { Choice } from "../../shared/menu";
import { Segmented } from "../../shared/ui";

type Kind = "talk" | "split";

const isLead = (b: Bot) => b.handle.toLowerCase() === "lead";

/** Brings several bots together: in a group that keeps talking, or to work on a goal the lead splits into tasks. */
export function NewTeam({
  bots,
  projectId: startProject = null,
  onStarted,
}: {
  bots: Bot[];
  projectId?: string | null;
  onStarted: (teamId: string) => void;
}) {
  const lead = bots.find(isLead) ?? bots[0];
  const [kind, setKind] = useState<Kind>("talk");
  const [goal, setGoal] = useState("");
  const [left, setLeft] = useState<string[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [projectId, setProjectId] = useState(startProject ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.listProjects().then((list) => setProjects(list.filter((p) => !p.archived))).catch(() => {});
  }, []);

  // The lead splits and sums up the work, and takes no tasks of its own.
  const candidates = kind === "talk" ? bots : bots.filter((b) => b !== lead);
  const members = candidates.filter((b) => !left.includes(b.id));
  const project = projects.find((p) => p.id === projectId);
  const text = goal.trim();
  const ready = text !== "" && members.length > 0 && !busy;

  const start = () => {
    if (!ready) return;
    setBusy(true);
    setError("");
    (kind === "talk" ? api.openGroup : api.startTeam)(text, members.map((b) => b.id), projectId || null)
      .then(onStarted)
      .catch((e) => {
        setError(String(e));
        setBusy(false);
      });
  };

  return (
    <section aria-label="新建 Team" className="ui-panel flex-1 overflow-y-auto glass-scroll">
      <div className="mx-auto max-w-[640px] px-8 pt-[12vh] pb-8">
        <h1 className="mb-4 text-center text-display font-semibold tracking-tight">{kind === "talk" ? "拉个群一起聊" : "分工去做一件事"}</h1>
        <div className="mb-6 flex justify-center">
          <Segmented
            label="怎么配合"
            value={kind}
            options={[
              { id: "talk", label: "群聊" },
              { id: "split", label: "分工" },
            ]}
            onChange={setKind}
          />
        </div>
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
              aria-label={kind === "talk" ? "第一句话" : "要做成什么"}
              value={goal}
              onChange={(e) => setGoal(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                start();
              }}
              placeholder={kind === "talk" ? "说第一句话，群里的 Bot 会接着聊" : `写清目标和做到什么样算完，${lead.handle} 来拆开和汇总`}
            />
            <div className="col-span-2 flex items-center min-w-0">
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
