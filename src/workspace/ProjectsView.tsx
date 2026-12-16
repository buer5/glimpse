import { useEffect, useState } from "react";
import { AskGlimpse } from "./AskGlimpse";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { AgentIcon, DownloadIcon, FolderIcon, PlusIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Project, SessionItem } from "../shared/types";
import { NEW_PROJECT, ProjectForm } from "../panel/tabs/ProjectSettings";
import { TemplatePackDialog } from "./TemplatePackDialog";

function ProjectSessions({ project }: { project: Project }) {
  const { openSession } = useHost();
  const [list, setList] = useState<SessionItem[]>([]);
  useEffect(() => {
    api
      .listSessions()
      .then((all) => setList(all.filter((s) => s.project === project.name)))
      .catch(() => {});
  }, [project.name, project.sessions]);
  return (
    <section className="space-y-2">
      <h2 className="text-[12px] text-[var(--text-muted)]">对话</h2>
      {list.length === 0 ? (
        <p className="text-[12px] text-[var(--text-muted)]">在对话里输入 /project {project.name} 把对话归进这个项目。</p>
      ) : (
        <ul className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
          {list.map((s) => (
            <li key={s.id}>
              <button
                type="button"
                onClick={() => openSession(s.id)}
                className="w-full flex items-center gap-3 py-2 text-left text-[12.5px] hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                <span className="flex-1 min-w-0 truncate">{s.title}</span>
                <span className="text-[11.5px] text-[var(--text-muted)] font-mono-num shrink-0">{formatWhen(s.updated_at)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Projects: the list on the left, the chosen one's settings, memory and conversations on the right. */
export function ProjectsView({
  request,
  onStartTeam,
}: {
  request: { id: string; n: number } | null;
  onStartTeam?: (projectId: string) => void;
}) {
  const [list, setList] = useState<Project[]>([]);
  const [selected, setSelected] = useState<string | null>(request?.id ?? null);
  const [packOpen, setPackOpen] = useState(false);
  useEffect(() => {
    if (request) setSelected(request.id);
  }, [request]);
  const load = () => {
    api
      .listProjects()
      .then((ps) => {
        setList(ps);
        setSelected((cur) => (cur === "" || ps.some((p) => p.id === cur) ? cur : (ps[0]?.id ?? null)));
      })
      .catch(() => {});
  };
  useEffect(load, []);
  const project = selected === "" ? NEW_PROJECT : list.find((p) => p.id === selected);

  return (
    <div className="h-full flex">
      <div className="w-[280px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col">
        <header className="h-14 shrink-0 px-4 flex items-center justify-between border-b border-[var(--border-hairline)]">
          <h1 className="text-[15px] font-semibold tracking-tight">项目</h1>
          <div className="flex items-center gap-1">
            <button type="button" title="导入 / 导出模板包" onClick={() => setPackOpen(true)} className="ui-icon-btn !w-8 !h-8">
              <DownloadIcon className="w-4 h-4" />
            </button>
            <button type="button" title="新建项目" onClick={() => setSelected("")} className="ui-icon-btn !w-8 !h-8">
              <PlusIcon className="w-4 h-4" />
            </button>
          </div>
        </header>
        <div className="flex-1 overflow-y-auto glass-scroll px-2 py-2 space-y-0.5">
          {list.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => setSelected(p.id)}
              className={`w-full flex items-center gap-3 px-2.5 py-2 rounded-lg text-left cursor-pointer ${selected === p.id ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"}`}
            >
              <span className="w-9 h-9 shrink-0 rounded-lg border border-[var(--border-hairline)] flex items-center justify-center text-[var(--text-secondary)]">
                <FolderIcon className="w-4 h-4" />
              </span>
              <span className="min-w-0 flex-1">
              <div className={`text-[13px] truncate ${selected === p.id ? "font-medium" : ""} ${p.archived ? "text-[var(--text-muted)]" : ""}`}>{p.name}</div>
              <div className="text-[11.5px] text-[var(--text-muted)] font-mono-num">
                {[`${p.sessions} 段对话`, p.archived && "已归档"].filter(Boolean).join(" · ")}
              </div>
              </span>
            </button>
          ))}
          {list.length === 0 && <p className="px-2.5 py-2 text-[12px] text-[var(--text-muted)]">还没有项目</p>}
        </div>
      </div>
      <div className="flex-1 min-w-0 overflow-y-auto glass-scroll">
        {project && (
          <div className="max-w-[760px] px-10 py-8 space-y-8">
            <header className="flex items-start justify-between gap-4">
              <div className="min-w-0 flex-1">
                <h2 className="text-[20px] font-semibold tracking-tight">{project.id ? project.name : "新建项目"}</h2>
                <p className="mt-1 text-[12.5px] text-[var(--text-muted)] truncate">
                  {project.id
                    ? [`${project.sessions} 段对话`, project.workspace ?? "没有绑定文件夹", project.archived && "已归档"].filter(Boolean).join(" · ")
                    : "说说想做什么，Glimpse 会问清楚再建好；也可以自己填"}
                </p>
              </div>
              {project.id && !project.archived && onStartTeam && (
                <button
                  type="button"
                  onClick={() => onStartTeam(project.id)}
                  className="h-8 px-3 win-btn inline-flex items-center gap-1.5 text-[12.5px] shrink-0 cursor-pointer"
                >
                  <AgentIcon className="w-3.5 h-3.5" />
                  发起团队任务
                </button>
              )}
            </header>
            {!project.id && <AskGlimpse />}
            <ProjectForm
              key={project.id || "new"}
              project={project}
              onDone={(changed) => {
                if (selected === "") setSelected(null);
                if (changed) load();
              }}
            />
            {project.id && <ProjectSessions project={project} />}
          </div>
        )}
      </div>
      {packOpen && <TemplatePackDialog onClose={() => setPackOpen(false)} onImported={load} />}
    </div>
  );
}
