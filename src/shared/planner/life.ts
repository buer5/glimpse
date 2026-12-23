import { useCallback, useEffect, useState } from "react";
import { useHost } from "../host";
import { api } from "../ipc";
import { daysUntil, shortMonthDay, todayKey } from "../lifeParser";
import type { AutoCareItem, EntryTargetKind, LifeNote, LifeOverview, SyncedItem } from "../types";

/** Todos, habits, special days and the evening summary, with everything that can be done to them. */
export function useLife() {
  const { runAgentTask } = useHost();
  const [overview, setOverview] = useState<LifeOverview | null>(null);
  const [synced, setSynced] = useState<SyncedItem[]>([]);
  const [tip, setTip] = useState("");
  const [summarizing, setSummarizing] = useState(false);

  const load = useCallback(() => {
    api.getLifeOverview().then(setOverview).catch(() => {});
    api.listSyncedTasks().then(setSynced).catch(() => {});
  }, []);
  useEffect(() => {
    load();
    const un = api.onLifeUpdated(load);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);
  useEffect(() => {
    if (!tip) return;
    const t = window.setTimeout(() => setTip(""), 3500);
    return () => window.clearTimeout(t);
  }, [tip]);

  const patch = (part: Partial<LifeOverview>) => setOverview((cur) => (cur ? { ...cur, ...part } : cur));

  return {
    /** Whether it has been read yet. */
    ready: overview !== null,
    notes: overview?.notes ?? [],
    habits: overview?.habits ?? [],
    dates: [...(overview?.countdowns ?? [])].sort((a, b) => daysUntil(a.target_date) - daysUntil(b.target_date)),
    summary: overview?.evening_summary ?? null,
    autoCare: overview?.auto_care ?? [],
    synced,
    tip,
    setTip,
    summarizing,

    setNotes: (notes: LifeNote[]) => patch({ notes }),
    toggleNote: async (id: string) => patch({ notes: await api.toggleLifeNote(id) }),
    renameNote: async (id: string, text: string) => patch({ notes: await api.updateLifeNote(id, text) }),
    removeNote: (id: string) => void api.deleteLifeNote(id).then(load),
    clearDone: () => void api.clearDoneLifeNotes().then(load),
    remindOfNote: async (note: LifeNote) => {
      const label = await api.convertNoteToReminder(note.id, note.content);
      setTip(`已转为提醒 · ${label}`);
      load();
    },
    toggleHabit: async (id: string) => patch({ habits: await api.toggleHabit(id) }),
    renameHabit: async (id: string, text: string) => patch({ habits: await api.updateHabit(id, text) }),
    removeHabit: (id: string) => void api.deleteHabit(id).then(load),
    saveDate: async (id: string, title: string, day: string) => patch({ countdowns: await api.updateCountdown(id, title, day) }),
    rollDate: async (id: string) => patch({ countdowns: await api.rollCountdownNextMonth(id) }),
    removeDate: (id: string) => void api.deleteCountdown(id).then(load),
    summarize: async () => {
      setSummarizing(true);
      try {
        patch({ evening_summary: await api.generateEveningSummary() });
      } finally {
        setSummarizing(false);
      }
    },
    dismissCare: (id: string) => void api.dismissAutoCare(id).then(load),
    applyCare: (item: AutoCareItem) => {
      if (item.apply_task) runAgentTask(item.apply_task, `正在应用工作区副本：${item.workspace_path ?? item.title}`);
    },
  };
}

export type Life = ReturnType<typeof useLife>;

/** What a line typed on the todo page can become. */
export const ENTRY_KINDS: { value: EntryTargetKind; label: string }[] = [
  { value: "auto", label: "自动" },
  { value: "event", label: "日程" },
  { value: "note", label: "待办" },
  { value: "habit", label: "习惯" },
  { value: "countdown", label: "日子" },
  { value: "reminder", label: "提醒" },
];

export const listsOf = (notes: LifeNote[]): string[] => [...new Set(notes.map((n) => n.list_name).filter((l): l is string => !!l))];

/** Todos by when they are due, the most pressing first in each part. */
export function byDue(notes: LifeNote[]): { title: string; notes: LifeNote[] }[] {
  const today = todayKey();
  const due = (n: LifeNote) => `${n.due_date ?? "9999"} ${n.due_time ?? "99"}`;
  const open = notes.filter((n) => !n.done).sort((a, b) => due(a).localeCompare(due(b)) || b.priority - a.priority);
  return [
    { title: "今天", notes: open.filter((n) => n.due_date && n.due_date <= today) },
    { title: "之后", notes: open.filter((n) => n.due_date && n.due_date > today) },
    { title: "没定时间", notes: open.filter((n) => !n.due_date) },
  ].filter((g) => g.notes.length > 0);
}

/** "今天 18:00", "明天", "12-15"; overdue once the day, or the time on it, has passed. */
export function dueLabel(date: string, time: string | null, now = new Date()): { text: string; overdue: boolean } {
  const days = daysUntil(date, now);
  const day = days === 0 ? "今天" : days === 1 ? "明天" : days === -1 ? "昨天" : shortMonthDay(date);
  const hm = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  return { text: time ? `${day} ${time}` : day, overdue: days < 0 || (days === 0 && !!time && time < hm) };
}

/** Due time, priority, list and reminder of a todo, in the order they are read. */
export function todoMeta(note: LifeNote): { text: string; late?: boolean; clock?: boolean }[] {
  const parts: { text: string; late?: boolean; clock?: boolean }[] = [];
  if (note.due_date) {
    const due = dueLabel(note.due_date, note.due_time);
    const late = !note.done && due.overdue;
    parts.push({ text: late ? `${due.text} 已过期` : due.text, late, clock: true });
  }
  if (note.priority > 0) parts.push({ text: note.priority === 2 ? "紧急" : "重要", late: !note.done && note.priority === 2 });
  if (note.list_name) parts.push({ text: note.list_name });
  if (note.reminder_label) parts.push({ text: `已设 ${note.reminder_label} 提醒` });
  return parts;
}

/** A todo's due time, priority and list while they are being changed. */
export function useTodoDraft(note: LifeNote, onClose: (notes?: LifeNote[]) => void) {
  const [date, setDate] = useState(note.due_date ?? "");
  const [time, setTime] = useState(note.due_time ?? "");
  const [priority, setPriority] = useState(note.priority);
  const [list, setList] = useState(note.list_name ?? "");
  const [error, setError] = useState("");
  const save = async () => {
    try {
      const due = date ? (time ? `${date} ${time}` : date) : "";
      onClose(await api.updateLifeTodo(note.id, due, priority, list.trim()));
    } catch (e) {
      setError(String(e));
    }
  };
  return { date, setDate, time, setTime, priority, setPriority, list, setList, error, save };
}
