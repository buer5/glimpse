import { useState } from "react";
import { FolderOpenIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Project } from "../../shared/types";
import { IconButton, Switch } from "../../shared/ui";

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

/** Sets up a project, or changes one: its name, its folder, and what holds for every conversation in it. */
export function ProjectForm({ project, onSaved, onCancel }: { project: Project; onSaved: (saved: Project) => void; onCancel?: () => void }) {
  const [draft, setDraft] = useState(project);
  const [error, setError] = useState("");
  const set = (patch: Partial<Project>) => setDraft((d) => ({ ...d, ...patch }));
  const fail = (e: unknown) => setError(String(e));

  const save = () =>
    api
      .saveProject({
        id: draft.id || null,
        name: draft.name,
        workspace: draft.workspace,
        instructions: draft.instructions,
        inherit_memory: draft.inherit_memory,
      })
      .then(onSaved, fail);
  const pickFolder = () =>
    api.pickFolder("选择项目文件夹", draft.workspace ?? undefined).then((picked) => picked && set({ workspace: picked }), fail);

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      className="space-y-5"
    >
      <div>
        <label htmlFor="project-name" className="ui-label block">
          名字
        </label>
        <input id="project-name" autoFocus={!!project.id} value={draft.name} onChange={(e) => set({ name: e.target.value })} className="ui-input" />
      </div>
      <div>
        <label htmlFor="project-folder" className="ui-label block">
          文件夹
        </label>
        <div className="flex items-center gap-1.5">
          <input
            id="project-folder"
            value={draft.workspace ?? ""}
            onChange={(e) => set({ workspace: e.target.value || null })}
            placeholder="Agent 在这里读写文件，可以不填"
            className="ui-input flex-1 min-w-0"
          />
          <IconButton label="选择文件夹" onClick={() => void pickFolder()}>
            <FolderOpenIcon />
          </IconButton>
        </div>
      </div>
      <div>
        <label htmlFor="project-rules" className="ui-label block">
          说明
        </label>
        <textarea
          id="project-rules"
          value={draft.instructions}
          onChange={(e) => set({ instructions: e.target.value })}
          rows={6}
          placeholder="目标、约定、风格，项目里的每段对话都会照着做"
          className="ui-input block"
        />
      </div>
      <div className="flex items-center gap-3">
        <span className="flex-1">项目里也用上个人记忆本</span>
        <Switch checked={draft.inherit_memory} label="项目里也用上个人记忆本" onChange={(v) => set({ inherit_memory: v })} />
      </div>
      <div className="flex items-center gap-2">
        <span className="flex-1 min-w-0 text-ui text-[var(--danger)]">{error}</span>
        {onCancel && (
          <button type="button" onClick={onCancel} className="ui-btn">
            取消
          </button>
        )}
        <button type="submit" disabled={!draft.name.trim()} className="ui-btn-primary">
          {project.id ? "保存" : "新建"}
        </button>
      </div>
    </form>
  );
}
