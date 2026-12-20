import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { CustomSelect } from "../../shared/CustomSelect";
import { api } from "../../shared/ipc";
import { ChatIcon, CheckIcon, ClockIcon, CloseIcon, EditIcon, RefreshIcon, TodayIcon } from "../../shared/icons";
import { daysUntil, formatDaysLeft, shortMonthDay } from "../../shared/lifeParser";
import type { AutoCareItem, EntryTargetKind, LifeNote, LifeOverview, SyncedItem } from "../../shared/types";
import { useHost } from "../../shared/host";
import { DateInput, TimeInput } from "../../shared/Pickers";

const SERIF = '"Source Serif 4", "Source Han Serif SC", "Noto Serif SC", "SimSun", serif';

const PRIORITY_OPTIONS = [
  { v: 0, label: "普通" },
  { v: 1, label: "重要" },
  { v: 2, label: "紧急" },
];

/** "今天 18:00", "明天", "12-15"; overdue once the day, or the time on it, has passed. */
function dueLabel(date: string, time: string | null, now = new Date()): { text: string; overdue: boolean } {
  const days = daysUntil(date, now);
  const day = days === 0 ? "今天" : days === 1 ? "明天" : days === -1 ? "昨天" : shortMonthDay(date);
  const hm = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  return { text: time ? `${day} ${time}` : day, overdue: days < 0 || (days === 0 && !!time && time < hm) };
}

/** Due time, priority, list and reminder of a todo, as one muted line. */
function TodoMeta({ note }: { note: LifeNote }) {
  const open = !note.done;
  const parts: ReactNode[] = [];
  if (note.due_date) {
    const due = dueLabel(note.due_date, note.due_time);
    const late = open && due.overdue;
    parts.push(
      <span key="due" className={`font-mono-num ${late ? "text-[var(--danger)]" : ""}`}>
        {late ? `${due.text} 已过期` : due.text}
      </span>
    );
  }
  if (note.priority > 0) {
    parts.push(
      <span key="priority" className={open && note.priority === 2 ? "text-[var(--danger)]" : ""}>
        {note.priority === 2 ? "紧急" : "重要"}
      </span>
    );
  }
  if (note.list_name) parts.push(<span key="list">{note.list_name}</span>);
  if (note.reminder_label) parts.push(<span key="reminder">已设 {note.reminder_label} 提醒</span>);
  if (parts.length === 0) return null;
  return (
    <span className="block mt-0.5 text-[11px] text-[var(--text-muted)]">
      {parts.flatMap((p, i) => (i === 0 ? [p] : [" · ", p]))}
    </span>
  );
}

/** Inline editor for a todo's due date and time, priority and list. */
function TodoDetails({
  note,
  lists,
  onClose,
}: {
  note: LifeNote;
  lists: string[];
  onClose: (notes?: LifeNote[]) => void;
}) {
  const [date, setDate] = useState(note.due_date ?? "");
  const [time, setTime] = useState(note.due_time ?? "");
  const [priority, setPriority] = useState(note.priority);
  const [list, setList] = useState(note.list_name ?? "");
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    try {
      const due = date ? (time ? `${date} ${time}` : date) : "";
      onClose(await api.updateLifeTodo(note.id, due, priority, list.trim()));
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="mt-1.5 mb-1 ml-[22px] space-y-1.5">
      <div className="flex items-center gap-1.5">
        <DateInput ariaLabel="截止日期" value={date} onChange={setDate} clearable placeholder="截止日期" className="!h-7 !w-[128px] px-1.5 text-[12px]" />
        <TimeInput ariaLabel="截止时间" value={time} disabled={!date} onChange={setTime} className="!h-7 !w-[84px] px-1.5 text-[12px]" />
        <div className="ui-seg">
          {PRIORITY_OPTIONS.map((opt) => (
            <button key={opt.v} type="button" data-active={priority === opt.v} onClick={() => setPriority(opt.v)}>
              {opt.label}
            </button>
          ))}
        </div>
      </div>
      <div className="flex items-center gap-1.5">
        <input
          list={`todo-lists-${note.id}`}
          aria-label="清单"
          value={list}
          onChange={(e) => setList(e.target.value)}
          placeholder="清单"
          className="ui-input !h-7 flex-1 min-w-0 px-1.5 text-[12px]"
        />
        <datalist id={`todo-lists-${note.id}`}>
          {lists.map((l) => (
            <option key={l} value={l} />
          ))}
        </datalist>
        <button
          type="button"
          onClick={() => onClose()}
          className="h-7 px-2.5 shrink-0 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer"
        >
          取消
        </button>
        <button type="button" onClick={() => void save()} className="ui-btn-primary shrink-0 !h-7 text-[12px]">
          保存
        </button>
      </div>
      {error && <p className="text-[11px] text-[var(--danger)]">{error}</p>}
    </div>
  );
}

function Section({
  title,
  right,
  first = false,
  children,
}: {
  title: string;
  right?: ReactNode;
  first?: boolean;
  children: ReactNode;
}) {
  return (
    <section className={`py-2.5 ${first ? "" : "border-t border-[var(--border-hairline)]"}`}>
      <div className="h-[18px] mb-1.5 flex items-center justify-between gap-2">
        <h3 className="text-[11px] font-semibold tracking-wide text-[var(--text-secondary)]">{title}</h3>
        {right}
      </div>
      {children}
    </section>
  );
}

function AutoCareRow({
  item,
  onDismiss,
  onApplyWorkspace,
}: {
  item: AutoCareItem;
  onDismiss: (id: string) => void;
  onApplyWorkspace: (item: AutoCareItem) => void;
}) {
  const [expanded, setExpanded] = useState(false);

  return (
    <li className="ui-list-item py-1.5 space-y-1">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="text-[12.5px] leading-snug text-[var(--text-primary)]">{item.title}</div>
          {item.detail && (
            <div className="mt-0.5 text-[11px] leading-relaxed text-[var(--text-muted)]">{item.detail}</div>
          )}
        </div>
        <button
          type="button"
          title={item.kind === "workspace" ? "忽略这条改动" : "撤销"}
          onClick={() => onDismiss(item.id)}
          className="ui-icon-btn !w-6 !h-6 shrink-0"
        >
          <CloseIcon className="w-3.5 h-3.5" />
        </button>
      </div>

      {item.kind === "workspace" ? (
        <div className="flex items-center gap-3 text-[11px]">
          {item.preview && (
            <button
              type="button"
              onClick={() => setExpanded((v) => !v)}
              className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              {expanded ? "收起改动" : "查看改动"}
            </button>
          )}
          {item.apply_task && (
            <button
              type="button"
              onClick={() => onApplyWorkspace(item)}
              className="text-[var(--accent)] hover:underline cursor-pointer"
            >
              交给 Agent 应用
            </button>
          )}
        </div>
      ) : (
        <div className="flex items-center gap-3 text-[11px]">
          <button
            type="button"
            onClick={() => onDismiss(item.id)}
            className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            撤销
          </button>
        </div>
      )}

      {expanded && item.preview && (
        <pre className="mt-1 p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11px] leading-relaxed font-mono-num overflow-x-auto glass-scroll">
          {item.preview.split("\n").map((line, idx) => {
            const cls = line.startsWith("+")
              ? "text-[var(--success)]"
              : line.startsWith("-")
                ? "text-[var(--danger)]"
                : "text-[var(--text-secondary)]";
            return (
              <div key={idx} className={cls}>
                {line}
              </div>
            );
          })}
        </pre>
      )}
    </li>
  );
}

export function LifeTab({ layout = "panel" }: { layout?: "panel" | "studio" }) {
  const { runAgentTask, submitAssistantEntry, chatAbout } = useHost();
  const [overview, setOverview] = useState<LifeOverview | null>(null);
  const [autoCareOpen, setAutoCareOpen] = useState(false);
  const [input, setInput] = useState("");
  const [targetKind, setTargetKind] = useState<EntryTargetKind>("auto");
  const [noteFilter, setNoteFilter] = useState<"all" | "open">("all");
  const [listFilter, setListFilter] = useState("");
  const [detailId, setDetailId] = useState<string | null>(null);
  const [busySummary, setBusySummary] = useState(false);
  const [editingHabitId, setEditingHabitId] = useState<string | null>(null);
  const [editingHabitText, setEditingHabitText] = useState("");
  const [editingNoteId, setEditingNoteId] = useState<string | null>(null);
  const [editingNoteText, setEditingNoteText] = useState("");
  const [editingCdId, setEditingCdId] = useState<string | null>(null);
  const [editingCdTitle, setEditingCdTitle] = useState("");
  const [editingCdDate, setEditingCdDate] = useState("");
  const cancelEditRef = useRef(false);

  const commitCountdownEdit = async (id: string, prevTitle: string, prevDate: string) => {
    if (cancelEditRef.current) {
      cancelEditRef.current = false;
      return;
    }
    const cleanTitle = editingCdTitle.trim();
    const cleanDate = editingCdDate.trim();
    setEditingCdId(null);
    if (!cleanTitle || !/^\d{4}-\d{2}-\d{2}$/.test(cleanDate)) return;
    if (cleanTitle === prevTitle && cleanDate === prevDate) return;
    const countdowns = await api.updateCountdown(id, cleanTitle, cleanDate);
    setOverview((cur) => (cur ? { ...cur, countdowns } : cur));
  };

  const commitHabitEdit = async (id: string, prevTitle: string) => {
    if (cancelEditRef.current) {
      cancelEditRef.current = false;
      return;
    }
    const clean = editingHabitText.trim();
    setEditingHabitId(null);
    if (!clean || clean === prevTitle) return;
    const habits = await api.updateHabit(id, clean);
    setOverview((cur) => (cur ? { ...cur, habits } : cur));
  };

  const commitNoteEdit = async (id: string, prevContent: string) => {
    if (cancelEditRef.current) {
      cancelEditRef.current = false;
      return;
    }
    const clean = editingNoteText.trim();
    setEditingNoteId(null);
    if (!clean || clean === prevContent) return;
    const notes = await api.updateLifeNote(id, clean);
    setOverview((cur) => (cur ? { ...cur, notes } : cur));
  };
  const [statusTip, setStatusTip] = useState<string | null>(null);

  useEffect(() => {
    if (!statusTip) return;
    const t = window.setTimeout(() => setStatusTip(null), 3500);
    return () => window.clearTimeout(t);
  }, [statusTip]);

  const [syncedTasks, setSyncedTasks] = useState<SyncedItem[]>([]);
  const load = useCallback(() => {
    api.getLifeOverview().then(setOverview).catch(() => {});
    api.listSyncedTasks().then(setSyncedTasks).catch(() => {});
  }, []);

  useEffect(() => {
    load();
    const un = api.onLifeUpdated(load);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);

  const handleSubmit = async () => {
    const rawText = input.trim();
    if (!rawText) return;
    const sent = await submitAssistantEntry({ target: targetKind, rawText });
    if (!sent) setStatusTip("正在回答上一条，等它说完再发");
  };

  const handleToggleHabit = async (id: string) => {
    const habits = await api.toggleHabit(id);
    setOverview((prev) => (prev ? { ...prev, habits } : prev));
  };

  const handleToggleNote = async (id: string) => {
    const notes = await api.toggleLifeNote(id);
    setOverview((prev) => (prev ? { ...prev, notes } : prev));
  };

  const handleNoteToReminder = async (id: string, text: string) => {
    const label = await api.convertNoteToReminder(id, text);
    setStatusTip(`已转为提醒 · ${label}`);
    load();
  };

  const handleApplyWorkspace = (item: AutoCareItem) => {
    if (!item.apply_task) return;
    runAgentTask(item.apply_task, `正在应用工作区副本：${item.workspace_path ?? item.title}`);
  };

  const handleRefreshSummary = async () => {
    setBusySummary(true);
    try {
      const summary = await api.generateEveningSummary();
      setOverview((prev) => (prev ? { ...prev, evening_summary: summary } : prev));
    } finally {
      setBusySummary(false);
    }
  };

  const autoCare = overview?.auto_care ?? [];
  const habits = overview?.habits ?? [];
  const countdowns = [...(overview?.countdowns ?? [])].sort(
    (a, b) => daysUntil(a.target_date) - daysUntil(b.target_date)
  );
  const notes = overview?.notes ?? [];
  const lists = [...new Set(notes.map((n) => n.list_name).filter((l): l is string => !!l))];
  const activeList = lists.includes(listFilter) ? listFilter : "";
  const visibleNotes = notes.filter(
    (n) => (noteFilter === "all" || !n.done) && (!activeList || n.list_name === activeList)
  );
  const summary = overview?.evening_summary ?? null;
  const doneHabits = habits.filter((h) => h.done_today).length;
  const hasDoneNotes = notes.some((n) => n.done);

  const autoCareSection = autoCare.length > 0 && (
    <Section
      title="替你留心"
      first={layout === "panel"}
      right={
        <button
          type="button"
          onClick={() => setAutoCareOpen((v) => !v)}
          className="text-[11px] font-mono-num text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
        >
          {autoCare.length} 项 · {autoCareOpen ? "收起" : "展开"}
        </button>
      }
    >
      {autoCareOpen ? (
        <ul className="divide-y divide-[var(--border-hairline)]">
          {autoCare.map((item) => (
            <AutoCareRow
              key={item.id}
              item={item}
              onDismiss={(id) => api.dismissAutoCare(id).then(load)}
              onApplyWorkspace={handleApplyWorkspace}
            />
          ))}
        </ul>
      ) : (
        <p className="py-1 text-[12px] text-[var(--text-muted)]">
          默认折叠，避免打断待办；点右上角「展开」查看 {autoCare.length} 条自动发现。
        </p>
      )}
    </Section>
  );

  const composerBar = (
    <div className={layout === "studio" ? "space-y-1.5" : "shrink-0 px-4 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1.5"}>
      {statusTip && (
        <div className="px-0.5 text-[11px] text-[var(--text-muted)] truncate">{statusTip}</div>
      )}
      <div className="flex items-center gap-1.5">
        <CustomSelect
          ariaLabel="添加到"
          placement={layout === "studio" ? "down" : "up"}
          value={targetKind}
          onChange={(val) => setTargetKind(val as EntryTargetKind)}
          className="!w-[74px] shrink-0 text-[11.5px]"
          options={[
            { value: "auto", label: "自动" },
            { value: "event", label: "日程" },
            { value: "note", label: "待办" },
            { value: "habit", label: "习惯" },
            { value: "countdown", label: "日子" },
            { value: "reminder", label: "提醒" },
          ]}
        />
        <input
          type="text"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === "Enter") handleSubmit();
          }}
          placeholder="记一句，交给 AI 整理并填入…"
          className="ui-input flex-1 min-w-0"
        />
        <button
          type="button"
          onClick={handleSubmit}
          disabled={!input.trim()}
          className="ui-btn-primary shrink-0"
        >
          发送
        </button>
      </div>
    </div>
  );

  if (layout === "studio") {
    return (
      <div className="max-w-[1160px] mx-auto px-8 py-6 space-y-6">
        <header className="flex flex-wrap items-center justify-between gap-4 border-b border-[var(--border-hairline)] pb-4">
          <h1 className="text-[18px] font-semibold tracking-tight">待办与随手记</h1>
          <div className="w-full max-w-[520px]">{composerBar}</div>
        </header>
        <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_360px] gap-8 items-start">
          <div className="min-w-0 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-5 py-3">
            <Section
              title="待办与随手记"
              first
              right={
                <div className="flex items-center gap-2">
                  {lists.length > 0 && (
                    <CustomSelect
                      ariaLabel="清单"
                      value={activeList}
                      onChange={setListFilter}
                      className="!w-[96px] !h-[22px] text-[11px]"
                      options={[{ value: "", label: "全部清单" }, ...lists.map((l) => ({ value: l, label: l }))]}
                    />
                  )}
                  {notes.length > 0 && (
                    <button
                      type="button"
                      onClick={() => setNoteFilter((v) => (v === "all" ? "open" : "all"))}
                      className={`text-[11px] cursor-pointer ${
                        noteFilter === "open" ? "text-[var(--accent)] font-medium" : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      {noteFilter === "open" ? "仅未完成" : "全部"}
                    </button>
                  )}
                  {hasDoneNotes && (
                    <button
                      type="button"
                      onClick={() => api.clearDoneLifeNotes().then(load)}
                      className="text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                    >
                      清理已勾
                    </button>
                  )}
                </div>
              }
            >
              {visibleNotes.length === 0 ? (
                <p className="py-4 text-[12.5px] text-[var(--text-muted)]">
                  {notes.length > 0 ? "这里没有未完成的待办" : "在右上角输入一句待办或随手记，支持自动识别截止时间与分类"}
                </p>
              ) : (
                <ul className="divide-y divide-[var(--border-hairline)]/60">
                  {visibleNotes.map((n) => (
                    <li key={n.id} data-active={detailId === n.id} className="ui-list-item py-2">
                      <div className="flex items-start justify-between gap-2">
                        <button
                          type="button"
                          onClick={() => handleToggleNote(n.id)}
                          className="flex items-start gap-2.5 min-w-0 flex-1 text-left cursor-pointer"
                        >
                          <span
                            className={`mt-[3px] w-4 h-4 rounded-[4px] border flex items-center justify-center shrink-0 transition-colors ${
                              n.done
                                ? "bg-[var(--accent)] border-[var(--accent)] text-white"
                                : "border-[var(--border-hairline)]"
                            }`}
                          >
                            {n.done && <CheckIcon className="w-3 h-3" />}
                          </span>
                          {editingNoteId === n.id ? (
                            <input
                              autoFocus
                              value={editingNoteText}
                              onClick={(e) => e.stopPropagation()}
                              onChange={(e) => setEditingNoteText(e.target.value)}
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  e.preventDefault();
                                  void commitNoteEdit(n.id, n.content);
                                } else if (e.key === "Escape") {
                                  e.preventDefault();
                                  e.stopPropagation();
                                  cancelEditRef.current = true;
                                  setEditingNoteId(null);
                                }
                              }}
                              onBlur={() => void commitNoteEdit(n.id, n.content)}
                              className="ui-input !h-6 px-1.5 text-[13px] w-full"
                            />
                          ) : (
                            <span className="min-w-0">
                              <span
                                onDoubleClick={(e) => {
                                  e.stopPropagation();
                                  setEditingNoteId(n.id);
                                  setEditingNoteText(n.content);
                                }}
                                title="双击编辑"
                                className={`text-[13px] leading-snug break-words ${
                                  n.done ? "line-through text-[var(--text-muted)]" : "text-[var(--text-primary)]"
                                }`}
                              >
                                {n.content}
                              </span>
                              <TodoMeta note={n} />
                            </span>
                          )}
                        </button>
                        <div className="ui-list-actions flex items-center gap-0.5 shrink-0">
                          <button type="button" title="编辑" onClick={() => { setEditingNoteId(n.id); setEditingNoteText(n.content); }} className="ui-icon-btn !w-6 !h-6">
                            <EditIcon className="w-3.5 h-3.5" />
                          </button>
                          <button type="button" title="截止时间、优先级和清单" onClick={() => setDetailId((cur) => (cur === n.id ? null : n.id))} className="ui-icon-btn !w-6 !h-6">
                            <TodayIcon className="w-3.5 h-3.5" />
                          </button>
                          {!n.done && (
                            <button type="button" title="问 Glimpse 拆解步骤" onClick={() => chatAbout(`帮我把这条待办拆成 2-3 个可直接执行的步骤：「${n.content}」`, true)} className="ui-icon-btn !w-6 !h-6">
                              <ChatIcon className="w-3.5 h-3.5" />
                            </button>
                          )}
                          {!n.reminder_label && !n.done && (
                            <button type="button" title="转为下一时段提醒" onClick={() => handleNoteToReminder(n.id, n.content)} className="ui-icon-btn !w-6 !h-6">
                              <ClockIcon className="w-3.5 h-3.5" />
                            </button>
                          )}
                          <button type="button" title="删除" onClick={() => api.deleteLifeNote(n.id).then(load)} className="ui-icon-btn !w-6 !h-6">
                            <CloseIcon className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                      {detailId === n.id && (
                        <TodoDetails
                          note={n}
                          lists={lists}
                          onClose={(updated) => {
                            setDetailId(null);
                            if (updated) setOverview((cur) => (cur ? { ...cur, notes: updated } : cur));
                          }}
                        />
                      )}
                    </li>
                  ))}
                </ul>
              )}
              {syncedTasks.length > 0 && (
                <div className="mt-4 pt-3 border-t border-[var(--border-hairline)]">
                  <div className="text-[11px] font-medium text-[var(--text-secondary)] mb-2">
                    外部待办同步 · {syncedTasks.filter((t) => !t.done).length} 未完成 · 共 {syncedTasks.length}
                  </div>
                  <ul className="space-y-1">
                    {syncedTasks.slice(0, 20).map((t) => (
                      <li key={t.id} className="py-1 flex items-center justify-between gap-2 text-[12px]">
                        <span className="flex items-center gap-2 min-w-0">
                          <span className={`w-3.5 h-3.5 rounded-[3px] border flex items-center justify-center shrink-0 ${t.done ? "bg-[var(--accent)] border-[var(--accent)] text-white" : "border-[var(--border-hairline)]"}`}>
                            {t.done && <CheckIcon className="w-2.5 h-2.5" />}
                          </span>
                          <span className={`truncate ${t.done ? "line-through text-[var(--text-muted)]" : "text-[var(--text-primary)]"}`}>
                            {t.title}
                          </span>
                        </span>
                        <span className="shrink-0 text-[10.5px] font-mono-num text-[var(--text-muted)]">
                          {[t.provider.toUpperCase(), t.due_date].filter(Boolean).join(" · ")}
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </Section>
          </div>

          <aside className="min-w-0 space-y-5">
            <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-5 py-3">
              <Section
                title="习惯"
                first
                right={
                  habits.length > 0 ? (
                    <div className="flex items-center gap-2">
                      <div className="ui-meter w-14">
                        <span style={{ width: `${Math.round((doneHabits / habits.length) * 100)}%` }} />
                      </div>
                      <span className="text-[11px] font-mono-num text-[var(--text-muted)]">
                        {doneHabits}/{habits.length}
                      </span>
                    </div>
                  ) : undefined
                }
              >
                {habits.length === 0 ? (
                  <p className="py-1 text-[12px] text-[var(--text-muted)]">写一句「每天…」就会自动记到这里</p>
                ) : (
                  <ul>
                    {habits.map((h) => (
                      <li key={h.id} className="ui-list-item h-7 flex items-center justify-between gap-2">
                        <button type="button" onClick={() => handleToggleHabit(h.id)} className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer">
                          <span className={`w-3.5 h-3.5 rounded-[3px] border flex items-center justify-center shrink-0 ${h.done_today ? "bg-[var(--accent)] border-[var(--accent)] text-white" : "border-[var(--border-hairline)]"}`}>
                            {h.done_today && <CheckIcon className="w-2.5 h-2.5" />}
                          </span>
                          <span className={`text-[12.5px] truncate ${h.done_today ? "line-through text-[var(--text-muted)]" : "text-[var(--text-primary)]"}`}>{h.title}</span>
                        </button>
                        <span className="font-mono-num text-[11px] text-[var(--text-muted)]">{h.streak} 天</span>
                      </li>
                    ))}
                  </ul>
                )}
              </Section>

              <Section title="重要日子">
                {countdowns.length === 0 ? (
                  <p className="py-1 text-[12px] text-[var(--text-muted)]">还没有倒计时或纪念日</p>
                ) : (
                  <ul>
                    {countdowns.map((c) => {
                      const days = daysUntil(c.target_date);
                      return (
                        <li key={c.id} className="ui-list-item py-1 flex items-center justify-between gap-2 text-[12.5px]">
                          <span className="truncate">{c.title}</span>
                          <span className="font-mono-num text-[11.5px] text-[var(--text-muted)] shrink-0">
                            {shortMonthDay(c.target_date)} · {formatDaysLeft(days)}
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </Section>

              <Section
                title="今日小结"
                right={
                  <button type="button" title="重写今日小结" disabled={busySummary} onClick={handleRefreshSummary} className="ui-icon-btn !w-5 !h-5">
                    <RefreshIcon className={`w-3 h-3 ${busySummary ? "animate-spin" : ""}`} />
                  </button>
                }
              >
                {summary ? (
                  <div className="space-y-1.5 pb-1">
                    <p className="text-[13px] leading-[1.7] text-[var(--text-primary)]" style={{ fontFamily: SERIF }}>
                      {summary.line}
                    </p>
                    {summary.highlights.length > 0 && (
                      <ul className="space-y-0.5 text-[11.5px] text-[var(--text-muted)]">
                        {summary.highlights.map((line, i) => (
                          <li key={i}>· {line}</li>
                        ))}
                      </ul>
                    )}
                  </div>
                ) : (
                  <p className="py-1 text-[12px] text-[var(--text-muted)]">点右上角生成今天的收尾小结</p>
                )}
              </Section>

              {autoCareSection}
            </div>
          </aside>
        </div>
      </div>
    );
  }

  return (
    <div className="h-full min-h-0 flex flex-col">
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-5 py-2">
        {autoCareSection}

        <Section
          title="习惯"
          first={autoCare.length === 0}
          right={
            habits.length > 0 ? (
              <div className="flex items-center gap-2">
                <div className="ui-meter w-14">
                  <span style={{ width: `${Math.round((doneHabits / habits.length) * 100)}%` }} />
                </div>
                <span className="text-[11px] font-mono-num text-[var(--text-muted)]">
                  {doneHabits}/{habits.length}
                </span>
              </div>
            ) : undefined
          }
        >
          {habits.length === 0 ? (
            <p className="py-1 text-[12px] text-[var(--text-muted)]">写一句「每天…」就会自动记到这里</p>
          ) : (
            <ul>
              {habits.map((h) => (
                <li key={h.id} className="ui-list-item h-7 flex items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => handleToggleHabit(h.id)}
                    className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer"
                  >
                    <span
                      className={`w-3.5 h-3.5 rounded-[3px] border flex items-center justify-center shrink-0 transition-colors ${
                        h.done_today
                          ? "bg-[var(--accent)] border-[var(--accent)] text-white"
                          : "border-[var(--border-hairline)]"
                      }`}
                    >
                      {h.done_today && <CheckIcon className="w-2.5 h-2.5" />}
                    </span>
                    {editingHabitId === h.id ? (
                      <input
                        autoFocus
                        value={editingHabitText}
                        onClick={(e) => e.stopPropagation()}
                        onChange={(e) => setEditingHabitText(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void commitHabitEdit(h.id, h.title);
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            e.stopPropagation();
                            cancelEditRef.current = true;
                            setEditingHabitId(null);
                          }
                        }}
                        onBlur={() => void commitHabitEdit(h.id, h.title)}
                        className="ui-input !h-6 px-1.5 text-[12.5px] w-full"
                      />
                    ) : (
                      <span
                        onDoubleClick={(e) => {
                          e.stopPropagation();
                          setEditingHabitId(h.id);
                          setEditingHabitText(h.title);
                        }}
                        title="双击编辑"
                        className={`text-[12.5px] truncate ${
                          h.done_today ? "line-through text-[var(--text-muted)]" : "text-[var(--text-primary)]"
                        }`}
                      >
                        {h.title}
                      </span>
                    )}
                  </button>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <div className="flex items-center gap-0.5" title={`近 7 日连续 ${Math.min(7, h.streak)} 天`}>
                      {Array.from({ length: 7 }, (_, i) => {
                        const filled = i >= 7 - Math.min(7, h.streak);
                        return (
                          <span
                            key={i}
                            className={`w-1.5 h-1.5 rounded-full ${
                              filled ? "bg-[var(--accent)]" : "bg-[var(--border-hairline)]"
                            }`}
                          />
                        );
                      })}
                    </div>
                    <span className="text-[11px] font-mono-num text-[var(--text-muted)]">
                      {h.streak > 0 ? `连续 ${h.streak} 天` : "今天起"}
                    </span>
                    <button
                      type="button"
                      title="编辑习惯"
                      onClick={() => {
                        setEditingHabitId(h.id);
                        setEditingHabitText(h.title);
                      }}
                      className="ui-list-actions ui-icon-btn !w-5 !h-5"
                    >
                      <EditIcon className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      title="删除习惯"
                      onClick={() => api.deleteHabit(h.id).then(load)}
                      className="ui-list-actions ui-icon-btn !w-5 !h-5"
                    >
                      <CloseIcon className="w-3 h-3" />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title="日子">
          {countdowns.length === 0 ? (
            <p className="py-1 text-[12px] text-[var(--text-muted)]">写上日期，比如「12月5日 交房租」</p>
          ) : (
            <ul>
              {countdowns.map((c) => {
                const days = daysUntil(c.target_date);
                return (
                  <li key={c.id} className="ui-list-item h-7 flex items-center justify-between gap-2 text-[12.5px]">
                    {editingCdId === c.id ? (
                      <div className="min-w-0 flex-1 flex items-center gap-1.5">
                        <input
                          autoFocus
                          value={editingCdTitle}
                          onChange={(e) => setEditingCdTitle(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              void commitCountdownEdit(c.id, c.title, c.target_date);
                            } else if (e.key === "Escape") {
                              e.preventDefault();
                              e.stopPropagation();
                              cancelEditRef.current = true;
                              setEditingCdId(null);
                            }
                          }}
                          className="ui-input !h-6 px-1.5 text-[12px] flex-1 min-w-0"
                        />
                        <input
                          value={editingCdDate}
                          onChange={(e) => setEditingCdDate(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              void commitCountdownEdit(c.id, c.title, c.target_date);
                            } else if (e.key === "Escape") {
                              e.preventDefault();
                              e.stopPropagation();
                              cancelEditRef.current = true;
                              setEditingCdId(null);
                            }
                          }}
                          onBlur={() => void commitCountdownEdit(c.id, c.title, c.target_date)}
                          placeholder="YYYY-MM-DD"
                          className="ui-input !h-6 !w-[88px] px-1.5 text-[11px] font-mono-num shrink-0"
                        />
                      </div>
                    ) : (
                      <>
                        <div
                          onDoubleClick={() => {
                            setEditingCdId(c.id);
                            setEditingCdTitle(c.title);
                            setEditingCdDate(c.target_date);
                          }}
                          title="双击编辑名称与日期"
                          className="min-w-0 flex items-center gap-2 truncate cursor-default"
                        >
                          <span className="text-[var(--text-primary)] truncate">{c.title}</span>
                          <span className="text-[11px] font-mono-num text-[var(--text-muted)]">
                            {shortMonthDay(c.target_date)}
                          </span>
                        </div>
                        <div className="flex items-center gap-1 shrink-0">
                          <span
                            className={`text-[11.5px] font-mono-num ${
                              days >= 0 && days <= 3 ? "text-[var(--accent)] font-medium" : "text-[var(--text-muted)]"
                            }`}
                          >
                            {formatDaysLeft(days)}
                          </span>
                          <button
                            type="button"
                            title="顺延到下个月同一天（适合房租/账单）"
                            onClick={() =>
                              api.rollCountdownNextMonth(c.id).then((countdowns) =>
                                setOverview((cur) => (cur ? { ...cur, countdowns } : cur))
                              )
                            }
                            className="ui-list-actions h-5 px-1 rounded-[4px] text-[10.5px] font-mono-num text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-subtle)] cursor-pointer"
                          >
                            +1月
                          </button>
                          <button
                            type="button"
                            title="编辑日子"
                            onClick={() => {
                              setEditingCdId(c.id);
                              setEditingCdTitle(c.title);
                              setEditingCdDate(c.target_date);
                            }}
                            className="ui-list-actions ui-icon-btn !w-5 !h-5"
                          >
                            <EditIcon className="w-3 h-3" />
                          </button>
                          <button
                            type="button"
                            title="删除日子"
                            onClick={() => api.deleteCountdown(c.id).then(load)}
                            className="ui-list-actions ui-icon-btn !w-5 !h-5"
                          >
                            <CloseIcon className="w-3 h-3" />
                          </button>
                        </div>
                      </>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </Section>

        <Section
          title="待办"
          right={
            <div className="flex items-center gap-2">
              {lists.length > 0 && (
                <CustomSelect
                  ariaLabel="清单"
                  value={activeList}
                  onChange={setListFilter}
                  className="!w-[92px] !h-[18px] text-[11px]"
                  options={[{ value: "", label: "全部清单" }, ...lists.map((l) => ({ value: l, label: l }))]}
                />
              )}
              {notes.length > 0 && (
                <button
                  type="button"
                  onClick={() => setNoteFilter((v) => (v === "all" ? "open" : "all"))}
                  className={`text-[11px] cursor-pointer ${
                    noteFilter === "open" ? "text-[var(--accent)] font-medium" : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  {noteFilter === "open" ? "仅未完成" : "全部"}
                </button>
              )}
              {hasDoneNotes && (
                <button
                  type="button"
                  onClick={() => api.clearDoneLifeNotes().then(load)}
                  className="text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  清理已勾
                </button>
              )}
            </div>
          }
        >
          {visibleNotes.length === 0 ? (
            <p className="py-1 text-[12px] text-[var(--text-muted)]">
              {notes.length > 0 ? "这里没有未完成的待办" : "想到要做的事就记一句，可以带上时间"}
            </p>
          ) : (
            <ul>
              {visibleNotes.map((n) => (
                <li key={n.id} data-active={detailId === n.id} className="ui-list-item py-1">
                  <div className="flex items-start justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => handleToggleNote(n.id)}
                    className="flex items-start gap-2 min-w-0 flex-1 text-left cursor-pointer"
                  >
                    <span
                      className={`mt-[3px] w-3.5 h-3.5 rounded-[3px] border flex items-center justify-center shrink-0 transition-colors ${
                        n.done
                          ? "bg-[var(--accent)] border-[var(--accent)] text-white"
                          : "border-[var(--border-hairline)]"
                      }`}
                    >
                      {n.done && <CheckIcon className="w-2.5 h-2.5" />}
                    </span>
                    {editingNoteId === n.id ? (
                      <input
                        autoFocus
                        value={editingNoteText}
                        onClick={(e) => e.stopPropagation()}
                        onChange={(e) => setEditingNoteText(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void commitNoteEdit(n.id, n.content);
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            e.stopPropagation();
                            cancelEditRef.current = true;
                            setEditingNoteId(null);
                          }
                        }}
                        onBlur={() => void commitNoteEdit(n.id, n.content)}
                        className="ui-input !h-6 px-1.5 text-[12.5px] w-full"
                      />
                    ) : (
                      <span className="min-w-0">
                        <span
                          onDoubleClick={(e) => {
                            e.stopPropagation();
                            setEditingNoteId(n.id);
                            setEditingNoteText(n.content);
                          }}
                          title="双击编辑"
                          className={`text-[12.5px] leading-snug break-words ${
                            n.done ? "line-through text-[var(--text-muted)]" : "text-[var(--text-primary)]"
                          }`}
                        >
                          {n.content}
                        </span>
                        <TodoMeta note={n} />
                      </span>
                    )}
                  </button>
                  <div className="ui-list-actions flex items-center gap-0.5 shrink-0">
                    <button
                      type="button"
                      title="编辑"
                      onClick={() => {
                        setEditingNoteId(n.id);
                        setEditingNoteText(n.content);
                      }}
                      className="ui-icon-btn !w-5 !h-5"
                    >
                      <EditIcon className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      title="截止时间、优先级和清单"
                      onClick={() => setDetailId((cur) => (cur === n.id ? null : n.id))}
                      className="ui-icon-btn !w-5 !h-5"
                    >
                      <TodayIcon className="w-3 h-3" />
                    </button>
                    {!n.done && (
                      <button
                        type="button"
                        title="问 Glimpse 拆解步骤"
                        onClick={() => chatAbout(`帮我把这条待办拆成 2-3 个可直接执行的步骤：「${n.content}」`, true)}
                        className="ui-icon-btn !w-5 !h-5"
                      >
                        <ChatIcon className="w-3 h-3" />
                      </button>
                    )}
                    {!n.reminder_label && !n.done && (
                      <button
                        type="button"
                        title="转为下一时段提醒"
                        onClick={() => handleNoteToReminder(n.id, n.content)}
                        className="ui-icon-btn !w-5 !h-5"
                      >
                        <ClockIcon className="w-3 h-3" />
                      </button>
                    )}
                    <button
                      type="button"
                      title="删除"
                      onClick={() => api.deleteLifeNote(n.id).then(load)}
                      className="ui-icon-btn !w-5 !h-5"
                    >
                      <CloseIcon className="w-3 h-3" />
                    </button>
                  </div>
                  </div>
                  {detailId === n.id && (
                    <TodoDetails
                      note={n}
                      lists={lists}
                      onClose={(updated) => {
                        setDetailId(null);
                        if (updated) setOverview((cur) => (cur ? { ...cur, notes: updated } : cur));
                      }}
                    />
                  )}
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section
          title="今日小结"
          right={
            <button
              type="button"
              title="重写今日小结"
              disabled={busySummary}
              onClick={handleRefreshSummary}
              className="ui-icon-btn !w-5 !h-5"
            >
              <RefreshIcon className={`w-3 h-3 ${busySummary ? "animate-spin" : ""}`} />
            </button>
          }
        >
          {summary ? (
            <div className="space-y-1.5 pb-1">
              <p className="text-[13.5px] leading-[1.7] text-[var(--text-primary)]" style={{ fontFamily: SERIF }}>
                {summary.line}
              </p>
              {summary.highlights.length > 0 && (
                <ul className="space-y-0.5 text-[11.5px] text-[var(--text-muted)]">
                  {summary.highlights.map((line, i) => (
                    <li key={i}>· {line}</li>
                  ))}
                </ul>
              )}
            </div>
          ) : (
            <p className="py-1 text-[12px] text-[var(--text-muted)]">点右上角生成今天的收尾小结</p>
          )}
        </Section>
      </div>

      <div className="shrink-0 px-4 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1.5">
        {statusTip && (
          <div className="px-0.5 text-[11px] text-[var(--text-muted)] truncate">{statusTip}</div>
        )}
        <div className="flex items-center gap-1.5">
          <CustomSelect
            ariaLabel="添加到"
            placement="up"
            value={targetKind}
            onChange={(val) => setTargetKind(val as EntryTargetKind)}
            className="!w-[74px] shrink-0 text-[11.5px]"
            options={[
              { value: "auto", label: "自动" },
              { value: "event", label: "日程" },
              { value: "note", label: "待办" },
              { value: "habit", label: "习惯" },
              { value: "countdown", label: "日子" },
              { value: "reminder", label: "提醒" },
            ]}
          />
          <input
            type="text"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === "Enter") handleSubmit();
            }}
            placeholder="记一句，交给 AI 整理并填入…"
            className="ui-input flex-1 min-w-0"
          />
          <button
            type="button"
            onClick={handleSubmit}
            disabled={!input.trim()}
            className="ui-btn-primary shrink-0"
          >
            发送
          </button>
        </div>
      </div>
    </div>
  );
}
