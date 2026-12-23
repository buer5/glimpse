import { useCallback, useEffect, useState } from "react";
import { formatWhen } from "../../shared/format";
import { useHost } from "../../shared/host";
import { ArrowUpIcon, PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Project, SessionItem } from "../../shared/types";
import { EmptyState } from "../../shared/ui";
import { MenuButton, MoreButton } from "../../shared/menu";
import { PanelHead, SideFold, SideHeading, SideRow } from "../../shared/panels";
import { TemplatePackDialog } from "../TemplatePackDialog";
import { NewProject } from "./NewProject";
import { ProjectForm } from "./ProjectForm";
import { ProjectSide } from "./ProjectSide";

const SIDE_KEY = "glimpse.project.panel";

/** The conversations in a project, and a line to start another. */
function ProjectSessions({ project, onAsk }: { project: Project; onAsk: (text: string) => Promise<void> }) {
  const { openSession } = useHost();
  const [list, setList] = useState<SessionItem[] | null>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const ask = () => {
    if (text.trim()) onAsk(text.trim()).catch((e) => setError(String(e)));
  };
  useEffect(() => {
    api
      .listSessions()
      .then((all) => setList(all.filter((s) => s.project === project.name)))
      .catch(() => {});
  }, [project.name]);
  return (
    <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-[7px] pb-2">
      {!project.archived && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            ask();
          }}
          className="composer mx-row mb-2"
        >
          <div className="composer-line">
            <textarea
              aria-label="在这个项目里开始对话"
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                ask();
              }}
              rows={1}
              placeholder="在这个项目里问一句，或者交代一件事"
            />
            <div className="composer-end">
              <button type="submit" aria-label="发送" disabled={!text.trim()} className="send-btn">
                <ArrowUpIcon className="w-[18px] h-[18px]" />
              </button>
            </div>
          </div>
        </form>
      )}
      {error && <p className="px-row pb-2 text-ui text-[var(--danger)]">{error}</p>}
      {list?.length === 0 && <EmptyState>项目里的对话会列在这里。已有的对话，从它右上角的“更多”里归入</EmptyState>}
      {list?.map((s) => (
        <button key={s.id} type="button" onClick={() => openSession(s.id)} className="ui-line w-full flex items-center gap-4 text-left cursor-pointer">
          <span className="flex-1 min-w-0 truncate">{s.title}</span>
          <span className="shrink-0 text-ui text-[var(--text-muted)]">{formatWhen(s.updated_at)}</span>
        </button>
      ))}
    </div>
  );
}

/** Projects: conversations that share a folder, instructions and memory. What they share opens from the name. */
export function ProjectsPage({
  request,
  onAsk,
  onStartTeam,
}: {
  /** The project to open; an empty id starts a new one. */
  request: { id: string; n: number } | null;
  /** Starts a conversation in a project. */
  onAsk: (projectId: string, text: string) => Promise<void>;
  onStartTeam: (projectId: string) => void;
}) {
  const [list, setList] = useState<Project[] | null>(null);
  /** An empty id is the page for a new project; `null` is the first one there is. */
  const [picked, setPicked] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [packsOpen, setPacksOpen] = useState(false);
  const [sideOpen, setSideOpen] = useState(() => localStorage.getItem(SIDE_KEY) === "1");
  const [error, setError] = useState("");
  const load = useCallback(() => void api.listProjects().then(setList).catch(() => {}), []);
  useEffect(load, [load]);
  const pick = (id: string | null) => {
    setPicked(id);
    setEditing(false);
    setError("");
  };
  useEffect(() => {
    if (request) pick(request.id);
  }, [request]);

  const active = list?.filter((p) => !p.archived) ?? [];
  const archived = list?.filter((p) => p.archived) ?? [];
  const project = picked === "" ? undefined : ((picked && list?.find((p) => p.id === picked)) || active[0]);
  const saved = (p: Project) => {
    load();
    pick(p.id);
  };
  const act = (done: Promise<unknown>, next: () => void) => void done.then(next).catch((e) => setError(String(e)));
  const toggleSide = () => {
    localStorage.setItem(SIDE_KEY, sideOpen ? "0" : "1");
    setSideOpen(!sideOpen);
  };

  const row = (p: Project) => <SideRow key={p.id} active={p === project} onClick={() => pick(p.id)} title={p.name} />;

  return (
    <div className="page-columns">
      <aside aria-label="项目" className="page-side overflow-y-auto glass-scroll">
        <SideHeading
          actions={
            <MenuButton
              label="新建"
              size="sm"
              items={[
                { label: "新建项目", onPick: () => pick("") },
                { label: "导入或导出", apart: true, onPick: () => setPacksOpen(true) },
              ]}
            >
              <PlusIcon />
            </MenuButton>
          }
        >
          项目
        </SideHeading>
        {active.map(row)}
        {archived.length > 0 && (
          <div className="pt-4">
            <SideFold title="已归档" count={archived.length} shown={project?.archived}>
              {archived.map(row)}
            </SideFold>
          </div>
        )}
      </aside>

      {list && !project && <NewProject onSaved={saved} />}
      {project && (
        <>
          <section aria-label={project.name} className="ui-panel flex-1 flex flex-col">
            <PanelHead
              title={project.name}
              meta={error || (project.archived ? "已归档" : undefined)}
              tone={error ? "danger" : "muted"}
              more="看说明、记忆和文件夹"
              open={sideOpen}
              onMore={toggleSide}
            >
              <MoreButton
                size="md"
                items={[
                  !project.archived && { label: "让几个 Bot 一起做", onPick: () => onStartTeam(project.id) },
                  { label: "修改", onPick: () => setEditing(true) },
                  {
                    label: project.archived ? "取消归档" : "归档",
                    onPick: () => act(api.setProjectArchived(project.id, !project.archived), () => saved(project)),
                  },
                  {
                    label: "删除",
                    tone: "danger",
                    apart: true,
                    ask: { note: "项目记忆会一起删掉，对话会留着。", confirm: "确认删除" },
                    onPick: () =>
                      act(api.deleteProject(project.id), () => {
                        load();
                        pick(null);
                      }),
                  },
                ]}
              />
            </PanelHead>
            {editing ? (
              <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
                <div className="mx-auto max-w-[640px] px-8 py-5">
                  <ProjectForm key={project.id} project={project} onSaved={saved} onCancel={() => setEditing(false)} />
                </div>
              </div>
            ) : (
              <ProjectSessions key={project.id} project={project} onAsk={(text) => onAsk(project.id, text)} />
            )}
          </section>
          {sideOpen && <ProjectSide key={project.id} project={project} onEdit={() => setEditing(true)} onClose={toggleSide} />}
        </>
      )}
      {packsOpen && <TemplatePackDialog onClose={() => setPacksOpen(false)} onImported={load} />}
    </div>
  );
}
