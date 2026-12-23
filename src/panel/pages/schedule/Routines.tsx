import { useEffect, useState, type ReactNode } from "react";
import { PlusIcon } from "../../../shared/icons";
import { MenuButton } from "../../../shared/menu";
import { PanelSection } from "../../../shared/panels";
import { QuickAdd } from "../../../shared/planner/QuickAdd";
import { RoutineEntry, RoutineForm, RoutineTemplates } from "../../../shared/planner/RoutineParts";
import { draftOf, EMPTY_ROUTINE, ROUTINE_TEMPLATES, useRoutines, type RoutineDraft } from "../../../shared/planner/routines";
import type { Routine } from "../../../shared/types";
import { PageHead } from "../../shell/Header";

/** What runs by itself. One that is being written or changed takes the page. */
export function Routines({ title }: { title: ReactNode }) {
  const { list, refresh } = useRoutines();
  const [form, setForm] = useState<{ routine: Routine | null; draft: RoutineDraft } | null>(null);
  const [, setTick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(id);
  }, []);
  const start = (draft: RoutineDraft) => setForm({ routine: null, draft });
  const leave = () => {
    setForm(null);
    refresh();
  };

  if (form) {
    return (
      <>
        <PageHead title={form.routine ? "修改例行任务" : "新建例行任务"} onBack={leave} />
        <div className="panel-page glass-scroll">
          <div className="px-row">
            <RoutineForm routine={form.routine} draft={form.draft} onClose={leave} />
          </div>
        </div>
      </>
    );
  }
  return (
    <>
      <PageHead title={title} />
      <div className="panel-page glass-scroll">
        {list.map((r) => (
          <RoutineEntry key={r.id} routine={r} active={false} onChanged={refresh} onEdit={() => setForm({ routine: r, draft: draftOf(r) })} />
        ))}
        {list.length === 0 && (
          <PanelSection title="从现成的开始">
            <RoutineTemplates onPick={start} />
          </PanelSection>
        )}
      </div>
      <div className="panel-foot">
        <QuickAdd
          target="routine"
          label="说一句就能加例行任务"
          placeholder="每个工作日 8:30 汇总日程和天气"
          lead={
            <MenuButton
              label="新建例行任务"
              align="start"
              items={[
                { label: "自己写一个", onPick: () => start(EMPTY_ROUTINE) },
                { label: "从现成的开始", choices: ROUTINE_TEMPLATES.map((t) => ({ label: t.name, hint: t.when, onPick: () => start(t) })) },
              ]}
            >
              <PlusIcon />
            </MenuButton>
          }
        />
      </div>
    </>
  );
}
