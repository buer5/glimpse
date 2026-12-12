import { useCallback, useEffect, useState } from "react";
import { ChatIcon, ChevronLeftIcon, DownloadIcon, FileIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MarkdownView } from "../../shared/MarkdownView";
import type { Artifact } from "../../shared/types";
import { usePanelStore } from "../store";
import { reminderTime } from "./RemindersView";

function useArtifacts() {
  const [list, setList] = useState<Artifact[] | null>(null);
  const refresh = useCallback(() => {
    api.listArtifacts().then(setList).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const un = api.onLifeUpdated(refresh);
    return () => {
      un.then((fn) => fn());
    };
  }, [refresh]);
  return { list, refresh };
}

/** One piece: read it, touch it up, export it. */
function ArtifactPage({ artifact, onBack }: { artifact: Artifact; onBack: () => void }) {
  const { openSession } = usePanelStore();
  const [title, setTitle] = useState(artifact.title);
  const [body, setBody] = useState(artifact.body);
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const dirty = title !== artifact.title || body !== artifact.body;

  const save = () => {
    setError("");
    api
      .saveArtifact(artifact.id, title, body)
      .then(() => {
        setEditing(false);
        setNote("已保存");
      })
      .catch((e) => setError(String(e)));
  };
  const exportFile = () => {
    setError("");
    api
      .exportArtifact(title.trim() || artifact.title, body)
      .then((path) => path && setNote(`已导出到 ${path}`))
      .catch((e) => setError(String(e)));
  };

  return (
    <div className="h-full flex flex-col">
      <div className="shrink-0 px-4 pb-2 flex items-center gap-1.5">
        <button type="button" title="返回成品列表" onClick={onBack} className="ui-icon-btn !w-7 !h-7">
          <ChevronLeftIcon className="w-4 h-4" />
        </button>
        <input
          aria-label="标题"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          className="ui-input flex-1 min-w-0 !text-[13px]"
        />
        {artifact.session_id && (
          <button type="button" title="打开这次运行的对话" onClick={() => openSession(artifact.session_id!)} className="ui-icon-btn !w-7 !h-7">
            <ChatIcon className="w-4 h-4" />
          </button>
        )}
        <button type="button" title="导出为 Markdown 文件" onClick={exportFile} className="ui-icon-btn !w-7 !h-7">
          <DownloadIcon className="w-4 h-4" />
        </button>
        <button type="button" title="删除" data-tone="danger" onClick={() => setDeleting((v) => !v)} className="ui-icon-btn !w-7 !h-7">
          <TrashIcon className="w-4 h-4" />
        </button>
      </div>
      {deleting && (
        <div className="shrink-0 px-4 pb-2 flex items-center gap-3 text-[11.5px]">
          <button
            type="button"
            onClick={() => api.deleteArtifact(artifact.id).then(onBack).catch((e) => setError(String(e)))}
            className="text-[var(--danger)] hover:underline cursor-pointer"
          >
            确认删除
          </button>
          <button type="button" onClick={() => setDeleting(false)} className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer">
            不删
          </button>
        </div>
      )}
      <div className="flex-1 min-h-0 px-4">
        {editing ? (
          <textarea
            aria-label="正文"
            autoFocus
            value={body}
            onChange={(e) => setBody(e.target.value)}
            className="ui-input !h-full w-full py-2 leading-relaxed resize-none block font-mono-num text-[12.5px]"
          />
        ) : (
          <div
            onDoubleClick={() => setEditing(true)}
            className="h-full overflow-y-auto glass-scroll rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 text-[13px]"
          >
            <MarkdownView content={body} />
          </div>
        )}
      </div>
      <div className="shrink-0 px-4 pb-3 pt-2 flex items-center gap-1.5">
        <span className={`flex-1 min-w-0 truncate text-[11px] ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {error || note || `${reminderTime(artifact.created_at)} · ${body.length} 字`}
        </span>
        <button
          type="button"
          onClick={() => setEditing((v) => !v)}
          className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer"
        >
          {editing ? "预览" : "修改"}
        </button>
        <button type="button" onClick={save} disabled={!dirty} className="ui-btn-primary">
          保存
        </button>
      </div>
    </div>
  );
}

/** Make: the longer pieces routines wrote, newest first. */
export function ArtifactsView() {
  const { list, refresh } = useArtifacts();
  const [openId, setOpenId] = useState<string | null>(null);
  const open = list?.find((a) => a.id === openId);

  if (open) {
    return (
      <ArtifactPage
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
    <div className="h-full overflow-y-auto glass-scroll px-4 py-3">
      {list && list.length === 0 ? (
        <div className="pt-10 flex flex-col items-center text-center gap-3 text-[var(--text-muted)]">
          <FileIcon className="w-6 h-6" />
          <p className="text-[12px] leading-relaxed">
            例行任务写出的较长结果会放在这里：周报初稿、新文档要点、资料汇总。
            <br />
            可以修改，也可以导出成 Markdown 文件。
          </p>
        </div>
      ) : (
        <div className="rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)]">
          {list?.map((a) => (
            <button
              key={a.id}
              type="button"
              onClick={() => setOpenId(a.id)}
              className="w-full px-3 py-2 border-t first:border-t-0 border-[var(--border-hairline)] text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
            >
              <span className="block text-[13px] leading-snug truncate text-[var(--text-primary)]">{a.title}</span>
              <span className="mt-0.5 block text-[11px] font-mono-num text-[var(--text-muted)] truncate">
                {reminderTime(a.updated_at)} · {a.body.length} 字 · {a.body.replace(/[#*`>\-\n]+/g, " ").trim().slice(0, 40)}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
