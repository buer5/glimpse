import { useEffect, useState, type ReactNode } from "react";
import { PanelSection } from "../../../shared/panels";
import { QuickAdd } from "../../../shared/planner/QuickAdd";
import { ReminderRow } from "../../../shared/planner/ReminderRow";
import { splitByToday, useReminders } from "../../../shared/planner/reminders";
import type { ReminderItem } from "../../../shared/types";
import { EmptyState } from "../../../shared/ui";
import { PageHead } from "../../shell/Header";

/** Today's reminders, then those that come later. */
export function Reminders({ title }: { title: ReactNode }) {
  const { list, refresh } = useReminders();
  const [note, setNote] = useState("");
  useEffect(() => {
    if (!note) return;
    const t = window.setTimeout(() => setNote(""), 3500);
    return () => window.clearTimeout(t);
  }, [note]);

  const { today, later } = splitByToday(list);
  const part = (name: string, items: ReminderItem[]) =>
    items.length > 0 && (
      <PanelSection title={name}>
        {items.map((r) => (
          <ReminderRow key={r.id} reminder={r} onChanged={refresh} onNote={setNote} />
        ))}
      </PanelSection>
    );
  return (
    <>
      <PageHead title={title} />
      <div className="panel-page glass-scroll space-y-4">
        {part("今天", today)}
        {part("之后", later)}
        {list.length === 0 && <EmptyState>没有要提醒的事。到点时，角落的小球会叫你</EmptyState>}
      </div>
      <div className="panel-foot">
        {note && <p className="px-row pb-1.5 text-ui text-[var(--text-muted)]">{note}</p>}
        <QuickAdd target="reminder" label="添加提醒" placeholder="半小时后提醒我喝水" />
      </div>
    </>
  );
}
