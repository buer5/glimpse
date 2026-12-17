import { useCallback, useEffect, useState } from "react";
import { CustomSelect } from "../../shared/CustomSelect";
import { EditIcon, FolderOpenIcon, PlayIcon, PlusIcon, RepeatIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { ROUTINE_WATCHING, type Routine, type RoutineRepeat } from "../../shared/types";
import { useHost } from "../../shared/host";
import { reminderTime } from "./RemindersView";
import { Switch } from "./settingsUi";

type RepeatChoice = RoutineRepeat | "none";

const REPEAT_OPTIONS: { value: RepeatChoice; label: string }[] = [
  { value: "daily", label: "每天" },
  { value: "workdays", label: "工作日" },
  { value: "weekends", label: "周末" },
  { value: "weekly", label: "每周" },
  { value: "monthly", label: "每月" },
  { value: "hourly", label: "每小时" },
  { value: "watch", label: "有新文件时" },
  { value: "none", label: "只一次" },
];

interface Draft {
  name: string;
  at: string;
  repeat: RepeatChoice;
  prompt: string;
  folder: string;
  watchUrl: string;
}

const EMPTY: Draft = { name: "", at: "", repeat: "daily", prompt: "", folder: "", watchUrl: "" };

/** Ready-made routines the empty list offers; picking one fills the form. */
const TEMPLATES: (Draft & { when: string })[] = [
  {
    name: "工作日晨报",
    when: "工作日 08:30",
    at: "08:30",
    repeat: "workdays",
    folder: "",
    watchUrl: "",
    prompt:
      "写今天的晨报：先列今天最要紧的 3 件事（看日程、今天截止和高优先的待办）；下一个会议从知识库和记忆里找 3 条会前要知道的资料；昨晚到现在例行任务的结果一句话带过；其余不急的放到最后的「其他」里。",
  },
  {
    name: "周末轻简报",
    when: "周末 10:00",
    at: "10:00",
    repeat: "weekends",
    folder: "",
    watchUrl: "",
    prompt: "写一份周末简报：只看个人安排、重要日子、生活类待办和天气，不提工作。",
  },
  {
    name: "收工复盘",
    when: "工作日 18:30",
    at: "18:30",
    repeat: "workdays",
    folder: "",
    watchUrl: "",
    prompt: "复盘今天：列出今天完成的待办、还没做完的事和明天上午的安排，给一条明天最该先做的建议。",
  },
  {
    name: "会前资料包",
    when: "每小时第 50 分",
    at: "09:50",
    repeat: "hourly",
    folder: "",
    watchUrl: "",
    prompt:
      "看接下来 70 分钟内有没有开始的日程。有就从知识库和记忆里找和它相关的内容，写 3 条会前要知道的背景；没有就保持安静。",
  },
  {
    name: "新文档要点",
    when: "文件夹里来了新文档时",
    at: "",
    repeat: "watch",
    folder: "",
    watchUrl: "",
    prompt: "给新来的每个文件写 3 条要点：是什么文件、看得出的话是谁发来的、有没有要我处理的事项和截止日期。",
  },
  {
    name: "网页更新盯梢",
    when: "每小时整点 · 网页有变化时提醒",
    at: "09:00",
    repeat: "hourly",
    folder: "",
    watchUrl: "https://",
    prompt: "检查盯梢网页的最新变动，用 2–4 条要点总结与上次相比新增或修改了什么；没有实质变化就保持安静。",
  },
  {
    name: "临期待办提醒",
    when: "每小时整点",
    at: "09:00",
    repeat: "hourly",
    folder: "",
    watchUrl: "",
    prompt:
      "看有没有今天截止、离截止不到 4 小时还没完成的高优先待办；有就温和提醒我，并给一个拆成小步的建议；没有就保持安静。",
  },
  {
    name: "周五周报初稿",
    when: "每周五 17:00",
    at: "周五 17:00",
    repeat: "weekly",
    folder: "",
    watchUrl: "",
    prompt:
      "起草本周周报：根据本周完成的待办和参加的日程，按主题归纳成 3–5 项进展，再列下周计划和需要协调的事。写成可以直接修改的完整文档。",
  },
];

function TemplateList({ onPick }: { onPick: (draft: Draft) => void }) {
  return (
    <div className="w-full rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-left">
      {TEMPLATES.map((t) => (
        <button
          key={t.name}
          type="button"
          onClick={() => onPick(t)}
          className="w-full px-3 py-2 border-t first:border-t-0 border-[var(--border-hairline)] flex items-center gap-2 text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
        >
          <span className="min-w-0 flex-1">
            <span className="block text-[13px] text-[var(--text-primary)]">{t.name}</span>
            <span className="block text-[11px] font-mono-num text-[var(--text-muted)]">{t.when}</span>
          </span>
          <PlusIcon className="w-3.5 h-3.5 shrink-0" />
        </button>
      ))}
    </div>
  );
}

const WEEKDAY = ["日", "一", "二", "三", "四", "五", "六"];

/** A routine's time the way the form shows it: the time of day, with the weekday or date its repeat keeps. */
function atOf(r: Routine): string {
  const time = r.start.slice(11);
  if (r.repeat === "watch") return "";
  if (r.repeat === "hourly" || r.repeat === "daily" || r.repeat === "workdays" || r.repeat === "weekends") return time;
  if (r.repeat === "weekly") {
    const [y, m, d] = r.start.slice(0, 10).split("-").map(Number);
    return `周${WEEKDAY[new Date(y, m - 1, d).getDay()]} ${time}`;
  }
  return r.start;
}

function useRoutines() {
  const [list, setList] = useState<Routine[]>([]);
  const refresh = useCallback(() => {
    api.listRoutines().then(setList).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const un = api.onLifeUpdated(refresh);
    return () => {
      un.then((fn) => fn());
    };
  }, [refresh]);
  return { list, refresh };
}

function RoutineEntry({ routine: r, onEdit, onChanged }: { routine: Routine; onEdit: () => void; onChanged: () => void }) {
  const { openSession } = useHost();
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState("");
  const on = r.next_at !== null;
  const act = (done: Promise<unknown>) => {
    setError("");
    done.then(onChanged).catch((e) => setError(String(e)));
  };
  const state = r.running
    ? "正在运行"
    : r.next_at === ROUTINE_WATCHING
      ? "等新文件"
      : r.next_at !== null
        ? `下次 ${reminderTime(r.next_at)}`
        : "已暂停";
  const last =
    r.last_run_at !== null &&
    [`上次 ${reminderTime(r.last_run_at)}`, r.last_note && `${r.last_failed ? "没做完：" : ""}${r.last_note}`].filter(Boolean).join(" · ");
  const lastTone = r.last_failed ? "text-[var(--danger)]" : "text-[var(--text-muted)]";

  return (
    <div className="ui-list-item px-3 py-2 border-t first:border-t-0 border-[var(--border-hairline)]">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <div title={r.prompt} className={`text-[13px] leading-snug truncate ${on ? "" : "text-[var(--text-muted)]"}`}>
            {r.name}
          </div>
          <div title={r.watch_url ?? r.folder ?? undefined} className="mt-0.5 text-[11px] font-mono-num text-[var(--text-muted)]">
            {r.when} · <span className={r.running ? "text-[var(--accent)]" : ""}>{state}</span>
          </div>
          {last &&
            (r.last_session_id ? (
              <button
                type="button"
                title="打开这次的结果"
                onClick={() => openSession(r.last_session_id!)}
                className={`mt-0.5 block max-w-full truncate text-left text-[11px] hover:underline cursor-pointer ${lastTone}`}
              >
                {last}
              </button>
            ) : (
              <div className={`mt-0.5 truncate text-[11px] ${lastTone}`}>{last}</div>
            ))}
        </div>
        <div className="ui-list-actions flex items-center">
          <button
            type="button"
            title={r.repeat === "watch" ? "用文件夹里最新的 3 个文件试跑一次" : "现在运行一次"}
            disabled={r.running}
            onClick={() => act(api.runRoutine(r.id))}
            className="ui-icon-btn !w-6 !h-6 disabled:opacity-40"
          >
            <PlayIcon className="w-3.5 h-3.5" />
          </button>
          <button type="button" title="编辑" onClick={onEdit} className="ui-icon-btn !w-6 !h-6">
            <EditIcon className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            title="删除"
            data-tone="danger"
            onClick={() => setDeleting((v) => !v)}
            className="ui-icon-btn !w-6 !h-6"
          >
            <TrashIcon className="w-3.5 h-3.5" />
          </button>
        </div>
        <div className="shrink-0 pt-0.5">
          <Switch checked={on} label={`${r.name} 按时运行`} onChange={(next) => act(api.setRoutineEnabled(r.id, next))} />
        </div>
      </div>
      {deleting && (
        <div className="mt-1.5 flex items-center gap-3 text-[11.5px]">
          <button
            type="button"
            onClick={() => act(api.deleteRoutine(r.id))}
            className="text-[var(--danger)] hover:underline cursor-pointer"
          >
            确认删除
          </button>
          <button
            type="button"
            onClick={() => setDeleting(false)}
            className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            不删
          </button>
        </div>
      )}
      {error && <p className="mt-1 text-[11px] text-[var(--danger)]">{error}</p>}
    </div>
  );
}

/** Sets up a routine, or changes `routine`. Its time is sent only when it was edited, so other edits keep the schedule. */
function RoutineForm({ routine, draft, onClose }: { routine: Routine | null; draft: Draft; onClose: () => void }) {
  const [name, setName] = useState(draft.name);
  const [at, setAt] = useState(draft.at);
  const [atEdited, setAtEdited] = useState(false);
  const [repeat, setRepeat] = useState<RepeatChoice>(draft.repeat);
  const [prompt, setPrompt] = useState(draft.prompt);
  const [folder, setFolder] = useState(draft.folder);
  const [watchUrl, setWatchUrl] = useState(draft.watchUrl);
  const [error, setError] = useState("");
  const watching = repeat === "watch";

  const pick = () => {
    api
      .pickFolder("选择要盯着的文件夹", folder || undefined)
      .then((picked) => picked && setFolder(picked))
      .catch((e) => setError(String(e)));
  };

  const save = () => {
    api
      .saveRoutine(routine?.id ?? null, {
        name: name.trim() || null,
        prompt: prompt.trim(),
        at: watching ? null : !routine || atEdited ? at.trim() || null : null,
        repeat,
        folder: watching ? folder.trim() || null : null,
        watch_url: watching ? "" : watchUrl.trim(),
      })
      .then(onClose)
      .catch((e) => setError(String(e)));
  };

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onClose();
      }}
      className="space-y-1.5"
    >
      <div className="flex items-center gap-1.5">
        <input
          autoFocus
          aria-label="名称"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="名称（可选）"
          className="ui-input flex-1 min-w-0"
        />
        {!watching && (
          <input
            aria-label="时间"
            title="08:30、明天 09:00、周五 17:00、2026-12-20 09:00"
            value={at}
            onChange={(e) => {
              setAt(e.target.value);
              setAtEdited(true);
            }}
            placeholder={repeat === "hourly" ? "09:15" : "08:30"}
            className="ui-input !w-[104px] font-mono-num"
          />
        )}
        <CustomSelect
          ariaLabel="重复"
          value={repeat}
          options={REPEAT_OPTIONS}
          onChange={(v) => setRepeat(v as RepeatChoice)}
          className={watching ? "!w-[112px]" : "!w-[84px]"}
        />
      </div>
      {watching ? (
        <div className="flex items-center gap-1.5">
          <input
            aria-label="文件夹"
            value={folder}
            onChange={(e) => setFolder(e.target.value)}
            placeholder="要盯着的文件夹，如下载目录"
            className="ui-input flex-1 min-w-0 font-mono-num"
          />
          <button type="button" title="选择文件夹" onClick={pick} className="ui-icon-btn !w-7 !h-7">
            <FolderOpenIcon className="w-4 h-4" />
          </button>
        </div>
      ) : (
        <input
          aria-label="盯梢网址"
          value={watchUrl}
          onChange={(e) => setWatchUrl(e.target.value)}
          placeholder="盯梢网址（可选，如 https://…，网页有变化时才触发）"
          className="ui-input w-full font-mono-num"
        />
      )}
      <textarea
        aria-label="要做的事"
        value={prompt}
        onChange={(e) => setPrompt(e.target.value)}
        rows={3}
        placeholder={watching ? "新文件来了要做的事：提要点、找截止日期、归纳成表" : "每次要做的事：查什么、怎么汇报、什么情况才告诉你"}
        className="ui-input !h-auto py-1.5 leading-relaxed resize-none block"
      />
      <div className="flex items-center justify-end gap-1.5">
        <span className="flex-1 min-w-0 text-[11px] text-[var(--danger)]">{error}</span>
        <button type="button" onClick={onClose} className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
          取消
        </button>
        <button type="submit" disabled={!prompt.trim() || (watching && !folder.trim())} className="ui-btn-primary">
          保存
        </button>
      </div>
    </form>
  );
}

/** The routines, and a line to set one up in words or by hand. */
export function RoutinesView() {
  const { submitAssistantEntry } = useHost();
  const { list, refresh } = useRoutines();
  const [form, setForm] = useState<{ routine: Routine | null; draft: Draft } | null>(null);
  const [input, setInput] = useState("");
  const [tip, setTip] = useState("");
  const [showTemplates, setShowTemplates] = useState(false);
  const [, setTick] = useState(0);

  useEffect(() => {
    const id = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(id);
  }, []);

  const close = () => {
    setForm(null);
    refresh();
  };

  const send = async () => {
    const rawText = input.trim();
    if (!rawText) return;
    const sent = await submitAssistantEntry({ target: "routine", rawText });
    if (!sent) setTip("正在回答上一条，等它说完再发");
  };

  return (
    <div className="h-full flex flex-col">
      <div className="flex-1 overflow-y-auto glass-scroll px-4 py-3">
        {list.length === 0 ? (
          <div className="pt-10 flex flex-col items-center text-center gap-3 text-[var(--text-muted)]">
            <RepeatIcon className="w-6 h-6" />
            <p className="text-[12px] leading-relaxed">
              到点自动替你做事：汇总日程、查资料、盯着有没有更新。
              <br />
              有结果时角落小球会告诉你，没有新情况不打扰。
            </p>
            <TemplateList onPick={(draft) => setForm({ routine: null, draft })} />
          </div>
        ) : (
          <>
            <div className="rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)]">
              {list.map((r) =>
                form?.routine?.id === r.id ? (
                  <div key={r.id} className="px-3 py-2.5 border-t first:border-t-0 border-[var(--border-hairline)]">
                    <RoutineForm routine={r} draft={form.draft} onClose={close} />
                  </div>
                ) : (
                  <RoutineEntry
                    key={r.id}
                    routine={r}
                    onChanged={refresh}
                    onEdit={() =>
                      setForm({
                        routine: r,
                        draft: {
                          name: r.name,
                          at: atOf(r),
                          repeat: r.repeat ?? "none",
                          prompt: r.prompt,
                          folder: r.folder ?? "",
                          watchUrl: r.watch_url ?? "",
                        },
                      })
                    }
                  />
                )
              )}
            </div>
            <button
              type="button"
              onClick={() => setShowTemplates((v) => !v)}
              className="mt-2 text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              {showTemplates ? "收起模板" : "从模板添加"}
            </button>
            {showTemplates && (
              <div className="mt-1.5">
                <TemplateList
                  onPick={(draft) => {
                    setShowTemplates(false);
                    setForm({ routine: null, draft });
                  }}
                />
              </div>
            )}
          </>
        )}
      </div>

      <div className="shrink-0 px-4 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1.5">
        {tip && <p className="text-[11px] text-[var(--text-muted)]">{tip}</p>}
        {form && !form.routine ? (
          <RoutineForm routine={null} draft={form.draft} onClose={close} />
        ) : (
          <div className="flex items-center gap-1.5">
            <button type="button" title="自己填写" onClick={() => setForm({ routine: null, draft: EMPTY })} className="ui-icon-btn !w-7 !h-7">
              <PlusIcon className="w-4 h-4" />
            </button>
            <input
              value={input}
              onChange={(e) => {
                setInput(e.target.value);
                setTip("");
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.nativeEvent.isComposing) void send();
              }}
              placeholder="每个工作日 8:30 汇总日程和天气…"
              className="ui-input flex-1 min-w-0"
            />
            <button type="button" onClick={() => void send()} disabled={!input.trim()} className="ui-btn-primary shrink-0">
              发送
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
