import { useCallback, useEffect, useMemo, useState } from "react";
import { displayText } from "../../shared/agent/protocol";
import { byDay, deletingNote, sessionActions } from "../../shared/conversations";
import { formatWhen } from "../../shared/format";
import { api } from "../../shared/ipc";
import { Choice, MenuButton } from "../../shared/menu";
import { RowEnd, SideFold } from "../../shared/panels";
import type { SessionItem } from "../../shared/types";
import { Checkbox, EmptyState, InlineEdit, SearchField } from "../../shared/ui";
import { useCopyFeedback } from "../../shared/useCopyFeedback";
import { PageHead } from "../shell/Header";
import { usePanelStore } from "../store";

const SCENES = ["开发", "阅读", "冲浪", "杂活"];

/** `text` with the first place that says `words` standing out. */
function Found({ text, words }: { text: string; words: string }) {
  const at = words ? text.toLowerCase().indexOf(words.toLowerCase()) : -1;
  if (at < 0) return text;
  const end = at + words.length;
  return (
    <>
      {text.slice(0, at)}
      <mark className="bg-transparent font-semibold text-[var(--accent-text)]">{text.slice(at, end)}</mark>
      {text.slice(end)}
    </>
  );
}

function Row({
  session: s,
  words,
  active,
  running,
  picked,
  onOpen,
  onPick,
  onPin,
  onRename,
  onDelete,
}: {
  session: SessionItem;
  words: string;
  active: boolean;
  running: boolean;
  /** Set while conversations are being picked. */
  picked?: boolean;
  onOpen: () => void;
  onPick: () => void;
  onPin: () => void;
  onRename: (title: string) => void;
  onDelete: () => void;
}) {
  const [renaming, setRenaming] = useState(false);
  const picking = picked !== undefined;
  const when = running ? <span className="text-[var(--accent-text)]">在做</span> : formatWhen(s.updated_at).replace(/^(今天|昨天) /, "");
  return (
    <div
      data-row
      data-active={picking ? picked : active}
      title={[s.scene_tag, s.source_app, s.project].filter(Boolean).join(" · ")}
      className="ui-list-item ui-line relative flex items-start gap-3"
    >
      {picking && <Checkbox checked={picked} label={`选中：${s.title}`} onChange={onPick} className="relative z-[1] mt-[1.5px]" />}
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-3">
          {renaming ? (
            <InlineEdit
              label="对话名称"
              value={s.title}
              onCancel={() => setRenaming(false)}
              onSave={(title) => {
                setRenaming(false);
                onRename(title);
              }}
            />
          ) : (
            <button
              type="button"
              onClick={picking ? onPick : onOpen}
              className="min-w-0 flex-1 truncate text-left cursor-pointer after:absolute after:inset-0 after:rounded-[inherit]"
            >
              <Found text={s.title} words={words} />
            </button>
          )}
          {picking ? (
            <span className="shrink-0 text-ui font-mono-num text-[var(--text-muted)]">{when}</span>
          ) : (
            <RowEnd label="这段对话" items={sessionActions(s, { pin: onPin, rename: () => setRenaming(true), remove: onDelete })}>
              <span className="text-ui font-mono-num text-[var(--text-muted)]">{when}</span>
            </RowEnd>
          )}
        </div>
        <p className="line-clamp-2 text-ui text-[var(--text-muted)]">
          <Found text={displayText(s.matched_snippet ?? s.preview)} words={words} />
        </p>
      </div>
    </div>
  );
}

/** Every conversation by day, a search over them, and a way to deal with several at once. */
export function HistoryPage() {
  const { snap, activeSessionId, openSession, deleteSession, openSettings } = usePanelStore();
  const [sessions, setSessions] = useState<SessionItem[] | null>(null);
  const [query, setQuery] = useState("");
  /** What was searched for when `sessions` came. */
  const [words, setWords] = useState("");
  const [scene, setScene] = useState("");
  const [picked, setPicked] = useState<string[] | null>(null);
  const [days, setDays] = useState<number | null>(null);
  const [copied, markCopied] = useCopyFeedback();

  const load = useCallback(() => {
    const q = query.trim();
    api
      .listSessions(scene || undefined, q || undefined)
      .then((list) => {
        setSessions(list);
        setWords(q);
      })
      .catch(() => {});
  }, [scene, query]);
  useEffect(() => {
    const wait = window.setTimeout(load, query ? 180 : 0);
    const un = [api.onSessionUpdated(load), api.onLifeUpdated(load)];
    return () => {
      window.clearTimeout(wait);
      un.forEach((p) => void p.then((fn) => fn()));
    };
  }, [load, query]);
  useEffect(() => {
    api.getConfig().then((cfg) => setDays(cfg.history_retention_days)).catch(() => {});
  }, []);

  const midnight = new Date().setHours(0, 0, 0, 0);
  const { groups, smallTalk } = useMemo(() => byDay(sessions ?? [], midnight), [sessions, midnight]);
  const running = snap?.agent_running_sessions ?? [];
  const all = sessions ?? [];
  const chosen = all.filter((s) => picked?.includes(s.id));
  const allPinned = chosen.length > 0 && chosen.every((s) => s.pinned);

  const pick = (id: string) => setPicked((cur) => (cur!.includes(id) ? cur!.filter((x) => x !== id) : [...cur!, id]));
  /** Does it to each of the chosen ones, one after another. */
  const each = async (list: SessionItem[], act: (id: string) => Promise<unknown>) => {
    for (const s of list) await act(s.id).catch(() => {});
    setPicked(null);
    load();
  };
  const copy = () => {
    const text = chosen
      .map((s) => `## ${s.title}\n- 场景：${s.scene_tag} · 来源：${s.source_app}\n\n${displayText(s.preview)}`)
      .join("\n\n---\n\n");
    void navigator.clipboard.writeText(text).then(() => markCopied(true));
  };

  const row = (s: SessionItem) => (
    <Row
      key={s.id}
      session={s}
      words={words}
      active={s.id === activeSessionId}
      running={running.includes(s.id)}
      picked={picked?.includes(s.id)}
      onOpen={() => openSession(s.id)}
      onPick={() => pick(s.id)}
      onPin={() => void api.toggleSessionPin(s.id).then(load).catch(() => {})}
      onRename={(title) => void api.renameSession(s.id, title).then(load).catch(() => {})}
      onDelete={() => void deleteSession(s.id).then(load).catch(() => {})}
    />
  );

  return (
    <>
      <PageHead
        title={picked ? (picked.length > 0 ? `选了 ${picked.length} 条` : "选几条一起处理") : "对话"}
        onBack={picked ? () => setPicked(null) : undefined}
        actions={
          picked ? (
            <button type="button" onClick={() => setPicked(picked.length === all.length ? [] : all.map((s) => s.id))} className="ui-trigger">
              {picked.length === all.length ? "全不选" : "全选"}
            </button>
          ) : (
            all.length > 0 && (
              <button type="button" onClick={() => setPicked([])} className="ui-trigger">
                整理
              </button>
            )
          )
        }
      />
      <div className="panel-tools">
        <SearchField label="搜索对话" value={query} onChange={setQuery}>
          <Choice
            label="哪类场景"
            value={scene}
            options={[{ id: "", label: "全部场景" }, ...SCENES.map((id) => ({ id, label: id }))]}
            onChange={setScene}
          />
        </SearchField>
      </div>
      <div className="panel-page glass-scroll space-y-4">
        {sessions && all.length === 0 && <EmptyState>{words || scene ? "没有找到" : "还没有对话"}</EmptyState>}
        {groups.map(([label, list]) => (
          <section key={label}>
            <h2 className="side-title">{label}</h2>
            {list.map(row)}
          </section>
        ))}
        {smallTalk.length > 0 && (
          <SideFold title="后台闲聊" count={smallTalk.length} shown={words !== "" || picked !== null}>
            {smallTalk.map(row)}
          </SideFold>
        )}
        {all.length > 0 && days !== null && !picked && (
          <button type="button" title="去设置里改" onClick={() => openSettings("privacy")} className="ui-link px-row text-ui">
            {days === 0 ? "对话会一直留着" : `对话留 ${days} 天，置顶的一直留着`}
          </button>
        )}
      </div>
      {picked && (
        <div className="panel-foot">
          <div className="panel-acts">
            <button
              type="button"
              disabled={chosen.length === 0}
              onClick={() => void each(chosen.filter((s) => s.pinned === allPinned), api.toggleSessionPin)}
              className="ui-btn"
            >
              {allPinned ? "取消置顶" : "置顶"}
            </button>
            <button type="button" disabled={chosen.length === 0} onClick={copy} className="ui-btn">
              {copied ? "已复制" : "复制成 Markdown"}
            </button>
            <MenuButton
              label="删除选中的对话"
              note={deletingNote(chosen)}
              disabled={chosen.length === 0}
              className="ui-btn !text-[var(--danger)]"
              items={[{ label: `删除 ${chosen.length} 条`, tone: "danger", onPick: () => void each(chosen, deleteSession) }, { label: "取消" }]}
            >
              删除
            </MenuButton>
          </div>
        </div>
      )}
    </>
  );
}
