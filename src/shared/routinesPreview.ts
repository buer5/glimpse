import { notifyLifeChanged } from "./lifePreview";
import { ROUTINE_WATCHING, type Artifact, type Routine, type RoutineFields, type RoutineRepeat } from "./types";

/** The routines the browser preview shows; nothing here runs inside the app. */

const WEEKDAY = ["日", "一", "二", "三", "四", "五", "六"];
const pad = (n: number) => String(n).padStart(2, "0");
const minute = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
const unix = (d: Date) => Math.floor(d.getTime() / 1000);
const read = (start: string) => {
  const [y, m, d] = start.slice(0, 10).split("-").map(Number);
  return new Date(y, m - 1, d, Number(start.slice(11, 13)), Number(start.slice(14, 16)));
};

function describe(start: Date, repeat: RoutineRepeat | null): string {
  const time = `${pad(start.getHours())}:${pad(start.getMinutes())}`;
  switch (repeat) {
    case null:
      return `${pad(start.getMonth() + 1)}-${pad(start.getDate())} ${time}`;
    case "hourly":
      return start.getMinutes() === 0 ? "每小时整点" : `每小时第 ${start.getMinutes()} 分`;
    case "daily":
      return `每天 ${time}`;
    case "workdays":
      return `工作日 ${time}`;
    case "weekends":
      return `周末 ${time}`;
    case "watch":
      return "有新文件时";
    case "weekly":
      return `每周${WEEKDAY[start.getDay()]} ${time}`;
    case "monthly":
      return `每月 ${start.getDate()} 号 ${time}`;
  }
}

function nextRun(start: Date, repeat: RoutineRepeat | null): number | null {
  const now = Date.now();
  const t = new Date(start);
  if (!repeat) return t.getTime() > now ? unix(t) : null;
  if (repeat === "watch") return ROUTINE_WATCHING;
  const weekend = () => t.getDay() === 0 || t.getDay() === 6;
  const offDay = () => (repeat === "workdays" && weekend()) || (repeat === "weekends" && !weekend());
  while (t.getTime() <= now || offDay()) {
    if (repeat === "hourly") t.setHours(t.getHours() + 1);
    else if (repeat === "weekly") t.setDate(t.getDate() + 7);
    else if (repeat === "monthly") t.setMonth(t.getMonth() + 1);
    else t.setDate(t.getDate() + 1);
  }
  return unix(t);
}

/** `08:30`, `明天 09:00`, `周五 17:00` or `2026-12-20 09:00`, as the app reads them. */
function readAt(at: string): Date {
  const s = at.trim().replace("：", ":");
  const clock = s.match(/(\d{1,2}):(\d{2})$/);
  if (!clock) throw new Error("时间写成 08:30、明天 09:00、周五 17:00 或 2026-12-20 09:00 这样的格式");
  const now = new Date();
  const date = s.match(/^(\d{4})-(\d{2})-(\d{2})/);
  const d = date
    ? new Date(Number(date[1]), Number(date[2]) - 1, Number(date[3]), Number(clock[1]), Number(clock[2]))
    : new Date(now.getFullYear(), now.getMonth(), now.getDate(), Number(clock[1]), Number(clock[2]));
  if (date) return d;
  const weekday = s.match(/^(?:周|星期)([一二三四五六日天])/);
  if (s.startsWith("明天")) {
    d.setDate(d.getDate() + 1);
  } else if (weekday) {
    const target = WEEKDAY.indexOf(weekday[1] === "天" ? "日" : weekday[1]);
    let diff = (target - d.getDay() + 7) % 7;
    if (diff === 0 && d <= now) diff = 7;
    d.setDate(d.getDate() + diff);
  } else if (d <= now) {
    d.setDate(d.getDate() + 1);
  }
  return d;
}

const folderName = (folder: string) => folder.split(/[\\/]/).filter(Boolean).pop() ?? folder;
const watchHost = (url: string) => url.replace(/^https?:\/\//i, "").split("/")[0].replace(/^www\./i, "") || url;
const whenOf = (start: Date, repeat: RoutineRepeat | null, folder: string | null, watchUrl: string | null = null) =>
  repeat === "watch" && folder
    ? `${folderName(folder)} 有新文件时`
    : watchUrl
      ? `${describe(start, repeat)} · 盯梢 ${watchHost(watchUrl)}`
      : describe(start, repeat);

function make(id: string, name: string, prompt: string, start: Date, repeat: RoutineRepeat | null, last: Partial<Routine> = {}): Routine {
  return {
    id,
    name,
    prompt,
    start: minute(start),
    repeat,
    when: describe(start, repeat),
    next_at: nextRun(start, repeat),
    running: false,
    last_run_at: null,
    last_note: null,
    last_failed: false,
    last_session_id: null,
    folder: null,
    bot_id: null,
    watch_url: null,
    ...last,
  };
}

const today = new Date();
const at = (days: number, h: number, m: number) => new Date(today.getFullYear(), today.getMonth(), today.getDate() + days, h, m);
const hourAgo = Math.floor(Date.now() / 1000) - 3600;

let routines: Routine[] = [
  make("rt1", "早间简报", "汇总今天的日程、待办和天气，写成三五行的早间简报，先说最要紧的一件事。", at(-7, 8, 30), "workdays", {
    last_run_at: hourAgo,
    last_note: "上午两个会，下午有雨",
  }),
  make("rt2", "新版本检查", "看看 Tauri 和 React 有没有发布新版本，有就列出和我项目相关的变化；没有新版本就不用告诉我。", at(-3, 10, 0), "daily", {
    last_run_at: hourAgo - 86400,
    last_note: "没有新情况",
  }),
  {
    ...make("rt3", "一周回顾", "回顾这周完成的待办和日程，列出下周已经排上的安排和还没定日期的待办，给一条下周最该先做的建议。", at(-2, 17, 0), "weekly"),
    next_at: null,
  },
];

const sorted = () =>
  [...routines].sort((a, b) => (a.next_at === null ? 1 : 0) - (b.next_at === null ? 1 : 0) || (a.next_at ?? 0) - (b.next_at ?? 0));

const REPEATS: Record<string, RoutineRepeat | null> = {
  none: null,
  hourly: "hourly",
  daily: "daily",
  workdays: "workdays",
  weekends: "weekends",
  weekly: "weekly",
  monthly: "monthly",
  watch: "watch",
};

function saved(next: Routine): Routine {
  routines = routines.some((r) => r.id === next.id) ? routines.map((r) => (r.id === next.id ? next : r)) : [...routines, next];
  notifyLifeChanged();
  return next;
}

export const previewRoutines = {
  list: (): Routine[] => sorted(),
  save(id: string | null, fields: RoutineFields): Routine {
    const old = routines.find((r) => r.id === id);
    const prompt = fields.prompt?.trim() || old?.prompt;
    if (!prompt) throw new Error("要写清每次做什么");
    const repeat = fields.repeat ? REPEATS[fields.repeat] : old ? old.repeat : "daily";
    if (repeat === undefined) throw new Error(`例行任务不能按「${fields.repeat}」重复`);
    const start = fields.at?.trim() ? readAt(fields.at) : old ? read(old.start) : repeat === "watch" ? new Date() : null;
    if (!start) throw new Error("要写明几点运行");
    const folder = fields.folder?.trim() || old?.folder || null;
    if (repeat === "watch" && !folder) throw new Error("要选一个盯着的文件夹");
    // As in the app, a new schedule switches a routine on and anything else leaves it as it is.
    const moved = !old || minute(start) !== old.start || repeat !== old.repeat;
    const next = moved ? nextRun(start, repeat) : old.next_at;
    if (moved && next === null) throw new Error(`${describe(start, null)} 已经过去了，换一个之后的时间`);
    const name = (fields.name?.trim() || old?.name || prompt.split("\n")[0]).slice(0, 20);
    const watch_url = fields.watch_url === undefined ? (old?.watch_url ?? null) : fields.watch_url?.trim() || null;
    return saved({
      ...(old ?? make(crypto.randomUUID(), name, prompt, start, repeat)),
      name,
      prompt,
      start: minute(start),
      repeat,
      folder,
      bot_id: fields.bot_id === undefined ? (old?.bot_id ?? null) : fields.bot_id || null,
      watch_url,
      when: whenOf(start, repeat, folder, watch_url),
      next_at: next,
    });
  },
  setEnabled(id: string, enabled: boolean): Routine {
    const r = routines.find((x) => x.id === id)!;
    const next = enabled ? nextRun(read(r.start), r.repeat) : null;
    if (enabled && next === null) throw new Error(`${describe(read(r.start), null)} 已经过去了，换一个之后的时间`);
    return saved({ ...r, next_at: next });
  },
  remove(id: string) {
    routines = routines.filter((r) => r.id !== id);
    notifyLifeChanged();
  },
  run(id: string) {
    const r = routines.find((x) => x.id === id)!;
    saved({ ...r, running: true });
    window.setTimeout(() => {
      const current = routines.find((x) => x.id === id);
      if (current) saved({ ...current, running: false, last_run_at: Math.floor(Date.now() / 1000), last_note: "有结果了", last_failed: false });
    }, 2500);
  },
};

const longReport = `## 本周进展

1. **Glimpse 2.1**：本地 Token 账本上线，/cost 可以看到五类 token 和花费。
2. **例行任务**：新增监控文件夹和周末简报。
3. **评审**：周三需求评审通过，周四补完测试。

## 下周计划

- 做完成品页的导出和局部改写
- 周二和设计对一遍大窗口布局

## 需要协调

- 安装包签名证书还没到，需要找行政跟进。
`;

let artifacts: Artifact[] = [
  {
    id: "mk1",
    title: "周五周报初稿 · 本周三项进展",
    body: longReport,
    routine_id: "rt3",
    session_id: null,
    created_at: hourAgo,
    updated_at: hourAgo,
  },
  {
    id: "mk2",
    title: "新文档要点 · 租房合同",
    body: "**租房合同.pdf**\n\n- 押金三个月，退租后 30 天内退还\n- 每年 3 月可调租，涨幅不超过 5%\n- 需要在 12 月 20 日前签字寄回",
    routine_id: null,
    session_id: null,
    created_at: hourAgo - 86400,
    updated_at: hourAgo - 86400,
  },
];

export const previewArtifacts = {
  list: (): Artifact[] => [...artifacts].sort((a, b) => b.updated_at - a.updated_at),
  save(id: string, title: string, body: string) {
    if (!title.trim()) throw new Error("成品要有标题");
    artifacts = artifacts.map((a) => (a.id === id ? { ...a, title: title.trim(), body, updated_at: Math.floor(Date.now() / 1000) } : a));
    notifyLifeChanged();
  },
  remove(id: string) {
    artifacts = artifacts.filter((a) => a.id !== id);
    notifyLifeChanged();
  },
};
