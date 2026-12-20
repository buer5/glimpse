import { addDaysKey, smartReminderSlot, todayKey } from "./lifeParser";
import type {
  AppMode,
  AutoCareItem,
  ConfigView,
  CountdownItem,
  EveningSummary,
  HabitItem,
  LifeNote,
  LifeOverview,
  MemoryItem,
  MessageItem,
  ModelTier,
  ReminderItem,
  ReminderRepeat,
  SaveConfigInput,
  SessionItem,
  SessionOrigin,
  StateSnapshot,
  TodayBrief,
  UpdateCheckInfo,
} from "./types";

const LIFE_STORAGE_KEY = "glimpse.life.preview.v2";
const LIFE_EVENT = "glimpse:life-updated";
const STATE_EVENT = "glimpse:preview-state";

export const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function notifyLifeChanged() {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(LIFE_EVENT));
  }
}

export function onPreviewLifeChange(cb: () => void): () => void {
  if (typeof window === "undefined") return () => {};
  window.addEventListener(LIFE_EVENT, cb);
  return () => window.removeEventListener(LIFE_EVENT, cb);
}

let previewState: StateSnapshot = {
  mode: "NormalScan",
  model_tier: "Light",
  visual_state: "Idle",
  hook_phrase: null,
  docked: true,
  stealth_hidden: false,
  panel_open: true,
  panel_pinned: true,
  temp_privacy_until: null,
  theme: "dark",
  exclude_from_capture: false,
  has_dropped_payload: false,
  auto_stealth_reason: null,
  game_suppressed: false,
  video_dimmed: false,
  auto_privacy_closed: false,
  pending_approval: null,
  unread_async_count: 0,
  agent_status: "Off",
  agent_running_sessions: [],
  agent_enabled: false,
  thinking_level: "low",
  unread_session_id: null,
  unread_session_title: null,
};

let previewConfig: ConfigView = {
  mode: "NormalScan",
  model_tier: "Light",
  provider: "OpenAiCompatible",
  base_url: "https://api.openai.com/v1",
  light_model: "gpt-4o-mini",
  deep_model: "gpt-4o",
  voice_model: "",
  has_api_key: true,
  api_key_masked: "sk-****preview",
  daily_token_limit: 500000,
  daily_call_limit: 120,
  auto_downgrade_on_limit: true,
  hotkey_summon: "Alt+Space",
  hotkey_stealth: "Alt+H",
  hotkey_control: "Alt+Shift+C",
  autostart_silent: false,
  exclude_from_capture: false,
  theme: "dark",
  blacklist_processes: [],
  blacklist_keywords: [],
  pause_trigger_secs: 6,
  proactive_cooldown_secs: 180,
  sound_enabled: true,
  auto_memory_extract: true,
  chat_per_hour: 2,
  agent_workspace: "~/.glimpse/workspace",
  agent_worktree_isolation: true,
  agent_max_tokens_per_run: 0,
  agent_max_cost_usd_per_run: 0,
  auto_agent_on_repeat: true,
  history_retention_days: 30,
  scan_other_desktops: true,
  scan_saver: true,
  battery_saver: true,
};

let previewReminders: ReminderItem[] = [
  { id: "r1", due_at: Math.floor(Date.now() / 1000) + 2700, text: "下班前提交周报", repeat: null },
  { id: "r2", due_at: Math.floor(Date.now() / 1000) + 14400, text: "和设计组对一下首页", repeat: null },
  { id: "r3", due_at: Math.floor(Date.now() / 1000) + 43200, text: "晨间站会过排期", repeat: "workdays" },
];

let previewMemories: MemoryItem[] = [
  {
    id: "m1",
    category: "偏好",
    scene: "开发",
    content: "回答直接给结论和能复制的命令",
    source: "auto",
    created_at: Math.floor(Date.now() / 1000) - 86400,
    updated_at: Math.floor(Date.now() / 1000) - 86400,
  },
  {
    id: "m2",
    category: "进行中项目",
    scene: "开发",
    content: "在开发 Glimpse 桌面伴侣（Tauri 2 + React + SQLite FTS5）",
    source: "manual",
    created_at: Math.floor(Date.now() / 1000) - 72000,
    updated_at: Math.floor(Date.now() / 1000) - 3600,
  },
  {
    id: "m3",
    category: "偏好",
    scene: "阅读",
    content: "长文章先给 3 条核心观点再附原文细节",
    source: "manual",
    created_at: Math.floor(Date.now() / 1000) - 172800,
    updated_at: Math.floor(Date.now() / 1000) - 64000,
  },
  {
    id: "m4",
    category: "习惯",
    scene: "生活",
    content: "周末上午去楼下买无糖乌龙茶和咖啡豆",
    source: "auto",
    created_at: Math.floor(Date.now() / 1000) - 259200,
    updated_at: Math.floor(Date.now() / 1000) - 129600,
  },
  {
    id: "m5",
    category: "偏好",
    scene: "通用",
    content: "时间表述默认使用 24 小时制，代码与命令保留英文原样",
    source: "manual",
    created_at: Math.floor(Date.now() / 1000) - 432000,
    updated_at: Math.floor(Date.now() / 1000) - 172800,
  },
  {
    id: "m6",
    category: "进行中项目",
    scene: "开发",
    content: "Rust 后端统一使用 cargo test 验证存储与 Agent 工具链路",
    source: "auto",
    created_at: Math.floor(Date.now() / 1000) - 96000,
    updated_at: Math.floor(Date.now() / 1000) - 18000,
  },
];

const nowSec = Math.floor(Date.now() / 1000);
let previewSessionMessages: Record<string, MessageItem[]> = {
  s1: [
    { id: "sm1", session_id: "s1", role: "user", content: "排查 sync.toml 超时报错", created_at: nowSec - 7200 },
    { id: "sm2", session_id: "s1", role: "assistant", content: "已定位是 timeout_ms = 500 过小导致弱网超时，已调整为 5000。", created_at: nowSec - 7100 },
  ],
  s2: [
    { id: "sm3", session_id: "s2", role: "user", content: "SQLite FTS5 搜索中文短词搜不到怎么办？", created_at: nowSec - 28800 },
    { id: "sm4", session_id: "s2", role: "assistant", content: "unicode61 分词器按整段连续汉字切分，检索时需对 `messages.content` 补充 `LIKE` 子串兜底，并用 UPDATE/DELETE 触发器保持 FTS5 同步。", created_at: nowSec - 28700 },
  ],
  s3: [
    { id: "sm5", session_id: "s3", role: "user", content: "帮我理一下周末露营要带的东西", created_at: nowSec - 86400 },
    { id: "sm6", session_id: "s3", role: "assistant", content: "已整理天幕、防潮垫、保温壶和无糖乌龙茶清单，并放进随手记。", created_at: nowSec - 86300 },
  ],
};

let previewSessions: SessionItem[] = [
  {
    id: "s1",
    title: "Agent · 修复 sync.toml 超时配置",
    scene_tag: "开发",
    source_app: "Glimpse Agent",
    origin: "user",
    pinned: false,
    preview: "已将 timeout_ms 从 500 调整为 5000。",
    created_at: nowSec - 7200,
    updated_at: nowSec - 7000,
  },
  {
    id: "s2",
    title: "SQLite FTS5 中文子串检索方案",
    scene_tag: "开发",
    source_app: "Code.exe",
    origin: "user",
    pinned: true,
    preview: "使用 unicode61 搭配 LIKE 中文子串与 DELETE/UPDATE 触发器同步。",
    created_at: nowSec - 28800,
    updated_at: nowSec - 28700,
  },
  {
    id: "s3",
    title: "周末露营与随手记采购",
    scene_tag: "杂活",
    source_app: "Glimpse",
    origin: "user",
    pinned: false,
    preview: "天幕、防潮垫、保温壶、无糖乌龙茶已归档。",
    created_at: nowSec - 86400,
    updated_at: nowSec - 86300,
  },
];

let previewUpdateInfo: UpdateCheckInfo = {
  current: "1.4.0",
  latest: "1.5.0",
  newer: true,
  page_url: "https://github.com/buer5/glimpse/releases",
  notes: [
    "### 核心更新",
    "- **设置页更新详情抽屉**：点击 `详情` 以底部抽屉形式呈现完整 Markdown 更新日志，支持代码块与链接跳转",
    "- **专注徽章延展与进度**：点击顶栏计时可一键 `+5 分钟` 或结束专注",
    "- **对话效率增强**：输入栏支持 `↑ / ↓` 回溯历史提问，AI 回复支持一键「引用追问」",
    "",
    "### 生活与 Agent 体验",
    "- **习惯 7 日连续点阵**与随手记未完成筛选，未完成条目可一键拆解步骤",
    "- **提醒分组倒数**与 Agent 审批 `Diff` 高亮视图、工具输出密钥脱敏",
  ].join("\n"),
  installer_url: "https://github.com/buer5/glimpse/releases/download/v1.5.0/Glimpse_1.5.0_x64-setup.exe",
};

export function getPreviewUpdate(): UpdateCheckInfo {
  return previewUpdateInfo;
}

export function togglePreviewUpdate(): UpdateCheckInfo {
  const nextNewer = !previewUpdateInfo.newer;
  previewUpdateInfo = {
    ...previewUpdateInfo,
    newer: nextNewer,
    latest: nextNewer ? "1.5.0" : "1.4.0",
  };
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent("glimpse:preview-update", { detail: previewUpdateInfo }));
  }
  return previewUpdateInfo;
}

export function getPreviewState(): StateSnapshot {
  return previewState;
}

export function patchPreviewState(patch: Partial<StateSnapshot>): StateSnapshot {
  previewState = { ...previewState, ...patch };
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(STATE_EVENT, { detail: previewState }));
  }
  return previewState;
}

export function onPreviewStateChange(cb: (state: StateSnapshot) => void): () => void {
  if (typeof window === "undefined") return () => {};
  const handler = (e: Event) => cb((e as CustomEvent<StateSnapshot>).detail);
  window.addEventListener(STATE_EVENT, handler);
  return () => window.removeEventListener(STATE_EVENT, handler);
}

export function getPreviewConfig(): ConfigView {
  return previewConfig;
}

export function savePreviewConfig(input: SaveConfigInput): ConfigView {
  previewConfig = {
    ...previewConfig,
    mode: input.mode,
    model_tier: input.model_tier,
    provider: input.provider,
    base_url: input.base_url,
    light_model: input.light_model,
    deep_model: input.deep_model,
    voice_model: input.voice_model ?? "",
    daily_token_limit: input.daily_token_limit,
    daily_call_limit: input.daily_call_limit,
    auto_downgrade_on_limit: input.auto_downgrade_on_limit,
    hotkey_summon: input.hotkey_summon,
    hotkey_stealth: input.hotkey_stealth,
    hotkey_control: input.hotkey_control ?? "Alt+Shift+C",
    autostart_silent: input.autostart_silent,
    exclude_from_capture: input.exclude_from_capture,
    theme: input.theme,
    blacklist_processes: input.blacklist_processes,
    blacklist_keywords: input.blacklist_keywords,
    pause_trigger_secs: input.pause_trigger_secs,
    proactive_cooldown_secs: input.proactive_cooldown_secs,
    sound_enabled: input.sound_enabled,
    auto_memory_extract: input.auto_memory_extract,
    chat_per_hour: input.chat_per_hour,
    agent_workspace: input.agent_workspace,
    auto_agent_on_repeat: input.auto_agent_on_repeat,
    history_retention_days: input.history_retention_days,
    scan_other_desktops: input.scan_other_desktops,
    scan_saver: input.scan_saver,
    battery_saver: input.battery_saver,
  };
  patchPreviewState({
    mode: input.mode as AppMode,
    model_tier: input.model_tier as ModelTier,
    theme: input.theme,
    exclude_from_capture: input.exclude_from_capture,
  });
  return previewConfig;
}

export function getPreviewReminders() {
  return previewReminders;
}

function computeDueAtFromWhen(when?: string): number {
  const now = new Date();
  const base = Math.floor(now.getTime() / 1000);
  if (!when) return base + 1800;
  const rel = when.trim().match(/^(\d+)\s*([mh])$/i);
  if (rel) {
    const n = Number(rel[1]);
    return base + n * (rel[2].toLowerCase() === "h" ? 3600 : 60);
  }
  const hm = when.trim().match(/^(明天\s*)?(\d{1,2}):(\d{2})$/);
  if (hm) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + (hm[1] ? 1 : 0), Number(hm[2]), Number(hm[3]));
    if (!hm[1] && d.getTime() <= now.getTime()) d.setDate(d.getDate() + 1);
    return Math.floor(d.getTime() / 1000);
  }
  return base + 3600;
}

export function addPreviewReminder(
  text: string,
  offsetSecs = 1800,
  whenStr?: string,
  repeat: ReminderRepeat | null = null
) {
  const dueAt = whenStr ? computeDueAtFromWhen(whenStr) : Math.floor(Date.now() / 1000) + offsetSecs;
  previewReminders = [
    ...previewReminders,
    { id: `r-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, due_at: dueAt, text, repeat },
  ].sort((a, b) => a.due_at - b.due_at);
  notifyLifeChanged();
}

export function setPreviewReminderRepeat(id: string, repeat: ReminderRepeat | null): ReminderItem[] {
  previewReminders = previewReminders.map((r) => (r.id === id ? { ...r, repeat } : r));
  notifyLifeChanged();
  return previewReminders;
}

function nextRepeatDueAt(dueAt: number, repeat: ReminderRepeat): number {
  const d = new Date(dueAt * 1000);
  if (repeat === "daily") {
    d.setDate(d.getDate() + 1);
  } else if (repeat === "workdays") {
    do {
      d.setDate(d.getDate() + 1);
    } while (d.getDay() === 0 || d.getDay() === 6);
  } else if (repeat === "weekly") {
    d.setDate(d.getDate() + 7);
  } else if (repeat === "monthly") {
    const targetDay = d.getDate();
    d.setDate(1);
    d.setMonth(d.getMonth() + 1);
    const maxDay = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
    d.setDate(Math.min(targetDay, maxDay));
  }
  return Math.floor(d.getTime() / 1000);
}

export function completePreviewReminder(id: string): { rotated: boolean; next_due_at: number | null } {
  const target = previewReminders.find((r) => r.id === id);
  if (!target) return { rotated: false, next_due_at: null };
  if (target.repeat) {
    const nextDue = nextRepeatDueAt(Math.max(target.due_at, Math.floor(Date.now() / 1000)), target.repeat);
    previewReminders = previewReminders
      .map((r) => (r.id === id ? { ...r, due_at: nextDue } : r))
      .sort((a, b) => a.due_at - b.due_at);
    notifyLifeChanged();
    return { rotated: true, next_due_at: nextDue };
  }
  previewReminders = previewReminders.filter((r) => r.id !== id);
  notifyLifeChanged();
  return { rotated: false, next_due_at: null };
}

export function cancelPreviewReminder(id: string | null): number {
  if (!id) {
    const count = previewReminders.length;
    previewReminders = [];
    notifyLifeChanged();
    return count;
  }
  const before = previewReminders.length;
  previewReminders = previewReminders.filter((r) => r.id !== id);
  notifyLifeChanged();
  return before - previewReminders.length;
}

export function snoozePreviewReminder(id: string, addSeconds: number, nextDueAt?: number) {
  const now = Math.floor(Date.now() / 1000);
  previewReminders = previewReminders
    .map((r) => (r.id === id ? { ...r, due_at: nextDueAt ?? Math.max(now, r.due_at) + addSeconds } : r))
    .sort((a, b) => a.due_at - b.due_at);
  notifyLifeChanged();
  return previewReminders;
}

export function updatePreviewReminder(id: string, text: string) {
  const clean = text.trim();
  if (!clean) return previewReminders;
  previewReminders = previewReminders.map((r) => (r.id === id ? { ...r, text: clean } : r));
  notifyLifeChanged();
  return previewReminders;
}

export function listPreviewMemories(category?: string): MemoryItem[] {
  if (!category || category === "全部") return previewMemories;
  return previewMemories.filter((m) => m.category === category);
}

export function upsertPreviewMemory(input: { id?: string; category: string; scene: string; content: string }): MemoryItem {
  const now = Math.floor(Date.now() / 1000);
  if (input.id) {
    let updated: MemoryItem | null = null;
    previewMemories = previewMemories.map((m) => {
      if (m.id !== input.id) return m;
      updated = { ...m, category: input.category, scene: input.scene, content: input.content, updated_at: now };
      return updated;
    });
    if (updated) {
      notifyLifeChanged();
      return updated;
    }
  }
  const created: MemoryItem = {
    id: `m-${Date.now()}`,
    category: input.category,
    scene: input.scene,
    content: input.content,
    source: "manual",
    created_at: now,
    updated_at: now,
  };
  previewMemories = [created, ...previewMemories];
  notifyLifeChanged();
  return created;
}

export function deletePreviewMemory(id: string) {
  previewMemories = previewMemories.filter((m) => m.id !== id);
  notifyLifeChanged();
}

function buildMatchedSnippet(content: string, kw: string): string | null {
  const idx = content.toLowerCase().indexOf(kw.toLowerCase());
  if (idx < 0) return null;
  const start = Math.max(0, idx - 12);
  const end = Math.min(content.length, idx + kw.length + 28);
  const prefix = start > 0 ? "…" : "";
  const suffix = end < content.length ? "…" : "";
  return `${prefix}${content.slice(start, end).replace(/\s+/g, " ")}${suffix}`;
}

export function listPreviewSessions(sceneTag?: string, query?: string, origin?: SessionOrigin): SessionItem[] {
  const kw = query?.trim().toLowerCase() ?? "";
  return previewSessions
    .filter((s) => {
      if (origin && s.origin !== origin) return false;
      if (sceneTag && sceneTag !== "全部" && s.scene_tag !== sceneTag) return false;
      if (!kw) return true;
      if (
        s.title.toLowerCase().includes(kw) ||
        s.source_app.toLowerCase().includes(kw) ||
        s.preview.toLowerCase().includes(kw)
      ) {
        return true;
      }
      const msgs = previewSessionMessages[s.id] ?? [];
      return msgs.some(
        (m) => m.role !== "tool" && m.role !== "context" && m.content.toLowerCase().includes(kw)
      );
    })
    .map((s) => {
      if (!kw) return { ...s, matched_snippet: null };
      const msgs = previewSessionMessages[s.id] ?? [];
      const hitMsg = msgs.find(
        (m) => m.role !== "tool" && m.role !== "context" && m.content.toLowerCase().includes(kw)
      );
      const snippet = hitMsg ? buildMatchedSnippet(hitMsg.content, kw) : buildMatchedSnippet(s.preview, kw);
      return { ...s, matched_snippet: snippet };
    });
}

export function getPreviewSessionMessages(sessionId: string): MessageItem[] {
  return previewSessionMessages[sessionId] ?? [];
}

export function appendPreviewSessionMessage(sessionId: string, role: MessageItem["role"], content: string) {
  const list = previewSessionMessages[sessionId] ?? [];
  previewSessionMessages[sessionId] = [
    ...list,
    {
      id: `pm-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      session_id: sessionId,
      role,
      content,
      created_at: Math.floor(Date.now() / 1000),
    },
  ];
}

export function truncatePreviewSessionFrom(sessionId: string, keepCount: number) {
  const list = previewSessionMessages[sessionId];
  if (!list) return;
  previewSessionMessages[sessionId] = list.slice(0, Math.max(0, keepCount));
  notifyLifeChanged();
}

export function setPreviewFocus(minutes: number | null, label?: string): StateSnapshot {
  if (!minutes || minutes <= 0) {
    return patchPreviewState({ focus_until: null, focus_label: null });
  }
  const until = Math.floor(Date.now() / 1000) + Math.round(minutes) * 60;
  return patchPreviewState({ focus_until: until, focus_label: label?.trim() || "专注" });
}

export function togglePreviewSessionPin(id: string): boolean {
  let next = false;
  previewSessions = previewSessions.map((s) => {
    if (s.id !== id) return s;
    next = !s.pinned;
    return { ...s, pinned: next };
  });
  return next;
}

export function deletePreviewSession(id: string) {
  previewSessions = previewSessions.filter((s) => s.id !== id);
  notifyLifeChanged();
}

export function renamePreviewSession(id: string, title: string) {
  const clean = title.trim();
  if (!clean) return;
  const now = Math.floor(Date.now() / 1000);
  previewSessions = previewSessions.map((s) =>
    s.id === id ? { ...s, title: clean, updated_at: now } : s
  );
  notifyLifeChanged();
}

export function upsertPreviewSession(id: string, title: string, preview: string, sceneTag = "闲聊") {
  const now = Math.floor(Date.now() / 1000);
  const existing = previewSessions.find((s) => s.id === id);
  if (existing) {
    previewSessions = previewSessions.map((s) =>
      s.id === id ? { ...s, title, preview, scene_tag: sceneTag, updated_at: now } : s
    );
  } else {
    previewSessions = [
      {
        id,
        title,
        scene_tag: sceneTag,
        source_app: "Glimpse 预览",
        origin: "user",
        pinned: false,
        preview,
        created_at: now,
        updated_at: now,
      },
      ...previewSessions,
    ];
  }
  notifyLifeChanged();
}

function defaultOverview(): LifeOverview {
  const now = Math.floor(Date.now() / 1000);
  const today = todayKey();
  return {
    notes: [
      {
        id: "n1",
        content: "买一盒无糖乌龙茶放工位",
        done: false,
        created_at: now - 3600,
        due_date: today,
        due_time: "18:00",
        priority: 1,
        list_name: "生活",
        done_at: null,
      },
      {
        id: "n2",
        content: "周末把台灯的色温调暖一点",
        done: true,
        created_at: now - 7200,
        due_date: null,
        due_time: null,
        priority: 0,
        list_name: null,
        done_at: now - 600,
      },
    ],
    habits: [
      { id: "h1", title: "喝够八杯水", streak: 6, done_today: true, last_done_day: today },
      { id: "h2", title: "久坐起来走两步", streak: 3, done_today: false, last_done_day: null },
      { id: "h3", title: "十二点半前睡", streak: 2, done_today: false, last_done_day: null },
    ],
    countdowns: [
      { id: "c1", title: "交房租", target_date: addDaysKey(3) },
      { id: "c2", title: "妈妈生日", target_date: addDaysKey(11) },
    ],
    evening_summary: {
      day: today,
      line: "下午把卡住的同步配置理顺了，晚上别盯太晚，记得早点歇。",
      highlights: [
        "喝够八杯水已经连续 6 天",
        "替你把 sync.toml 的副本改好了，就放在工作区等你确认",
      ],
      generated_at: now - 1800,
    },
    auto_care: [
      {
        id: "ac1",
        kind: "workspace",
        title: "已把 sync.toml 拷到工作区并改好副本",
        detail: "原文件未动，副本在工作区 · 超时从 500ms 改为 5000ms",
        workspace_path: "~/.glimpse/workspace/sync.toml",
        source_path: "D:/project/sync.toml",
        preview: "- timeout_ms = 500\n+ timeout_ms = 5000\n  retry_limit = 3",
        apply_task: "把工作区副本 ~/.glimpse/workspace/sync.toml 的修改应用回原文件 D:/project/sync.toml，改前给我看一眼 diff。",
        created_at: now - 2400,
      },
      {
        id: "ac2",
        kind: "reminder",
        title: "看到聊天里约了明天 09:30 对首页，已设好提醒",
        detail: "明天 09:30 · 和设计组对一下首页",
        created_at: now - 5400,
      },
    ],
  };
}

export function loadLifePreview(): LifeOverview {
  try {
    const raw = localStorage.getItem(LIFE_STORAGE_KEY);
    if (!raw) {
      const seed = defaultOverview();
      localStorage.setItem(LIFE_STORAGE_KEY, JSON.stringify(seed));
      return seed;
    }
    return JSON.parse(raw) as LifeOverview;
  } catch {
    return defaultOverview();
  }
}

function saveLifePreview(next: LifeOverview): LifeOverview {
  try {
    localStorage.setItem(LIFE_STORAGE_KEY, JSON.stringify(next));
  } catch {
    // ignore quota errors in preview
  }
  notifyLifeChanged();
  return next;
}

export function simulateScanCare(): AutoCareItem {
  const ov = loadLifePreview();
  const item: AutoCareItem = {
    id: `ac-${Date.now()}`,
    kind: "memory",
    title: "记下了你这周常用的项目约定",
    detail: "「写文档先给结论，代码块保留语言标记」已放进记忆本",
    created_at: Math.floor(Date.now() / 1000),
  };
  ov.auto_care = [item, ...ov.auto_care];
  saveLifePreview(ov);
  return item;
}

export const previewLifeOps = {
  getOverview: () => loadLifePreview(),
  addNote: (content: string): LifeNote => {
    const ov = loadLifePreview();
    const item: LifeNote = {
      id: crypto.randomUUID(),
      content: content.trim(),
      done: false,
      created_at: Math.floor(Date.now() / 1000),
      due_date: null,
      due_time: null,
      priority: 0,
      list_name: null,
      done_at: null,
    };
    ov.notes = [item, ...ov.notes];
    saveLifePreview(ov);
    return item;
  },
  toggleNote: (id: string): LifeNote[] => {
    const ov = loadLifePreview();
    const now = Math.floor(Date.now() / 1000);
    ov.notes = ov.notes.map((n) => (n.id === id ? { ...n, done: !n.done, done_at: n.done ? null : now } : n));
    saveLifePreview(ov);
    return ov.notes;
  },
  clearDoneNotes: () => {
    const ov = loadLifePreview();
    ov.notes = ov.notes.filter((n) => !n.done);
    saveLifePreview(ov);
  },
  deleteNote: (id: string) => {
    const ov = loadLifePreview();
    ov.notes = ov.notes.filter((n) => n.id !== id);
    saveLifePreview(ov);
  },
  updateNote: (id: string, content: string): LifeNote[] => {
    const clean = content.trim();
    const ov = loadLifePreview();
    if (!clean) return ov.notes;
    ov.notes = ov.notes.map((n) => (n.id === id ? { ...n, content: clean } : n));
    saveLifePreview(ov);
    return ov.notes;
  },
  updateTodo: (id: string, due: string, priority: number, list: string): LifeNote[] => {
    const ov = loadLifePreview();
    const [date, time] = due.trim().split(/\s+/);
    ov.notes = ov.notes.map((n) =>
      n.id === id
        ? { ...n, due_date: date || null, due_time: date ? time || null : null, priority, list_name: list.trim() || null }
        : n
    );
    saveLifePreview(ov);
    return ov.notes;
  },
  markNoteReminder: (id: string): string => {
    const ov = loadLifePreview();
    const slot = smartReminderSlot();
    const target = ov.notes.find((n) => n.id === id);
    if (target) {
      addPreviewReminder(target.content, 3600);
    }
    ov.notes = ov.notes.map((n) => (n.id === id ? { ...n, reminder_label: slot.label } : n));
    saveLifePreview(ov);
    return slot.label;
  },
  addHabit: (title: string): HabitItem => {
    const ov = loadLifePreview();
    const item: HabitItem = {
      id: crypto.randomUUID(),
      title: title.trim(),
      streak: 0,
      done_today: false,
      last_done_day: null,
    };
    ov.habits = [...ov.habits, item];
    saveLifePreview(ov);
    return item;
  },
  toggleHabit: (id: string): HabitItem[] => {
    const ov = loadLifePreview();
    const today = todayKey();
    ov.habits = ov.habits.map((h) => {
      if (h.id !== id) return h;
      const done = !h.done_today;
      return {
        ...h,
        done_today: done,
        streak: done ? h.streak + 1 : Math.max(0, h.streak - 1),
        last_done_day: done ? today : null,
      };
    });
    saveLifePreview(ov);
    return ov.habits;
  },
  deleteHabit: (id: string) => {
    const ov = loadLifePreview();
    ov.habits = ov.habits.filter((h) => h.id !== id);
    saveLifePreview(ov);
  },
  updateHabit: (id: string, title: string): HabitItem[] => {
    const clean = title.trim();
    const ov = loadLifePreview();
    if (!clean) return ov.habits;
    ov.habits = ov.habits.map((h) => (h.id === id ? { ...h, title: clean } : h));
    saveLifePreview(ov);
    return ov.habits;
  },
  addCountdown: (title: string, target_date: string): CountdownItem => {
    const ov = loadLifePreview();
    const item: CountdownItem = { id: crypto.randomUUID(), title: title.trim(), target_date };
    ov.countdowns = [...ov.countdowns, item];
    saveLifePreview(ov);
    return item;
  },
  deleteCountdown: (id: string) => {
    const ov = loadLifePreview();
    ov.countdowns = ov.countdowns.filter((c) => c.id !== id);
    saveLifePreview(ov);
  },
  updateCountdown: (id: string, title: string, target_date: string): CountdownItem[] => {
    const clean = title.trim();
    const ov = loadLifePreview();
    if (!clean || !/^\d{4}-\d{2}-\d{2}$/.test(target_date.trim())) return ov.countdowns;
    ov.countdowns = ov.countdowns.map((c) =>
      c.id === id ? { ...c, title: clean, target_date: target_date.trim() } : c
    );
    saveLifePreview(ov);
    return ov.countdowns;
  },
  rollCountdownNextMonth: (id: string): CountdownItem[] => {
    const ov = loadLifePreview();
    ov.countdowns = ov.countdowns.map((c) => {
      if (c.id !== id) return c;
      const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(c.target_date);
      if (!m) return c;
      const year = Number(m[1]);
      const monthIndex = Number(m[2]) - 1;
      const day = Number(m[3]);
      const nextMonthFirst = new Date(year, monthIndex + 1, 1);
      const maxDay = new Date(nextMonthFirst.getFullYear(), nextMonthFirst.getMonth() + 1, 0).getDate();
      const target = new Date(nextMonthFirst.getFullYear(), nextMonthFirst.getMonth(), Math.min(day, maxDay));
      const nextDate = `${target.getFullYear()}-${String(target.getMonth() + 1).padStart(2, "0")}-${String(
        target.getDate()
      ).padStart(2, "0")}`;
      return { ...c, target_date: nextDate };
    });
    saveLifePreview(ov);
    return ov.countdowns;
  },
  generateSummary: (): EveningSummary => {
    const ov = loadLifePreview();
    const doneHabits = ov.habits.filter((h) => h.done_today).map((h) => h.title);
    const openNotes = ov.notes.filter((n) => !n.done).length;
    const summary: EveningSummary = {
      day: todayKey(),
      line:
        doneHabits.length > 0
          ? `今天完成了「${doneHabits[0]}」等 ${doneHabits.length} 项习惯，还有 ${openNotes} 条随手记留着慢慢看。`
          : `今天先收个尾吧，还有 ${openNotes} 条随手记记在清单里，明天接着来。`,
      highlights: [
        doneHabits.length > 0 ? `今日已打卡：${doneHabits.join("、")}` : "今天还没来得及打卡习惯，睡前挑一件轻松的完成吧",
        ov.auto_care.length > 0
          ? `替你留心了 ${ov.auto_care.length} 件事，都在上面列着`
          : "今天后台安安静静，没有需要额外留心的事",
      ],
      generated_at: Math.floor(Date.now() / 1000),
    };
    ov.evening_summary = summary;
    saveLifePreview(ov);
    return summary;
  },
  dismissAutoCare: (id: string) => {
    const ov = loadLifePreview();
    ov.auto_care = ov.auto_care.filter((a: AutoCareItem) => a.id !== id);
    saveLifePreview(ov);
  },
};

export const PREVIEW_TODAY: TodayBrief = {
  day: todayKey(),
  place: { name: "南京", region: "江苏 · 中国", lat: 32.06, lon: 118.77, auto: true },
  place_error: null,
  weather: {
    temp: 14,
    feels: 12,
    humidity: 58,
    wind: 10,
    code: 0,
    text: "晴",
    is_day: true,
    days: [
      { date: todayKey(), code: 0, text: "晴", max: 18, min: 6, rain: 0 },
      { date: addDaysKey(1), code: 2, text: "多云", max: 19, min: 8, rain: 10 },
      { date: addDaysKey(2), code: 61, text: "小雨", max: 15, min: 9, rain: 70 },
    ],
    hours: [
      { time: "14:00", temp: 14, code: 0, rain: 0 },
      { time: "15:00", temp: 15, code: 0, rain: 0 },
      { time: "16:00", temp: 15, code: 1, rain: 0 },
      { time: "17:00", temp: 13, code: 1, rain: 0 },
      { time: "18:00", temp: 11, code: 2, rain: 0 },
      { time: "19:00", temp: 10, code: 2, rain: 0 },
    ],
    sunrise: "06:45",
    sunset: "17:00",
    uv_max: 4,
    aqi: 62,
    aqi_text: "良",
    pm25: 22,
  },
  news: {
    items: [
      "气象台：下周前期气温回升明显，早晚温差仍在 10 度以上",
      "多地推行居家办公节能照明标准，建议屏幕旁加一盏暖色背景灯",
      "本周日历提示：距离月底账单周期还有三天",
    ],
    link: null,
    source: "预览摘要",
  },
  history: [{ year: "1948", title: "平津战役爆发", link: null }],
  quote: { text: "把注意力留给真正重要的事，琐碎交给顺手的工具。", from: "Glimpse" },
  insight: {
    line: "晴朗微凉的一天，把手头最难的那件改完就可以早点歇着。",
    tips: ["早晚温差 12 度，出门多带件薄外套", "记得起身走两步，别一直盯着屏幕"],
  },
  fetched_at: Math.floor(Date.now() / 1000),
};
