import { useState } from "react";
import { excerptOf, useArtifactDraft, useArtifacts } from "../../shared/planner/artifacts";
import { reminderTime } from "../../shared/planner/reminders";
import { formatWhen } from "../../shared/format";
import { useHost } from "../../shared/host";
import { MarkdownView } from "../../shared/MarkdownView";
import type { Artifact } from "../../shared/types";
import { EmptyState } from "../../shared/ui";
import { MoreButton } from "../../shared/menu";

function Sheet({ artifact, onGone }: { artifact: Artifact; onGone: () => void }) {
  const { openSession } = useHost();
  const draft = useArtifactDraft(artifact, onGone);
  return (
    <div className="h-full flex flex-col">
      <header className="panel-bar">
        <span className={`min-w-0 flex-1 truncate text-ui ${draft.error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {draft.error || draft.status}
        </span>
        {draft.dirty && (
          <button type="button" onClick={draft.save} className="ui-btn-primary">
            保存
          </button>
        )}
        <button type="button" onClick={() => draft.setEditing((v) => !v)} className="ui-btn !bg-transparent">
          {draft.editing ? "预览" : "修改"}
        </button>
        <MoreButton
          size="md"
          items={[
            artifact.session_id !== null && { label: "打开写它的那次对话", onPick: () => openSession(artifact.session_id!) },
            { label: "导出为 Markdown", onPick: draft.exportFile },
            { label: "删除", tone: "danger", apart: true, ask: { confirm: "确认删除" }, onPick: draft.remove },
          ]}
        />
      </header>
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
        <div className="mx-auto max-w-[780px] min-h-full px-8 pt-3 pb-10 flex flex-col">
          <input
            aria-label="标题"
            value={draft.title}
            onChange={(e) => draft.setTitle(e.target.value)}
            className="w-full bg-transparent outline-none text-heading font-semibold tracking-tight"
          />
          {draft.editing ? (
            <textarea
              aria-label="正文"
              autoFocus
              value={draft.body}
              onChange={(e) => draft.setBody(e.target.value)}
              className="mt-4 flex-1 w-full bg-transparent outline-none resize-none text-body leading-[1.8]"
            />
          ) : (
            <div onDoubleClick={() => draft.setEditing(true)} className="mt-4 text-title leading-[1.8]">
              <MarkdownView content={draft.body} />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

/** The longer pieces routines and agents wrote: the list, and the open one beside it. */
export function ArtifactsPage() {
  const { list, refresh } = useArtifacts();
  const [openId, setOpenId] = useState<string | null>(null);
  if (list && list.length === 0) {
    return <EmptyState>例行任务和 Agent 写出的长文会放在这里：周报初稿、文档要点、资料汇总。</EmptyState>;
  }
  const open = list?.find((a) => a.id === openId) ?? list?.[0];
  return (
    <div className="page-columns">
      <aside aria-label="成品" className="page-side overflow-y-auto glass-scroll">
        {list?.map((a) => (
          <button
            key={a.id}
            type="button"
            title={`${reminderTime(a.updated_at)} · ${excerptOf(a.body)}`}
            data-active={a.id === open?.id}
            onClick={() => setOpenId(a.id)}
            className="side-item shrink-0"
          >
            <span className="min-w-0 flex-1 truncate">{a.title}</span>
            <span className="shrink-0 text-ui font-normal text-[var(--text-muted)]">{formatWhen(a.updated_at)}</span>
          </button>
        ))}
      </aside>
      <main className="ui-panel flex-1 overflow-hidden">
        {open && (
          <Sheet
            key={open.id}
            artifact={open}
            onGone={() => {
              setOpenId(null);
              refresh();
            }}
          />
        )}
      </main>
    </div>
  );
}
