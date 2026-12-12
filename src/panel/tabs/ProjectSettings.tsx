import { useEffect, useState } from "react";
import { EditIcon, FolderOpenIcon, PlusIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Project, ProjectMemory } from "../../shared/types";
import { Group, Switch } from "./settingsUi";

export const NEW_PROJECT: Project = {
  id: "",
  name: "",
  workspace: null,
  instructions: "",
  inherit_memory: true,
  archived: false,
  created_at: 0,
  sessions: 0,
};

function ProjectMemories({ projectId }: { projectId: string }) {
  const [list, setList] = useState<ProjectMemory[]>([]);
  const [draft, setDraft] = useState("");
  const [err, setErr] = useState("");
  const load = () => {
    api.listProjectMemories(projectId).then(setList).catch((e) => setErr(String(e)));
  };
  useEffect(load, [projectId]);
  const add = () => {
    if (!draft.trim()) return;
    api
      .addProjectMemory(projectId, draft)
      .then(() => {
        setDraft("");
        load();
      })
      .catch((e) => setErr(String(e)));
  };
  return (
    <div className="space-y-1">
      <span className="ui-label">项目记忆 · 这个项目里的对话和 Agent 记下的事只留在项目里</span>
      {list.map((m) => (
        <div key={m.id} className="ui-list-item flex items-start gap-1.5 text-[12px] leading-relaxed">
          <span className="min-w-0 flex-1 text-[var(--text-primary)]">{m.content}</span>
          <button
            type="button"
            title="删除"
            data-tone="danger"
            onClick={() => api.forgetProjectMemory(m.id).then(load).catch((e) => setErr(String(e)))}
            className="ui-list-actions ui-icon-btn !w-5 !h-5 shrink-0"
          >
            <TrashIcon className="w-3 h-3" />
          </button>
        </div>
      ))}
      <div className="flex items-center gap-1.5">
        <input
          aria-label="新的项目记忆"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.nativeEvent.isComposing) {
              e.preventDefault();
              add();
            }
          }}
          placeholder="补一条，比如：接口统一写在 ipc.ts"
          className="ui-input flex-1 min-w-0"
        />
        <button type="button" title="添加" onClick={add} disabled={!draft.trim()} className="ui-icon-btn !w-7 !h-7 disabled:opacity-40">
          <PlusIcon className="w-3.5 h-3.5" />
        </button>
      </div>
      {err && <p className="text-[11px] text-[var(--danger)]">{err}</p>}
    </div>
  );
}

export function ProjectForm({ project, onDone }: { project: Project; onDone: (changed: boolean) => void }) {
  const [draft, setDraft] = useState(project);
  const [deleting, setDeleting] = useState(false);
  const [err, setErr] = useState("");
  const set = (patch: Partial<Project>) => setDraft((d) => ({ ...d, ...patch }));
  const act = (op: Promise<unknown>) =>
    op.then(() => onDone(true)).catch((e) => setErr(String(e)));

  return (
    <div className="ui-block space-y-2">
      <form
        className="space-y-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          act(
            api.saveProject({
              id: draft.id || null,
              name: draft.name,
              workspace: draft.workspace,
              instructions: draft.instructions,
              inherit_memory: draft.inherit_memory,
            })
          );
        }}
      >
        <input
          autoFocus
          aria-label="项目名"
          value={draft.name}
          onChange={(e) => set({ name: e.target.value })}
          placeholder="项目名"
          className="ui-input w-full"
        />
        <div className="flex items-center gap-1.5">
          <input
            aria-label="项目文件夹"
            value={draft.workspace ?? ""}
            onChange={(e) => set({ workspace: e.target.value || null })}
            placeholder="Agent 在这个项目里的工作文件夹（可选）"
            className="ui-input flex-1 min-w-0 font-mono-num"
          />
          <button
            type="button"
            title="选择文件夹"
            onClick={() =>
              api
                .pickFolder("选择项目文件夹", draft.workspace ?? undefined)
                .then((picked) => picked && set({ workspace: picked }))
                .catch((e) => setErr(String(e)))
            }
            className="ui-icon-btn !w-7 !h-7"
          >
            <FolderOpenIcon className="w-4 h-4" />
          </button>
        </div>
        <textarea
          aria-label="项目说明"
          value={draft.instructions}
          onChange={(e) => set({ instructions: e.target.value })}
          rows={3}
          placeholder="每次都要遵守的说明：目标、约定、风格"
          className="ui-input !h-auto py-1.5 leading-relaxed resize-none block"
        />
        <div className="flex items-center gap-2 text-[12px] text-[var(--text-secondary)]">
          <Switch checked={draft.inherit_memory} label="用上个人记忆" onChange={(v) => set({ inherit_memory: v })} />
          <span className="flex-1">用上个人记忆本</span>
        </div>
        <div className="flex items-center justify-end gap-1.5">
          <span className="flex-1 min-w-0 text-[11px] text-[var(--danger)]">{err}</span>
          <button type="button" onClick={() => onDone(false)} className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            取消
          </button>
          <button type="submit" disabled={!draft.name.trim()} className="ui-btn-primary">
            保存
          </button>
        </div>
      </form>
      {project.id && (
        <>
          <ProjectMemories projectId={project.id} />
          <div className="flex items-center gap-3 text-[11.5px]">
            <button
              type="button"
              onClick={() => act(api.setProjectArchived(project.id, !project.archived))}
              className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              {project.archived ? "取消归档" : "归档"}
            </button>
            {deleting ? (
              <>
                <button type="button" onClick={() => act(api.deleteProject(project.id))} className="text-[var(--danger)] hover:underline cursor-pointer">
                  确认删除（对话保留）
                </button>
                <button type="button" onClick={() => setDeleting(false)} className="text-[var(--text-secondary)] cursor-pointer">
                  不删
                </button>
              </>
            ) : (
              <button type="button" onClick={() => setDeleting(true)} className="text-[var(--danger)] hover:underline cursor-pointer">
                删除项目
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
}

/** Projects: conversations grouped with their own folder, instructions and memory. */
export function ProjectsGroup() {
  const [list, setList] = useState<Project[]>([]);
  const [editing, setEditing] = useState<string | null>(null);
  const load = () => {
    api.listProjects().then(setList).catch(() => {});
  };
  useEffect(load, []);
  const done = (changed: boolean) => {
    setEditing(null);
    if (changed) load();
  };
  return (
    <Group
      title="项目"
      aside={
        <button type="button" title="新建项目" onClick={() => setEditing("")} className="ui-icon-btn !w-6 !h-6">
          <PlusIcon className="w-3.5 h-3.5" />
        </button>
      }
    >
      <div className="ui-block !pb-1">
        <span className="ui-label">在对话里输入 /project 项目名 把这段对话归进项目。项目里的对话共用项目说明和项目记忆，Agent 在项目文件夹里工作。</span>
      </div>
      {editing === "" && <ProjectForm project={NEW_PROJECT} onDone={done} />}
      {list.map((p) =>
        editing === p.id ? (
          <ProjectForm key={p.id} project={p} onDone={done} />
        ) : (
          <div key={p.id} className="ui-row ui-list-item">
            <div className="min-w-0">
              <div className={`ui-row-title ${p.archived ? "text-[var(--text-muted)]" : ""}`}>{p.name}</div>
              <div className="ui-row-desc truncate font-mono-num">
                {[`${p.sessions} 段对话`, p.archived && "已归档", !p.inherit_memory && "不用个人记忆", p.workspace].filter(Boolean).join(" · ")}
              </div>
            </div>
            <div className="ui-list-actions flex items-center shrink-0">
              <button type="button" title="编辑" onClick={() => setEditing(p.id)} className="ui-icon-btn !w-6 !h-6">
                <EditIcon className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        )
      )}
    </Group>
  );
}
