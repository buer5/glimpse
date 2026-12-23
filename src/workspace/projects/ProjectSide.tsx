import { useCallback, useEffect, useState, type FormEvent } from "react";
import { CloseIcon, PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Project, ProjectMemory } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { PanelSection, RowEnd } from "../../shared/panels";

/** What holds for every conversation in the project: its instructions, what it remembers, and its folder. */
export function ProjectSide({ project, onEdit, onClose }: { project: Project; onEdit: () => void; onClose: () => void }) {
  const [list, setList] = useState<ProjectMemory[]>([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const load = useCallback(() => api.listProjectMemories(project.id).then(setList), [project.id]);
  const act = (done: Promise<unknown>) => void done.then(load).catch((e) => setError(String(e)));
  useEffect(() => {
    load().catch((e) => setError(String(e)));
  }, [load]);
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!draft.trim()) return;
    act(api.addProjectMemory(project.id, draft).then(() => setDraft("")));
  };
  return (
    <aside aria-label="说明和项目记忆" className="ui-panel ui-panel-rows slide-in w-[320px] shrink-0 overflow-y-auto glass-scroll space-y-5">
      <PanelSection
        title="说明"
        action={
          <IconButton label="收起" size="sm" onClick={onClose}>
            <CloseIcon />
          </IconButton>
        }
      >
        <p className={`px-row whitespace-pre-wrap leading-[1.75] ${project.instructions ? "text-[var(--text-secondary)]" : "text-[var(--text-muted)]"}`}>
          {project.instructions || "目标、约定、风格写在这里，项目里的每段对话都会照着做"}
        </p>
        <button type="button" onClick={onEdit} className="ui-link px-row pt-1.5 text-ui">
          {project.instructions ? "修改" : "写一份"}
        </button>
      </PanelSection>
      <PanelSection title="项目记忆">
        {list.map((m) => (
          <div key={m.id} data-row className="ui-line ui-list-item flex items-start gap-2 leading-[1.65]">
            <span className="min-w-0 flex-1">{m.content}</span>
            <RowEnd label="这条记忆" items={[{ label: "忘掉这条", tone: "danger", onPick: () => act(api.forgetProjectMemory(m.id)) }]} />
          </div>
        ))}
        <form onSubmit={add} className="side-search">
          <PlusIcon className="w-4 h-4 shrink-0" />
          <input aria-label="新的项目记忆" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="记一条，比如接口统一写在 ipc.ts" />
          {draft.trim() && (
            <button type="submit" data-tone="accent" className="ui-link shrink-0">
              记下
            </button>
          )}
        </form>
        {!project.inherit_memory && <p className="px-row pt-2 text-ui text-[var(--text-muted)]">个人记忆本不会带进这个项目</p>}
        {error && <p className="px-row pt-2 text-ui text-[var(--danger)]">{error}</p>}
      </PanelSection>
      {project.workspace && (
        <PanelSection title="文件夹">
          <p className="px-row pb-1 text-ui font-code break-all text-[var(--text-muted)]">{project.workspace}</p>
        </PanelSection>
      )}
    </aside>
  );
}
