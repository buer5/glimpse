import { useEffect, useState } from "react";
import { api } from "./ipc";
import { addDaysKey, daysUntil, shortMonthDay, todayKey } from "./lifeParser";
import type { CalendarEvent, EventRepeat } from "./types";

export const EVENT_REPEAT_LABEL: Record<EventRepeat, string> = {
  daily: "每天",
  workdays: "工作日",
  weekly: "每周",
  biweekly: "每两周",
  monthly: "每月",
  yearly: "每年",
};

export const WEEKDAY = ["日", "一", "二", "三", "四", "五", "六"];

export const dayOf = (key: string): Date => {
  const [y, m, d] = key.slice(0, 10).split("-").map(Number);
  return new Date(y, m - 1, d);
};

/** The day `offset` days after `key` (YYYY-MM-DD). */
export const dayAfter = (key: string, offset: number): string => addDaysKey(offset, dayOf(key));

/** The Monday of the week `key` is in. */
export const weekStart = (key: string): string => dayAfter(key, -((dayOf(key).getDay() + 6) % 7));

/** `今天，周四`, `12 月 15 日，周二`. */
export function dayTitle(key: string): string {
  const days = daysUntil(key);
  const at = dayOf(key);
  const name = days === 0 ? "今天" : days === 1 ? "明天" : days === -1 ? "昨天" : `${at.getMonth() + 1} 月 ${at.getDate()} 日`;
  return `${name}，周${WEEKDAY[at.getDay()]}`;
}

export const isAllDay = (e: CalendarEvent): boolean => e.start.length === 10;

/** Whether an event is on `day`; one that ends at midnight is not yet on the next day. */
export function eventTouches(e: CalendarEvent, day: string): boolean {
  const end = e.end.slice(0, 10);
  const last = e.end.endsWith(" 00:00") && e.end !== e.start ? dayAfter(end, -1) : end;
  return e.start.slice(0, 10) <= day && day <= last;
}

/** What stands before an event in the list of `day`: when it starts, or 全天. */
export function eventLead(e: CalendarEvent, day: string): string {
  if (!isAllDay(e) && e.start.startsWith(day)) return e.start.slice(11);
  return !isAllDay(e) && e.end.startsWith(day) ? "00:00" : "全天";
}

/** When an event ends, as seen on `day`: `到 16:00`, `到 12-12`. */
export function eventUntil(e: CalendarEvent, day: string): string | null {
  if (e.start === e.end) return null;
  if (isAllDay(e)) return `到 ${shortMonthDay(e.end)}`;
  return `到 ${e.end.startsWith(day) ? e.end.slice(11) : `${shortMonthDay(e.end.slice(0, 10))} ${e.end.slice(11)}`}`;
}

/** Orders by the code of the characters: clock times first, then keys that start with `~`. */
export const compareOrder = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/** `2026-12-08 15:04` for a moment, comparable with the times of events. */
export function momentKey(at = new Date()): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${todayKey(at)} ${two(at.getHours())}:${two(at.getMinutes())}`;
}

const LINK = /https?:\/\/[^\s<>"'，。）]+/;

/** The first link in an event's location or notes, usually the online meeting. */
export const eventLink = (e: CalendarEvent): string | null =>
  `${e.location ?? ""}\n${e.notes ?? ""}`.match(LINK)?.[0] ?? null;

/** The place without links, on one line. */
export const eventPlace = (e: CalendarEvent): string | null =>
  (e.location ?? "").replace(LINK, "").replace(/\s+/g, " ").trim() || null;

/** Events that touch the `days` days from `from`, kept up to date. */
export function useCalendarEvents(from: string, days: number): CalendarEvent[] {
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  useEffect(() => {
    let current = true;
    const load = () =>
      api.calendarEvents(from, days).then((list) => {
        if (current) setEvents(list);
      });
    load();
    const un1 = api.onLifeUpdated(load);
    const un2 = api.onCalendarUpdated(load);
    return () => {
      current = false;
      un1.then((fn) => fn());
      un2.then((fn) => fn());
    };
  }, [from, days]);
  return events;
}
