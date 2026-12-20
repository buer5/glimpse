import { useEffect, useState, type ReactNode } from "react";
import { CustomSelect } from "../../shared/CustomSelect";
import {
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  EditIcon,
  GlobeIcon,
  PlusIcon,
  TodayIcon,
  TrashIcon,
} from "../../shared/icons";
import { api } from "../../shared/ipc";
import { REPEAT_LABEL, shortMonthDay, todayKey } from "../../shared/lifeParser";
import {
  compareOrder,
  dayAfter,
  dayOf,
  dayTitle,
  EVENT_REPEAT_LABEL,
  eventLead,
  eventLink,
  eventPlace,
  eventTouches,
  eventUntil,
  isAllDay,
  momentKey,
  useCalendarEvents,
  WEEKDAY,
  weekStart,
} from "../../shared/schedule";
import type { CalendarEvent, EventRepeat, LifeOverview, OwnEvent, ScheduleView } from "../../shared/types";
import { useHost } from "../../shared/host";
import { DateInput, TimeInput } from "../../shared/Pickers";
import { RemindersView, useReminders } from "./RemindersView";
import { ArtifactsView } from "./ArtifactsView";
import { RoutinesView } from "./RoutinesView";

const VIEWS: { id: ScheduleView; label: string }[] = [
  { id: "events", label: "日程" },
  { id: "reminders", label: "提醒" },
  { id: "routines", label: "例行" },
  { id: "made", label: "成品" },
];

const REPEAT_OPTIONS = [
  { value: "", label: "不重复" },
  ...Object.entries(EVENT_REPEAT_LABEL).map(([value, label]) => ({ value, label })),
];

/** Days listed below the week, the selected one first. */
const LISTED_DAYS = 7;

export function ScheduleTab({ layout = "panel" }: { layout?: "panel" | "studio" }) {
  const { scheduleView, setScheduleView } = useHost();
  if (layout === "studio") {
    return (
      <div className="max-w-[1160px] mx-auto px-8 py-6 space-y-5">
        <header className="flex flex-wrap items-center justify-between gap-4 border-b border-[var(--border-hairline)] pb-4">
          <h1 className="text-[18px] font-semibold tracking-tight">日程与自动安排</h1>
          <div className="inline-flex items-center rounded-lg bg-[var(--bg-subtle)] p-0.5 text-[12px]">
            {VIEWS.map((v) => (
              <button
                key={v.id}
                type="button"
                onClick={() => setScheduleView(v.id)}
                className={`h-7 px-3 rounded-md cursor-pointer transition-colors ${
                  scheduleView === v.id
                    ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs"
                    : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                }`}
              >
                {v.label}
              </button>
            ))}
          </div>
        </header>
        {scheduleView === "events" ? (
          <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_360px] gap-8 items-start">
            <div className="min-w-0 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] py-3">
              <EventsView />
            </div>
            <aside className="min-w-0 space-y-5">
              <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] py-3">
                <div className="px-4 pb-2 text-[12px] font-medium text-[var(--text-secondary)]">即将到来的提醒</div>
                <RemindersView />
              </div>
              <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] py-3">
                <div className="px-4 pb-2 text-[12px] font-medium text-[var(--text-secondary)]">例行任务</div>
                <RoutinesView />
              </div>
            </aside>
          </div>
        ) : (
          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] py-3">
            {scheduleView === "reminders" ? (
              <RemindersView />
            ) : scheduleView === "routines" ? (
              <RoutinesView />
            ) : (
              <ArtifactsView />
            )}
          </div>
        )}
      </div>
    );
  }
  return (
    <div className="h-full min-h-0 flex flex-col">
      <div className="shrink-0 px-4 pt-1 pb-2">
        <div className="ui-seg ui-seg-fill">
          {VIEWS.map((v) => (
            <button key={v.id} type="button" data-active={scheduleView === v.id} onClick={() => setScheduleView(v.id)}>
              {v.label}
            </button>
          ))}
        </div>
      </div>
      <div className="flex-1 min-h-0">
        {scheduleView === "events" ? (
          <EventsView />
        ) : scheduleView === "reminders" ? (
          <RemindersView />
        ) : scheduleView === "routines" ? (
          <RoutinesView />
        ) : (
          <ArtifactsView />
        )}
      </div>
    </div>
  );
}

/** One thing on a day: when, what, and the rest in a muted line. */
function Entry({
  lead,
  tone = "text-[var(--text-secondary)]",
  title,
  dim = false,
  meta,
  actions,
  children,
}: {
  lead: string;
  tone?: string;
  title: string;
  dim?: boolean;
  meta: (string | null | undefined | false)[];
  actions?: ReactNode;
  children?: ReactNode;
}) {
  const line = meta.filter(Boolean).join(" · ");
  return (
    <div className="ui-list-item px-3 py-2 border-t first:border-t-0 border-[var(--border-hairline)]">
      <div className="grid grid-cols-[38px_minmax(0,1fr)_auto] items-start gap-2">
        <span className={`pt-px text-[12px] font-mono-num ${tone}`}>{lead}</span>
        <div className="min-w-0">
          <div className={`text-[13px] leading-snug break-words ${dim ? "text-[var(--text-muted)]" : ""}`}>{title}</div>
          {line && <div className="mt-0.5 text-[11px] text-[var(--text-muted)] break-words">{line}</div>}
        </div>
        <div className="ui-list-actions flex items-center">{actions}</div>
      </div>
      {children}
    </div>
  );
}

function CheckAction({ title, onClick }: { title: string; onClick: () => void }) {
  return (
    <button type="button" title={title} onClick={onClick} className="ui-icon-btn !w-6 !h-6">
      <CheckIcon className="w-3.5 h-3.5" />
    </button>
  );
}

/** The first other timed event that shares some of `event`'s time. */
function clashOf(event: CalendarEvent, others: CalendarEvent[]): CalendarEvent | undefined {
  if (isAllDay(event)) return undefined;
  return others.find((o) => o !== event && !isAllDay(o) && o.start < event.end && event.start < o.end);
}

function EventEntry({
  event,
  day,
  now,
  clash,
  onEdit,
}: {
  event: CalendarEvent;
  day: string;
  now: string;
  clash?: CalendarEvent;
  onEdit: () => void;
}) {
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState("");
  const timed = !isAllDay(event);
  const running = timed && event.start <= now && now < event.end;
  const link = eventLink(event);

  const remove = (onlyDay: string | null) => {
    api.deleteCalendarEvent(event.id, onlyDay).catch((e) => setError(String(e)));
  };

  return (
    <Entry
      lead={eventLead(event, day)}
      tone={running ? "text-[var(--accent)]" : undefined}
      title={event.title}
      dim={timed && event.end <= now}
      meta={[
        running && "进行中",
        eventUntil(event, day),
        eventPlace(event),
        event.repeat && EVENT_REPEAT_LABEL[event.repeat],
        event.calendar,
        clash && `和「${clash.title}」时间重叠`,
      ]}
      actions={
        <>
          {link && (
            <a href={link} target="_blank" rel="noreferrer" title={`打开 ${link}`} className="ui-icon-btn !w-6 !h-6">
              <GlobeIcon className="w-3.5 h-3.5" />
            </a>
          )}
          {!event.calendar && (
            <>
              <button type="button" title="编辑" onClick={onEdit} className="ui-icon-btn !w-6 !h-6">
                <EditIcon className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                title="删除"
                data-tone="danger"
                onClick={() => setDeleting((v) => !v)}
                className="ui-icon-btn !w-6 !h-6"
              >
                <TrashIcon className="w-3.5 h-3.5" />
              </button>
            </>
          )}
        </>
      }
    >
      {deleting && (
        <div className="mt-1.5 ml-[46px] flex items-center gap-3 text-[11.5px]">
          {event.repeat && (
            <button
              type="button"
              onClick={() => remove(event.start.slice(0, 10))}
              className="text-[var(--danger)] hover:underline cursor-pointer"
            >
              只取消这一次
            </button>
          )}
          <button type="button" onClick={() => remove(null)} className="text-[var(--danger)] hover:underline cursor-pointer">
            {event.repeat ? "删除每一次" : "确认删除"}
          </button>
          <button
            type="button"
            onClick={() => setDeleting(false)}
            className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            不删
          </button>
        </div>
      )}
      {error && <p className="mt-1 ml-[46px] text-[11px] text-[var(--danger)]">{error}</p>}
    </Entry>
  );
}

/** Makes an event, or changes `event`: every occurrence of it when it repeats. */
function EventForm({ event, day, onClose }: { event: OwnEvent | null; day: string; onClose: () => void }) {
  const [title, setTitle] = useState(event?.title ?? "");
  const [allDay, setAllDay] = useState(event ? event.start.length === 10 : false);
  const hour = day === todayKey() ? Math.min(new Date().getHours() + 1, 22) : 9;
  const clock = (h: number) => `${String(h).padStart(2, "0")}:00`;
  const [startDay, setStartDay] = useState(event?.start.slice(0, 10) ?? day);
  const [startTime, setStartTime] = useState(event?.start.slice(11) || clock(hour));
  const [endDay, setEndDay] = useState(event?.end.slice(0, 10) ?? day);
  const [endTime, setEndTime] = useState(event?.end.slice(11) || clock(hour + 1));
  const [repeat, setRepeat] = useState<EventRepeat | "">(event?.repeat ?? "");
  const [until, setUntil] = useState(event?.until ?? "");
  const [location, setLocation] = useState(event?.location ?? "");
  const [notes, setNotes] = useState(event?.notes ?? "");
  const [error, setError] = useState("");

  /** Moving the start takes the end along, so the event keeps its length. */
  const moveStart = (nextDay: string, nextTime: string) => {
    setStartDay(nextDay);
    setStartTime(nextTime);
    const at = (d: string, t: string) => new Date(`${d}T${t}`).getTime();
    const end = at(endDay, endTime) + at(nextDay, nextTime) - at(startDay, startTime);
    if (Number.isNaN(end)) return;
    const moved = momentKey(new Date(end));
    setEndDay(moved.slice(0, 10));
    setEndTime(moved.slice(11));
  };

  const save = () => {
    api
      .saveCalendarEvent(event?.id ?? null, {
        title,
        start: allDay ? startDay : `${startDay} ${startTime}`,
        end: allDay ? endDay : `${endDay} ${endTime}`,
        repeat: repeat || null,
        until: until || null,
        location: location || null,
        notes: notes || null,
      })
      .then(onClose)
      .catch((e) => setError(String(e)));
  };

  const label = "w-7 shrink-0 text-[11px] text-[var(--text-secondary)]";
  const dateInput = "!w-[132px]";
  const timeInput = "!w-[100px]";
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onClose();
      }}
      className="space-y-1.5"
    >
      <div className="flex items-center gap-1.5">
        <input
          autoFocus
          aria-label="标题"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          placeholder="标题"
          className="ui-input flex-1 min-w-0"
        />
        <div className="ui-seg shrink-0">
          <button type="button" data-active={!allDay} onClick={() => setAllDay(false)}>
            时段
          </button>
          <button type="button" data-active={allDay} onClick={() => setAllDay(true)}>
            全天
          </button>
        </div>
      </div>
      <div className="flex items-center gap-1.5">
        <span className={label}>开始</span>
        <DateInput ariaLabel="开始日期" value={startDay} onChange={(v) => moveStart(v, startTime)} className={dateInput} />
        {!allDay && <TimeInput ariaLabel="开始时间" value={startTime} onChange={(v) => moveStart(startDay, v)} className={timeInput} />}
      </div>
      <div className="flex items-center gap-1.5">
        <span className={label}>结束</span>
        <DateInput ariaLabel="结束日期" value={endDay} onChange={setEndDay} className={dateInput} />
        {!allDay && <TimeInput ariaLabel="结束时间" value={endTime} onChange={setEndTime} className={timeInput} />}
      </div>
      <div className="flex items-center gap-1.5">
        <span className={label}>重复</span>
        <CustomSelect
          ariaLabel="重复"
          value={repeat}
          options={REPEAT_OPTIONS}
          onChange={(v) => setRepeat(v as EventRepeat | "")}
          className="!w-[132px]"
        />
        {repeat && (
          <>
            <span className="shrink-0 text-[11px] text-[var(--text-secondary)]">到</span>
            <DateInput
              ariaLabel="重复到哪天为止"
              title="不填就一直重复"
              value={until}
              onChange={setUntil}
              clearable
              placeholder="一直重复"
              className={dateInput}
            />
          </>
        )}
      </div>
      <div className="flex items-center gap-1.5">
        <input aria-label="地点" value={location} onChange={(e) => setLocation(e.target.value)} placeholder="地点或会议链接" className="ui-input flex-1 min-w-0" />
        <input aria-label="备注" value={notes} onChange={(e) => setNotes(e.target.value)} placeholder="备注" className="ui-input flex-1 min-w-0" />
      </div>
      <div className="flex items-center justify-end gap-1.5">
        <span className={`flex-1 min-w-0 text-[11px] ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {error || (event?.repeat && "改动会用到每一次")}
        </span>
        <button type="button" onClick={onClose} className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
          取消
        </button>
        <button type="submit" disabled={!title.trim()} className="ui-btn-primary">
          保存
        </button>
      </div>
    </form>
  );
}

function EventsView() {
  const { submitAssistantEntry, openConnections } = useHost();
  const [selected, setSelected] = useState(() => todayKey());
  const [life, setLife] = useState<LifeOverview | null>(null);
  const [editing, setEditing] = useState<{ event: OwnEvent; day: string } | null>(null);
  const [adding, setAdding] = useState(false);
  const [input, setInput] = useState("");
  const [tip, setTip] = useState("");
  const [now, setNow] = useState(() => momentKey());
  const { list: reminders, refresh: refreshReminders } = useReminders();
  const monday = weekStart(selected);
  // The week on show, and the days listed below when its last day is selected.
  const events = useCalendarEvents(monday, 7 + LISTED_DAYS);
  const today = todayKey();

  useEffect(() => {
    const load = () => api.getLifeOverview().then(setLife).catch(() => {});
    load();
    const un = api.onLifeUpdated(load);
    const tick = window.setInterval(() => setNow(momentKey()), 30_000);
    return () => {
      un.then((fn) => fn());
      window.clearInterval(tick);
    };
  }, []);

  const finishTodo = (id: string) => {
    api.toggleLifeNote(id).then((notes) => setLife((prev) => (prev ? { ...prev, notes } : prev)));
  };

  /** What `day` holds, in order: whole days, then by time, then what has no time. */
  const entriesOn = (day: string): { key: string; order: string; node: ReactNode }[] => {
    const todos = (life?.notes ?? []).filter((n) => !n.done && n.due_date);
    const onDay = events.filter((e) => eventTouches(e, day));
    return [
      ...onDay
        .map((e) => ({
          key: `${e.id}@${e.start}`,
          order: isAllDay(e) ? "" : eventLead(e, day),
          node:
            editing?.event.id === e.id && editing.day === day ? (
              <div key={`${e.id}@${e.start}`} className="px-3 py-2.5 border-t first:border-t-0 border-[var(--border-hairline)]">
                <EventForm event={editing.event} day={day} onClose={() => setEditing(null)} />
              </div>
            ) : (
              <EventEntry
                key={`${e.id}@${e.start}`}
                event={e}
                day={day}
                now={now}
                clash={clashOf(e, onDay)}
                onEdit={() => api.calendarEvent(e.id).then((event) => setEditing({ event, day }))}
              />
            ),
        })),
      ...reminders
        .filter((r) => momentKey(new Date(r.due_at * 1000)).startsWith(day))
        .map((r) => {
          const at = momentKey(new Date(r.due_at * 1000)).slice(11);
          return {
            key: r.id,
            order: at,
            node: (
              <Entry
                key={r.id}
                lead={at}
                title={r.text}
                meta={["提醒", r.repeat && REPEAT_LABEL[r.repeat]]}
                actions={<CheckAction title="完成" onClick={() => api.completeReminder(r.id).then(refreshReminders)} />}
              />
            ),
          };
        }),
      ...todos
        .filter((n) => n.due_date === day || (day === today && n.due_date! < today))
        .map((n) => {
          const late = n.due_date! < today;
          return {
            key: n.id,
            order: late ? "~0" : n.due_time ?? "~1",
            node: (
              <Entry
                key={n.id}
                lead={late ? "过期" : n.due_time ?? "待办"}
                tone={late ? "text-[var(--danger)]" : undefined}
                title={n.content}
                meta={[
                  (late || n.due_time) && "待办",
                  late && `${shortMonthDay(n.due_date!)} 截止`,
                  n.priority === 2 ? "紧急" : n.priority === 1 ? "重要" : null,
                  n.list_name,
                ]}
                actions={<CheckAction title="完成" onClick={() => finishTodo(n.id)} />}
              />
            ),
          };
        }),
      ...(life?.countdowns ?? [])
        .filter((c) => c.target_date === day)
        .map((c) => ({ key: c.id, order: "~2", node: <Entry key={c.id} lead="日子" title={c.title} meta={[]} /> })),
    ].sort((a, b) => compareOrder(a.order, b.order));
  };

  const listed = Array.from({ length: LISTED_DAYS }, (_, i) => dayAfter(selected, i)).map((day) => ({ day, entries: entriesOn(day) }));
  const nothing = listed.every((d) => d.entries.length === 0);
  const shown = dayOf(selected);

  const send = async () => {
    const rawText = input.trim();
    if (!rawText) return;
    const sent = await submitAssistantEntry({ target: "event", rawText });
    if (!sent) setTip("正在回答上一条，等它说完再发");
  };

  return (
    <div className="h-full flex flex-col">
      <div className="shrink-0 px-4 pb-2 border-b border-[var(--border-hairline)]">
        <div className="h-7 flex items-center justify-between">
          <span className="text-[12px] font-semibold tabular-nums">
            {shown.getFullYear()} 年 {shown.getMonth() + 1} 月
          </span>
          <div className="flex items-center gap-0.5">
            {selected !== today && (
              <button type="button" onClick={() => setSelected(today)} className="ui-chip">
                回到今天
              </button>
            )}
            <button type="button" title="上一周" onClick={() => setSelected(dayAfter(selected, -7))} className="ui-icon-btn !w-6 !h-6">
              <ChevronLeftIcon className="w-3.5 h-3.5" />
            </button>
            <button type="button" title="下一周" onClick={() => setSelected(dayAfter(selected, 7))} className="ui-icon-btn !w-6 !h-6">
              <ChevronRightIcon className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
        <div className="grid grid-cols-7">
          {Array.from({ length: 7 }, (_, i) => dayAfter(monday, i)).map((day) => (
            <button
              key={day}
              type="button"
              aria-label={dayTitle(day)}
              aria-pressed={day === selected}
              onClick={() => setSelected(day)}
              className={`py-1 flex flex-col items-center gap-0.5 rounded-[6px] cursor-pointer ${
                day === selected ? "bg-[var(--accent-soft)]" : "hover:bg-[var(--bg-subtle)]"
              }`}
            >
              <span className="text-[10.5px] text-[var(--text-muted)]">{WEEKDAY[dayOf(day).getDay()]}</span>
              <span
                className={`text-[13px] font-mono-num ${
                  day === today || day === selected ? "font-semibold text-[var(--accent)]" : "text-[var(--text-primary)]"
                }`}
              >
                {dayOf(day).getDate()}
              </span>
              <span className={`w-1 h-1 rounded-full ${entriesOn(day).length > 0 ? "bg-[var(--text-muted)]" : ""}`} />
            </button>
          ))}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto glass-scroll px-4 py-3 space-y-3">
        {nothing ? (
          <div className="pt-12 flex flex-col items-center text-center gap-2 text-[var(--text-muted)]">
            <TodayIcon className="w-6 h-6" />
            <p className="text-[12px] leading-relaxed">
              这几天没有安排。说一句「周三下午两点和张总开会」就能加，
              <br />
              也可以
              <button type="button" onClick={openConnections} className="text-[var(--accent)] hover:underline cursor-pointer">
                订阅 Google、Outlook、iCloud 或飞书日历
              </button>
              。
            </p>
          </div>
        ) : (
          listed
            .filter((d) => d.entries.length > 0 || d.day === selected)
            .map(({ day, entries }) => (
              <section key={day}>
                <h3 className="px-1 pb-1 text-[11px] font-semibold text-[var(--text-secondary)]">{dayTitle(day)}</h3>
                {entries.length === 0 ? (
                  <p className="px-1 text-[12px] text-[var(--text-muted)]">没有安排</p>
                ) : (
                  <div className="rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)]">
                    {entries.map((e) => e.node)}
                  </div>
                )}
              </section>
            ))
        )}
      </div>

      <div className="shrink-0 px-4 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1.5">
        {tip && <p className="text-[11px] text-[var(--text-muted)]">{tip}</p>}
        {adding ? (
          <EventForm event={null} day={selected} onClose={() => setAdding(false)} />
        ) : (
          <div className="flex items-center gap-1.5">
            <button type="button" title="自己填写" onClick={() => setAdding(true)} className="ui-icon-btn !w-7 !h-7">
              <PlusIcon className="w-4 h-4" />
            </button>
            <input
              value={input}
              onChange={(e) => {
                setInput(e.target.value);
                setTip("");
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.nativeEvent.isComposing) void send();
              }}
              placeholder="周三下午两点和张总开会…"
              className="ui-input flex-1 min-w-0"
            />
            <button type="button" onClick={() => void send()} disabled={!input.trim()} className="ui-btn-primary shrink-0">
              发送
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
