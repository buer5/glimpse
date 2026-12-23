import { useEffect, useState } from "react";
import { CloseIcon, PlusIcon } from "../../shared/icons";
import { draftOf, EMPTY_ROUTINE, ROUTINE_TEMPLATES, useRoutines, type RoutineDraft } from "../../shared/planner/routines";
import type { Routine } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { MenuButton } from "../../shared/menu";
import { Page, PageActions } from "../shell/Page";
import { PanelSection } from "../../shared/panels";
import { QuickAdd } from "../../shared/planner/QuickAdd";
import { RoutineEntry, RoutineForm, RoutineTemplates } from "../../shared/planner/RoutineParts";

/** What runs by itself. A routine being written or changed stands beside the list. */
export function RoutinesPage() {
  const { list, refresh } = useRoutines();
  const [form, setForm] = useState<{ routine: Routine | null; draft: RoutineDraft } | null>(null);
  const [, setTick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(id);
  }, []);
  const start = (draft: RoutineDraft) => setForm({ routine: null, draft });

  return (
    <Page>
      <PageActions>
        <MenuButton
          label="新建例行任务"
          items={[
            { label: "自己写一个", onPick: () => start(EMPTY_ROUTINE) },
            { label: "从现成的开始", choices: ROUTINE_TEMPLATES.map((t) => ({ label: t.name, hint: t.when, onPick: () => start(t) })) },
          ]}
        >
          <PlusIcon />
        </MenuButton>
      </PageActions>
      <div className={form ? "grid grid-cols-[minmax(0,1fr)_380px] gap-x-6 items-start" : ""}>
        <div>
          <QuickAdd target="routine" label="说一句就能加例行任务" placeholder="每个工作日 8:30 汇总日程和天气" />
          <div className="pt-5">
            {list.length > 0 ? (
              <div className={form ? "" : "grid grid-cols-2 gap-x-8"}>
                {list.map((r) => (
                  <RoutineEntry
                    key={r.id}
                    routine={r}
                    active={form?.routine?.id === r.id}
                    onChanged={refresh}
                    onEdit={() => setForm({ routine: r, draft: draftOf(r) })}
                  />
                ))}
              </div>
            ) : (
              <PanelSection title="从现成的开始">
                <div className={form ? "" : "grid grid-cols-2 gap-x-8"}>
                  <RoutineTemplates onPick={start} />
                </div>
              </PanelSection>
            )}
          </div>
        </div>
        {form && (
          <aside aria-label="例行任务的设定" className="ui-panel ui-panel-rows slide-in">
            <PanelSection
              title={form.routine ? "修改例行任务" : "新建例行任务"}
              action={
                <IconButton label="收起" size="sm" onClick={() => setForm(null)}>
                  <CloseIcon />
                </IconButton>
              }
            >
              <div className="px-row pt-1 pb-3">
                <RoutineForm
                  key={`${form.routine?.id ?? ""} ${form.draft.name}`}
                  routine={form.routine}
                  draft={form.draft}
                  onClose={() => {
                    setForm(null);
                    refresh();
                  }}
                />
              </div>
            </PanelSection>
          </aside>
        )}
      </div>
    </Page>
  );
}
