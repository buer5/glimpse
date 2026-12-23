import { useCallback, useEffect, useState, type FormEvent } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { formatWhen } from "../../shared/format";
import { CloseIcon, PlusIcon, SearchIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { KnowledgeDebugHit, KnowledgeSource, KnowledgeSourceDoc, KnowledgeView } from "../../shared/types";
import { EmptyState, IconButton } from "../../shared/ui";
import { MenuButton, MoreButton, type MenuItems } from "../../shared/menu";
import { PanelHead, SideHeading, SideRow } from "../../shared/panels";

const DOCUMENT_EXTENSIONS = ["pdf", "docx", "pptx", "xlsx", "md", "txt", "html", "csv", "json", "log"];
const MAX_HITS = 20;

const nameOf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

function sizeOf(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return bytes >= 1024 ? `${Math.round(bytes / 1024)} KB` : `${bytes} B`;
}

/** What is up with a source; nothing once it has been read. */
function stateOf(source: KnowledgeSource, view: KnowledgeView): string | undefined {
  const progress = view.progress?.source_id === source.id ? view.progress : null;
  if (progress) return `正在读 ${progress.done + 1} / ${progress.total}`;
  if (source.error) return "读取出错";
  return source.indexed_at ? undefined : "等着读取";
}

/** The words that matched come marked as `【word】`. */
const Snippet = ({ text }: { text: string }) =>
  text.split(/(【[^】]+】)/).map((part, i) =>
    part.startsWith("【") ? (
      <mark key={i} className="px-0.5 rounded-sm bg-[var(--accent-soft)] font-semibold text-[var(--accent-text)]">
        {part.slice(1, -1)}
      </mark>
    ) : (
      part
    )
  );

function Hit({ hit: h }: { hit: KnowledgeDebugHit }) {
  const [open, setOpen] = useState(false);
  return (
    <article>
      <button type="button" aria-expanded={open} disabled={!h.body} onClick={() => setOpen((v) => !v)} title={h.path} className="ui-line w-full block text-left cursor-pointer disabled:cursor-default">
        <span className="flex items-baseline gap-3">
          <span className="min-w-0 truncate font-semibold">{h.title}</span>
          <span
            title={`相关度 ${h.score.toFixed(2)} · 这段 ${h.chunk_chars} 字，占整篇的 ${h.share_pct}%`}
            className="shrink-0 text-ui text-[var(--text-muted)]"
          >
            第 {h.part} 段
          </span>
        </span>
        <span className="mt-0.5 block leading-[1.65] text-[var(--text-secondary)]">
          {h.snippet ? <Snippet text={h.snippet} /> : "文件名对得上，里面读不出文字"}
        </span>
      </button>
      {open && <p className="mx-row mt-1 mb-3 ui-inset px-4 py-3 whitespace-pre-wrap break-words leading-[1.75]">{h.body}</p>}
    </article>
  );
}

function Docs({ source }: { source: KnowledgeSource }) {
  const [docs, setDocs] = useState<KnowledgeSourceDoc[] | null>(null);
  useEffect(() => {
    api.knowledgeListDocs(source.id, 200).then(setDocs).catch(() => {});
  }, [source.id, source.indexed_at]);
  return (
    <>
      {docs?.map((d) => (
        <div key={d.path} title={`${d.path} · ${d.chunks} 段`} className="ui-line flex items-center gap-3">
          <span className="min-w-0 flex-1 truncate">{d.title}</span>
          <span className={`shrink-0 text-ui ${d.chunks === 0 ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {d.chunks === 0 ? "读不出文字" : sizeOf(d.size)}
          </span>
        </div>
      ))}
      {docs && source.docs > docs.length && <p className="px-row py-2 text-ui text-[var(--text-muted)]">还有 {source.docs - docs.length} 个文档</p>}
    </>
  );
}

/** Folders and files Glimpse can look things up in, and a way to see what it would find. */
export function KnowledgePage() {
  const [view, setView] = useState<KnowledgeView | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  /** The line to look something up with; `null` while it is put away. */
  const [query, setQuery] = useState<string | null>(null);
  const [found, setFound] = useState<{ query: string; hits: KnowledgeDebugHit[]; ms: number } | null>(null);
  const [error, setError] = useState("");
  const apply = useCallback((change: Promise<KnowledgeView>) => {
    setError("");
    change.then(setView).catch((e) => setError(String(e)));
  }, []);
  useEffect(() => {
    apply(api.knowledgeView());
    const un = api.onKnowledge(setView);
    return () => {
      un.then((fn) => fn());
    };
  }, [apply]);

  const add = async (directory: boolean) => {
    const paths = await openDialog({
      directory,
      multiple: true,
      title: directory ? "选择要加入知识库的文件夹" : "选择要加入知识库的文件",
      filters: directory ? undefined : [{ name: "文档", extensions: DOCUMENT_EXTENSIONS }],
    });
    if (paths && paths.length > 0) apply(api.addKnowledgeSources(paths));
  };
  const search = async (e: FormEvent) => {
    e.preventDefault();
    const q = (query ?? "").trim();
    if (!q) return;
    setError("");
    const started = performance.now();
    try {
      const hits = await api.knowledgeSearchDebug(q, MAX_HITS);
      setFound({ query: q, hits, ms: Math.round(performance.now() - started) });
    } catch (err) {
      setError(String(err));
    }
  };

  const sources = view?.sources ?? [];
  const source = sources.find((s) => s.id === picked) ?? sources[0];
  const busy = view?.progress != null;
  const putAway = () => {
    setQuery(null);
    setFound(null);
  };
  const addItems: MenuItems = [
    { label: "添加文件夹", onPick: () => void add(true) },
    { label: "添加文件", onPick: () => void add(false) },
  ];

  return (
    <div className="page-columns">
      <aside aria-label="知识库来源" className="page-side overflow-y-auto glass-scroll">
        <SideHeading
          actions={
            <MenuButton
              label="添加资料"
              size="sm"
              items={[...addItems, sources.length > 0 && { label: "检查新增和改动", apart: true, disabled: busy, onPick: () => void api.refreshKnowledge() }]}
            >
              <PlusIcon />
            </MenuButton>
          }
        >
          资料
        </SideHeading>
        {view &&
          sources.map((s) => (
            <SideRow
              key={s.id}
              active={!found && s === source}
              onClick={() => {
                setPicked(s.id);
                putAway();
              }}
              title={nameOf(s.path)}
              meta={stateOf(s, view)}
              tone={s.error ? "danger" : view.progress?.source_id === s.id ? "accent" : "muted"}
            />
          ))}
      </aside>

      <section aria-label="资料内容" className="ui-panel flex-1 min-w-0 flex flex-col">
        {source ? (
          <>
            {query === null ? (
              <PanelHead
                title={<span title={source.path}>{nameOf(source.path)}</span>}
                meta={
                  error ||
                  [
                    source.indexed_at && `${source.docs} 个文档 · ${formatWhen(source.indexed_at)}更新`,
                    source.note,
                  ]
                    .filter(Boolean)
                    .join(" · ")
                }
                tone={error ? "danger" : "muted"}
              >
                <IconButton label="试着查一句" onClick={() => setQuery("")}>
                  <SearchIcon />
                </IconButton>
                <MoreButton
                  size="md"
                  items={[
                    { label: "从头读一遍", disabled: busy, onPick: () => apply(api.knowledgeRebuildSource(source.id)) },
                    {
                      label: "移出知识库",
                      tone: "danger",
                      apart: true,
                      ask: { note: "文件本身不受影响。", confirm: "确认移出" },
                      onPick: () => {
                        setPicked(null);
                        apply(api.removeKnowledgeSource(source.id));
                      },
                    },
                  ]}
                />
              </PanelHead>
            ) : (
              <form
                onSubmit={(e) => void search(e)}
                onKeyDown={(e) => e.key === "Escape" && putAway()}
                className="panel-bar !min-h-[60px] !gap-3"
              >
                <SearchIcon className="w-[17px] h-[17px] shrink-0 text-[var(--text-muted)]" />
                <input
                  autoFocus
                  aria-label="在知识库里查"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="问一句，看看对话时会查到什么"
                  className="flex-1 min-w-0 bg-transparent outline-none text-title placeholder:text-[var(--text-muted)]"
                />
                <span className={`shrink-0 text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
                  {error || (found && `${found.hits.length} 段 · ${found.ms} 毫秒`)}
                </span>
                <IconButton label="不查了" onClick={putAway}>
                  <CloseIcon />
                </IconButton>
              </form>
            )}
            <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-[7px] pb-2">
              {found ? (
                <>
                  {found.hits.length === 0 && <EmptyState>没有查到，换个说法试试</EmptyState>}
                  {found.hits.map((h) => (
                    <Hit key={`${h.path}#${h.part}`} hit={h} />
                  ))}
                </>
              ) : (
                <>
                  {source.error && (
                    <p className="px-row pb-3 text-ui text-[var(--danger)]">
                      {source.error}
                      {source.docs > 0 && "，之前读到的内容仍能查到"}
                    </p>
                  )}
                  <Docs source={source} />
                </>
              )}
            </div>
          </>
        ) : (
          view && (
            <EmptyState
              action={
                <MenuButton label="添加资料" align="start" className="ui-btn-primary" items={addItems}>
                  添加资料
                </MenuButton>
              }
            >
              加入放笔记、合同、论文的文件夹，聊天时就能问里面的内容。索引只存在本机，回答用到的片段会发给模型。
              {error && <span className="block pt-2 text-[var(--danger)]">{error}</span>}
            </EmptyState>
          )
        )}
      </section>
    </div>
  );
}
