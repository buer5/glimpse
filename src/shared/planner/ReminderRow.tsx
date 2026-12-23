import { useEffect, useState } from "react";
import { api } from "../ipc";
import { REPEAT_CYCLE, REPEAT_LABEL } from "../lifeParser";
import { minutesToMorning, relativeCountdown, reminderTime } from "./reminders";
import type { ReminderItem } from "../types";
import { Checkbox, InlineEdit } from "../ui";
import { RowEnd } from "../panels";

/** A reminder: when, what, and in its menu the ways to put it off, repeat it or drop it. */
export function ReminderRow({ reminder: r, onChanged, onNote }: { reminder: ReminderItem; onChanged: () => void; onNote: (text: string) => void }) {
  const [editing, setEditing] = useState(false);
  const [, setTick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(id);
  }, []);
  const act = (done: Promise<unknown>) => void done.catch(() => {}).then(onChanged);

  const complete = async () => {
    const res = await api.completeReminder(r.id).catch(() => null);
    if (res?.rotated) onNote(`「${r.text}」已顺延至下一周期`);
    onChanged();
  };
  const at = reminderTime(r.due_at).replace(/^今天 /, "");

  return (
    <div data-row className="ui-list-item ui-line flex items-start gap-3">
      <Checkbox
        checked={false}
        label={r.repeat ? `完成本次，顺延到下一周期：${r.text}` : `完成：${r.text}`}
        onChange={() => void complete()}
        className="mt-[1.5px]"
      />
      <span className={`shrink-0 font-mono-num text-[var(--text-muted)] ${at.includes(" ") ? "w-[88px]" : "w-[42px]"}`}>{at}</span>
      <div className="row-body min-w-0 flex-1 flex items-start gap-3">
        {editing ? (
          <InlineEdit
            label="提醒内容"
            value={r.text}
            onSave={(text) => {
              setEditing(false);
              act(api.updateReminder(r.id, text));
            }}
            onCancel={() => setEditing(false)}
          />
        ) : (
          <button type="button" title="点一下修改" onClick={() => setEditing(true)} className="min-w-0 flex-1 text-left break-words cursor-pointer">
            {r.text}
          </button>
        )}
        <RowEnd
          long={Boolean(r.repeat)}
          items={[
            { label: "推迟 15 分钟", onPick: () => act(api.snoozeReminder(r.id, 15)) },
            { label: "推迟 1 小时", onPick: () => act(api.snoozeReminder(r.id, 60)) },
            { label: "明早 9 点再说", onPick: () => act(api.snoozeReminder(r.id, minutesToMorning())) },
            {
              label: "重复",
              hint: r.repeat ? REPEAT_LABEL[r.repeat] : "只一次",
              apart: true,
              choices: REPEAT_CYCLE.map((repeat) => ({
                label: repeat ? REPEAT_LABEL[repeat] : "只一次",
                checked: (r.repeat ?? null) === repeat,
                onPick: () => act(api.setReminderRepeat(r.id, repeat)),
              })),
            },
            { label: "改内容", onPick: () => setEditing(true) },
            { label: "取消这条提醒", tone: "danger", apart: true, onPick: () => act(api.cancelReminders(r.id)) },
          ]}
        >
          <span className="text-ui leading-[21px] font-mono-num text-[var(--text-muted)]">
            {[r.repeat && REPEAT_LABEL[r.repeat], relativeCountdown(r.due_at)].filter(Boolean).join(" · ")}
          </span>
        </RowEnd>
      </div>
    </div>
  );
}
