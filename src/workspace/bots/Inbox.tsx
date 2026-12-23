import { formatWhen } from "../../shared/format";
import { useHost } from "../../shared/host";
import type { PendingCard } from "../../shared/types";
import { EmptyState } from "../../shared/ui";

/** Changes that wait for a yes, from every conversation. */
export function Inbox({ list }: { list: PendingCard[] }) {
  const { openSession } = useHost();
  return (
    <section className="ui-panel ui-panel-rows flex-1 overflow-y-auto glass-scroll">
      <header className="px-row min-h-[50px] flex items-center">
        <h1 className="text-title font-semibold">等你确认</h1>
      </header>
      {list.length === 0 && <EmptyState>都处理完了</EmptyState>}
      {list.map((p) => (
        <button key={p.card.id} type="button" onClick={() => openSession(p.session_id)} className="ui-line w-full block text-left cursor-pointer">
          <span className="block truncate">{p.card.summary}</span>
          <span className="block truncate text-ui text-[var(--text-muted)]">
            {p.session_title} · {formatWhen(p.written_at)}
          </span>
        </button>
      ))}
    </section>
  );
}
