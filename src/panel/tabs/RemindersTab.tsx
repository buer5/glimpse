import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../shared/ipc";
import { CheckIcon, ClockIcon, CloseIcon, EditIcon, RepeatIcon } from "../../shared/icons";
import { REPEAT_CYCLE, REPEAT_LABEL } from "../../shared/lifeParser";
import type { ReminderItem } from "../../shared/types";
import { usePanelStore } from "../store";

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

function relativeCountdown(ts: number): string | null {
  const mins = Math.round((ts * 1000 - Date.now()) / 60_000);
  if (mins <= 0 || mins > 12 * 60) return null;
  if (mins < 60) return `${mins} 分钟后`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return m >= 10 ? `${h} 小时 ${m} 分后` : `${h} 小时后`;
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

export function RemindersTab() {
  const { submitAssistantEntry } = usePanelStore();
  const { list, refresh } = useReminders();
  const [when, setWhen] = useState("");
  const [text, setText] = useState("");
  const [msg, setMsg] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingText, setEditingText] = useState("");
  const cancelEditRef = useRef(false);
  const [, setTick] = useState(0);

  useEffect(() => {
    if (!msg) return;
    const t = window.setTimeout(() => setMsg(""), 3500);
    return () => window.clearTimeout(t);
  }, [msg]);

  useEffect(() => {
    const id = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(id);
  }, []);

  const commitEdit = async (r: ReminderItem) => {
    if (cancelEditRef.current) {
      cancelEditRef.current = false;
      return;
    }
    const clean = editingText.trim();
    setEditingId(null);
    if (!clean || clean === r.text) return;
    await api.updateReminder(r.id, clean).catch(() => {});
    refresh();
  };

  const handleComplete = async (r: ReminderItem) => {
    const res = await api.completeReminder(r.id).catch(() => null);
    if (res?.rotated) {
      setMsg(`「${r.text}」已顺延至下一周期`);
    }
    refresh();
  };

  const cycleRepeat = async (r: ReminderItem) => {
    const idx = REPEAT_CYCLE.indexOf(r.repeat ?? null);
    const next = REPEAT_CYCLE[(idx + 1) % REPEAT_CYCLE.length];
    await api.setReminderRepeat(r.id, next).catch(() => {});
    refresh();
  };

  const snoozeToTomorrowMorning = async (r: ReminderItem) => {
    const now = new Date();
    const tmr = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9, 0, 0);
    const mins = Math.max(15, Math.round((tmr.getTime() - now.getTime()) / 60_000));
    await api.snoozeReminder(r.id, mins).catch(() => {});
    refresh();
  };

  const add = async () => {
    if (!text.trim()) return;
    try {
      const content = text.trim();
      const whenHint = when.trim() || undefined;
      setWhen("");
      setText("");
      await submitAssistantEntry({
        source: "reminders",
        target: "reminder",
        rawText: content,
        whenHint,
      });
    } catch (e) {
      setMsg(String(e));
    }
  };

  const now = new Date();
  const endOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() / 1000;
  const todayList = list.filter((r) => r.due_at < endOfToday);
  const laterList = list.filter((r) => r.due_at >= endOfToday);
  const groups = [
    ...(todayList.length > 0 ? [{ title: "今天", items: todayList }] : []),
    ...(laterList.length > 0 ? [{ title: "之后", items: laterList }] : []),
  ];

  const renderRow = (r: ReminderItem) => {
    const countdown = relativeCountdown(r.due_at);
    return (
      <div key={r.id} className="ui-row ui-list-item gap-2">
        <button
          type="button"
          title={r.repeat ? "完成本次并顺延下一周期" : "完成这条提醒"}
          onClick={() => void handleComplete(r)}
          className="w-4 h-4 rounded-[4px] border border-[var(--border-strong)] hover:border-[var(--accent)] hover:text-[var(--accent)] flex items-center justify-center shrink-0 cursor-pointer transition-colors"
        >
          <CheckIcon className="w-2.5 h-2.5 opacity-0 hover:opacity-100" />
        </button>
        <div className="min-w-0 flex-1">
          {editingId === r.id ? (
            <input
              autoFocus
              value={editingText}
              onChange={(e) => setEditingText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void commitEdit(r);
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  cancelEditRef.current = true;
                  setEditingId(null);
                }
              }}
              onBlur={() => void commitEdit(r)}
              className="ui-input !h-6 px-1.5 text-[13px] w-full"
            />
          ) : (
            <div
              onDoubleClick={() => {
                setEditingId(r.id);
                setEditingText(r.text);
              }}
              title="双击编辑内容"
              className="text-[13px] truncate"
            >
              {r.text}
            </div>
          )}
          <div className="text-[11px] font-mono-num text-[var(--text-muted)]">
            {[r.repeat ? REPEAT_LABEL[r.repeat] : null, reminderTime(r.due_at), countdown].filter(Boolean).join(" · ")}
          </div>
        </div>
        <div className="ui-list-actions flex items-center gap-0.5 shrink-0">
          <button
            type="button"
            title="切换循环周期（单次 / 每天 / 工作日 / 每周 / 每月）"
            onClick={() => void cycleRepeat(r)}
            className={`h-5 px-1.5 rounded-[5px] text-[10.5px] flex items-center gap-0.5 cursor-pointer hover:bg-[var(--bg-subtle)] ${
              r.repeat ? "text-[var(--accent)]" : "text-[var(--text-muted)] hover:text-[var(--accent)]"
            }`}
          >
            <RepeatIcon className="w-2.5 h-2.5" />
            <span>{r.repeat ? REPEAT_LABEL[r.repeat] : "单次"}</span>
          </button>
          <button
            type="button"
            title="推迟 15 分钟"
            onClick={() => api.snoozeReminder(r.id, 15).then(refresh)}
            className="h-5 px-1.5 rounded-[5px] text-[10.5px] font-mono-num text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-subtle)] cursor-pointer"
          >
            +15m
          </button>
          <button
            type="button"
            title="推迟 1 小时"
            onClick={() => api.snoozeReminder(r.id, 60).then(refresh)}
            className="h-5 px-1.5 rounded-[5px] text-[10.5px] font-mono-num text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-subtle)] cursor-pointer"
          >
            +1h
          </button>
          <button
            type="button"
            title="顺延至明早 09:00"
            onClick={() => void snoozeToTomorrowMorning(r)}
            className="h-5 px-1.5 rounded-[5px] text-[10.5px] text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-subtle)] cursor-pointer"
          >
            明早
          </button>
          <button
            type="button"
            title="编辑"
            onClick={() => {
              setEditingId(r.id);
              setEditingText(r.text);
            }}
            className="ui-icon-btn !w-6 !h-6"
          >
            <EditIcon className="w-3 h-3" />
          </button>
          <button
            type="button"
            title="取消这条提醒"
            onClick={() => api.cancelReminders(r.id).then(refresh)}
            className="ui-icon-btn !w-6 !h-6 hover:!text-[var(--danger)]"
          >
            <CloseIcon className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>
    );
  };

  return (
    <div className="h-full flex flex-col">
      <div className="flex-1 overflow-y-auto glass-scroll px-4 py-3">
        {list.length === 0 ? (
          <div className="pt-16 flex flex-col items-center text-center gap-2 text-[var(--text-muted)]">
            <ClockIcon className="w-6 h-6" />
            <p className="text-[12px] leading-relaxed">
              在下面添加，或者在对话里说「半小时后提醒我喝水」。
              <br />
              到点时角落小球会提醒你。
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            {groups.map((g) => (
              <div key={g.title}>
                {groups.length > 1 && (
                  <div className="px-1 pb-1 flex items-center justify-between text-[11px] font-semibold text-[var(--text-secondary)]">
                    <span>{g.title}</span>
                    <span className="font-mono-num font-normal text-[var(--text-muted)]">{g.items.length}</span>
                  </div>
                )}
                <div className="rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)]">
                  {g.items.map(renderRow)}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
      <div className="shrink-0 px-4 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1.5">
        <div className="grid grid-cols-[112px_minmax(0,1fr)_auto] gap-1.5">
          <input
            value={when}
            onChange={(e) => setWhen(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && add()}
            placeholder="时间（可选）"
            title="支持：半小时后、今晚 20:00、明早、每天 09:30、工作日 18:00"
            className="ui-input font-mono-num"
          />
          <input
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && add()}
            placeholder="提醒内容，交给 AI 解析…"
            className="ui-input"
          />
          <button type="button" onClick={add} disabled={!text.trim()} className="ui-btn-primary shrink-0">
            发送
          </button>
        </div>
        {msg && <p className="text-[11px] text-[var(--text-muted)]">{msg}</p>}
      </div>
    </div>
  );
}
