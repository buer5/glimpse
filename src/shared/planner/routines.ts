import { useCallback, useEffect, useState } from "react";
import { api } from "../ipc";
import { ROUTINE_WATCHING, type Routine, type RoutineRepeat } from "../types";
import { reminderTime } from "./reminders";

export type RepeatChoice = RoutineRepeat | "none";

export const REPEAT_OPTIONS: { value: RepeatChoice; label: string }[] = [
  { value: "daily", label: "每天" },
  { value: "workdays", label: "工作日" },
  { value: "weekends", label: "周末" },
  { value: "weekly", label: "每周" },
  { value: "monthly", label: "每月" },
  { value: "hourly", label: "每小时" },
  { value: "watch", label: "有新文件时" },
  { value: "none", label: "只一次" },
];

export interface RoutineDraft {
  name: string;
  at: string;
  repeat: RepeatChoice;
  prompt: string;
  folder: string;
  watchUrl: string;
}

export const EMPTY_ROUTINE: RoutineDraft = { name: "", at: "", repeat: "daily", prompt: "", folder: "", watchUrl: "" };

/** Ready-made routines; picking one fills the form. */
export const ROUTINE_TEMPLATES: (RoutineDraft & { when: string })[] = [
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

/** The form's fields for a routine that exists. */
export const draftOf = (r: Routine): RoutineDraft => ({
  name: r.name,
  at: atOf(r),
  repeat: r.repeat ?? "none",
  prompt: r.prompt,
  folder: r.folder ?? "",
  watchUrl: r.watch_url ?? "",
});

export function useRoutines() {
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

/** What a routine does next. */
export function routineState(r: Routine): string {
  if (r.running) return "正在运行";
  if (r.next_at === ROUTINE_WATCHING) return "等新文件";
  return r.next_at !== null ? `下次 ${reminderTime(r.next_at)}` : "已暂停";
}

/** How its last run went; empty before the first one. */
export function routineLast(r: Routine): string {
  if (r.last_run_at === null) return "";
  return [`上次 ${reminderTime(r.last_run_at)}`, r.last_note && `${r.last_failed ? "没做完：" : ""}${r.last_note}`].filter(Boolean).join(" · ");
}

/** A routine being set up or changed. Its time is sent only when it was edited, so other edits keep the schedule. */
export function useRoutineDraft(routine: Routine | null, from: RoutineDraft, onSaved: () => void) {
  const [draft, setDraft] = useState(from);
  const [atEdited, setAtEdited] = useState(false);
  const [error, setError] = useState("");
  const watching = draft.repeat === "watch";
  return {
    draft,
    watching,
    error,
    ready: Boolean(draft.prompt.trim()) && !(watching && !draft.folder.trim()),
    patch: (part: Partial<RoutineDraft>) => {
      if ("at" in part) setAtEdited(true);
      setDraft((cur) => ({ ...cur, ...part }));
    },
    pickFolder: () => {
      api
        .pickFolder("选择要盯着的文件夹", draft.folder || undefined)
        .then((picked) => picked && setDraft((cur) => ({ ...cur, folder: picked })))
        .catch((e) => setError(String(e)));
    },
    save: () => {
      api
        .saveRoutine(routine?.id ?? null, {
          name: draft.name.trim() || null,
          prompt: draft.prompt.trim(),
          at: watching ? null : !routine || atEdited ? draft.at.trim() || null : null,
          repeat: draft.repeat,
          folder: watching ? draft.folder.trim() || null : null,
          watch_url: watching ? "" : draft.watchUrl.trim(),
        })
        .then(onSaved)
        .catch((e) => setError(String(e)));
    },
  };
}
