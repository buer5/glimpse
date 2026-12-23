import { useState, type ReactNode } from "react";
import { useHost } from "../../../shared/host";
import { ChevronLeftIcon, ChevronRightIcon, PlusIcon } from "../../../shared/icons";
import { todayKey } from "../../../shared/lifeParser";
import { PanelHint, PanelSection } from "../../../shared/panels";
import { itemsOn, useAgenda } from "../../../shared/planner/agenda";
import { DayEntries } from "../../../shared/planner/DayEntries";
import { EventForm } from "../../../shared/planner/EventForm";
import { QuickAdd } from "../../../shared/planner/QuickAdd";
import { dayAfter, dayOf, dayTitle, WEEKDAY, weekStart } from "../../../shared/schedule";
import { IconButton } from "../../../shared/ui";
import { PageHead } from "../../shell/Header";

/** Days listed below the week, the selected one first. */
const LISTED = 7;

/** A week to pick a day from, and that day with the ones after it. */
export function Events({ title }: { title: ReactNode }) {
  const { openConnections } = useHost();
  const today = todayKey();
  const [selected, setSelected] = useState(today);
  /** The entry that is open, on one of the days. */
  const [open, setOpen] = useState<{ day: string; key: string } | null>(null);
  const [writing, setWriting] = useState(false);
  const monday = weekStart(selected);
  // The week on show, and the days listed below when its last day is selected.
  const agenda = useAgenda(monday, 7 + LISTED);
  const shown = dayOf(selected);
  const listed = Array.from({ length: LISTED }, (_, i) => dayAfter(selected, i)).filter(
    (day) => day === selected || itemsOn(agenda, day).length > 0
  );

  return (
    <>
      <PageHead title={title} />
      <div className="panel-tools">
        <div className="flex items-center h-[34px] pl-row pr-[3px]">
          <h2 className="flex-1 font-semibold">
            <span className="font-mono-num">{shown.getFullYear()}</span> 年 <span className="font-mono-num">{shown.getMonth() + 1}</span> 月
          </h2>
          {selected !== today && (
            <button type="button" onClick={() => setSelected(today)} className="ui-link px-2 text-ui">
              回到今天
            </button>
          )}
          <IconButton label="上一周" size="sm" onClick={() => setSelected(dayAfter(selected, -7))}>
            <ChevronLeftIcon />
          </IconButton>
          <IconButton label="下一周" size="sm" onClick={() => setSelected(dayAfter(selected, 7))}>
            <ChevronRightIcon />
          </IconButton>
        </div>
        <div className="grid grid-cols-7">
          {Array.from({ length: 7 }, (_, i) => dayAfter(monday, i)).map((day) => (
            <button
              key={day}
              type="button"
              aria-label={dayTitle(day)}
              aria-pressed={day === selected}
              data-today={day === today}
              data-holds={itemsOn(agenda, day).length > 0}
              onClick={() => setSelected(day)}
              className="week-day"
            >
              {WEEKDAY[dayOf(day).getDay()]}
              <span>{dayOf(day).getDate()}</span>
            </button>
          ))}
        </div>
      </div>
      <div className="panel-page glass-scroll space-y-4">
        {listed.map((day) => (
          <PanelSection key={day} title={dayTitle(day)}>
            {itemsOn(agenda, day).length === 0 && <PanelHint>没有安排</PanelHint>}
            <DayEntries
              agenda={agenda}
              day={day}
              open={open?.day === day ? open.key : null}
              onOpen={(key) => setOpen(key ? { day, key } : null)}
            />
          </PanelSection>
        ))}
        {agenda.events.every((e) => !e.calendar) && (
          <button type="button" onClick={openConnections} className="ui-link px-row text-ui text-left">
            订阅 Google、Outlook、iCloud 或飞书日历
          </button>
        )}
      </div>
      <div className="panel-foot">
        {writing ? (
          <div className="ui-panel p-3">
            <EventForm event={null} day={selected} onClose={() => setWriting(false)} />
          </div>
        ) : (
          <QuickAdd
            target="event"
            label="说一句就能加日程"
            placeholder="周三下午两点和张总开会"
            lead={
              <IconButton label="自己填写" onClick={() => setWriting(true)}>
                <PlusIcon />
              </IconButton>
            }
          />
        )}
      </div>
    </>
  );
}
