import { useEffect, useState } from "react";
import { api } from "../ipc";
import { REPEAT_LABEL, shortMonthDay, todayKey } from "../lifeParser";
import {
  compareOrder,
  EVENT_REPEAT_LABEL,
  eventLead,
  eventPlace,
  eventTouches,
  eventUntil,
  isAllDay,
  momentKey,
  useCalendarEvents,
} from "../schedule";
import type { CalendarEvent, CountdownItem, EventRepeat, LifeNote, LifeOverview, OwnEvent, ReminderItem } from "../types";
import { useReminders } from "./reminders";

export interface Agenda {
  events: CalendarEvent[];
  reminders: ReminderItem[];
  notes: LifeNote[];
  countdowns: CountdownItem[];
  /** The current minute, written the way events write theirs. */
  now: string;
  completeReminder: (id: string) => void;
  finishTodo: (id: string) => void;
}

/** Everything that has a date in the `days` days from `from`, kept up to date. */
export function useAgenda(from: string, days: number): Agenda {
  const events = useCalendarEvents(from, days);
  const { list: reminders, refresh } = useReminders();
  const [life, setLife] = useState<LifeOverview | null>(null);
  const [now, setNow] = useState(() => momentKey());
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
  return {
    events,
    reminders,
    notes: life?.notes ?? [],
    countdowns: life?.countdowns ?? [],
    now,
    completeReminder: (id) => void api.completeReminder(id).then(refresh),
    finishTodo: (id) => void api.toggleLifeNote(id).then((notes) => setLife((cur) => (cur ? { ...cur, notes } : cur))),
  };
}

/** One thing on a day. `order` puts whole days first, then clock times, then what has no time. */
export type DayItem = { key: string; order: string } & (
  | { kind: "event"; event: CalendarEvent; clash?: CalendarEvent }
  | { kind: "reminder"; reminder: ReminderItem; at: string }
  | { kind: "todo"; note: LifeNote; late: boolean }
  | { kind: "date"; countdown: CountdownItem }
);

/** The first other timed event that shares some of `event`'s time. */
function clashOf(event: CalendarEvent, others: CalendarEvent[]): CalendarEvent | undefined {
  if (isAllDay(event)) return undefined;
  return others.find((o) => o !== event && !isAllDay(o) && o.start < event.end && event.start < o.end);
}

/** What `day` holds, in order. Overdue todos show on today. */
export function itemsOn(agenda: Agenda, day: string): DayItem[] {
  const today = todayKey();
  const onDay = agenda.events.filter((e) => eventTouches(e, day));
  const items: DayItem[] = onDay.map((event) => ({
    kind: "event",
    key: `${event.id}@${event.start}`,
    order: isAllDay(event) ? "" : eventLead(event, day),
    event,
    clash: clashOf(event, onDay),
  }));
  for (const reminder of agenda.reminders) {
    const moment = momentKey(new Date(reminder.due_at * 1000));
    if (moment.startsWith(day)) items.push({ kind: "reminder", key: reminder.id, order: moment.slice(11), reminder, at: moment.slice(11) });
  }
  for (const note of agenda.notes) {
    if (note.done || !note.due_date) continue;
    const late = note.due_date < today;
    if (note.due_date === day || (day === today && late)) {
      items.push({ kind: "todo", key: note.id, order: late ? "~0" : (note.due_time ?? "~1"), note, late });
    }
  }
  for (const countdown of agenda.countdowns) {
    if (countdown.target_date === day) items.push({ kind: "date", key: countdown.id, order: "~2", countdown });
  }
  return items.sort((a, b) => compareOrder(a.order, b.order));
}

export interface ItemText {
  lead: string;
  tone: "accent" | "danger" | null;
  title: string;
  dim: boolean;
  /** Place, repeat, list and the like, as one muted line. */
  meta: string;
}

/** How `item` reads on `day`: when, what, and the rest. */
export function itemText(item: DayItem, day: string, now: string): ItemText {
  const line = (parts: (string | null | undefined | false)[]) => parts.filter(Boolean).join(" · ");
  switch (item.kind) {
    case "event": {
      const { event, clash } = item;
      const timed = !isAllDay(event);
      const running = timed && event.start <= now && now < event.end;
      return {
        lead: eventLead(event, day),
        tone: running ? "accent" : null,
        title: event.title,
        dim: timed && event.end <= now,
        meta: line([
          running && "进行中",
          eventUntil(event, day),
          eventPlace(event),
          event.repeat && EVENT_REPEAT_LABEL[event.repeat],
          event.calendar,
          clash && `和「${clash.title}」时间重叠`,
        ]),
      };
    }
    case "reminder": {
      const { reminder } = item;
      return { lead: item.at, tone: null, title: reminder.text, dim: false, meta: line(["提醒", reminder.repeat && REPEAT_LABEL[reminder.repeat]]) };
    }
    case "todo": {
      const { note, late } = item;
      return {
        lead: late ? "过期" : (note.due_time ?? "待办"),
        tone: late ? "danger" : null,
        title: note.content,
        dim: false,
        meta: line([
          (late || note.due_time) && "待办",
          late && `${shortMonthDay(note.due_date!)} 截止`,
          note.priority === 2 ? "紧急" : note.priority === 1 ? "重要" : null,
          note.list_name,
        ]),
      };
    }
    case "date":
      return { lead: "日子", tone: null, title: item.countdown.title, dim: false, meta: "" };
  }
}

export const EVENT_REPEATS = [
  { value: "", label: "不重复" },
  ...Object.entries(EVENT_REPEAT_LABEL).map(([value, label]) => ({ value, label })),
];

/**
 * An event being made, or `event` being changed: every occurrence of it when it repeats.
 * `time` (`HH:MM`) is where a new one starts; without it, the next full hour of today or nine in the morning.
 */
export function useEventDraft(event: OwnEvent | null, day: string, onSaved: () => void, time?: string) {
  const hour = day === todayKey() ? Math.min(new Date().getHours() + 1, 22) : 9;
  const starts = time ?? `${String(hour).padStart(2, "0")}:00`;
  const hourLater = momentKey(new Date(new Date(`${day}T${starts}`).getTime() + 3_600_000));
  const [title, setTitle] = useState(event?.title ?? "");
  const [allDay, setAllDay] = useState(event ? event.start.length === 10 : false);
  const [startDay, setStartDay] = useState(event?.start.slice(0, 10) ?? day);
  const [startTime, setStartTime] = useState(event?.start.slice(11) || starts);
  const [endDay, setEndDay] = useState(event?.end.slice(0, 10) ?? hourLater.slice(0, 10));
  const [endTime, setEndTime] = useState(event?.end.slice(11) || hourLater.slice(11));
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
      .then(onSaved)
      .catch((e) => setError(String(e)));
  };

  return {
    title,
    setTitle,
    allDay,
    setAllDay,
    startDay,
    startTime,
    moveStart,
    endDay,
    setEndDay,
    endTime,
    setEndTime,
    repeat,
    setRepeat,
    until,
    setUntil,
    location,
    setLocation,
    notes,
    setNotes,
    error,
    save,
  };
}
