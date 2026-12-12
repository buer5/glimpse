import { useEffect, useState } from "react";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { PlusIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Project, SessionItem } from "../shared/types";
import { NEW_PROJECT, ProjectForm } from "../panel/tabs/ProjectSettings";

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
    <section className="space-y-1.5 px-3">
      <h2 className="text-[13px] font-medium">对话</h2>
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
export function ProjectsView() {
  const [list, setList] = useState<Project[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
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
      <div className="w-[240px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col">
        <div className="flex items-center justify-between px-4 pt-5 pb-3">
          <h1 className="text-[15px] font-semibold tracking-tight">项目</h1>
          <button type="button" title="新建项目" onClick={() => setSelected("")} className="ui-icon-btn !w-7 !h-7">
            <PlusIcon className="w-4 h-4" />
          </button>
        </div>
        <div className="flex-1 overflow-y-auto glass-scroll px-2 pb-3 space-y-0.5">
          {list.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => setSelected(p.id)}
              className={`w-full px-2.5 py-2 rounded-md text-left cursor-pointer ${selected === p.id ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"}`}
            >
              <div className={`text-[13px] truncate ${p.archived ? "text-[var(--text-muted)]" : ""}`}>{p.name}</div>
              <div className="text-[11.5px] text-[var(--text-muted)] font-mono-num">
                {[`${p.sessions} 段对话`, p.archived && "已归档"].filter(Boolean).join(" · ")}
              </div>
            </button>
          ))}
          {list.length === 0 && <p className="px-2.5 py-2 text-[12px] text-[var(--text-muted)]">还没有项目</p>}
        </div>
      </div>
      <div className="flex-1 min-w-0 overflow-y-auto glass-scroll">
        {project && (
          <div className="max-w-[720px] px-8 py-6 space-y-6">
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
    </div>
  );
}
