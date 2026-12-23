import { useMemo, useState } from "react";
import { waitingFor } from "../../shared/agent/tools";
import { byDay, sessionActions } from "../../shared/conversations";
import { formatWhen } from "../../shared/format";
import type { SessionItem, ToolCard } from "../../shared/types";
import { InlineEdit, SearchField } from "../../shared/ui";
import { RowEnd, SideFold } from "../../shared/panels";

function Row({
  session,
  active,
  doing,
  onPick,
  onPin,
  onRename,
  onDelete,
}: {
  session: SessionItem;
  active: boolean;
  /** Where the agent in it is at, if one works there. */
  doing: string | undefined;
  onPick: () => void;
  onPin: () => void;
  onRename: (title: string) => void;
  onDelete: () => void;
}) {
  const [renaming, setRenaming] = useState(false);
  if (renaming) {
    return (
      <div className="px-1 py-[3px]">
        <InlineEdit
          label="对话名称"
          value={session.title}
          onCancel={() => setRenaming(false)}
          onSave={(title) => {
            setRenaming(false);
            onRename(title);
          }}
        />
      </div>
    );
  }
  return (
    <div data-row data-active={active} title={[session.title, session.project, formatWhen(session.updated_at)].filter(Boolean).join(" · ")} className="side-item relative">
      <button
        type="button"
        aria-current={active ? "true" : undefined}
        onClick={onPick}
        className="min-w-0 flex-1 truncate text-left cursor-pointer after:absolute after:inset-0 after:rounded-[inherit]"
      >
        {session.title}
      </button>
      <RowEnd label="这段对话" items={sessionActions(session, { pin: onPin, rename: () => setRenaming(true), remove: onDelete })}>
        {doing && <span className="text-caption font-normal text-[var(--accent-text)]">{doing}</span>}
      </RowEnd>
    </div>
  );
}

/** Every conversation by day, a search over them, and Glimpse's own small talk folded at the end. When each one was
 *  is in its tooltip: the day is already in the heading. */
export function ConversationList({
  sessions,
  running,
  asked,
  query,
  current,
  onQuery,
  onPick,
  onPin,
  onRename,
  onDelete,
}: {
  sessions: SessionItem[];
  running: ReadonlySet<string>;
  /** The calls that wait for you, by conversation. */
  asked: Readonly<Record<string, ToolCard>>;
  query: string;
  current: (string | null)[];
  onQuery: (q: string) => void;
  onPick: (id: string) => void;
  onPin: (id: string) => void;
  onRename: (id: string, title: string) => void;
  onDelete: (session: SessionItem) => void;
}) {
  const midnight = new Date().setHours(0, 0, 0, 0);
  const { groups, smallTalk } = useMemo(() => byDay(sessions, midnight), [sessions, midnight]);
  const row = (s: SessionItem) => (
    <Row
      key={s.id}
      session={s}
      active={current.includes(s.id)}
      doing={asked[s.id] ? waitingFor(asked[s.id]) : running.has(s.id) ? "在做" : undefined}
      onPick={() => onPick(s.id)}
      onPin={() => onPin(s.id)}
      onRename={(title) => onRename(s.id, title)}
      onDelete={() => onDelete(s)}
    />
  );
  return (
    <aside aria-label="对话" className="page-side">
      <SearchField label="搜索对话" value={query} onChange={onQuery} />
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll pt-3 pb-2 space-y-4">
        {sessions.length === 0 && <p className="px-row text-ui text-[var(--text-muted)]">{query ? "没有找到" : "还没有对话"}</p>}
        {groups.map(([label, list]) => (
          <section key={label}>
            <h2 className="side-title">{label}</h2>
            {list.map(row)}
          </section>
        ))}
        {smallTalk.length > 0 && (
          <SideFold title="后台闲聊" count={smallTalk.length} shown={query !== ""}>
            {smallTalk.map(row)}
          </SideFold>
        )}
      </div>
    </aside>
  );
}
