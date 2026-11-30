import { useCallback, useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import { BookIcon, CloseIcon, EditIcon, PlusIcon, SearchIcon, TrashIcon } from "../../shared/icons";
import type { MemoryItem } from "../../shared/types";
import { usePanelStore } from "../store";

const CATEGORIES = ["全部", "习惯", "进行中项目", "偏好", "待处理问题", "降噪"];

export function MemoryTab() {
  const { submitAssistantEntry } = usePanelStore();
  const [items, setItems] = useState<MemoryItem[]>([]);
  const [catFilter, setCatFilter] = useState("全部");
  const [editingId, setEditingId] = useState<string | undefined>(undefined);
  const [category, setCategory] = useState("习惯");
  const [scene, setScene] = useState("通用");
  const [content, setContent] = useState("");
  const [query, setQuery] = useState("");
  const [inlineId, setInlineId] = useState<string | null>(null);
  const [inlineText, setInlineText] = useState("");

  const commitInlineEdit = async (item: MemoryItem) => {
    const clean = inlineText.trim();
    setInlineId(null);
    if (!clean || clean === item.content) return;
    await api.upsertMemory({ id: item.id, category: item.category, scene: item.scene, content: clean });
    load();
  };

  const q = query.trim().toLowerCase();
  const visibleItems = q
    ? items.filter(
        (m) =>
          m.content.toLowerCase().includes(q) ||
          m.scene.toLowerCase().includes(q) ||
          m.category.toLowerCase().includes(q)
      )
    : items;

  const load = useCallback(() => {
    api.listMemories(catFilter === "全部" ? undefined : catFilter).then(setItems).catch(() => {});
  }, [catFilter]);

  useEffect(() => {
    load();
    const un = api.onLifeUpdated(load);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);

  const cancelEdit = () => {
    setEditingId(undefined);
    setContent("");
  };

  const handleSave = () => {
    const raw = content.trim();
    if (!raw) return;
    const id = editingId;
    setEditingId(undefined);
    setContent("");
    void submitAssistantEntry({
      source: "memory",
      target: "memory",
      rawText: raw,
      editId: id,
      category,
      scene: scene.trim() || "通用",
    });
  };

  return (
    <div className="h-full flex flex-col">
      <div className="px-3 py-2 border-b border-[var(--border-hairline)] space-y-2 shrink-0">
        <div className="flex items-center justify-between gap-2">
          <div className="flex gap-0.5 flex-wrap">
            {CATEGORIES.map((c) => (
              <button
                key={c}
                type="button"
                data-active={catFilter === c}
                onClick={() => setCatFilter(c)}
                className="ui-chip"
              >
                {c}
              </button>
            ))}
          </div>
          <span className="text-[10.5px] text-[var(--text-muted)] font-mono-num shrink-0">
            {visibleItems.length} 条
          </span>
        </div>
        <div className="relative">
          <SearchIcon className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="快搜记忆、场景或关键词…"
            className="ui-input !h-7 !pl-8 !pr-7 text-[11.5px]"
          />
          {query && (
            <button
              type="button"
              title="清除搜索"
              onClick={() => setQuery("")}
              className="ui-icon-btn !w-5 !h-5 absolute right-1 top-1/2 -translate-y-1/2"
            >
              <CloseIcon className="w-3 h-3" />
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto glass-scroll px-1.5 py-1.5">
        {visibleItems.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center gap-2 text-center px-8">
            <BookIcon className="w-5 h-5 text-[var(--text-muted)]" />
            <p className="text-xs text-[var(--text-secondary)]">
              {q ? "没有匹配的记忆条目" : "习惯、偏好和进行中的项目会记在这里"}
            </p>
            {!q && (
              <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
                在下方手动添加，或开启「自动提炼记忆」让 Glimpse 在对话后整理
              </p>
            )}
          </div>
        ) : (
          visibleItems.map((item) => {
            const isEditing = editingId === item.id;
            return (
              <div
                key={item.id}
                data-active={isEditing}
                className={`ui-list-item relative px-2.5 py-2 rounded-[6px] flex items-start justify-between gap-2 transition-colors ${
                  isEditing ? "bg-[var(--accent-soft)]" : "hover:bg-[var(--bg-subtle)]"
                }`}
              >
                {isEditing && (
                  <span className="absolute left-0 top-1/2 -translate-y-1/2 h-4 w-[3px] rounded-full bg-[var(--accent)]" />
                )}
                <div className="min-w-0 flex-1">
                  {inlineId === item.id ? (
                    <input
                      autoFocus
                      value={inlineText}
                      onChange={(e) => setInlineText(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void commitInlineEdit(item);
                        } else if (e.key === "Escape") {
                          setInlineId(null);
                        }
                      }}
                      onBlur={() => void commitInlineEdit(item)}
                      className="ui-input !h-6 px-1.5 text-xs w-full"
                    />
                  ) : (
                    <p
                      onDoubleClick={() => {
                        setInlineId(item.id);
                        setInlineText(item.content);
                      }}
                      title="双击原地秒改"
                      className="text-xs leading-relaxed text-[var(--text-primary)] break-words"
                    >
                      {item.content}
                    </p>
                  )}
                  <div className="mt-0.5 text-[10.5px] text-[var(--text-muted)]">
                    {item.category} · {item.scene} · {item.source === "auto" ? "自动提炼" : "手动"}
                  </div>
                </div>
                <div className="ui-list-actions flex items-center -mr-1 shrink-0">
                  <button
                    type="button"
                    title="编辑"
                    onClick={() => {
                      setEditingId(item.id);
                      setCategory(item.category);
                      setScene(item.scene);
                      setContent(item.content);
                    }}
                    className="ui-icon-btn !w-6 !h-6"
                  >
                    <EditIcon className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    title="删除"
                    data-tone="danger"
                    onClick={() => {
                      if (isEditing) cancelEdit();
                      api.deleteMemory(item.id).then(load);
                    }}
                    className="ui-icon-btn !w-6 !h-6"
                  >
                    <TrashIcon className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>

      <div className="p-2.5 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] space-y-2 shrink-0">
        <div className="flex items-center justify-between gap-2">
          <div className="ui-seg">
            {CATEGORIES.slice(1).map((c) => (
              <button key={c} type="button" data-active={category === c} onClick={() => setCategory(c)}>
                {c}
              </button>
            ))}
          </div>
          <input
            type="text"
            value={scene}
            onChange={(e) => setScene(e.target.value)}
            placeholder="场景"
            title="适用场景"
            className="ui-input !w-20 !h-7 text-[11px]"
          />
        </div>
        <div className="flex gap-1.5">
          <input
            type="text"
            value={content}
            onChange={(e) => setContent(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === "Enter") handleSave();
              if (e.key === "Escape" && editingId) cancelEdit();
            }}
            placeholder={editingId ? "描述如何修改这条记忆（Esc 取消）" : "描述想记住的习惯或偏好，交给 AI 整理…"}
            className="ui-input flex-1"
          />
          {editingId && (
            <button
              type="button"
              onClick={cancelEdit}
              className="h-7 px-2.5 win-btn text-xs text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              取消
            </button>
          )}
          <button
            type="button"
            disabled={!content.trim()}
            onClick={handleSave}
            className="ui-btn-primary !px-2.5 flex items-center gap-1"
          >
            {!editingId && <PlusIcon className="w-3.5 h-3.5" />}
            <span>{editingId ? "更新" : "添加"}</span>
          </button>
        </div>
      </div>
    </div>
  );
}
