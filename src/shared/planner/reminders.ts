import { useCallback, useEffect, useState } from "react";
import { api } from "../ipc";
import type { ReminderItem } from "../types";

/** `今天 18:30`, `明天 09:00` or `12-01 09:00`. */
export function reminderTime(ts: number): string {
  const d = new Date(ts * 1000);
  const day = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const now = new Date();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const hm = d.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
  const diff = Math.round((day - today) / 86_400_000);
  if (diff === 0) return `今天 ${hm}`;
  if (diff === 1) return `明天 ${hm}`;
  return `${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")} ${hm}`;
}

/** "45 分钟后", for the next twelve hours. */
export function relativeCountdown(ts: number): string | null {
  const mins = Math.round((ts * 1000 - Date.now()) / 60_000);
  if (mins <= 0 || mins > 12 * 60) return null;
  if (mins < 60) return `${mins} 分钟后`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return m >= 10 ? `${h} 小时 ${m} 分后` : `${h} 小时后`;
}

/** Minutes until nine tomorrow morning, for putting a reminder off. */
export function minutesToMorning(): number {
  const now = new Date();
  const morning = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9, 0, 0);
  return Math.max(15, Math.round((morning.getTime() - now.getTime()) / 60_000));
}

/** Today's reminders, and those after today. */
export function splitByToday(list: ReminderItem[]): { today: ReminderItem[]; later: ReminderItem[] } {
  const now = new Date();
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() / 1000;
  return { today: list.filter((r) => r.due_at < midnight), later: list.filter((r) => r.due_at >= midnight) };
}

export function useReminders() {
  const [list, setList] = useState<ReminderItem[]>([]);
  const refresh = useCallback(() => {
    api.listReminders().then(setList).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const un = [api.onReminder(refresh), api.onReminderSet(refresh), api.onLifeUpdated(refresh)];
    return () => un.forEach((p) => p.then((fn) => fn()));
  }, [refresh]);
  return { list, refresh };
}
