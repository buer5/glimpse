import { useState } from "react";
import { Choice } from "../../shared/menu";
import { Fold, PanelSection } from "../../shared/panels";
import { byDue, ENTRY_KINDS, listsOf, useLife } from "../../shared/planner/life";
import { CareRow, DateRow, HabitRow, Summary, SyncedRows, TodoRow } from "../../shared/planner/LifeRows";
import { QuickAdd } from "../../shared/planner/QuickAdd";
import type { EntryTargetKind } from "../../shared/types";
import { EmptyState } from "../../shared/ui";
import { PageHead } from "../shell/Header";

/** Todos, habits, special days and the evening summary. Parts with nothing in them are left out: the line at the foot
 *  makes any of them. */
export function LifePage() {
  const life = useLife();
  const [kind, setKind] = useState<EntryTargetKind>("auto");
  const [listFilter, setListFilter] = useState("");
  const lists = listsOf(life.notes);
  const list = lists.includes(listFilter) ? listFilter : "";
  const notes = life.notes.filter((n) => !list || n.list_name === list);
  const due = byDue(notes);
  const done = notes.filter((n) => n.done);

  return (
    <>
      <PageHead
        title="随手记"
        actions={
          lists.length > 0 && (
            <Choice
              label="看哪个清单"
              value={list}
              options={[{ id: "", label: "全部清单" }, ...lists.map((id) => ({ id, label: id }))]}
              onChange={setListFilter}
            />
          )
        }
      />
      <div className="panel-page glass-scroll space-y-4">
        {life.autoCare.length > 0 && (
          <Fold title="替你留心" value={`${life.autoCare.length} 件`} tone="accent">
            <ul>
              {life.autoCare.map((item) => (
                <CareRow key={item.id} life={life} item={item} />
              ))}
            </ul>
          </Fold>
        )}
        {life.ready && due.length === 0 && <EmptyState>没有要做的事</EmptyState>}
        {due.map((g) => (
          <PanelSection key={g.title} title={g.title}>
            <ul>
              {g.notes.map((n) => (
                <TodoRow key={n.id} life={life} note={n} lists={lists} />
              ))}
            </ul>
          </PanelSection>
        ))}
        {life.habits.length > 0 && (
          <PanelSection
            title="习惯"
            action={
              <span className="pr-[7px] font-mono-num text-ui text-[var(--text-muted)]">
                {life.habits.filter((h) => h.done_today).length}/{life.habits.length}
              </span>
            }
          >
            <ul>
              {life.habits.map((h) => (
                <HabitRow key={h.id} life={life} habit={h} />
              ))}
            </ul>
          </PanelSection>
        )}
        {life.dates.length > 0 && (
          <PanelSection title="日子">
            <ul>
              {life.dates.map((d) => (
                <DateRow key={d.id} life={life} date={d} />
              ))}
            </ul>
          </PanelSection>
        )}
        {life.synced.length > 0 && (
          <PanelSection title="来自其他服务">
            <SyncedRows items={life.synced} />
          </PanelSection>
        )}
        <div>
          <Fold title="今日小结" value={life.summary?.line ?? "还没写"}>
            <Summary life={life} />
          </Fold>
          {done.length > 0 && (
            <Fold title="已完成" value={`${done.length} 条`}>
              <ul>
                {done.map((n) => (
                  <TodoRow key={n.id} life={life} note={n} lists={lists} />
                ))}
              </ul>
              <button type="button" onClick={life.clearDone} className="ui-link px-row py-2 text-ui">
                清空已完成
              </button>
            </Fold>
          )}
        </div>
      </div>
      <div className="panel-foot">
        {life.tip && <p className="px-row pb-1.5 text-ui text-[var(--text-muted)]">{life.tip}</p>}
        <QuickAdd target={kind} label="记一句" placeholder="记一句，会自动认出时间和分类">
          <Choice label="记成什么" value={kind} options={ENTRY_KINDS.map((k) => ({ id: k.value, label: k.label }))} onChange={setKind} />
        </QuickAdd>
      </div>
    </>
  );
}
