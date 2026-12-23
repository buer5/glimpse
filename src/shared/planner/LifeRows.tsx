import { useState } from "react";
import { useHost } from "../host";
import { daysUntil, formatDaysLeft, shortMonthDay, todayKey } from "../lifeParser";
import { DateInput, TimeInput } from "../Pickers";
import { todoMeta, useTodoDraft, type Life } from "./life";
import type { AutoCareItem, CountdownItem, HabitItem, LifeNote, SyncedItem } from "../types";
import { Checkbox, InlineEdit, Segmented } from "../ui";
import { RowEnd } from "../panels";

const SERIF = '"Source Serif 4", "Source Han Serif SC", "Noto Serif SC", "SimSun", serif';

/** Due time, priority, list and reminder of a todo. The day is left out where it is today. */
const metaOf = (note: LifeNote) =>
  todoMeta(note)
    .map((p) => (p.clock && note.due_date === todayKey() ? { ...p, text: p.text.replace(/^今天 ?/, "") } : p))
    .filter((p) => p.text);

function TodoMeta({ parts }: { parts: ReturnType<typeof metaOf> }) {
  return (
    <span className="block max-w-[280px] truncate text-ui leading-[21px] text-[var(--text-muted)]">
      {parts.map((p, i) => (
        <span key={i}>
          {i > 0 && " · "}
          <span className={`${p.clock ? "font-mono-num" : ""} ${p.late ? "text-[var(--danger)]" : ""}`}>{p.text}</span>
        </span>
      ))}
    </span>
  );
}

const PRIORITIES = [
  { id: "0", label: "普通" },
  { id: "1", label: "重要" },
  { id: "2", label: "紧急" },
] as const;

/** A todo opened in place: what it says, when it is due, how much it matters and its list. */
function TodoEditor({ life, note, lists, onClose }: { life: Life; note: LifeNote; lists: string[]; onClose: () => void }) {
  const [text, setText] = useState(note.content);
  const draft = useTodoDraft(note, (notes) => {
    onClose();
    if (notes) life.setNotes(notes);
  });
  const save = async () => {
    const next = text.trim();
    if (next && next !== note.content) await life.renameNote(note.id, next);
    await draft.save();
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onClose();
      }}
      className="min-w-0 flex-1 space-y-2.5"
    >
      <input
        autoFocus
        aria-label="待办内容"
        value={text}
        onChange={(e) => setText(e.target.value)}
        className="block w-full bg-transparent outline-none leading-[21px]"
      />
      <div className="flex flex-wrap items-center gap-1.5">
        <DateInput ariaLabel="截止日期" value={draft.date} onChange={draft.setDate} clearable placeholder="哪天截止" className="!w-[128px]" />
        {draft.date && <TimeInput ariaLabel="截止时间" value={draft.time} onChange={draft.setTime} className="!w-[96px]" />}
        <input
          list={`todo-lists-${note.id}`}
          aria-label="清单"
          value={draft.list}
          onChange={(e) => draft.setList(e.target.value)}
          placeholder="清单"
          className="ui-input !w-[112px]"
        />
        <datalist id={`todo-lists-${note.id}`}>
          {lists.map((l) => (
            <option key={l} value={l} />
          ))}
        </datalist>
        <Segmented label="优先级" value={String(draft.priority) as "0" | "1" | "2"} options={PRIORITIES} onChange={(v) => draft.setPriority(Number(v))} />
        <span className="flex-1 min-w-0 text-ui text-[var(--danger)]">{draft.error}</span>
        <button type="button" onClick={onClose} className="ui-btn !bg-transparent">
          取消
        </button>
        <button type="submit" className="ui-btn-primary">
          保存
        </button>
      </div>
    </form>
  );
}

/** A todo. A click on its text opens it in place. */
export function TodoRow({ life, note, lists }: { life: Life; note: LifeNote; lists: string[] }) {
  const { chatAbout } = useHost();
  const [open, setOpen] = useState(false);
  const meta = metaOf(note);
  const check = (
    <Checkbox checked={note.done} label={`完成：${note.content}`} onChange={() => void life.toggleNote(note.id)} className="mt-[1.5px]" />
  );
  if (open) {
    return (
      <li data-active="true" className="ui-list-item life-row !py-3 flex items-start gap-3">
        {check}
        <TodoEditor life={life} note={note} lists={lists} onClose={() => setOpen(false)} />
      </li>
    );
  }
  return (
    <li data-row className="ui-list-item life-row flex items-start gap-3">
      {check}
      <div className="row-body min-w-0 flex-1 flex items-start gap-3">
        <button
          type="button"
          title="点开修改"
          onClick={() => setOpen(true)}
          className={`min-w-0 flex-1 text-left break-words cursor-pointer ${note.done ? "line-through text-[var(--text-muted)]" : ""}`}
        >
          {note.content}
        </button>
        <RowEnd
          long={meta.length > 1}
          items={[
            { label: "修改", onPick: () => setOpen(true) },
            !note.done && {
              label: "让 Glimpse 拆成几步",
              onPick: () => chatAbout(`帮我把这条待办拆成 2-3 个可直接执行的步骤：「${note.content}」`, true),
            },
            !note.done && !note.reminder_label && { label: "转为提醒", onPick: () => void life.remindOfNote(note) },
            { label: "删除", tone: "danger", apart: true, onPick: () => life.removeNote(note.id) },
          ]}
        >
          {meta.length > 0 && <TodoMeta parts={meta} />}
        </RowEnd>
      </div>
    </li>
  );
}

export function HabitRow({ life, habit }: { life: Life; habit: HabitItem }) {
  const [editing, setEditing] = useState(false);
  return (
    <li data-row className="ui-list-item life-row flex items-center gap-3">
      <Checkbox checked={habit.done_today} label={`今天完成：${habit.title}`} onChange={() => void life.toggleHabit(habit.id)} />
      {editing ? (
        <InlineEdit
          label="习惯名称"
          value={habit.title}
          onSave={(text) => void life.renameHabit(habit.id, text).then(() => setEditing(false))}
          onCancel={() => setEditing(false)}
        />
      ) : (
        <span onDoubleClick={() => setEditing(true)} className={`min-w-0 flex-1 truncate ${habit.done_today ? "text-[var(--text-muted)]" : ""}`}>
          {habit.title}
        </span>
      )}
      <RowEnd
        items={[
          { label: "改名字", onPick: () => setEditing(true) },
          { label: "删除", tone: "danger", apart: true, onPick: () => life.removeHabit(habit.id) },
        ]}
      >
        {habit.streak > 0 && <span className="text-ui font-mono-num text-[var(--text-muted)]">连续 {habit.streak} 天</span>}
      </RowEnd>
    </li>
  );
}

export function DateRow({ life, date }: { life: Life; date: CountdownItem }) {
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(date.title);
  const [day, setDay] = useState(date.target_date);
  const left = daysUntil(date.target_date);
  const edit = () => {
    setTitle(date.title);
    setDay(date.target_date);
    setEditing(true);
  };
  const save = () => {
    setEditing(false);
    const next = title.trim();
    if (next && day && (next !== date.title || day !== date.target_date)) void life.saveDate(date.id, next, day);
  };

  if (editing) {
    return (
      <li data-active="true" className="ui-list-item life-row flex flex-wrap items-center gap-1.5">
        <input
          autoFocus
          aria-label="名称"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.nativeEvent.isComposing) save();
            if (e.key === "Escape") {
              e.stopPropagation();
              setEditing(false);
            }
          }}
          className="ui-input flex-1 min-w-[96px]"
        />
        <DateInput ariaLabel="日期" value={day} onChange={setDay} className="!w-[128px]" />
        <button type="button" onClick={save} className="ui-btn-primary">
          保存
        </button>
      </li>
    );
  }
  return (
    <li data-row className="ui-list-item life-row flex items-center gap-3">
      <span onDoubleClick={edit} title={shortMonthDay(date.target_date)} className="min-w-0 flex-1 truncate">
        {date.title}
      </span>
      <RowEnd
        items={[
          { label: "修改", onPick: edit },
          { label: "挪到下个月同一天", onPick: () => void life.rollDate(date.id) },
          { label: "删除", tone: "danger", apart: true, onPick: () => life.removeDate(date.id) },
        ]}
      >
        <span className={`text-ui font-mono-num ${left >= 0 && left <= 3 ? "text-[var(--accent-text)]" : "text-[var(--text-muted)]"}`}>
          {formatDaysLeft(left)}
        </span>
      </RowEnd>
    </li>
  );
}

/** The day in a sentence, written in the evening, or now if you like. */
export function Summary({ life }: { life: Life }) {
  const { summary } = life;
  return (
    <div className="px-row pb-2 space-y-2">
      {summary && (
        <p className="text-title leading-[1.75]" style={{ fontFamily: SERIF }}>
          {summary.line}
        </p>
      )}
      {summary && summary.highlights.length > 0 && (
        <ul className="space-y-0.5 text-ui text-[var(--text-muted)]">
          {summary.highlights.map((line, i) => (
            <li key={i}>{line}</li>
          ))}
        </ul>
      )}
      <button type="button" disabled={life.summarizing} onClick={() => void life.summarize()} className="ui-link text-ui disabled:opacity-50">
        {life.summarizing ? "在写了" : summary ? "重写" : "现在写一份"}
      </button>
    </div>
  );
}

/** Something Glimpse did or noticed by itself: a workspace copy to apply, or an entry to take back. */
export function CareRow({ life, item }: { life: Life; item: AutoCareItem }) {
  const [expanded, setExpanded] = useState(false);
  const workspace = item.kind === "workspace";
  return (
    <li className="life-row">
      <div>{item.title}</div>
      {item.detail && <div className="mt-0.5 text-ui leading-relaxed text-[var(--text-muted)]">{item.detail}</div>}
      <div className="mt-1 flex items-center gap-3 text-ui">
        {workspace && item.preview && (
          <button type="button" onClick={() => setExpanded((v) => !v)} className="ui-link">
            {expanded ? "收起改动" : "查看改动"}
          </button>
        )}
        {workspace && item.apply_task && (
          <button type="button" data-tone="accent" onClick={() => life.applyCare(item)} className="ui-link">
            交给 Agent 应用
          </button>
        )}
        <button type="button" onClick={() => life.dismissCare(item.id)} className="ui-link">
          {workspace ? "忽略" : "撤销"}
        </button>
      </div>
      {expanded && item.preview && (
        <pre className="ui-inset mt-1.5 p-2.5 text-micro leading-relaxed font-code overflow-x-auto glass-scroll">
          {item.preview.split("\n").map((line, i) => (
            <div
              key={i}
              className={
                line.startsWith("+") ? "text-[var(--success)]" : line.startsWith("-") ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"
              }
            >
              {line}
            </div>
          ))}
        </pre>
      )}
    </li>
  );
}

/** Todos read from connected services; they are ticked off there. */
export function SyncedRows({ items }: { items: SyncedItem[] }) {
  return (
    <ul>
      {items.slice(0, 20).map((t) => (
        <li key={t.id} className="life-row flex items-center gap-3">
          <span className={`min-w-0 flex-1 truncate ${t.done ? "line-through text-[var(--text-muted)]" : ""}`}>{t.title}</span>
          <span className="shrink-0 text-ui font-mono-num text-[var(--text-muted)]">
            {[t.provider.toUpperCase(), t.due_date].filter(Boolean).join(" · ")}
          </span>
        </li>
      ))}
    </ul>
  );
}
