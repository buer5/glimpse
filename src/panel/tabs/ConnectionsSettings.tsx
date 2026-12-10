import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { formatWhen } from "../../shared/format";
import { RefreshIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { KnowledgeSource, KnowledgeView } from "../../shared/types";
import { Group, Row } from "./settingsUi";

const DOCUMENT_EXTENSIONS = ["pdf", "docx", "pptx", "xlsx", "md", "txt", "html", "csv", "json", "log"];

function sourceStatus(source: KnowledgeSource, view: KnowledgeView): string {
  const progress = view.progress?.source_id === source.id ? view.progress : null;
  if (progress) return `正在读取 ${progress.done + 1} / ${progress.total}`;
  if (!source.indexed_at) return source.error ? "" : "等待读取";
  const parts = [`${source.docs} 个文档`];
  if (source.without_text > 0) parts.push(`${source.without_text} 个读不出文字`);
  if (source.note) parts.push(source.note);
  parts.push(`${formatWhen(source.indexed_at)}更新`);
  return parts.join(" · ");
}

/** Folders and files Glimpse can look things up in. */
function KnowledgeGroup() {
  const [view, setView] = useState<KnowledgeView>({ sources: [], progress: null });
  const [error, setError] = useState("");

  useEffect(() => {
    api.knowledgeView().then(setView).catch((e) => setError(String(e)));
    const un = api.onKnowledge(setView);
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  const apply = (change: Promise<KnowledgeView>) => {
    setError("");
    change.then(setView).catch((e) => setError(String(e)));
  };

  const add = async (directory: boolean) => {
    const picked = await openDialog({
      directory,
      multiple: true,
      title: directory ? "选择要加入知识库的文件夹" : "选择要加入知识库的文件",
      filters: directory ? undefined : [{ name: "文档", extensions: DOCUMENT_EXTENSIONS }],
    });
    if (picked && picked.length > 0) apply(api.addKnowledgeSources(picked));
  };

  return (
    <Group
      title="知识库"
      aside={
        view.sources.length > 0 && (
          <button
            type="button"
            title="现在检查新增和改动的文件"
            disabled={view.progress !== null}
            onClick={() => api.refreshKnowledge()}
            className="ui-icon-btn !w-6 !h-6 disabled:opacity-40"
          >
            <RefreshIcon className="w-3 h-3" />
          </button>
        )
      }
    >
      {view.sources.map((source) => {
        const name = source.path.split("\\").filter(Boolean).pop() ?? source.path;
        const status = sourceStatus(source, view);
        return (
          <Row
            key={source.id}
            title={name}
            desc={
              <>
                <span className="block truncate font-mono-num" title={source.path}>
                  {source.path}
                </span>
                {status && <span className="block">{status}</span>}
                {source.error && (
                  <span className="block text-[var(--danger)]">
                    {source.error}
                    {source.docs > 0 && "，之前读到的内容仍能查到"}
                  </span>
                )}
              </>
            }
          >
            <button
              type="button"
              title="移出知识库，文件本身不受影响"
              data-tone="danger"
              onClick={() => apply(api.removeKnowledgeSource(source.id))}
              className="ui-icon-btn"
            >
              <TrashIcon className="w-3.5 h-3.5" />
            </button>
          </Row>
        );
      })}
      <div className="ui-block space-y-2">
        {view.sources.length === 0 && (
          <p className="ui-label">
            加入放笔记、合同、论文的文件夹，聊天时就能问里面的内容。支持 PDF、Word、Excel、PPT、Markdown 和文本；索引只存在本机，回答时用到的片段会发给模型。
          </p>
        )}
        <div className="flex items-center gap-1.5">
          <button type="button" onClick={() => add(true)} className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            添加文件夹
          </button>
          <button type="button" onClick={() => add(false)} className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            添加文件
          </button>
          {error && <span className="min-w-0 text-[11px] text-[var(--danger)]">{error}</span>}
        </div>
      </div>
    </Group>
  );
}

/** Where Glimpse gets more to work with: the user's own documents. */
export function ConnectionsSettings() {
  return <KnowledgeGroup />;
}
