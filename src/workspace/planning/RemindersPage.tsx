import { useEffect, useState } from "react";
import { splitByToday, useReminders } from "../../shared/planner/reminders";
import { ReminderRow } from "../../shared/planner/ReminderRow";
import type { ReminderItem } from "../../shared/types";
import { Page } from "../shell/Page";
import { PanelSection } from "../../shared/panels";
import { QuickAdd } from "../../shared/planner/QuickAdd";

/** Today's reminders, and beside them those that come later. */
export function RemindersPage() {
  const { list, refresh } = useReminders();
  const [note, setNote] = useState("");
  useEffect(() => {
    if (!note) return;
    const t = window.setTimeout(() => setNote(""), 3500);
    return () => window.clearTimeout(t);
  }, [note]);

  const { today, later } = splitByToday(list);
  const column = (title: string, items: ReminderItem[]) =>
    items.length > 0 && (
      <PanelSection title={title}>
        {items.map((r) => (
          <ReminderRow key={r.id} reminder={r} onChanged={refresh} onNote={setNote} />
        ))}
      </PanelSection>
    );

  return (
    <Page>
      <QuickAdd target="reminder" label="添加提醒" placeholder="半小时后提醒我喝水" />
      {note && <p className="px-row pt-1.5 text-ui text-[var(--text-muted)]">{note}</p>}
      <div className="pt-5 grid grid-cols-2 gap-x-10 items-start">
        {column("今天", today)}
        {column("之后", later)}
        {list.length === 0 && <p className="px-row text-[var(--text-muted)]">没有要提醒的事</p>}
      </div>
    </Page>
  );
}
