import { notifyLifeChanged } from "./lifePreview";
import { todayKey } from "./lifeParser";
import type { CalendarEvent, CalendarSettings, EventFields, EventRepeat, OwnEvent } from "./types";

/** The calendar the browser preview shows; nothing here runs inside the app. */

const day = (key: string) => {
  const [y, m, d] = key.slice(0, 10).split("-").map(Number);
  return new Date(y, m - 1, d);
};
const after = (key: string, offset: number) => {
  const d = day(key);
  return todayKey(new Date(d.getFullYear(), d.getMonth(), d.getDate() + offset)) + key.slice(10);
};
const today = todayKey();

let events: OwnEvent[] = [
  { id: "e1", title: "站会", start: `${after(today, -7)} 09:30`, end: `${after(today, -7)} 09:45`, repeat: "workdays", until: null, location: "线上", notes: null },
  { id: "e2", title: "和设计组过首页", start: `${today} 15:00`, end: `${today} 16:00`, repeat: null, until: null, location: "三号会议室", notes: null },
  { id: "e3", title: "体检", start: after(today, 2), end: after(today, 2), repeat: null, until: null, location: "市一院", notes: "空腹" },
];

let settings: CalendarSettings = {
  feeds: [{ id: "f1", name: "工作日历", host: "calendar.google.com", checked_at: Math.floor(Date.now() / 1000) - 900, error: null }],
  alert_minutes: 10,
  sync_minutes: 15,
};

const subscribed: OwnEvent[] = [
  { id: "s1", title: "季度规划评审", start: `${after(today, 1)} 10:00`, end: `${after(today, 1)} 11:30`, repeat: null, until: null, location: "https://meet.google.com/abc-defg-hij", notes: null },
];

const STEP: Record<EventRepeat, number> = { daily: 1, workdays: 1, weekly: 7, biweekly: 14, monthly: 0, yearly: 0 };

function occursOn(e: OwnEvent, key: string): boolean {
  const first = e.start.slice(0, 10);
  if (key < first || (e.until && key > e.until)) return false;
  if (!e.repeat) return key === first;
  const d = day(key);
  const weekend = d.getDay() === 0 || d.getDay() === 6;
  if (e.repeat === "workdays" && weekend) return false;
  if (e.repeat === "monthly") return d.getDate() === day(first).getDate();
  if (e.repeat === "yearly") return key.slice(5) === first.slice(5);
  return Math.round((d.getTime() - day(first).getTime()) / 86_400_000) % STEP[e.repeat] === 0;
}

function item(e: OwnEvent, offset: number, calendar: string | null): CalendarEvent {
  const start = after(e.start, offset);
  const at = day(start);
  if (start.length > 10) at.setHours(Number(start.slice(11, 13)), Number(start.slice(14)));
  return { ...e, start, end: after(e.end, offset), start_at: at.getTime() / 1000, calendar };
}

export const previewCalendar = {
  between(from: string, days: number): CalendarEvent[] {
    const out: CalendarEvent[] = [];
    const last = after(from, days - 1);
    const add = (e: OwnEvent, calendar: string | null) => {
      // An event of several days that started before the window still shows in it.
      for (let i = -7; i < days; i++) {
        const key = after(from, i);
        if (!occursOn(e, key)) continue;
        const one = item(e, Math.round((day(key).getTime() - day(e.start).getTime()) / 86_400_000), calendar);
        if (one.end.slice(0, 10) >= from && one.start.slice(0, 10) <= last) out.push(one);
      }
    };
    events.forEach((e) => add(e, null));
    if (settings.feeds.length > 0) subscribed.forEach((e) => add(e, settings.feeds[0].name));
    return out.sort((a, b) => a.start_at - b.start_at);
  },
  get: (id: string) => events.find((e) => e.id === id)!,
  save(id: string | null, fields: EventFields): OwnEvent {
    const saved = { ...fields, id: id ?? crypto.randomUUID(), end: fields.end ?? fields.start };
    events = id ? events.map((e) => (e.id === id ? saved : e)) : [...events, saved];
    notifyLifeChanged();
    return saved;
  },
  delete(id: string) {
    events = events.filter((e) => e.id !== id);
    notifyLifeChanged();
  },
  settings: () => settings,
  setAlert: (alert_minutes: number) => (settings = { ...settings, alert_minutes }),
  setSync: (sync_minutes: number) => (settings = { ...settings, sync_minutes }),
  addFeed(url: string, name: string): CalendarSettings {
    const host = url.replace(/^\w+:\/\//, "").split("/")[0];
    const feed = { id: crypto.randomUUID(), name: name || host, host, checked_at: Math.floor(Date.now() / 1000), error: null };
    settings = { ...settings, feeds: [...settings.feeds, feed] };
    notifyLifeChanged();
    return settings;
  },
  removeFeed(id: string): CalendarSettings {
    settings = { ...settings, feeds: settings.feeds.filter((f) => f.id !== id) };
    notifyLifeChanged();
    return settings;
  },
};
