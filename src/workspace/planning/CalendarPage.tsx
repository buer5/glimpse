import { useState } from "react";
import { itemsOn, useAgenda, type Agenda, type DayItem } from "../../shared/planner/agenda";
import { DayEntries } from "../../shared/planner/DayEntries";
import { EventForm } from "../../shared/planner/EventForm";
import { useHost } from "../../shared/host";
import { ChevronLeftIcon, ChevronRightIcon, CloseIcon, PlusIcon } from "../../shared/icons";
import { todayKey } from "../../shared/lifeParser";
import { dayAfter, dayOf, momentKey, WEEKDAY, weekStart } from "../../shared/schedule";
import { IconButton } from "../../shared/ui";
import { PageActions } from "../shell/Page";
import { PanelHint, PanelSection } from "../../shared/panels";
import { QuickAdd } from "../../shared/planner/QuickAdd";
import { titleOf, WeekGrid } from "./WeekGrid";

const UPCOMING = 6;

/** The next things with a date after `day`. */
function upcoming(agenda: Agenda, day: string): { day: string; item: DayItem }[] {
  const dates = [
    ...agenda.events.map((e) => e.start.slice(0, 10)),
    ...agenda.reminders.map((r) => momentKey(new Date(r.due_at * 1000)).slice(0, 10)),
    ...agenda.notes.flatMap((n) => (n.done || !n.due_date ? [] : [n.due_date])),
    ...agenda.countdowns.map((c) => c.target_date),
  ];
  return [...new Set(dates)]
    .filter((d) => d > day)
    .sort()
    .flatMap((d) => itemsOn(agenda, d).map((item) => ({ day: d, item })))
    .slice(0, UPCOMING);
}

/** What stands beside the week: the chosen day, with one of its entries open or a new event being written. */
interface Beside {
  item: string | null;
  form: { time?: string } | null;
}

/** The week across the whole page. A day, an event or an empty hour opens the day beside it. */
export function CalendarPage() {
  const { openConnections } = useHost();
  const today = todayKey();
  const [selected, setSelected] = useState(today);
  const [beside, setBeside] = useState<Beside | null>(null);
  const monday = weekStart(selected);
  const agenda = useAgenda(monday, 14);
  const shown = dayOf(selected);

  /** Opens `day`; the same day once more closes it. */
  const show = (day: string, item: string | null = null) => {
    if (beside && !beside.form && !item && day === selected) {
      setBeside(null);
      return;
    }
    setSelected(day);
    setBeside({ item, form: null });
  };
  const write = (day: string, time?: string) => {
    setSelected(day);
    setBeside({ item: null, form: { time } });
  };
  const turn = (days: number) => {
    setSelected(dayAfter(selected, days));
    if (beside) setBeside({ item: null, form: null });
  };

  return (
    <div className="page-columns">
      <PageActions>
        {monday !== weekStart(today) && (
          <button type="button" onClick={() => setSelected(today)} className="ui-link px-2 text-ui">
            回到本周
          </button>
        )}
        <IconButton label="上一周" onClick={() => turn(-7)}>
          <ChevronLeftIcon />
        </IconButton>
        <h1 className="font-semibold">
          <span className="font-mono-num">{shown.getFullYear()}</span> 年 <span className="font-mono-num">{shown.getMonth() + 1}</span> 月
        </h1>
        <IconButton label="下一周" onClick={() => turn(7)}>
          <ChevronRightIcon />
        </IconButton>
        <IconButton label="新建日程" onClick={() => write(selected)} className="ml-2">
          <PlusIcon />
        </IconButton>
      </PageActions>

      <main className="ui-panel flex-1 overflow-x-auto overflow-y-hidden glass-scroll">
        <WeekGrid agenda={agenda} monday={monday} selected={beside && selected} onSelect={show} onNew={write} />
      </main>

      {beside && (
        <DaySide
          key={selected}
          agenda={agenda}
          day={selected}
          beside={beside}
          onBeside={setBeside}
          onShow={show}
          onSubscribe={agenda.events.every((e) => !e.calendar) ? openConnections : undefined}
        />
      )}
    </div>
  );
}

/** One day: what it holds, a line to add to it, and what comes after it. */
function DaySide({
  agenda,
  day,
  beside,
  onBeside,
  onShow,
  onSubscribe,
}: {
  agenda: Agenda;
  day: string;
  beside: Beside;
  onBeside: (next: Beside | null) => void;
  onShow: (day: string, item: string) => void;
  /** Set while no other calendar is subscribed to. */
  onSubscribe?: () => void;
}) {
  const at = dayOf(day);
  const name = day === todayKey() ? "今天" : `${at.getMonth() + 1} 月 ${at.getDate()} 日`;
  const next = upcoming(agenda, day);
  return (
    <aside aria-label="这一天" className="ui-panel ui-panel-rows slide-in w-[320px] shrink-0 overflow-y-auto glass-scroll space-y-5">
      <PanelSection
        title={`${name}，周${WEEKDAY[at.getDay()]}`}
        action={
          <IconButton label="收起" size="sm" onClick={() => onBeside(null)}>
            <CloseIcon />
          </IconButton>
        }
      >
        {beside.form ? (
          <div className="px-row pt-1 pb-3">
            <EventForm key={beside.form.time ?? ""} event={null} day={day} time={beside.form.time} onClose={() => onBeside({ item: null, form: null })} />
          </div>
        ) : (
          <QuickAdd quiet target="event" label="说一句就能加日程" placeholder="周三下午两点和张总开会" />
        )}
        <div className="pt-1">
          {itemsOn(agenda, day).length === 0 ? (
            <div className="py-2">
              <PanelHint>没有安排</PanelHint>
            </div>
          ) : (
            <DayEntries agenda={agenda} day={day} open={beside.item} onOpen={(item) => onBeside({ item, form: null })} />
          )}
        </div>
      </PanelSection>
      {next.length > 0 && (
        <PanelSection title="接下来">
          {next.map((n) => (
            <button
              key={n.item.key}
              type="button"
              onClick={() => onShow(n.day, n.item.key)}
              className="ui-line w-full flex items-baseline gap-2 text-left cursor-pointer"
            >
              <span className="w-[38px] shrink-0 font-mono-num text-ui text-[var(--text-muted)]">{n.day.slice(5).replace("-", "/")}</span>
              <span className="min-w-0 flex-1 truncate">{titleOf(n.item)}</span>
            </button>
          ))}
        </PanelSection>
      )}
      {onSubscribe && (
        <button type="button" onClick={onSubscribe} className="ui-link px-row pb-2 text-ui text-left">
          订阅 Google、Outlook、iCloud 或飞书日历
        </button>
      )}
    </aside>
  );
}
