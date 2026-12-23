import { useState } from "react";
import { CustomSelect } from "../../shared/CustomSelect";
import { ChevronDownIcon } from "../../shared/icons";
import { byDue, ENTRY_KINDS, listsOf, useLife } from "../../shared/planner/life";
import type { EntryTargetKind } from "../../shared/types";
import { MenuButton } from "../../shared/menu";
import { Page, PageActions } from "../shell/Page";
import { Fold, PanelSection } from "../../shared/panels";
import { CareRow, DateRow, HabitRow, Summary, SyncedRows, TodoRow } from "../../shared/planner/LifeRows";
import { QuickAdd } from "../../shared/planner/QuickAdd";

/** Todos on the left; habits, special days and what Glimpse has to say on the right. Parts with nothing in them are
 *  left out: the line at the top makes any of them. */
export function TodoPage() {
  const life = useLife();
  const [kind, setKind] = useState<EntryTargetKind>("auto");
  const [listFilter, setListFilter] = useState("");
  const lists = listsOf(life.notes);
  const list = lists.includes(listFilter) ? listFilter : "";
  const notes = life.notes.filter((n) => !list || n.list_name === list);
  const groups = byDue(notes);
  const done = notes.filter((n) => n.done);
  const kept = life.habits.filter((h) => h.done_today).length;

  return (
    <Page>
      <PageActions>
        {lists.length > 0 && (
          <MenuButton
            label="看哪个清单"
            className="ui-trigger"
            items={[
              { label: "全部清单", checked: list === "", onPick: () => setListFilter("") },
              ...lists.map((l) => ({ label: l, checked: l === list, onPick: () => setListFilter(l) })),
            ]}
          >
            {list || "全部清单"}
            <ChevronDownIcon className="w-3.5 h-3.5 text-[var(--text-muted)]" />
          </MenuButton>
        )}
      </PageActions>
      <div className="grid grid-cols-[minmax(0,1fr)_minmax(280px,340px)] gap-x-10 items-start">
        <div className="space-y-5">
          <div>
            <QuickAdd target={kind} label="记一句" placeholder="记一句，会自动认出时间和分类">
              <CustomSelect ariaLabel="记成什么" value={kind} onChange={(v) => setKind(v as EntryTargetKind)} className="!w-[84px] shrink-0" options={ENTRY_KINDS} />
            </QuickAdd>
            {life.tip && <p className="px-row pt-1.5 text-ui text-[var(--text-muted)]">{life.tip}</p>}
          </div>
          {groups.length === 0 && <p className="px-row text-[var(--text-muted)]">没有要做的事</p>}
          {groups.map((g) => (
            <PanelSection key={g.title} title={g.title}>
              <ul>
                {g.notes.map((n) => (
                  <TodoRow key={n.id} life={life} note={n} lists={lists} />
                ))}
              </ul>
            </PanelSection>
          ))}
          {life.synced.length > 0 && (
            <PanelSection title="来自其他服务">
              <SyncedRows items={life.synced} />
            </PanelSection>
          )}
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

        <aside aria-label="习惯、日子和小结" className="space-y-5">
          {life.habits.length > 0 && (
            <PanelSection
              title="习惯"
              action={
                <span className="pr-[7px] font-mono-num text-ui text-[var(--text-muted)]">
                  {kept}/{life.habits.length}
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
          <div>
            {life.autoCare.length > 0 && (
              <Fold title="替你留心" value={`${life.autoCare.length} 件`} tone="accent">
                <ul>
                  {life.autoCare.map((item) => (
                    <CareRow key={item.id} life={life} item={item} />
                  ))}
                </ul>
              </Fold>
            )}
            <Fold title="今日小结" value={life.summary?.line ?? "还没写"}>
              <Summary life={life} />
            </Fold>
          </div>
        </aside>
      </div>
    </Page>
  );
}
