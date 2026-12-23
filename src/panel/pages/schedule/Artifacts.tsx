import { useState, type ReactNode } from "react";
import { formatWhen } from "../../../shared/format";
import { useHost } from "../../../shared/host";
import { MarkdownView } from "../../../shared/MarkdownView";
import { MoreButton } from "../../../shared/menu";
import { excerptOf, useArtifactDraft, useArtifacts } from "../../../shared/planner/artifacts";
import type { Artifact } from "../../../shared/types";
import { EmptyState } from "../../../shared/ui";
import { PageHead } from "../../shell/Header";

/** One piece: read it, touch it up, take it elsewhere. */
function Piece({ artifact, onBack }: { artifact: Artifact; onBack: () => void }) {
  const { openSession } = useHost();
  const draft = useArtifactDraft(artifact, onBack);
  return (
    <>
      <PageHead
        title={
          <p className={`truncate pl-1 text-ui ${draft.error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {draft.error || draft.status}
          </p>
        }
        onBack={onBack}
        actions={
          <>
            {draft.dirty && (
              <button type="button" data-tone="primary" onClick={draft.save} className="ui-pill shrink-0">
                保存
              </button>
            )}
            <button type="button" onClick={() => draft.setEditing((v) => !v)} className="ui-trigger shrink-0">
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
          </>
        }
      />
      <div className="panel-page glass-scroll">
        <div className="min-h-full px-row pt-1 flex flex-col">
          <textarea
            aria-label="标题"
            rows={1}
            value={draft.title}
            onChange={(e) => draft.setTitle(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
            className="block shrink-0 w-full bg-transparent outline-none resize-none [field-sizing:content] text-title font-semibold"
          />
          {draft.editing ? (
            <textarea
              aria-label="正文"
              autoFocus
              value={draft.body}
              onChange={(e) => draft.setBody(e.target.value)}
              className="mt-2 flex-1 w-full bg-transparent outline-none resize-none text-body leading-[1.8]"
            />
          ) : (
            <div onDoubleClick={() => draft.setEditing(true)} className="mt-2 text-body leading-[1.8]">
              <MarkdownView content={draft.body} />
            </div>
          )}
        </div>
      </div>
    </>
  );
}

/** The longer pieces routines and agents wrote, newest first. */
export function Artifacts({ title }: { title: ReactNode }) {
  const { list, refresh } = useArtifacts();
  const [openId, setOpenId] = useState<string | null>(null);
  const open = list?.find((a) => a.id === openId);
  if (open) {
    return (
      <Piece
        key={open.id}
        artifact={open}
        onBack={() => {
          setOpenId(null);
          refresh();
        }}
      />
    );
  }
  return (
    <>
      <PageHead title={title} />
      <div className="panel-page glass-scroll">
        {list?.length === 0 && <EmptyState>例行任务和 Agent 写出的长文会放在这里：周报初稿、文档要点、资料汇总</EmptyState>}
        {list?.map((a) => (
          <button key={a.id} type="button" onClick={() => setOpenId(a.id)} className="ui-line block w-full text-left cursor-pointer">
            <span className="flex items-baseline gap-3">
              <span className="min-w-0 flex-1 truncate">{a.title}</span>
              <span className="shrink-0 text-ui font-mono-num text-[var(--text-muted)]">{formatWhen(a.updated_at)}</span>
            </span>
            <span className="block truncate text-ui text-[var(--text-muted)]">{excerptOf(a.body)}</span>
          </button>
        ))}
      </div>
    </>
  );
}
