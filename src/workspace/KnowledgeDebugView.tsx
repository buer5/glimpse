import { useEffect, useState } from "react";
import { CustomSelect } from "../shared/CustomSelect";
import { formatWhen } from "../shared/format";
import { ChevronRightIcon, FileIcon, FolderIcon, RefreshIcon, SearchIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { KnowledgeDebugHit, KnowledgeSourceDoc, KnowledgeView } from "../shared/types";

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

/** Renders a snippet with `【word】` markers highlighted cleanly. */
function HighlightedSnippet({ text }: { text: string }) {
  const parts = text.split(/(【[^】]+】)/g);
  return (
    <>
      {parts.map((part, i) =>
        part.startsWith("【") && part.endsWith("】") ? (
          <mark key={i} className="px-0.5 rounded bg-[var(--accent-soft)] text-[var(--accent)] font-medium">
            {part.slice(1, -1)}
          </mark>
        ) : (
          <span key={i}>{part}</span>
        )
      )}
    </>
  );
}

function HitCard({ hit }: { hit: KnowledgeDebugHit }) {
  const [expanded, setExpanded] = useState(false);
  return (
    <article className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3 space-y-2">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="text-[13px] font-medium truncate">{hit.title}</span>
            <span className="shrink-0 font-mono-num text-[11px] text-[var(--text-muted)]">第 {hit.part} 段</span>
          </div>
          <div className="mt-0.5 text-[11px] font-mono-num text-[var(--text-muted)] truncate" title={hit.path}>
            {hit.path}
          </div>
        </div>
        <div className="shrink-0 text-right font-mono-num">
          <div className="text-[12.5px] font-medium text-[var(--accent)]">{hit.score.toFixed(2)}</div>
          <div className="text-[10.5px] text-[var(--text-muted)]">
            {hit.chunk_chars}/{hit.doc_chars} 字 · {hit.share_pct}%
          </div>
        </div>
      </div>

      {/* Hairline character share indicator */}
      <div className="h-[2px] w-full rounded-full bg-[var(--bg-subtle)] overflow-hidden">
        <div className="h-full bg-[var(--accent)]/60" style={{ width: `${Math.min(100, Math.max(2, hit.share_pct))}%` }} />
      </div>

      {hit.snippet ? (
        <p className="text-[12.5px] leading-relaxed text-[var(--text-secondary)]">
          <HighlightedSnippet text={hit.snippet} />
        </p>
      ) : (
        <p className="text-[12px] text-[var(--text-muted)]">仅按文件名命中（该文件无提取文本）</p>
      )}

      {hit.body && (
        <div>
          <button
            type="button"
            onClick={() => setExpanded((v) => !v)}
            className="inline-flex items-center gap-1 text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <ChevronRightIcon className={`w-3 h-3 transition-transform ${expanded ? "rotate-90" : ""}`} />
            {expanded ? "收起完整片段" : "展开完整片段"}
          </button>
          {expanded && (
            <pre className="mt-2 max-h-[260px] overflow-auto glass-scroll rounded-md bg-[var(--bg-subtle)] p-3 text-[12px] leading-relaxed whitespace-pre-wrap break-words font-sans text-[var(--text-primary)]">
              {hit.body}
            </pre>
          )}
        </div>
      )}
    </article>
  );
}

/** Knowledge Base retrieval & index inspector workbench for Glimpse Studio. */
export function KnowledgeDebugView() {
  const [view, setView] = useState<KnowledgeView>({ sources: [], progress: null });
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState("12");
  const [hits, setHits] = useState<KnowledgeDebugHit[] | null>(null);
  const [tookMs, setTookMs] = useState<number | null>(null);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState("");

  const [openSource, setOpenSource] = useState<string | null>(null);
  const [docsBySource, setDocsBySource] = useState<Record<string, KnowledgeSourceDoc[]>>({});
  const [rebuilding, setRebuilding] = useState<string | null>(null);

  useEffect(() => {
    api.knowledgeView().then(setView).catch(() => {});
    const un = api.onKnowledge(setView);
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  const runSearch = async () => {
    const q = query.trim();
    if (!q || searching) return;
    setSearching(true);
    setError("");
    const t0 = performance.now();
    try {
      const res = await api.knowledgeSearchDebug(q, Number(limit) || 12);
      setHits(res);
      setTookMs(Math.round(performance.now() - t0));
    } catch (e) {
      setError(String(e));
    } finally {
      setSearching(false);
    }
  };

  const toggleSourceDocs = async (sourceId: string) => {
    if (openSource === sourceId) {
      setOpenSource(null);
      return;
    }
    setOpenSource(sourceId);
    try {
      const docs = await api.knowledgeListDocs(sourceId, 200);
      setDocsBySource((cur) => ({ ...cur, [sourceId]: docs }));
    } catch (e) {
      setError(String(e));
    }
  };

  const rebuildSource = async (sourceId: string) => {
    setRebuilding(sourceId);
    setError("");
    try {
      const next = await api.knowledgeRebuildSource(sourceId);
      setView(next);
      setDocsBySource((cur) => {
        const { [sourceId]: _, ...rest } = cur;
        return rest;
      });
    } catch (e) {
      setError(String(e));
    } finally {
      setRebuilding(null);
    }
  };

  return (
    <div className="grid grid-cols-[minmax(0,1fr)_340px] gap-8 items-start">
      {/* Left: Search query & scored hits */}
      <section className="min-w-0 space-y-4">
        <form
          className="flex items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void runSearch();
          }}
        >
          <label className="flex-1 min-w-0 flex items-center gap-2 h-9 px-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] focus-within:border-[var(--accent)]">
            <SearchIcon className="w-4 h-4 text-[var(--text-muted)] shrink-0" />
            <input
              aria-label="测试知识库查询"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="输入测试查询词，查看实际命中的文档片段与得分"
              className="flex-1 min-w-0 bg-transparent outline-none text-[13px] placeholder:text-[var(--text-muted)]"
            />
          </label>
          <div className="w-[96px] shrink-0">
            <CustomSelect
              value={limit}
              onChange={setLimit}
              options={[
                { value: "8", label: "前 8 条" },
                { value: "12", label: "前 12 条" },
                { value: "20", label: "前 20 条" },
              ]}
            />
          </div>
          <button type="submit" disabled={!query.trim() || searching} className="ui-btn-primary !h-9 shrink-0">
            {searching ? "检索中…" : "试跑检索"}
          </button>
        </form>

        {error && <p className="text-[12px] text-[var(--danger)]">{error}</p>}

        {hits !== null && (
          <div className="space-y-3">
            <div className="flex items-center justify-between text-[12px] text-[var(--text-muted)] font-mono-num">
              <span>命中 {hits.length} 段</span>
              {tookMs !== null && <span>耗时 {tookMs} ms</span>}
            </div>
            {hits.length === 0 ? (
              <p className="py-6 text-center text-[12.5px] text-[var(--text-muted)]">没有命中任何片段，可以换个关键词或在右侧检查来源索引状态。</p>
            ) : (
              <div className="space-y-2.5">
                {hits.map((hit, idx) => (
                  <HitCard key={`${hit.path}-${hit.part}-${idx}`} hit={hit} />
                ))}
              </div>
            )}
          </div>
        )}

        {hits === null && (
          <p className="py-8 text-[12.5px] text-[var(--text-muted)]">
            这里运行与对话 / Agent 完全一致的 FTS5 + 词法打分管线，可用来验证关键词命中、切分段落与单文档字符占比。
          </p>
        )}
      </section>

      {/* Right: Sources & per-file index inspector */}
      <aside className="min-w-0 space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-[12.5px] font-medium text-[var(--text-secondary)]">索引来源状态</h2>
          <button
            type="button"
            disabled={view.progress !== null}
            onClick={() => void api.refreshKnowledge()}
            className="text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-40"
          >
            全部增量刷新
          </button>
        </div>

        {view.sources.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有添加知识库来源，先在「记忆本与知识库」中添加文件夹或文件。</p>
        ) : (
          <div className="space-y-2">
            {view.sources.map((s) => {
              const name = s.path.split(/[\\/]/).filter(Boolean).pop() ?? s.path;
              const expanded = openSource === s.id;
              const docs = docsBySource[s.id];
              const prog = view.progress?.source_id === s.id ? view.progress : null;
              return (
                <div key={s.id} className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] overflow-hidden">
                  <div className="px-3 py-2.5 flex items-start gap-2">
                    <button
                      type="button"
                      onClick={() => void toggleSourceDocs(s.id)}
                      className="flex-1 min-w-0 text-left cursor-pointer"
                    >
                      <div className="flex items-center gap-1.5">
                        <FolderIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
                        <span className="text-[12.5px] font-medium truncate">{name}</span>
                      </div>
                      <div className="mt-0.5 text-[11px] font-mono-num text-[var(--text-muted)] truncate" title={s.path}>
                        {s.path}
                      </div>
                      <div className="mt-1 text-[11px] text-[var(--text-muted)] font-mono-num">
                        {prog
                          ? `索引中 ${prog.done + 1}/${prog.total}`
                          : [
                              `${s.docs} 文档`,
                              s.without_text > 0 ? `${s.without_text} 无文本` : "",
                              s.indexed_at ? `${formatWhen(s.indexed_at)}更新` : "等待索引",
                            ]
                              .filter(Boolean)
                              .join(" · ")}
                      </div>
                      {s.error && <div className="mt-0.5 text-[11px] text-[var(--danger)]">{s.error}</div>}
                    </button>
                    <button
                      type="button"
                      title="清空该来源索引并重新建立"
                      disabled={rebuilding === s.id || view.progress !== null}
                      onClick={() => void rebuildSource(s.id)}
                      className="ui-icon-btn !w-7 !h-7 shrink-0 disabled:opacity-40"
                    >
                      <RefreshIcon className={`w-3.5 h-3.5 ${rebuilding === s.id ? "animate-spin" : ""}`} />
                    </button>
                  </div>
                  {expanded && (
                    <div className="border-t border-[var(--border-hairline)] bg-[var(--bg-subtle)]/40 max-h-[260px] overflow-y-auto glass-scroll">
                      {!docs ? (
                        <div className="px-3 py-2 text-[11.5px] text-[var(--text-muted)]">读取文件列表中…</div>
                      ) : docs.length === 0 ? (
                        <div className="px-3 py-2 text-[11.5px] text-[var(--text-muted)]">还没有已索引的文档</div>
                      ) : (
                        <ul className="divide-y divide-[var(--border-hairline)]">
                          {docs.map((d) => (
                            <li key={d.path} className="px-3 py-1.5 flex items-center gap-2 text-[11.5px]" title={d.path}>
                              <FileIcon className="w-3 h-3 shrink-0 text-[var(--text-muted)]" />
                              <span className="flex-1 min-w-0 truncate">{d.title}</span>
                              <span className={`shrink-0 font-mono-num text-[10.5px] ${d.chunks === 0 ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
                                {d.chunks === 0 ? "无文本" : `${d.chunks} 段`} · {formatBytes(d.size)}
                              </span>
                            </li>
                          ))}
                        </ul>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </aside>
    </div>
  );
}
