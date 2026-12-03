import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../shared/ipc";
import { CheckIcon, CloseIcon, EditIcon, HistoryIcon, PinIcon, SearchIcon, TrashIcon } from "../../shared/icons";
import type { SessionItem, SessionOrigin } from "../../shared/types";
import { usePanelStore } from "../store";
import { displayText } from "./agentUi";

const SCENES = ["全部", "开发", "阅读", "冲浪", "杂活"];

const ORIGINS: { v: SessionOrigin; label: string; empty: string }[] = [
  { v: "user", label: "我发起的", empty: "你发起的对话和扫屏会出现在这里" },
  { v: "auto", label: "定时扫描", empty: "后台扫描给出的建议和闲聊会出现在这里" },
];

function formatWhen(unixSecs: number): string {
  const d = new Date(unixSecs * 1000);
  const diffMin = Math.floor((Date.now() - d.getTime()) / 60000);
  if (diffMin < 1) return "刚刚";
  if (diffMin < 60) return `${diffMin} 分钟前`;
  const now = new Date();
  const hm = d.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return `今天 ${hm}`;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (d.toDateString() === yesterday.toDateString()) return `昨天 ${hm}`;
  return `${d.toLocaleDateString("zh-CN", { month: "2-digit", day: "2-digit" })} ${hm}`;
}

function highlightQuery(text: string, kw: string) {
  const clean = kw.trim();
  if (!clean) return text;
  const idx = text.toLowerCase().indexOf(clean.toLowerCase());
  if (idx < 0) return text;
  return (
    <>
      {text.slice(0, idx)}
      <span className="text-[var(--accent)] font-medium">{text.slice(idx, idx + clean.length)}</span>
      {text.slice(idx + clean.length)}
    </>
  );
}

export function HistoryTab() {
  const { activeSessionId, openSession, deleteSession, addNotice } = usePanelStore();
  const [items, setItems] = useState<SessionItem[]>([]);
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [sceneFilter, setSceneFilter] = useState("全部");
  const [origin, setOrigin] = useState<SessionOrigin>("user");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingTitle, setEditingTitle] = useState("");
  const cancelRenameRef = useRef(false);
  const [batchMode, setBatchMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);

  useEffect(() => {
    const t = window.setTimeout(() => setDebouncedQuery(query), 180);
    return () => window.clearTimeout(t);
  }, [query]);

  const load = useCallback(() => {
    api
      .listSessions(sceneFilter === "全部" ? undefined : sceneFilter, debouncedQuery || undefined, origin)
      .then(setItems)
      .catch(() => {});
  }, [sceneFilter, debouncedQuery, origin]);

  useEffect(() => {
    load();
    const un = api.onLifeUpdated(load);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);

  const commitRename = async (item: SessionItem) => {
    if (cancelRenameRef.current) {
      cancelRenameRef.current = false;
      return;
    }
    const clean = editingTitle.trim();
    setEditingId(null);
    if (!clean || clean === item.title) return;
    await api.renameSession(item.id, clean).catch(() => {});
    load();
  };

  const toggleSelect = (id: string) => {
    setSelectedIds((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));
  };

  const handleBatchPin = async () => {
    for (const id of selectedIds) {
      await api.toggleSessionPin(id).catch(() => {});
    }
    setSelectedIds([]);
    setBatchMode(false);
    load();
  };

  const handleBatchDelete = async () => {
    for (const id of selectedIds) {
      await deleteSession(id).catch(() => {});
    }
    setSelectedIds([]);
    setBatchMode(false);
    load();
  };

  const handleBatchExport = () => {
    const picked = items.filter((it) => selectedIds.includes(it.id));
    if (picked.length === 0) return;
    const md = picked
      .map((it) => `## ${it.title}\n- 场景：${it.scene_tag} · 来源：${it.source_app}\n\n${displayText(it.preview)}`)
      .join("\n\n---\n\n");
    navigator.clipboard?.writeText(md).catch(() => {});
    setSelectedIds([]);
    setBatchMode(false);
    addNotice(`已将选中的 ${picked.length} 条会话合并复制为 Markdown。`);
  };

  const grouped = useMemo(() => {
    const now = new Date();
    const todayStr = now.toDateString();
    const yest = new Date(now);
    yest.setDate(now.getDate() - 1);
    const yestStr = yest.toDateString();
    const groups: { title: string; list: SessionItem[] }[] = [
      { title: "今天", list: [] },
      { title: "昨天", list: [] },
      { title: "更早", list: [] },
    ];
    for (const item of items) {
      const ds = new Date(item.updated_at * 1000).toDateString();
      if (ds === todayStr) groups[0].list.push(item);
      else if (ds === yestStr) groups[1].list.push(item);
      else groups[2].list.push(item);
    }
    return groups.filter((g) => g.list.length > 0);
  }, [items]);

  return (
    <div className="h-full flex flex-col">
      <div className="px-3 pt-3 pb-2 border-b border-[var(--border-hairline)] space-y-2 shrink-0">
        <div className="ui-seg ui-seg-fill w-full">
          {ORIGINS.map((o) => (
            <button key={o.v} type="button" data-active={origin === o.v} onClick={() => setOrigin(o.v)}>
              {o.label}
            </button>
          ))}
        </div>
        <div className="relative">
          <SearchIcon className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索近 3 天会话与已 Pin 记录"
            className="ui-input !h-8 !pl-8 !pr-8"
          />
          {query && (
            <button
              type="button"
              title="清除搜索"
              onClick={() => setQuery("")}
              className="ui-icon-btn !w-6 !h-6 absolute right-1 top-1/2 -translate-y-1/2"
            >
              <CloseIcon className="w-3 h-3" />
            </button>
          )}
        </div>
        <div className="flex items-center justify-between gap-2">
          <div className="flex gap-0.5">
            {SCENES.map((s) => (
              <button
                key={s}
                type="button"
                data-active={sceneFilter === s}
                onClick={() => setSceneFilter(s)}
                className="ui-chip"
              >
                {s}
              </button>
            ))}
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => {
                setBatchMode((v) => !v);
                setSelectedIds([]);
              }}
              className={`ui-chip !h-5 !px-1.5 text-[10.5px] ${batchMode ? "text-[var(--accent)]" : ""}`}
            >
              {batchMode ? "完成" : "整理"}
            </button>
            <span className="text-[10.5px] text-[var(--text-muted)] font-mono-num shrink-0">
              {items.length} 条
            </span>
          </div>
        </div>
      </div>

      <div className="flex-1 overflow-y-auto glass-scroll px-1.5 py-1.5">
        {items.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center gap-2 text-center px-8">
            <HistoryIcon className="w-5 h-5 text-[var(--text-muted)]" />
            <p className="text-xs text-[var(--text-secondary)]">
              {debouncedQuery ? "换个关键词试试" : ORIGINS.find((o) => o.v === origin)?.empty}
            </p>
            {!debouncedQuery && (
              <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
                会话保留 3 天，Pin 后永久保存 · 截图用完即删
              </p>
            )}
          </div>
        ) : (
          <div className="space-y-2.5">
            {grouped.map((g) => (
              <div key={g.title}>
                <div className="px-2.5 py-1 flex items-center justify-between text-[10.5px] font-medium text-[var(--text-muted)]">
                  <span>{g.title}</span>
                  <span className="font-mono-num">{g.list.length}</span>
                </div>
                {g.list.map((item) => {
                  const isActive = item.id === activeSessionId;
                  const isSelected = selectedIds.includes(item.id);
                  return (
                    <div
                      key={item.id}
                      role="button"
                      tabIndex={0}
                      data-active={batchMode ? isSelected : isActive}
                      onClick={() => (batchMode ? toggleSelect(item.id) : openSession(item.id))}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          if (batchMode) toggleSelect(item.id);
                          else openSession(item.id);
                        }
                      }}
                      className={`ui-list-item relative px-2.5 py-2 rounded-[6px] cursor-pointer transition-colors ${
                        (batchMode ? isSelected : isActive) ? "bg-[var(--accent-soft)]" : "hover:bg-[var(--bg-subtle)]"
                      }`}
                    >
                      {!batchMode && isActive && (
                        <span className="absolute left-0 top-1/2 -translate-y-1/2 h-4 w-[3px] rounded-full bg-[var(--accent)]" />
                      )}
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5 min-w-0 flex-1">
                          {batchMode && (
                            <span
                              className={`w-3.5 h-3.5 rounded-[3px] border flex items-center justify-center shrink-0 ${
                                isSelected
                                  ? "bg-[var(--accent)] border-[var(--accent)] text-white"
                                  : "border-[var(--border-strong)]"
                              }`}
                            >
                              {isSelected && <CheckIcon className="w-2.5 h-2.5" />}
                            </span>
                          )}
                          {item.pinned && <PinIcon className="w-3 h-3 text-[var(--accent)] shrink-0" />}
                          {editingId === item.id ? (
                            <input
                              autoFocus
                              value={editingTitle}
                              onChange={(e) => setEditingTitle(e.target.value)}
                              onClick={(e) => e.stopPropagation()}
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  e.preventDefault();
                                  void commitRename(item);
                                } else if (e.key === "Escape") {
                                  e.preventDefault();
                                  e.stopPropagation();
                                  cancelRenameRef.current = true;
                                  setEditingId(null);
                                }
                              }}
                              onBlur={() => void commitRename(item)}
                              className="ui-input !h-6 px-1.5 text-xs w-full"
                            />
                          ) : (
                            <span
                              onDoubleClick={(e) => {
                                if (batchMode) return;
                                e.stopPropagation();
                                setEditingId(item.id);
                                setEditingTitle(item.title);
                              }}
                              title="双击改名"
                              className="text-xs font-medium text-[var(--text-primary)] truncate"
                            >
                              {highlightQuery(item.title, debouncedQuery)}
                            </span>
                          )}
                        </div>
                        <span className="text-[10.5px] text-[var(--text-muted)] font-mono-num shrink-0">
                          {formatWhen(item.updated_at)}
                        </span>
                      </div>
                      {debouncedQuery && item.matched_snippet ? (
                        <p className="mt-0.5 text-[11px] leading-relaxed text-[var(--text-secondary)] line-clamp-2">
                          <span className="text-[var(--text-muted)]">命中 · </span>
                          {highlightQuery(displayText(item.matched_snippet), debouncedQuery)}
                        </p>
                      ) : (
                        item.preview && (
                          <p className="mt-0.5 text-[11px] leading-relaxed text-[var(--text-secondary)] line-clamp-2">
                            {displayText(item.preview)}
                          </p>
                        )
                      )}
                      <div className="mt-1 flex items-center justify-between gap-2">
                        <span className="text-[10.5px] text-[var(--text-muted)] truncate">
                          {item.scene_tag} · {item.source_app}
                        </span>
                        {!batchMode && (
                          <div
                            className="ui-list-actions flex items-center -my-1 -mr-1 shrink-0"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <button
                              type="button"
                              title="重命名"
                              onClick={() => {
                                setEditingId(item.id);
                                setEditingTitle(item.title);
                              }}
                              className="ui-icon-btn !w-6 !h-6"
                            >
                              <EditIcon className="w-3 h-3" />
                            </button>
                            <button
                              type="button"
                              title={item.pinned ? "取消永久保留" : "Pin 永久保留"}
                              data-active={item.pinned}
                              onClick={() => api.toggleSessionPin(item.id).then(load)}
                              className="ui-icon-btn !w-6 !h-6"
                            >
                              <PinIcon className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              title="删除会话"
                              data-tone="danger"
                              onClick={() => deleteSession(item.id).then(load)}
                              className="ui-icon-btn !w-6 !h-6"
                            >
                              <TrashIcon className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
        )}
      </div>

      {batchMode && (
        <div className="px-3 py-2 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0">
          <button
            type="button"
            onClick={() =>
              setSelectedIds((cur) => (cur.length === items.length ? [] : items.map((it) => it.id)))
            }
            className="text-[11px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            {selectedIds.length === items.length ? "取消全选" : "全选"}
          </button>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={selectedIds.length === 0}
              onClick={() => void handleBatchPin()}
              className="h-6 px-2 win-btn text-[11px] disabled:opacity-40 cursor-pointer"
            >
              批量 Pin
            </button>
            <button
              type="button"
              disabled={selectedIds.length === 0}
              onClick={handleBatchExport}
              className="h-6 px-2 win-btn text-[11px] disabled:opacity-40 cursor-pointer"
            >
              导出合集
            </button>
            <button
              type="button"
              disabled={selectedIds.length === 0}
              onClick={() => void handleBatchDelete()}
              className="h-6 px-2 win-btn text-[11px] text-[var(--danger)] disabled:opacity-40 cursor-pointer"
            >
              删除 ({selectedIds.length})
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
