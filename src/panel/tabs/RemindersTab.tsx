import { useCallback, useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import { ClockIcon, CloseIcon } from "../../shared/icons";
import { usePanelStore } from "../store";

type Reminder = Awaited<ReturnType<typeof api.listReminders>>[number];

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

export function useReminders() {
  const [list, setList] = useState<Reminder[]>([]);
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
          <div className="rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)]">
            {list.map((r) => (
              <div key={r.id} className="ui-row">
                <div className="min-w-0">
                  <div className="text-[13px] truncate">{r.text}</div>
                  <div className="text-[11px] font-mono-num text-[var(--text-muted)]">{reminderTime(r.due_at)}</div>
                </div>
                <button
                  type="button"
                  title="取消这条提醒"
                  onClick={() => api.cancelReminders(r.id).then(refresh)}
                  className="p-1 rounded-[6px] text-[var(--text-muted)] hover:text-[var(--danger)] hover:bg-[var(--bg-subtle)] cursor-pointer"
                >
                  <CloseIcon className="w-3.5 h-3.5" />
                </button>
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
            title="30m、2h、18:30、明天 09:00 或留空让 AI 决定"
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
