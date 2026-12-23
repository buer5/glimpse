import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useHost } from "./host";
import { PlusIcon } from "./icons";
import { api } from "./ipc";
import { Choice, MoreButton } from "./menu";
import { RowEnd } from "./panels";
import type { MemoryItem } from "./types";
import { useCopyFeedback } from "./useCopyFeedback";

const CATEGORIES = ["习惯", "偏好", "进行中项目", "待处理问题", "降噪"];
const ANY_SCENE = "通用";

const SOURCES = [
  { id: "all", label: "全部记忆" },
  { id: "auto", label: "只看自动记的" },
  { id: "manual", label: "只看手动加的" },
] as const;
type Source = (typeof SOURCES)[number]["id"];

/** What Glimpse remembers about you, and which of it is on show. */
export function useMemories() {
  const [items, setItems] = useState<MemoryItem[] | null>(null);
  const [category, setCategory] = useState("");
  const [source, setSource] = useState<Source>("all");
  const [query, setQuery] = useState("");
  const load = useCallback(() => void api.listMemories().then(setItems).catch(() => {}), []);
  useEffect(() => {
    load();
    const un = api.onLifeUpdated(load);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);

  const q = query.trim().toLowerCase();
  const found = (items ?? []).filter(
    (m) => (source === "all" || m.source === source) && [m.content, m.scene, m.category].some((t) => t.toLowerCase().includes(q))
  );
  return {
    ready: items !== null,
    load,
    /** The category on show; "" for all of them. */
    category,
    setCategory,
    source,
    setSource,
    query,
    setQuery,
    shown: found.filter((m) => !category || m.category === category),
    /** The categories that hold something, and the one on show. */
    categories: CATEGORIES.map((id) => ({ id, count: found.filter((m) => m.category === id).length })).filter(
      (c) => c.count > 0 || c.id === category
    ),
    /** What an empty list says. */
    says: q || category || source !== "all" ? "没有找到" : "习惯、偏好和进行中的项目记在这里，聊天时会自动用上",
  };
}

export type Memories = ReturnType<typeof useMemories>;

/** Which memories to look at, and a copy of them. What is out of the ordinary stands beside the button. */
export function MemoriesMore({ memories: { shown, source, setSource } }: { memories: Memories }) {
  const [copied, markCopied] = useCopyFeedback();
  const copy = () =>
    void navigator.clipboard.writeText(shown.map((m) => `- [${m.category} / ${m.scene}] ${m.content}`).join("\n")).then(() => markCopied(true));
  return (
    <>
      {(copied || source !== "all") && (
        <span className="text-ui text-[var(--text-muted)]">{copied ? "已复制" : SOURCES.find((s) => s.id === source)!.label}</span>
      )}
      <MoreButton
        size="md"
        items={[
          ...SOURCES.map((s) => ({ label: s.label, checked: s.id === source, onPick: () => setSource(s.id) })),
          { label: "复制成 Markdown", apart: true, disabled: shown.length === 0, onPick: copy },
        ]}
      />
    </>
  );
}

/** One thing to remember, new or changed. Its kind and when it matters are asked while it is written. */
export function MemoryForm({
  item,
  category,
  quiet = false,
  onSaved,
  onCancel,
}: {
  item?: MemoryItem;
  /** The kind a new one starts as. */
  category?: string;
  /** Looks like a line of the list it is in. */
  quiet?: boolean;
  onSaved: () => void;
  onCancel?: () => void;
}) {
  const first = category || CATEGORIES[0];
  const [content, setContent] = useState(item?.content ?? "");
  const [kind, setKind] = useState(item?.category ?? first);
  const [scene, setScene] = useState(item && item.scene !== ANY_SCENE ? item.scene : "");
  const [error, setError] = useState("");
  useEffect(() => {
    if (!item) setKind(first);
  }, [item, first]);
  const text = content.trim();
  const save = (e: FormEvent) => {
    e.preventDefault();
    if (!text) return;
    api
      .upsertMemory({ id: item?.id, category: kind, scene: scene.trim() || ANY_SCENE, content: text })
      .then(() => {
        setError("");
        setContent("");
        setScene("");
        onSaved();
      })
      .catch((err) => setError(String(err)));
  };
  return (
    <form
      onSubmit={save}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !onCancel) return;
        e.stopPropagation();
        onCancel();
      }}
    >
      <div data-typed={text !== ""} className={quiet ? "side-search !h-auto min-h-11" : "ui-entry"}>
        {quiet && !item && <PlusIcon className="w-4 h-4 shrink-0" />}
        <input
          autoFocus={!!item}
          aria-label="要记住的事"
          value={content}
          onChange={(e) => setContent(e.target.value)}
          placeholder="想让 Glimpse 记住什么"
          className="!text-body"
        />
        <span className="in-use">
          <input
            aria-label="什么场景下用"
            title="什么场景下用，不填就是通用"
            value={scene}
            onChange={(e) => setScene(e.target.value)}
            placeholder="什么场景"
            className="!flex-none w-[84px] bg-transparent outline-none text-right text-[var(--text-primary)] placeholder:text-[var(--text-muted)]"
          />
          <Choice label="分类" value={kind} options={CATEGORIES.map((c) => ({ id: c, label: c }))} onChange={setKind} />
        </span>
        {onCancel && (
          <button type="button" onClick={onCancel} className="ui-link shrink-0">
            取消
          </button>
        )}
        {text && (
          <button type="submit" data-tone={quiet ? "accent" : undefined} className={quiet ? "ui-link shrink-0" : "ui-btn-primary"}>
            {item ? "保存" : "记下"}
          </button>
        )}
      </div>
      {error && <p className="px-row pt-1.5 text-ui text-[var(--danger)]">{error}</p>}
    </form>
  );
}

/** Something remembered. A click on it changes it in place. */
export function MemoryRow({ memory: m, named, onChanged }: { memory: MemoryItem; /** Says its kind too. */ named: boolean; onChanged: () => void }) {
  const { chatAbout } = useHost();
  const [editing, setEditing] = useState(false);
  const about = [named && m.category, m.scene !== ANY_SCENE && m.scene].filter(Boolean);
  if (editing) {
    return (
      <MemoryForm
        quiet
        item={m}
        onSaved={() => {
          setEditing(false);
          onChanged();
        }}
        onCancel={() => setEditing(false)}
      />
    );
  }
  return (
    <div data-row className="row-body ui-line ui-list-item flex items-start gap-4 leading-[1.65]">
      <button type="button" title="点一下修改" onClick={() => setEditing(true)} className="min-w-0 flex-1 text-left break-words cursor-pointer">
        {m.content}
      </button>
      <RowEnd
        label="这条记忆"
        long={about.length > 1}
        items={[
          { label: "带着它开始对话", onPick: () => chatAbout(`参考我的背景（${m.content}）：`, false) },
          { label: "修改", onPick: () => setEditing(true) },
          { label: "忘掉", tone: "danger", apart: true, ask: { confirm: "忘掉这条" }, onPick: () => void api.deleteMemory(m.id).then(onChanged) },
        ]}
      >
        <span title={m.source === "auto" ? "自动记的" : "手动加的"} className="text-ui leading-[inherit] text-[var(--text-muted)]">
          {about.join(" · ")}
        </span>
      </RowEnd>
    </div>
  );
}
