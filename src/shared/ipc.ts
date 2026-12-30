import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { smartReminderSlot } from "./lifeParser";
import {
  addPreviewReminder,
  cancelPreviewReminder,
  completePreviewReminder,
  deletePreviewMemory,
  deletePreviewSession,
  getPreviewConfig,
  getPreviewReminders,
  getPreviewSessionMessages,
  getPreviewState,
  getPreviewUpdate,
  isTauriRuntime,
  listPreviewMemories,
  listPreviewSessions,
  onPreviewLifeChange,
  onPreviewStateChange,
  patchPreviewState,
  PREVIEW_TODAY,
  previewLifeOps,
  renamePreviewSession,
  savePreviewConfig,
  setPreviewFocus,
  setPreviewReminderRepeat,
  snoozePreviewReminder,
  togglePreviewSessionPin,
  truncatePreviewSessionFrom,
  updatePreviewReminder,
  upsertPreviewMemory,
} from "./lifePreview";
import { previewMcp } from "./mcpPreview";
import { previewHeatmap, previewLedger, previewSessionDetail, previewSessionUsage, previewWeekdayHeatmap } from "./usagePreview";
import { previewArtifacts, previewRoutines } from "./routinesPreview";
import { previewCalendar } from "./schedulePreview";
import type {
  ActivityPulse,
  Artifact,
  Backup,
  Bot,
  BotThread,
  BrowserPageClip,
  BrowserState,
  Team,
  TeamBoard,
  TeamTask,
  TemplateImportReport,
  Project,
  ProjectFields,
  ProjectMemory,
  PendingCard,
  ScanDecision,
  AgentCheckpoint,
  AgentEvent,
  AgentMode,
  AgentRequest,
  AppMode,
  LayerTokens,
  CalendarEvent,
  CalendarSettings,
  CaptureAttachedEvent,
  ChatStreamEvent,
  ChatToolEvent,
  ChatWebEvent,
  ConfigView,
  ControlRunSnapshot,
  CountdownItem,
  DroppedPayload,
  EventFields,
  EveningSummary,
  HabitItem,
  HardwareProfile,
  KnowledgeDebugHit,
  KnowledgeSourceDoc,
  KnowledgeView,
  LifeNote,
  LifeOverview,
  LocalEndpointProbe,
  LocalModelSpec,
  LogicalRect,
  McpCallLog,
  McpCatalogEntry,
  McpServerDebugView,
  McpServerView,
  McpTestResult,
  McpToolRule,
  MeetingMinutesResult,
  MemoryItem,
  MessageItem,
  ModelTier,
  NodeView,
  OwnEvent,
  PanelTab,
  PermDecision,
  PermissionDomain,
  CrudAction,
  DomainPermissionsMatrix,
  SkydiveAct,
  SkydiveScene,
  SyncAccountView,
  SyncProvider,
  SyncedItem,
  ReminderItem,
  ReminderRepeat,
  Routine,
  RoutineFields,
  SaveConfigInput,
  SaveNodeConfigInput,
  SendChatInput,
  SessionItem,
  SessionOrigin,
  SkillPack,
  SkillPackInput,
  ThinkingLevel,
  StateSnapshot,
  ToolCard,
  UsageSummary,
  LedgerQuery,
  LedgerStatistics,
  LedgerHeatmap,
  LedgerWeekdayHeatmap,
  LedgerSessionSummary,
  LedgerSessionDetail,
  ScreenScanSummary,
  ModelPricing,
  Lesson,
  LessonStep,
  ModelProfileView,
  RecordingView,
  VisualState,
  FileChange,
  Place,
  PlaceInfo,
  TodayBrief,
  TodayInsight,
  UpdateCheckInfo,
  ReleaseItem,
  InteractionMode,
  UseApiConfigView,
  SaveUseApiInput,
  AgentComputerUseProgress,
  ControlAuditEntry,
  ControlSafetyTier,
  SelectionAiDelta,
  BotsTalkConfig,
  NotifyConfig,
  SelectionMenuConfig,
  SelectionPopupPayload,
  SelectionTranslatePriority,
  LiveTranscriptLine,
  TranslateEngineCheck,
  TranslateResult,
  MicCalibrationResult,
  VoiceBriefEvent,
  VoiceConfigPayload,
  VoiceDownloadEvent,
  VoiceDuplexEvent,
  VoiceEvent,
  VoiceModelEntry,
  VoiceRewriteEvent,
  VoiceStatusView,
} from "./types";
import { getDriveFreeMb, getVoiceState, patchVoiceState } from "./voiceCatalog";

const noopUnlisten: UnlistenFn = () => {};

const PREVIEW_VOICE_CATALOG: VoiceModelEntry[] = [
  { id: "kws-bilingual-std", kind: "kws", name: "中英双语唤醒", note: "中文和英文唤醒词都能用", size_mb: 31.0 },
  { id: "kws-tiny-zh", kind: "kws", name: "中文轻量唤醒", note: "只认中文唤醒词，占用更小", size_mb: 14.0 },
  { id: "asr-sensevoice-small", kind: "asr", name: "SenseVoice", note: "普通话、英文、粤语、日韩语，带标点，边说边出字", size_mb: 155.0 },
  { id: "asr-paraformer-mini", kind: "asr", name: "Paraformer 中文", note: "只认中文，最小最快，不带标点", size_mb: 74.0 },
  { id: "asr-whisper-v3-turbo", kind: "asr", name: "Whisper Turbo", note: "多语言，说完后才出字，较慢", size_mb: 537.0 },
  { id: "tts-kokoro-zh-en", kind: "tts", name: "Kokoro 多音色（24kHz · 推荐）", note: "中英混读自然清晰，103 音色量化版，纯离线", size_mb: 141.0 },
  { id: "tts-kokoro-fp32", kind: "tts", name: "Kokoro 高清原版（24kHz）", note: "未量化原精度，本地最高音质，中英混读，纯离线", size_mb: 348.0 },
  { id: "tts-matcha-zh-en", kind: "tts", name: "Matcha 中英轻量（16kHz）", note: "体积小、CPU 合成最快，音质偏基础，纯离线", size_mb: 133.0 },
];

let previewKnowledge: KnowledgeView = {
  sources: [
    {
      id: "notes",
      path: "D:\\资料\\笔记",
      added_at: 0,
      indexed_at: Math.floor(Date.now() / 1000) - 600,
      docs: 128,
      without_text: 3,
      note: null,
      error: null,
    },
    { id: "papers", path: "E:\\论文", added_at: 0, indexed_at: null, docs: 35, without_text: 0, note: null, error: null },
  ],
  progress: { source_id: "papers", done: 35, total: 90 },
};

const previewVoiceListeners = new Set<(ev: VoiceEvent) => void>();
const previewDownloadListeners = new Set<(ev: VoiceDownloadEvent) => void>();
const previewDownloads: Record<string, number> = {};
let previewTtsVoice = "zh-CN-YunxiNeural";
let previewVoice: Partial<VoiceConfigPayload> = {};
let previewActiveTtsId = "tts-kokoro-zh-en";
let previewSpeaking = false;

function emitPreviewVoice(ev: VoiceEvent) {
  previewVoiceListeners.forEach((cb) => cb(ev));
}

function emitPreviewDownload(ev: VoiceDownloadEvent) {
  previewDownloadListeners.forEach((cb) => cb(ev));
}

let previewPricing: ModelPricing[] = [
  { model: "gpt-4o-mini", input_micros: 150_000, cache_write_micros: 0, cache_read_micros: 75_000, output_micros: 600_000 },
];
let previewLessons: Lesson[] = [
  {
    id: "l1",
    name: "导出周报",
    created_at: 1798300000,
    ran_at: 1798350000,
    steps: [
      { kind: "click", app: "msedge.exe", title: "项目看板", says: "点击「本周」" },
      { kind: "click", app: "msedge.exe", title: "项目看板", says: "点击「导出」" },
      { kind: "type", app: "msedge.exe", title: "项目看板", says: "输入「周报」", text: "周报", replace: true },
      { kind: "type", app: "msedge.exe", title: "项目看板", says: "你自己来：填这里的内容", text: "" },
      { kind: "keys", app: "msedge.exe", title: "项目看板", says: "按 回车" },
      { kind: "double_click", app: "explorer.exe", title: "下载", says: "双击「周报.xlsx」" },
      { kind: "yours", app: "excel.exe", title: "周报.xlsx", says: "你自己来：密码或隐私内容" },
    ],
  },
  { id: "l2", name: "每天打卡", created_at: 1798200000, ran_at: null, steps: [{ kind: "click", app: "msedge.exe", title: "考勤", says: "点击「签到」" }] },
];
let previewProfiles: ModelProfileView[] = [
  { id: "p1", name: "日常省钱", provider: "OpenAiCompatible", base_url: "https://api.openai.com/v1", light_model: "gpt-4o-mini", deep_model: "gpt-4o", has_key: true, active: true, backup: false },
  { id: "p2", name: "公司中转", provider: "OpenAiCompatible", base_url: "https://relay.example/v1", light_model: "gpt-4o-mini", deep_model: "gpt-4o", has_key: true, active: false, backup: false },
];
function savePreviewProfile(name: string): ModelProfileView[] {
  const kept = previewProfiles.filter((p) => p.name !== name).map((p) => ({ ...p, active: false }));
  previewProfiles = [...kept, { id: crypto.randomUUID(), name, provider: "OpenAiCompatible", base_url: "https://api.openai.com/v1", light_model: "gpt-4o-mini", deep_model: "gpt-4o", has_key: true, active: true, backup: false }];
  return previewProfiles;
}
function safeListen<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return Promise.resolve(noopUnlisten);
  return listen<T>(event, (e) => cb(e.payload));
}

/** A window-sync event as the backend sends it (`events::EventEnvelope`). */
interface EventEnvelope<T> {
  seq: number;
  ts: number;
  source_window: string | null;
  payload: T;
}

/** Listens to a window-sync event: a repeat, one older than the last `cb` got, or the echo of this window's own
 *  change, is skipped. */
function listenEnvelope<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return Promise.resolve(noopUnlisten);
  const self = getCurrentWindow().label;
  // Of this listener alone: several parts of a window follow the same event, and each has to hear of it.
  let last = 0;
  return listen<EventEnvelope<T>>(event, ({ payload: env }) => {
    if (env.source_window === self || env.seq <= last) return;
    last = env.seq;
    cb(env.payload);
  });
}

let previewBackups: Backup[] = [
  { name: "20261212-090000-weekly", reason: "weekly", created_at: 1_765_501_200, bytes: 5_120_000 },
  { name: "20261205-213000-before-upgrade", reason: "before-upgrade", created_at: 1_764_941_400, bytes: 4_960_000 },
];
const NEW_PREVIEW_PROJECT: Omit<Project, "id" | "name"> = { workspace: null, instructions: "", inherit_memory: true, archived: false, created_at: 0, sessions: 1 };
let previewProjects: Project[] = [
  { ...NEW_PREVIEW_PROJECT, id: "pj1", name: "Glimpse 3.0", workspace: "D:\\project\\247agent", instructions: "提交信息写英文；界面文案用简体中文。", sessions: 4 },
  { ...NEW_PREVIEW_PROJECT, id: "pj2", name: "搬家", inherit_memory: false, sessions: 2 },
];
let previewProjectMemories: ProjectMemory[] = [
  { id: "pm1", project_id: "pj1", content: "接口统一写在 src/shared/ipc.ts", created_at: 0 },
  { id: "pm2", project_id: "pj1", content: "小窗 UI 只加不改", created_at: 0 },
];

let previewBots: Bot[] = [
  { id: "b1", handle: "Lead", name: "总管", tier: "deep", mode: "Default", builtin: true, look: "cercle:encre", rules: "你是团队总管。先把用户的目标拆成几步，简单的自己做；需要查资料交给 @Scout，需要改代码交给 @Builder，改完交给 @Critic 审查。" },
  { id: "b2", handle: "Scout", name: "调研员", tier: "light", mode: "ReadOnly", builtin: true, look: "goutte:bleu", rules: "你是调研员，只读不写。把事实查清楚，结论都带上出处。" },
  { id: "b3", handle: "Builder", name: "工程师", tier: "deep", mode: "Auto", builtin: true, look: "hexagone:orange", rules: "你是工程师。按要求修改代码并运行测试验证。需要审查时交给 @Critic。" },
  { id: "b4", handle: "Critic", name: "审查员", tier: "deep", mode: "ReadOnly", builtin: true, look: "galet:violet", rules: "你是反方审查员，只读不写。逐条找出错误和漏掉的边界情况。" },
];

const previewNow = Math.floor(Date.now() / 1000);
const previewTask = (seq: number, subject: string, status: TeamTask["status"], owner: string | null, extra: Partial<TeamTask> = {}): TeamTask => ({
  id: `t${seq}`,
  team_id: "team-1",
  seq,
  subject,
  description: "",
  blocked_by: [],
  assignee: null,
  status,
  owner,
  session_id: owner ? `s-team-${seq}` : null,
  result: "",
  updated_at: previewNow - seq * 120,
  ...extra,
});
const previewBoard: TeamBoard = {
  team: {
    id: "team-1",
    kind: "work",
    goal: "给读书笔记小站加上全文搜索，并补齐测试",
    lead_id: "b1",
    members: ["b2", "b3", "b4"],
    status: "running",
    note: "",
    summary: "",
    summary_session: null,
    created_at: previewNow - 1800,
    updated_at: previewNow - 60,
  },
  tasks: [
    previewTask(1, "调研现有的笔记存储和索引方式", "completed", "b2", {
      description: "读 src/notes 和数据库结构，列出全文搜索可以挂在哪里。",
      result: "笔记存在 SQLite 的 notes 表，正文在 body 列；推荐用 FTS5 建一张影子表，写入时同步。",
    }),
    previewTask(2, "实现 FTS5 索引与搜索接口", "in_progress", "b3", { blocked_by: [1], description: "建 notes_fts，写入/删除时同步，新增 search(query) 接口。" }),
    previewTask(3, "搜索框与结果高亮", "in_progress", "b2", { description: "顶栏加搜索框，结果里高亮命中词。" }),
    previewTask(4, "审查索引同步与边界情况", "pending", null, { blocked_by: [2], assignee: "b4", description: "删除、改名、空查询、特殊字符。" }),
    previewTask(5, "补齐搜索相关测试", "pending", null, { blocked_by: [2] }),
  ],
  messages: [
    { id: "m1", team_id: "team-1", sender: "b3", recipient: "b2", content: "search 接口返回 { id, title, snippet }，snippet 里命中词用 <mark> 包好了。", created_at: previewNow - 300, opens: false, did: 0 },
    { id: "m2", team_id: "team-1", sender: "b2", recipient: null, content: "搜索框放在顶栏右侧，快捷键 Ctrl+F。", created_at: previewNow - 200, opens: false, did: 0 },
  ],
  seats: [],
};
const previewSaid = (id: string, sender: string, content: string, ago: number, recipient: string | null = null, opens = false, did = 0) => ({ id, team_id: "group-1", sender, recipient, content, created_at: previewNow - ago, opens, did });
let previewGroup: TeamBoard = {
  team: { ...previewBoard.team, id: "group-1", kind: "chat", goal: "周末做个什么小项目", members: ["b1", "b2", "b3"], status: "open", updated_at: previewNow - 30 },
  tasks: [],
  messages: [
    previewSaid("g1", "user", "周末想做个小项目，两天能做完的，大家有什么主意？", 400),
    previewSaid("g2", "b1", "先定范围：一个页面、一份数据、能发给朋友用。我倾向做**读书笔记的随机回顾**，@Scout 你看看有没有现成的可以借鉴？", 340),
    previewSaid("g3", "b2", "有两个思路接近的：Readwise 的每日回顾，和 Anki 的到期复习。前者只要随机抽，两天够。", 280, null, false, 2),
    previewSaid("g4", "b3", "那就用现有的 SQLite，加一个 `daily_pick` 查询和一页卡片。半天出原型。", 210),
    previewSaid("g5", "user", "Lead 的主意你私下怎么看？直说就行。", 160, "b2"),
    previewSaid("g6", "b2", "方向可以，但两天有点紧：导入笔记这一步没算进去。我建议先只支持粘贴。", 130, "user"),
    previewSaid("g7", "b1", "刚对了一下：导入笔记还没人管。先只做粘贴导入，@Builder 你看行吗？", 100, null, true),
    previewSaid("g8", "b3", "导入那块你查到有现成的解析库吗？有的话我就不自己写了。", 90, "b2", true),
    previewSaid("g9", "b2", "有，Markdown 的用 marked 就够。", 70, "b3"),
    previewSaid("g10", "b3", "可以，粘贴导入今晚就能好。", 50),
    previewSaid("g11", "b2", "你们俩要不要看一眼我找的三个同类产品？", 30, "b1,user", true),
  ],
  seats: [],
};

const previewDone = { way: "system", when: "away" } as const;
const previewDue = { way: "both", when: "always" } as const;
let previewBotsTalk: BotsTalkConfig = { on: true, every_minutes: 120, per_day: 5 };
let previewNotify: NotifyConfig = {
  chat: previewDone,
  agent: previewDone,
  bots: previewDone,
  team: previewDone,
  group: previewDone,
  routine: previewDue,
  reminder: previewDue,
  ask: previewDone,
  min_secs: 0,
};

/** What the page of the Skydive bar is to do with its WebRTC connection. */
export interface LivePeerNews {
  id: number;
  kind: "open" | "say" | "picture" | "sound" | "close";
  data: string;
}

export const api = {
  getState: () =>
    isTauriRuntime() ? invoke<StateSnapshot>("get_state") : Promise.resolve(getPreviewState()),
  setMode: (mode: AppMode) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_mode", { mode })
      : Promise.resolve(patchPreviewState({ mode })),
  setModelTier: (tier: ModelTier) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_model_tier", { tier })
      : Promise.resolve(patchPreviewState({ model_tier: tier })),
  setDocked: (docked: boolean) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_docked", { docked })
      : Promise.resolve(patchPreviewState({ docked })),
  togglePanel: (tab?: PanelTab) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("toggle_panel", { tab: tab ?? null })
      : Promise.resolve(getPreviewState()),
  closePanel: () =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("close_panel")
      : Promise.resolve(getPreviewState()),
  openUnreadSession: () =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("open_unread_session")
      : Promise.resolve(patchPreviewState({ unread_session_id: null, unread_session_title: null })),
  dismissUnreadSession: () =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("dismiss_unread_session")
      : Promise.resolve(patchPreviewState({ unread_session_id: null, unread_session_title: null })),
  /** The pointer came onto the phrase at the orb, or left it; it stays in the meantime. */
  holdHook: (held: boolean) => (isTauriRuntime() ? invoke<void>("hold_hook", { held }) : Promise.resolve()),
  /** Less of the like of the tip at the orb. */
  waveTipAway: () => (isTauriRuntime() ? invoke<void>("wave_tip_away") : Promise.resolve(void patchPreviewState({ hook_phrase: null, hook_is_tip: false }))),
  setPanelPinned: (pinned: boolean) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_panel_pinned", { pinned })
      : Promise.resolve(patchPreviewState({ panel_pinned: pinned })),
  setTempPrivacy: (minutes: number) => invoke<StateSnapshot>("set_temp_privacy", { minutes }),
  clearTempPrivacy: () => invoke<StateSnapshot>("clear_temp_privacy"),
  toggleStealth: () => invoke<StateSnapshot>("toggle_stealth"),
  triggerManualScan: () =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("trigger_manual_scan")
      : Promise.resolve(getPreviewState()),
  dismissHook: () => invoke<StateSnapshot>("dismiss_hook"),
  previewCapsuleState: (visualState: VisualState, hookPhrase: string | null) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("preview_capsule_state", { visualState, hookPhrase })
      : Promise.resolve(patchPreviewState({ visual_state: visualState, hook_phrase: hookPhrase })),
  updateCapsuleHitRects: (rects: LogicalRect[]) =>
    invoke<void>("update_capsule_hit_rects", { rects }),
  setCapsuleWindowSize: (width: number, height: number, rects?: LogicalRect[]) =>
    invoke<void>("set_capsule_window_size", { width, height, rects: rects ?? null }),
  consumeDroppedInput: () => invoke<DroppedPayload | null>("consume_dropped_input"),
  knowledgeView: () =>
    isTauriRuntime() ? invoke<KnowledgeView>("knowledge_view") : Promise.resolve(previewKnowledge),
  addKnowledgeSources: (paths: string[]) => invoke<KnowledgeView>("add_knowledge_sources", { paths }),
  removeKnowledgeSource: (id: string) => {
    if (isTauriRuntime()) return invoke<KnowledgeView>("remove_knowledge_source", { id });
    previewKnowledge = { ...previewKnowledge, sources: previewKnowledge.sources.filter((s) => s.id !== id) };
    return Promise.resolve(previewKnowledge);
  },
  refreshKnowledge: () => (isTauriRuntime() ? invoke<void>("refresh_knowledge") : Promise.resolve()),
  knowledgeSearchDebug: (query: string, limit = 12) =>
    isTauriRuntime()
      ? invoke<KnowledgeDebugHit[]>("knowledge_search_debug", { query, limit })
      : Promise.resolve<KnowledgeDebugHit[]>([
          {
            path: "D:\\资料\\笔记\\部署指南.md",
            title: "部署指南",
            part: 1,
            score: 4.82,
            chunk_chars: 420,
            doc_chars: 1680,
            share_pct: 25.0,
            snippet: "使用 【Tauri】 打包 Windows 【安装包】，并配置非 C 盘编译缓存。",
            body: "使用 Tauri 打包 Windows 安装包，并配置非 C 盘编译缓存。",
          },
        ]),
  knowledgeListDocs: (sourceId: string, limit = 200) =>
    isTauriRuntime()
      ? invoke<KnowledgeSourceDoc[]>("knowledge_list_docs", { sourceId, limit })
      : Promise.resolve<KnowledgeSourceDoc[]>([
          { path: "D:\\资料\\笔记\\部署指南.md", title: "部署指南", mtime: Date.now(), size: 3200, chunks: 3 },
        ]),
  knowledgeRebuildSource: (sourceId: string) =>
    isTauriRuntime()
      ? invoke<KnowledgeView>("knowledge_rebuild_source", { sourceId })
      : Promise.resolve(previewKnowledge),
  onKnowledge: (cb: (view: KnowledgeView) => void) => safeListen<KnowledgeView>("glimpse://knowledge", cb),
  calendarEvents: (from: string, days: number) =>
    isTauriRuntime()
      ? invoke<CalendarEvent[]>("calendar_events", { from, days })
      : Promise.resolve(previewCalendar.between(from, days)),
  /** An own event as it was entered: for a repeating one, its first occurrence. */
  calendarEvent: (id: string) =>
    isTauriRuntime() ? invoke<OwnEvent>("calendar_event", { id }) : Promise.resolve(previewCalendar.get(id)),
  saveCalendarEvent: (id: string | null, event: EventFields) =>
    isTauriRuntime()
      ? invoke<OwnEvent>("save_calendar_event", { id, event })
      : Promise.resolve(previewCalendar.save(id, event)),
  /** Deletes an event, or calls off only the occurrence of a repeating one on `day`. */
  deleteCalendarEvent: (id: string, day: string | null) =>
    isTauriRuntime()
      ? invoke<void>("delete_calendar_event", { id, day })
      : Promise.resolve(previewCalendar.delete(id)),
  calendarSettings: () =>
    isTauriRuntime() ? invoke<CalendarSettings>("calendar_settings") : Promise.resolve(previewCalendar.settings()),
  setCalendarAlert: (minutes: number) =>
    isTauriRuntime()
      ? invoke<CalendarSettings>("set_calendar_alert", { minutes })
      : Promise.resolve(previewCalendar.setAlert(minutes)),
  setCalendarSync: (minutes: number) =>
    isTauriRuntime()
      ? invoke<CalendarSettings>("set_calendar_sync", { minutes })
      : Promise.resolve(previewCalendar.setSync(minutes)),
  addCalendarFeed: (url: string, name: string) =>
    isTauriRuntime()
      ? invoke<CalendarSettings>("add_calendar_feed", { url, name })
      : Promise.resolve(previewCalendar.addFeed(url, name)),
  removeCalendarFeed: (id: string) =>
    isTauriRuntime()
      ? invoke<CalendarSettings>("remove_calendar_feed", { id })
      : Promise.resolve(previewCalendar.removeFeed(id)),
  refreshCalendarFeeds: () =>
    isTauriRuntime()
      ? invoke<CalendarSettings>("refresh_calendar_feeds")
      : Promise.resolve(previewCalendar.settings()),
  mcpServers: () =>
    isTauriRuntime() ? invoke<McpServerView[]>("mcp_servers") : Promise.resolve(previewMcp.servers()),
  mcpDebugView: () =>
    isTauriRuntime()
      ? invoke<McpServerDebugView[]>("mcp_debug_view")
      : Promise.resolve<McpServerDebugView[]>(
          previewMcp.servers().map((s) => ({
            name: s.name,
            command: s.command,
            enabled: s.enabled,
            running: s.enabled && !s.error,
            starting: s.starting,
            start_ms: 420,
            elapsed_ms: null,
            error: s.error,
            logs: ["[preview] MCP server ready"],
            tools: s.tools.map((t) => ({
              name: t.name,
              description: t.description,
              read_only: t.read_only,
              rule: t.rule,
              input_schema: { type: "object", properties: {} },
            })),
          }))
        ),
  mcpTestTool: (server: string, tool: string, args: Record<string, unknown>) =>
    isTauriRuntime()
      ? invoke<McpTestResult>("mcp_test_tool", { server, tool, arguments: args })
      : Promise.resolve<McpTestResult>({
          ok: true,
          elapsed_ms: 42,
          output: JSON.stringify({ preview: true, server, tool, args }, null, 2),
          error: null,
        }),
  /** Connects the servers in a JSON config or a command line. Returns the names of those that have
   * only a URL, which Glimpse cannot run. */
  addMcpServers: (text: string) =>
    isTauriRuntime() ? invoke<string[]>("add_mcp_servers", { text }) : previewMcp.add(text),
  setMcpServerEnabled: (name: string, enabled: boolean) =>
    isTauriRuntime()
      ? invoke<McpServerView[]>("set_mcp_server_enabled", { name, enabled })
      : Promise.resolve(previewMcp.setEnabled(name, enabled)),
  removeMcpServer: (name: string) =>
    isTauriRuntime()
      ? invoke<McpServerView[]>("remove_mcp_server", { name })
      : Promise.resolve(previewMcp.remove(name)),
  /** Starts a server afresh and reads its tools again; rejects when it does not come up. */
  restartMcpServer: (name: string) =>
    isTauriRuntime() ? invoke<McpServerView[]>("restart_mcp_server", { name }) : previewMcp.restart(name),
  stopMcpServer: (name: string) =>
    isTauriRuntime() ? invoke<McpServerDebugView[]>("stop_mcp_server", { name }) : Promise.resolve<McpServerDebugView[]>([]),
  mcpCatalog: (): Promise<McpCatalogEntry[]> =>
    isTauriRuntime() ? invoke<McpCatalogEntry[]>("mcp_catalog") : Promise.resolve([]),
  installMcpCatalogServer: (name: string, command: string, args: string[], env: Record<string, string>) =>
    isTauriRuntime()
      ? invoke<McpServerView[]>("install_mcp_catalog_server", { name, command, args, env })
      : Promise.resolve(previewMcp.servers()),
  mcpCallLogs: (server?: string | null, limit?: number): Promise<McpCallLog[]> =>
    isTauriRuntime() ? invoke<McpCallLog[]>("mcp_call_logs", { server: server ?? null, limit: limit ?? 100 }) : Promise.resolve([]),
  clearMcpCallLogs: (server?: string | null): Promise<void> =>
    isTauriRuntime() ? invoke<void>("clear_mcp_call_logs", { server: server ?? null }) : Promise.resolve(),
  listSkills: (): Promise<SkillPack[]> =>
    isTauriRuntime() ? invoke<SkillPack[]>("list_skills") : Promise.resolve([]),
  saveSkill: (input: SkillPackInput): Promise<SkillPack> =>
    invoke<SkillPack>("save_skill", { input }),
  deleteSkill: (id: string): Promise<void> =>
    invoke<void>("delete_skill", { id }),
  setSkillAgentInstalled: (id: string, installed: boolean): Promise<SkillPack> =>
    invoke<SkillPack>("set_skill_agent_installed", { id, installed }),
  setBotSkillInstalled: (botId: string, skillId: string, installed: boolean): Promise<void> =>
    invoke<void>("set_bot_skill_installed", { botId, skillId, installed }),
  setBotSkills: (botId: string, skillIds: string[]): Promise<void> =>
    invoke<void>("set_bot_skills", { botId, skillIds }),
  exportSkillPack: async (skillId: string, slug: string): Promise<string | null> => {
    const json = await invoke<string>("export_skill_pack", { skillId });
    const targetPath = await saveDialog({
      defaultPath: `glimpse-skill-${slug}.json`,
      filters: [{ name: "Glimpse 技能包", extensions: ["json"] }],
    });
    if (!targetPath) return null;
    await invoke<void>("save_markdown_export", { path: targetPath, content: json });
    return targetPath;
  },
  setMcpToolRule: (server: string, tool: string, rule: McpToolRule) =>
    isTauriRuntime()
      ? invoke<McpServerView[]>("set_mcp_tool_rule", { server, tool, rule })
      : Promise.resolve(previewMcp.setRule(server, tool, rule)),
  /** Lets the connected tool of a card (`mcp__github__create_issue`) run without asking from now on. */
  alwaysAllowTool: (tool: string) =>
    isTauriRuntime() ? invoke<void>("always_allow_tool", { tool }) : previewMcp.alwaysAllow(tool),
  onMcp: (cb: (servers: McpServerView[]) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? safeListen<McpServerView[]>("glimpse://mcp", cb)
      : Promise.resolve(previewMcp.subscribe(cb)),
  stageDroppedPaths: (paths: string[]) => invoke<StateSnapshot>("stage_dropped_paths", { paths }),
  clipboardFilePaths: () => invoke<string[]>("clipboard_file_paths"),
  savePastedImage: (base64: string, mime: string) => invoke<string>("save_pasted_image", { base64, mime }),

  sendChatMessage: (input: SendChatInput) => invoke<string>("send_chat_message", { input }),
  /** Stops the chat reply, and the agent working in `sessionId` when given; agents elsewhere go on. */
  stopChatStream: (sessionId?: string | null) =>
    isTauriRuntime() ? invoke<void>("stop_chat_stream", { sessionId: sessionId ?? null }) : Promise.resolve(),
  sendAgentMessage: (
    sessionId: string | null,
    text: string,
    mode: AgentMode,
    goal: string | null,
    maxTokens?: number | null,
    maxCostUsd?: number | null
  ) =>
    invoke<string>("send_agent_message", {
      sessionId,
      text,
      mode,
      goal,
      maxTokens: maxTokens ?? null,
      maxCostUsd: maxCostUsd ?? null,
    }),
  listAgentCheckpoints: () =>
    isTauriRuntime() ? invoke<AgentCheckpoint[]>("list_agent_checkpoints") : Promise.resolve<AgentCheckpoint[]>([]),
  resumeAgentCheckpoint: (sessionId: string, extraTokens?: number | null, extraCostUsd?: number | null) =>
    isTauriRuntime()
      ? invoke<string>("resume_agent_checkpoint", {
          sessionId,
          extraTokens: extraTokens ?? null,
          extraCostUsd: extraCostUsd ?? null,
        })
      : Promise.resolve(sessionId),
  dismissAgentCheckpoint: (sessionId: string) =>
    isTauriRuntime() ? invoke<void>("dismiss_agent_checkpoint", { sessionId }) : Promise.resolve(),
  steerAgent: (sessionId: string, text: string) => invoke<void>("steer_agent", { sessionId, text }),
  rewindSession: (sessionId: string) =>
    isTauriRuntime()
      ? invoke<string[]>("rewind_session", { sessionId })
      : Promise.resolve(["已模拟撤销本轮工作区修改"]),
  sessionChanges: (sessionId: string) => invoke<string[]>("session_changes", { sessionId }),
  lastRunChanges: (sessionId: string) => invoke<FileChange[]>("last_run_changes", { sessionId }),
  sideQuestion: (sessionId: string | null, question: string) => invoke<string>("side_question", { sessionId, question }),
  contextUsage: (sessionId: string | null, agent: boolean) =>
    isTauriRuntime()
      ? invoke<{
          system_tokens: number;
          conversation_tokens: number;
          tool_tokens: number;
          messages: number;
          compact_at_tokens: number;
          layer_tokens?: LayerTokens;
        }>("context_usage", { sessionId, agent })
      : Promise.resolve({
          system_tokens: agent ? 3600 : 2500,
          conversation_tokens: 1180,
          tool_tokens: 0,
          messages: 4,
          compact_at_tokens: 48000,
          layer_tokens: agent ? { system: 1800, project: 900, skills: 500, session: 400 } : undefined,
        }),
  respondAgentTool: (id: string, approve: boolean) => invoke<void>("respond_agent_tool", { id, approve }),
  /** Answers a question (`Ask`) the assistant or the agent is waiting on. */
  replyAgentQuestion: (id: string, text: string) => invoke<void>("reply_agent_question", { id, text }),
  /** Confirms or cancels a chat change, or takes back an addition; returns the updated card. */
  resolveToolCard: (sessionId: string, cardId: string, action: "confirm" | "cancel" | "undo") =>
    invoke<ToolCard>("resolve_tool_card", { sessionId, cardId, action }),
  listWorkspaceFiles: (query: string) =>
    isTauriRuntime() ? invoke<string[]>("list_workspace_files", { query }) : Promise.resolve([]),
  setThinkingLevel: (level: ThinkingLevel | null) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_thinking_level", { level })
      : Promise.resolve(patchPreviewState({ thinking_level: level })),
  setAgentEnabled: (enabled: boolean, sessionId: string | null) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_agent_enabled", { enabled, sessionId })
      : Promise.resolve(patchPreviewState({ agent_enabled: enabled })),
  addReminder: (when: string, text: string, sessionId: string | null, repeat?: ReminderRepeat | null) => {
    if (isTauriRuntime()) {
      return invoke<string>("add_reminder", { when, text, sessionId, repeat: repeat ?? null });
    }
    addPreviewReminder(text, 1800, when, repeat ?? null);
    return Promise.resolve(`已设提醒：${when} · ${text}`);
  },
  listReminders: () =>
    isTauriRuntime()
      ? invoke<ReminderItem[]>("list_reminders")
      : Promise.resolve(getPreviewReminders()),
  cancelReminders: (id: string | null) =>
    isTauriRuntime()
      ? invoke<number>("cancel_reminders", { id })
      : Promise.resolve(cancelPreviewReminder(id)),
  snoozeReminder: (id: string, minutes: number) =>
    isTauriRuntime()
      ? invoke<void>("snooze_reminder", { id, minutes })
      : Promise.resolve(void snoozePreviewReminder(id, minutes * 60)),
  updateReminder: (id: string, text: string) =>
    isTauriRuntime()
      ? invoke<void>("update_reminder", { id, text })
      : Promise.resolve(void updatePreviewReminder(id, text)),
  setReminderRepeat: (id: string, repeat: ReminderRepeat | null) =>
    isTauriRuntime()
      ? invoke<void>("set_reminder_repeat", { id, repeat })
      : Promise.resolve(void setPreviewReminderRepeat(id, repeat)),
  completeReminder: (id: string) =>
    isTauriRuntime()
      ? invoke<{ rotated: boolean; next_due_at: number | null }>("complete_reminder", { id })
      : Promise.resolve(completePreviewReminder(id)),
  listRoutines: () =>
    isTauriRuntime() ? invoke<Routine[]>("list_routines") : Promise.resolve(previewRoutines.list()),
  /** Sets up a routine, or edits the one `id` names. */
  saveRoutine: (id: string | null, fields: RoutineFields) =>
    isTauriRuntime()
      ? invoke<Routine>("save_routine", { id, fields })
      : Promise.resolve().then(() => previewRoutines.save(id, fields)),
  setRoutineEnabled: (id: string, enabled: boolean) =>
    isTauriRuntime()
      ? invoke<Routine>("set_routine_enabled", { id, enabled })
      : Promise.resolve().then(() => previewRoutines.setEnabled(id, enabled)),
  deleteRoutine: (id: string) =>
    isTauriRuntime() ? invoke<void>("delete_routine", { id }) : Promise.resolve(previewRoutines.remove(id)),
  /** Runs a routine now; its result arrives like a scheduled run's. */
  runRoutine: (id: string) =>
    isTauriRuntime() ? invoke<void>("run_routine", { id }) : Promise.resolve(previewRoutines.run(id)),
  /** A folder picked in the system dialog; `null` when cancelled. */
  pickFolder: async (title: string, defaultPath?: string): Promise<string | null> => {
    if (!isTauriRuntime()) return "D:\\Downloads";
    const picked = await openDialog({ directory: true, multiple: false, defaultPath, title });
    return typeof picked === "string" ? picked : null;
  },
  /** Minutes from a meeting transcript, kept with the made things, with extracted speakers and todos. */
  saveMeetingMinutes: (transcript: string): Promise<MeetingMinutesResult> =>
    isTauriRuntime()
      ? invoke<MeetingMinutesResult>("save_meeting_minutes", { transcript })
      : Promise.resolve({ title: "会议纪要 · 预览", speakers: ["我", "说话人 1"], todos_added: ["示例待办"] }),
  listBackups: () => (isTauriRuntime() ? invoke<Backup[]>("list_backups") : Promise.resolve([...previewBackups])),
  createBackup: async () => {
    if (isTauriRuntime()) return invoke<string>("create_backup");
    const name = `preview-${Date.now()}-manual`;
    previewBackups = [{ name, reason: "manual", created_at: Date.now() / 1000, bytes: 4_800_000 }, ...previewBackups];
    return name;
  },
  /** Restarts Glimpse with the backup put back. */
  restoreBackup: (name: string) => (isTauriRuntime() ? invoke<void>("restore_backup", { name }) : Promise.resolve()),
  deleteBackup: async (name: string) => {
    if (isTauriRuntime()) return invoke<void>("delete_backup", { name });
    previewBackups = previewBackups.filter((b) => b.name !== name);
  },
  detectHardware: (): Promise<HardwareProfile> =>
    isTauriRuntime()
      ? invoke<HardwareProfile>("detect_hardware")
      : Promise.resolve({
          total_ram_gb: 16,
          cpu_cores: 8,
          gpu_name: "Preview GPU",
          vram_gb: 8,
        }),
  listLocalModels: (): Promise<LocalModelSpec[]> =>
    isTauriRuntime() ? invoke<LocalModelSpec[]>("list_local_models") : Promise.resolve([]),
  probeLocalModelEndpoints: (): Promise<LocalEndpointProbe[]> =>
    isTauriRuntime() ? invoke<LocalEndpointProbe[]>("probe_local_model_endpoints") : Promise.resolve([]),
  nodeView: (): Promise<NodeView> =>
    isTauriRuntime()
      ? invoke<NodeView>("node_view")
      : Promise.resolve<NodeView>({
          enabled: false,
          url: "",
          has_token: false,
          token_masked: null,
          auto_sync_backup: true,
          auto_sync_routines: true,
          last_backup_synced: null,
          last_sync_at: null,
          online: false,
          error: null,
          status: null,
          tasks: [],
          backups: [],
        }),
  nodeSaveConfig: (input: SaveNodeConfigInput): Promise<NodeView> =>
    isTauriRuntime()
      ? invoke<NodeView>("node_save_config", { input })
      : Promise.resolve<NodeView>({
          enabled: input.enabled,
          url: input.url,
          has_token: Boolean(input.token),
          token_masked: input.token ? "••••" : null,
          auto_sync_backup: input.auto_sync_backup,
          auto_sync_routines: input.auto_sync_routines,
          last_backup_synced: null,
          last_sync_at: null,
          online: false,
          error: "预览模式无法连接远端节点",
          status: null,
          tasks: [],
          backups: [],
        }),
  nodeDispatchTask: (prompt: string, botId?: string | null): Promise<string> =>
    isTauriRuntime() ? invoke<string>("node_dispatch_task", { prompt, botId: botId ?? null }) : Promise.resolve("node-task-1"),
  nodeSyncResults: (): Promise<number> =>
    isTauriRuntime() ? invoke<number>("node_sync_results") : Promise.resolve(0),
  nodeSyncRoutines: (): Promise<number> =>
    isTauriRuntime() ? invoke<number>("node_sync_routines") : Promise.resolve(0),
  nodeSyncBackup: (): Promise<string> =>
    isTauriRuntime() ? invoke<string>("node_sync_backup") : Promise.resolve("preview.glimpse-bak.gz"),
  /** Opens the small window on a conversation. */
  openSessionInPanel: (sessionId: string) =>
    isTauriRuntime() ? invoke<void>("open_session_in_panel", { sessionId }) : Promise.resolve(),
  /** The conversation now open in the small window, `null` for a new one: it opens there again. */
  setActiveSession: (sessionId: string | null) =>
    isTauriRuntime() ? invoke<void>("set_active_session", { sessionId }) : Promise.resolve(),
  /** Shows the big window (Glimpse Studio), building it if needed, on `sessionId` when given. */
  openWorkspace: (sessionId?: string | null) =>
    isTauriRuntime() ? invoke<void>("open_workspace", { sessionId: sessionId ?? null }) : Promise.resolve(),
  openWorkspaceSettings: (section?: string | null) =>
    isTauriRuntime() ? invoke<void>("open_workspace_settings", { section: section ?? null }) : Promise.resolve(),
  takeWorkspaceSettings: () =>
    isTauriRuntime() ? invoke<string | null>("take_workspace_settings") : Promise.resolve<string | null>(null),
  onWorkspaceSettings: (cb: (section: string) => void): Promise<UnlistenFn> =>
    safeListen<string>("glimpse://workspace-settings", cb),
  /** The conversation handed to the big window, once. */
  takeWorkspaceSession: () =>
    isTauriRuntime() ? invoke<string | null>("take_workspace_session") : Promise.resolve(null),
  onWorkspaceSession: (cb: (sessionId: string) => void): Promise<UnlistenFn> =>
    safeListen<string>("glimpse://workspace-session", cb),
  stopSideStream: (sessionId: string) =>
    isTauriRuntime() ? invoke<void>("stop_side_stream", { sessionId }) : Promise.resolve(),
  openPanelSettings: () => (isTauriRuntime() ? invoke<void>("open_panel_settings") : Promise.resolve()),
  listProjects: () => (isTauriRuntime() ? invoke<Project[]>("list_projects") : Promise.resolve([...previewProjects])),
  saveProject: async (fields: ProjectFields): Promise<Project> => {
    if (isTauriRuntime()) return invoke<Project>("save_project", { fields });
    if (!fields.name.trim()) throw new Error("项目要有名字");
    const old = previewProjects.find((p) => p.id === fields.id);
    const saved: Project = { ...(old ?? { archived: false, created_at: Date.now() / 1000, sessions: 0 }), ...fields, id: fields.id || crypto.randomUUID(), name: fields.name.trim() };
    previewProjects = old ? previewProjects.map((p) => (p.id === saved.id ? saved : p)) : [...previewProjects, saved];
    return saved;
  },
  setProjectArchived: async (id: string, archived: boolean) => {
    if (isTauriRuntime()) return invoke<void>("set_project_archived", { id, archived });
    previewProjects = previewProjects.map((p) => (p.id === id ? { ...p, archived } : p));
  },
  deleteProject: async (id: string) => {
    if (isTauriRuntime()) return invoke<void>("delete_project", { id });
    previewProjects = previewProjects.filter((p) => p.id !== id);
  },
  /** Puts a conversation in the project named `project` (made if new); `null` takes it out. */
  assignSessionProject: (sessionId: string, project: string | null) =>
    isTauriRuntime()
      ? invoke<Project | null>("assign_session_project", { sessionId, project })
      : Promise.resolve(project ? ({ ...NEW_PREVIEW_PROJECT, id: crypto.randomUUID(), name: project } as Project) : null),
  listProjectMemories: (projectId: string) =>
    isTauriRuntime()
      ? invoke<ProjectMemory[]>("list_project_memories", { projectId })
      : Promise.resolve(previewProjectMemories.filter((m) => m.project_id === projectId)),
  addProjectMemory: async (projectId: string, content: string) => {
    if (isTauriRuntime()) return invoke<void>("add_project_memory", { projectId, content });
    previewProjectMemories = [{ id: crypto.randomUUID(), project_id: projectId, content: content.trim(), created_at: Date.now() / 1000 }, ...previewProjectMemories];
  },
  forgetProjectMemory: async (id: string) => {
    if (isTauriRuntime()) return invoke<void>("forget_project_memory", { id });
    previewProjectMemories = previewProjectMemories.filter((m) => m.id !== id);
  },
  listBots: () => (isTauriRuntime() ? invoke<Bot[]>("list_bots") : Promise.resolve([...previewBots])),
  saveBot: async (bot: Bot): Promise<Bot> => {
    if (isTauriRuntime()) return invoke<Bot>("save_bot", { bot });
    const handle = bot.handle.trim().replace(/^@/, "");
    if (!handle) throw new Error("称呼不能为空");
    const saved = { ...bot, handle, id: bot.id || crypto.randomUUID() };
    previewBots = previewBots.some((b) => b.id === saved.id) ? previewBots.map((b) => (b.id === saved.id ? saved : b)) : [...previewBots, saved];
    return saved;
  },
  deleteBot: async (id: string) => {
    if (isTauriRuntime()) return invoke<void>("delete_bot", { id });
    previewBots = previewBots.filter((b) => b.id !== id);
  },
  /** Each colleague's own conversation. */
  listBotThreads: () =>
    isTauriRuntime()
      ? invoke<BotThread[]>("list_bot_threads")
      : Promise.resolve<BotThread[]>([
          {
            bot_id: "b1",
            session_id: "s-bot-lead",
            updated_at: Math.floor(Date.now() / 1000) - 600,
            last_role: "assistant",
            last_text: "三件事已经拆好：先让 @Scout 查资料，再交给 @Builder 改代码。",
          },
        ]),
  /** Opens a web address in the big window's built-in browser. */
  browserOpen: (url: string) =>
    isTauriRuntime() ? invoke<void>("browser_open", { url }) : Promise.resolve(void window.open(url, "_blank", "noopener")),
  /** Where the browser's page area is in the big window; `visible: false` hides the page. */
  browserBounds: (x: number, y: number, width: number, height: number, visible: boolean) =>
    isTauriRuntime() ? invoke<void>("browser_bounds", { x, y, width, height, visible }) : Promise.resolve(),
  browserNavigate: (action: "back" | "forward" | "reload") =>
    isTauriRuntime() ? invoke<void>("browser_navigate", { action }) : Promise.resolve(),
  browserState: () =>
    isTauriRuntime()
      ? invoke<BrowserState>("browser_state")
      : Promise.resolve<BrowserState>({
          url: "",
          title: "",
          loading: false,
          open: false,
          agent: false,
          paused: false,
          active_tab: null,
          agent_tab: null,
          tabs: [],
          last_download: null,
        }),
  /** The panel with the pages was opened or closed; pages show only while it is open. */
  browserPanel: (open: boolean) => (isTauriRuntime() ? invoke<void>("browser_panel", { open }) : Promise.resolve()),
  /** The user takes the page over (`true`) or hands it back to the agent. */
  browserTakeover: (paused: boolean) => (isTauriRuntime() ? invoke<void>("browser_takeover", { paused }) : Promise.resolve()),
  browserNewTab: (url?: string | null) =>
    isTauriRuntime() ? invoke<string>("browser_new_tab", { url: url ?? null }) : Promise.resolve("t1"),
  browserSwitchTab: (id: string) =>
    isTauriRuntime() ? invoke<void>("browser_switch_tab", { id }) : Promise.resolve(),
  browserCloseTab: (id: string) =>
    isTauriRuntime() ? invoke<void>("browser_close_tab", { id }) : Promise.resolve(),
  browserExtract: () =>
    isTauriRuntime()
      ? invoke<BrowserPageClip>("browser_extract")
      : Promise.resolve<BrowserPageClip>({ url: "", title: "", text: "", selection: "" }),
  browserClipKnowledge: (selectionOnly = false) =>
    isTauriRuntime() ? invoke<string>("browser_clip_knowledge", { selectionOnly }) : Promise.resolve("web-clip.md"),
  browserClipNote: (selectionOnly = false) =>
    isTauriRuntime() ? invoke<string>("browser_clip_note", { selectionOnly }) : Promise.resolve("网页剪藏（预览）"),
  browserSetContext: (sessionId: string | null) =>
    isTauriRuntime() ? invoke<void>("browser_set_context", { sessionId }) : Promise.resolve(),
  browserOpenExternal: (url: string) =>
    isTauriRuntime() ? invoke<void>("browser_open_external", { url }) : Promise.resolve(void window.open(url, "_blank", "noopener")),
  onBrowser: (cb: (state: BrowserState) => void): Promise<UnlistenFn> => safeListen<BrowserState>("glimpse://browser", cb),
  /** You opened a web address, here or in another window. */
  onBrowserShow: (cb: () => void): Promise<UnlistenFn> => safeListen("glimpse://browser-show", cb),
  /** Starts an Agent Team on `goal`; returns the team's id. */
  startTeam: (goal: string, memberIds: string[], projectId?: string | null) =>
    isTauriRuntime()
      ? invoke<string>("start_team", { goal, memberIds, projectId: projectId ?? null })
      : Promise.resolve(previewBoard.team.id),
  stopTeam: (id: string) => (isTauriRuntime() ? invoke<void>("stop_team", { id }) : Promise.resolve()),
  /** Deletes a team; a group goes with everything said in it. */
  deleteTeam: (id: string) => (isTauriRuntime() ? invoke<void>("delete_team", { id }) : Promise.resolve()),
  /** Opens a group with the first thing said in it; returns its id. */
  openGroup: (text: string, memberIds: string[], projectId?: string | null) =>
    isTauriRuntime()
      ? invoke<string>("open_group", { text, memberIds, projectId: projectId ?? null })
      : Promise.resolve(previewGroup.team.id),
  /** Says something in a group, or to the bots `to` there alone. */
  sayInGroup: async (id: string, text: string, to: string[]): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("say_in_group", { id, text, to });
    previewGroup = { ...previewGroup, messages: [...previewGroup.messages, previewSaid(crypto.randomUUID(), "user", text, 0, to.length > 0 ? to.join(",") : null)] };
  },
  changeGroup: async (id: string, name: string, memberIds: string[]): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("change_group", { id, name, memberIds });
    previewGroup = { ...previewGroup, team: { ...previewGroup.team, goal: name, members: memberIds } };
  },
  steerTeam: (id: string, content: string, recipient?: string | null) =>
    isTauriRuntime()
      ? invoke<string>("steer_team", { id, content, recipient: recipient ?? null })
      : Promise.resolve("已传达给团队"),
  retryTeamTask: (teamId: string, taskId: string, assignee?: string | null) =>
    isTauriRuntime()
      ? invoke<void>("retry_team_task", { teamId, taskId, assignee: assignee === undefined ? null : assignee })
      : Promise.resolve(),
  saveTeamArtifact: (id: string) =>
    isTauriRuntime() ? invoke<string>("save_team_artifact", { id }) : Promise.resolve("art-team"),
  exportTemplatePack: async (opts: { skills?: boolean; bots: boolean; projects: boolean; routines: boolean }): Promise<string | null> => {
    const json = isTauriRuntime()
      ? await invoke<string>("export_template_pack", {
          includeSkills: opts.skills ?? true,
          includeBots: opts.bots,
          includeProjects: opts.projects,
          includeRoutines: opts.routines,
        })
      : JSON.stringify({ kind: "glimpse-template-pack", version: 2, skills: [], bots: [], projects: [], routines: [] }, null, 2);
    if (!isTauriRuntime()) return "glimpse-templates.json";
    const targetPath = await saveDialog({
      defaultPath: "glimpse-templates.json",
      filters: [{ name: "Glimpse 模板包", extensions: ["json"] }],
    });
    if (!targetPath) return null;
    await invoke<void>("save_markdown_export", { path: targetPath, content: json });
    return targetPath;
  },
  importTemplatePack: async (): Promise<TemplateImportReport | null> => {
    if (!isTauriRuntime()) {
      return {
        skills_imported: 1,
        skills_skipped: 4,
        bots_imported: 1,
        bots_skipped: 4,
        projects_imported: 1,
        projects_skipped: 0,
        routines_imported: 1,
        routines_skipped: 0,
      };
    }
    const picked = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: "Glimpse 模板包", extensions: ["json"] }],
    });
    const path = typeof picked === "string" ? picked : null;
    if (!path) return null;
    return invoke<TemplateImportReport>("import_template_pack", { path });
  },
  listTeams: () => (isTauriRuntime() ? invoke<Team[]>("list_teams") : Promise.resolve([previewGroup.team, previewBoard.team])),
  teamBoard: (id: string) => (isTauriRuntime() ? invoke<TeamBoard>("team_board", { id }) : Promise.resolve(id === previewGroup.team.id ? previewGroup : previewBoard)),
  onTeamUpdated: (cb: (teamId: string) => void): Promise<UnlistenFn> => safeListen<string>("glimpse://team", cb),
  /** Gives a colleague work in its own conversation; returns that conversation. */
  sendToBot: (botId: string, text: string) =>
    isTauriRuntime() ? invoke<string>("send_to_bot", { botId, text }) : Promise.resolve("s-bot-" + botId),
  /** Changes waiting for the user across conversations, newest first. */
  listPendingCards: () => (isTauriRuntime() ? invoke<PendingCard[]>("list_pending_cards") : Promise.resolve([] as PendingCard[])),
  activityPulse: (from: number, to: number) =>
    isTauriRuntime()
      ? invoke<ActivityPulse>("activity_pulse", { from, to })
      : Promise.resolve<ActivityPulse>({
          active_secs: 19_380,
          apps: [
            { app: "Code.exe", secs: 9_840 },
            { app: "chrome.exe", secs: 5_220 },
            { app: "WeChat.exe", secs: 2_460 },
            { app: "WindowsTerminal.exe", secs: 1_860 },
          ],
          first: Math.floor(Date.now() / 1000) - 8 * 3600,
          last: Math.floor(Date.now() / 1000) - 120,
        }),
  scanDecisions: (limit: number) =>
    isTauriRuntime()
      ? invoke<ScanDecision[]>("scan_decisions", { limit })
      : Promise.resolve<ScanDecision[]>([
          { ts: Math.floor(Date.now() / 1000) - 300, app: "Code.exe", title: "state_machine.rs", decision: "tip", note: "第 812 行少了一个右括号" },
          { ts: Math.floor(Date.now() / 1000) - 600, app: "Code.exe", title: "config.rs", decision: "aside", note: "有个更短的写法" },
          { ts: Math.floor(Date.now() / 1000) - 900, app: "chrome.exe", title: "新闻", decision: "silent", note: null },
          { ts: Math.floor(Date.now() / 1000) - 1500, app: "Code.exe", title: "main.rs", decision: "held", note: "只是复述了画面：正在编辑 main.rs" },
        ]),
  listArtifacts: () => (isTauriRuntime() ? invoke<Artifact[]>("list_artifacts") : Promise.resolve(previewArtifacts.list())),
  saveArtifact: (id: string, title: string, body: string) =>
    isTauriRuntime()
      ? invoke<void>("save_artifact", { id, title, body })
      : Promise.resolve().then(() => previewArtifacts.save(id, title, body)),
  deleteArtifact: (id: string) =>
    isTauriRuntime() ? invoke<void>("delete_artifact", { id }) : Promise.resolve(previewArtifacts.remove(id)),
  /** Saves a piece as a Markdown file the user picks; the path, or `null` when cancelled. */
  exportArtifact: async (title: string, body: string): Promise<string | null> => {
    const name = `${title.replace(/[\\/:*?"<>|]/g, " ").trim() || "成品"}.md`;
    if (!isTauriRuntime()) return name;
    const targetPath = await saveDialog({ defaultPath: name, filters: [{ name: "Markdown", extensions: ["md"] }] });
    if (!targetPath) return null;
    await invoke<void>("save_markdown_export", { path: targetPath, content: `# ${title}\n\n${body}\n` });
    return targetPath;
  },
  onReminder: (cb: (text: string) => void) =>
    safeListen<{ text: string }>("glimpse://reminder", (p) => cb(p.text)),
  onReminderSet: (cb: (sessionId: string, text: string) => void) =>
    safeListen<{ session_id: string; text: string }>("glimpse://reminder-set", (p) => cb(p.session_id, p.text)),
  todayBrief: (force: boolean) =>
    isTauriRuntime() ? invoke<TodayBrief>("today_brief", { force }) : Promise.resolve(PREVIEW_TODAY),
  todayInsight: (force: boolean) =>
    isTauriRuntime()
      ? invoke<TodayInsight>("today_insight", { force })
      : Promise.resolve(PREVIEW_TODAY.insight!),
  todayShouldOpen: () =>
    isTauriRuntime() ? invoke<boolean>("today_should_open") : Promise.resolve(false),
  todaySettings: () =>
    isTauriRuntime()
      ? invoke<{ location: Place | null; today_on_open: boolean }>("today_settings")
      : Promise.resolve({ location: null, today_on_open: false }),
  setTodayLocation: (place: Place | null) =>
    isTauriRuntime() ? invoke<void>("set_today_location", { place }) : Promise.resolve(),
  setTodayOnOpen: (enabled: boolean) =>
    isTauriRuntime() ? invoke<void>("set_today_on_open", { enabled }) : Promise.resolve(),
  searchPlaces: (query: string) =>
    isTauriRuntime() ? invoke<Place[]>("search_places", { query }) : Promise.resolve([]),
  detectPlace: () =>
    isTauriRuntime()
      ? invoke<PlaceInfo>("detect_place")
      : Promise.resolve<PlaceInfo>({ name: "杭州", region: "浙江 · 中国", lat: 30.25, lon: 120.17, auto: true }),
  checkUpdate: () =>
    isTauriRuntime()
      ? invoke<UpdateCheckInfo>("check_update")
      : Promise.resolve(getPreviewUpdate()),
  listUpdateReleases: () =>
    isTauriRuntime()
      ? invoke<ReleaseItem[]>("list_update_releases")
      : Promise.resolve<ReleaseItem[]>([]),
  installUpdate: (url: string) =>
    isTauriRuntime() ? invoke<void>("install_update", { url }) : Promise.resolve(),
  detailAnswer: (sessionId: string) => invoke<string>("detail_answer", { sessionId }),
  sessionAgent: (sessionId: string) =>
    isTauriRuntime() ? invoke<boolean>("session_agent", { sessionId }) : Promise.resolve(false),
  getSessionMessages: (sessionId: string) =>
    isTauriRuntime()
      ? invoke<MessageItem[]>("get_session_messages_cmd", { sessionId })
      : Promise.resolve(getPreviewSessionMessages(sessionId)),
  truncateSessionFrom: (sessionId: string, keepCount: number) =>
    isTauriRuntime()
      ? invoke<void>("truncate_session_messages_cmd", { sessionId, keepCount })
      : Promise.resolve(truncatePreviewSessionFrom(sessionId, keepCount)),
  setFocusTimer: (minutes: number | null, label?: string) =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_focus_timer", { minutes, label: label ?? null })
      : Promise.resolve(setPreviewFocus(minutes, label)),
  saveMarkdownExport: async (defaultName: string, content: string): Promise<string | null> => {
    if (!isTauriRuntime()) {
      try {
        const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = defaultName;
        a.click();
        URL.revokeObjectURL(url);
      } catch {
        // ignore download block in restricted headless browsers
      }
      return defaultName;
    }
    const targetPath = await saveDialog({
      defaultPath: defaultName,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (!targetPath) return null;
    await invoke<void>("save_markdown_export", { path: targetPath, content });
    return targetPath;
  },

  getConfig: () =>
    isTauriRuntime() ? invoke<ConfigView>("get_config") : Promise.resolve(getPreviewConfig()),

  ledgerStatistics: (query: LedgerQuery) =>
    isTauriRuntime()
      ? invoke<LedgerStatistics>("ledger_query_statistics", { query })
      : Promise.resolve(previewLedger(query)),
  ledgerHeatmap: (days = 30) =>
    isTauriRuntime()
      ? invoke<LedgerHeatmap>("ledger_query_heatmap", { days })
      : Promise.resolve(previewHeatmap(days)),
  ledgerWeekdayHeatmap: (from: number, to: number, source?: string | null) =>
    isTauriRuntime()
      ? invoke<LedgerWeekdayHeatmap>("ledger_weekday_heatmap", { from, to, source: source ?? null })
      : Promise.resolve(previewWeekdayHeatmap(from, to, source)),
  ledgerSessionList: (limit = 100, search?: string, source?: string | null) =>
    isTauriRuntime()
      ? invoke<LedgerSessionSummary[]>("ledger_session_list", { limit, search: search || null, source: source ?? null })
      : Promise.resolve(previewSessionUsage(search, source)),
  ledgerSessionDetail: (sessionId: string) =>
    isTauriRuntime()
      ? invoke<LedgerSessionDetail>("ledger_session_detail", { sessionId })
      : Promise.resolve(previewSessionDetail(sessionId)),
  getRecentScreenScans: (limit = 20, sinceTs?: number | null, appFilter?: string | null) =>
    isTauriRuntime()
      ? invoke<ScreenScanSummary[]>("get_recent_screen_scans", { limit, sinceTs: sinceTs ?? null, appFilter: appFilter ?? null })
      : Promise.resolve<ScreenScanSummary[]>([]),
  ledgerRecentTokens: () => (isTauriRuntime() ? invoke<number>("ledger_recent_tokens") : Promise.resolve(42_000)),
  /** Saves the calls of the last 31 days as CSV; null when the user cancels. */
  exportLedgerCsv: async (): Promise<string | null> => {
    if (!isTauriRuntime()) return "glimpse-usage.csv";
    const content = await invoke<string>("ledger_export");
    const targetPath = await saveDialog({ defaultPath: "glimpse-usage.csv", filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (!targetPath) return null;
    await invoke<void>("save_markdown_export", { path: targetPath, content });
    return targetPath;
  },
  listPricing: () => (isTauriRuntime() ? invoke<ModelPricing[]>("pricing_list") : Promise.resolve([...previewPricing])),
  builtinPricing: () =>
    isTauriRuntime()
      ? invoke<ModelPricing[]>("pricing_builtin")
      : Promise.resolve<ModelPricing[]>([
          { model: "deepseek-flash", input_micros: 300_000, cache_write_micros: 0, cache_read_micros: 6_000, output_micros: 1_200_000 },
          { model: "swe-2-flash*", input_micros: 100_000, cache_write_micros: 125_000, cache_read_micros: 10_000, output_micros: 500_000 },
        ]),
  upsertPricing: async (pricing: ModelPricing) => {
    if (isTauriRuntime()) return invoke<void>("pricing_upsert", { pricing });
    previewPricing = [...previewPricing.filter((p) => p.model !== pricing.model), pricing].sort((a, b) => a.model.localeCompare(b.model));
  },
  deletePricing: async (model: string) => {
    if (isTauriRuntime()) return invoke<void>("pricing_delete", { model });
    previewPricing = previewPricing.filter((p) => p.model !== model);
  },
  listModelProfiles: () =>
    isTauriRuntime() ? invoke<ModelProfileView[]>("list_model_profiles") : Promise.resolve([...previewProfiles]),
  saveModelProfile: (name: string) =>
    isTauriRuntime()
      ? invoke<ModelProfileView[]>("save_model_profile", { name })
      : Promise.resolve(savePreviewProfile(name)),
  switchModelProfile: (id: string) =>
    isTauriRuntime()
      ? invoke<ModelProfileView[]>("switch_model_profile", { id })
      : Promise.resolve((previewProfiles = previewProfiles.map((p) => ({ ...p, active: p.id === id })))),
  setBackupProfile: (id: string | null) =>
    isTauriRuntime()
      ? invoke<ModelProfileView[]>("set_backup_profile", { id })
      : Promise.resolve((previewProfiles = previewProfiles.map((p) => ({ ...p, backup: p.id === id })))),
  deleteModelProfile: (id: string) =>
    isTauriRuntime()
      ? invoke<ModelProfileView[]>("delete_model_profile", { id })
      : Promise.resolve((previewProfiles = previewProfiles.filter((p) => p.id !== id))),
  saveConfig: (input: SaveConfigInput) =>
    isTauriRuntime() ? invoke<ConfigView>("save_config", { input }) : Promise.resolve(savePreviewConfig(input)),

  listSessions: (sceneTag?: string, query?: string, origin?: SessionOrigin) =>
    isTauriRuntime()
      ? invoke<SessionItem[]>("list_sessions_cmd", {
          sceneTag: sceneTag ?? null,
          query: query ?? null,
          origin: origin ?? null,
        })
      : Promise.resolve(listPreviewSessions(sceneTag, query, origin)),
  toggleSessionPin: (id: string) =>
    isTauriRuntime()
      ? invoke<boolean>("toggle_session_pin_cmd", { id })
      : Promise.resolve(togglePreviewSessionPin(id)),
  deleteSession: (id: string) =>
    isTauriRuntime()
      ? invoke<void>("delete_session_cmd", { id })
      : Promise.resolve(deletePreviewSession(id)),
  renameSession: (id: string, title: string) =>
    isTauriRuntime()
      ? invoke<void>("rename_session_cmd", { id, title })
      : Promise.resolve(renamePreviewSession(id, title)),

  listMemories: (category?: string) =>
    isTauriRuntime()
      ? invoke<MemoryItem[]>("list_memories_cmd", { category: category ?? null })
      : Promise.resolve(listPreviewMemories(category)),
  upsertMemory: (input: { id?: string; category: string; scene: string; content: string }) =>
    isTauriRuntime()
      ? invoke<MemoryItem>("upsert_memory_cmd", {
          input: {
            id: input.id ?? null,
            category: input.category,
            scene: input.scene,
            content: input.content,
          },
        })
      : Promise.resolve(upsertPreviewMemory(input)),
  deleteMemory: (id: string) =>
    isTauriRuntime()
      ? invoke<void>("delete_memory_cmd", { id })
      : Promise.resolve(deletePreviewMemory(id)),
  getTodayUsage: () =>
    isTauriRuntime()
      ? invoke<UsageSummary>("get_today_usage_cmd")
      : Promise.resolve({
          date: new Date().toISOString().slice(0, 10),
          input_tokens: 12400,
          output_tokens: 3180,
          total_tokens: 15580,
          vision_calls: 2,
          cached_tokens: 8600,
        }),

  respondApproval: (id: string, approve: boolean) =>
    isTauriRuntime() ? invoke<string>("respond_approval", { id, approve }) : Promise.resolve(""),
  previewApprovalProposal: () =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("preview_approval_proposal")
      : Promise.resolve(getPreviewState()),
  dispatchAsyncDeepTask: (prompt: string, attachScreen: boolean) =>
    isTauriRuntime()
      ? invoke<string>("dispatch_async_deep_task", { prompt, attachScreen })
      : Promise.resolve("mock-deep-1"),
  submitNegativeFeedback: (scene: string, sourceApp: string, summary: string) =>
    isTauriRuntime()
      ? invoke<void>("submit_negative_feedback", { scene, sourceApp, summary })
      : Promise.resolve(),

  onState: (cb: (state: StateSnapshot) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? safeListen<StateSnapshot>("glimpse://state", cb)
      : Promise.resolve(onPreviewStateChange(cb)),
  onAltPassthrough: (cb: (active: boolean) => void): Promise<UnlistenFn> =>
    safeListen<boolean>("glimpse://alt-passthrough", cb),
  onPanelTab: (cb: (tab: PanelTab) => void): Promise<UnlistenFn> =>
    safeListen<PanelTab>("glimpse://panel-tab", cb),
  onPanelAnim: (cb: (kind: string) => void): Promise<UnlistenFn> =>
    safeListen<string>("glimpse://panel-anim", cb),
  onChatStream: (cb: (ev: ChatStreamEvent) => void): Promise<UnlistenFn> =>
    safeListen<ChatStreamEvent>("glimpse://chat-stream", cb),
  onChatWeb: (cb: (ev: ChatWebEvent) => void): Promise<UnlistenFn> =>
    safeListen<ChatWebEvent>("glimpse://chat-web", cb),
  onChatTool: (cb: (ev: ChatToolEvent) => void): Promise<UnlistenFn> =>
    safeListen<ChatToolEvent>("glimpse://chat-tool", cb),
  /** A long chat was folded into a summary before the new message was answered. */
  onChatCompacted: (cb: (ev: { session_id: string; summary: string }) => void): Promise<UnlistenFn> =>
    safeListen<{ session_id: string; summary: string }>("glimpse://chat-compacted", cb),
  /** Files dragged over this window (registered natively in win/drop_target.rs). */
  onFileDrag: (cb: (ev: { kind: "enter" | "leave" | "drop"; paths: string[] }) => void): Promise<UnlistenFn> =>
    safeListen<{ kind: "enter" | "leave" | "drop"; paths: string[] }>("glimpse://file-drag", cb),
  compactSession: (sessionId: string) => invoke<string>("compact_session", { sessionId }),
  exportSession: (sessionId: string) => invoke<string>("export_session", { sessionId }),
  onAgentEvent: (cb: (ev: AgentEvent) => void): Promise<UnlistenFn> =>
    safeListen<AgentEvent>("glimpse://agent", cb),
  onAgentRequest: (cb: (req: AgentRequest) => void): Promise<UnlistenFn> =>
    safeListen<AgentRequest>("glimpse://agent-request", cb),
  onOpenSession: (cb: (sessionId: string) => void): Promise<UnlistenFn> =>
    safeListen<string>("glimpse://open-session", cb),
  onSessionUpdated: (cb: (sessionId: string) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? listenEnvelope<string>("glimpse://session-updated", cb) : Promise.resolve(() => {}),
  onSessionsDeleted: (cb: (sessionIds: string[]) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? listenEnvelope<string[]>("glimpse://session-deleted", cb) : Promise.resolve(() => {}),
  onScanError: (cb: (err: string) => void): Promise<UnlistenFn> =>
    safeListen<string>("glimpse://scan-error", cb),
  onCaptureAttached: (cb: (ev: CaptureAttachedEvent) => void): Promise<UnlistenFn> =>
    safeListen<CaptureAttachedEvent>("glimpse://capture-attached", cb),

  // 随手记 & 生活助手
  getLifeOverview: (): Promise<LifeOverview> =>
    isTauriRuntime() ? invoke<LifeOverview>("get_life_overview") : Promise.resolve(previewLifeOps.getOverview()),
  addLifeNote: (content: string): Promise<LifeNote> =>
    isTauriRuntime() ? invoke<LifeNote>("add_life_note", { content }) : Promise.resolve(previewLifeOps.addNote(content)),
  toggleLifeNote: (id: string): Promise<LifeNote[]> =>
    isTauriRuntime() ? invoke<LifeNote[]>("toggle_life_note", { id }) : Promise.resolve(previewLifeOps.toggleNote(id)),
  clearDoneLifeNotes: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("clear_done_life_notes") : Promise.resolve(previewLifeOps.clearDoneNotes()),
  deleteLifeNote: (id: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("delete_life_note", { id }) : Promise.resolve(previewLifeOps.deleteNote(id)),
  updateLifeNote: (id: string, content: string): Promise<LifeNote[]> =>
    isTauriRuntime()
      ? invoke<LifeNote[]>("update_life_note", { id, content })
      : Promise.resolve(previewLifeOps.updateNote(id, content)),
  /** `due`: `YYYY-MM-DD`, optionally with ` HH:MM`; empty clears it. `list`: empty for the default list. */
  updateLifeTodo: (id: string, due: string, priority: number, list: string): Promise<LifeNote[]> =>
    isTauriRuntime()
      ? invoke<LifeNote[]>("update_life_todo", { id, due, priority, list })
      : Promise.resolve(previewLifeOps.updateTodo(id, due, priority, list)),
  convertNoteToReminder: async (id: string, text: string): Promise<string> => {
    const slot = smartReminderSlot();
    if (isTauriRuntime()) {
      return invoke<string>("convert_note_to_reminder", { id, when: slot.when, text, label: slot.label });
    }
    return previewLifeOps.markNoteReminder(id);
  },
  addHabit: (title: string): Promise<HabitItem> =>
    isTauriRuntime() ? invoke<HabitItem>("add_habit", { title }) : Promise.resolve(previewLifeOps.addHabit(title)),
  toggleHabit: (id: string): Promise<HabitItem[]> =>
    isTauriRuntime() ? invoke<HabitItem[]>("toggle_habit", { id }) : Promise.resolve(previewLifeOps.toggleHabit(id)),
  deleteHabit: (id: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("delete_habit", { id }) : Promise.resolve(previewLifeOps.deleteHabit(id)),
  updateHabit: (id: string, title: string): Promise<HabitItem[]> =>
    isTauriRuntime()
      ? invoke<HabitItem[]>("update_habit", { id, title })
      : Promise.resolve(previewLifeOps.updateHabit(id, title)),
  addCountdown: (title: string, targetDate: string): Promise<CountdownItem> =>
    isTauriRuntime()
      ? invoke<CountdownItem>("add_countdown", { title, targetDate })
      : Promise.resolve(previewLifeOps.addCountdown(title, targetDate)),
  deleteCountdown: (id: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("delete_countdown", { id }) : Promise.resolve(previewLifeOps.deleteCountdown(id)),
  updateCountdown: (id: string, title: string, targetDate: string): Promise<CountdownItem[]> =>
    isTauriRuntime()
      ? invoke<CountdownItem[]>("update_countdown", { id, title, targetDate })
      : Promise.resolve(previewLifeOps.updateCountdown(id, title, targetDate)),
  rollCountdownNextMonth: (id: string): Promise<CountdownItem[]> =>
    isTauriRuntime()
      ? invoke<CountdownItem[]>("roll_countdown_next_month", { id })
      : Promise.resolve(previewLifeOps.rollCountdownNextMonth(id)),
  generateEveningSummary: (): Promise<EveningSummary> =>
    isTauriRuntime()
      ? invoke<EveningSummary>("generate_evening_summary")
      : Promise.resolve(previewLifeOps.generateSummary()),
  dismissAutoCare: (id: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("dismiss_auto_care", { id }) : Promise.resolve(previewLifeOps.dismissAutoCare(id)),
  onLifeUpdated: (cb: () => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? listenEnvelope<null>("glimpse://life-updated", () => cb()) : Promise.resolve(onPreviewLifeChange(cb)),
  onTodayUpdated: (cb: (brief: TodayBrief) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<TodayBrief>("glimpse://today-updated", cb) : Promise.resolve(() => {}),
  onUpdateAvailable: (cb: (info: UpdateCheckInfo) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<UpdateCheckInfo>("glimpse://update-available", cb) : Promise.resolve(() => {}),

  getVoiceStatus: (): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("get_voice_status");
    const v = getVoiceState();
    const trimmed = v.modelDir.trim().replace(/[\\/]+$/, "") || "D:\\GlimpseModels";
    const phrases = v.wakePhrases
      .split(/[,，;；、\n]/)
      .map((s) => s.trim())
      .filter((s) => s.length >= 2);
    return Promise.resolve({
      config: {
        ...previewVoice,
        wake_enabled: v.wakeEnabled,
        wake_phrases: v.wakePhrases,
        sensitivity: v.sensitivity,
        ptt_enabled: v.pttEnabled,
        ptt_hotkey: v.pttHotkey,
        asr_idle_unload: v.asrIdleUnload,
        auto_pause_in_meeting: v.autoPauseInMeeting,
        voice_safe_guard: v.voiceSafeGuard,
        model_dir: v.modelDir,
        active_kws_id: v.activeKwsId,
        active_asr_id: v.activeAsrId,
        speak_replies: previewVoice.speak_replies ?? true,
        tts_voice: previewTtsVoice,
        active_tts_id: previewActiveTtsId,
      },
      catalog: PREVIEW_VOICE_CATALOG,
      installed_ids: v.installedIds,
      outdated_ids: [],
      vad_ready: true,
      runtime_ready: true,
      free_mb: getDriveFreeMb(v.modelDir),
      temp_dir: `${trimmed}\\.downloads`,
      meeting_paused: v.meetingPausedSim,
      kws_running: v.wakeEnabled && !v.meetingPausedSim,
      kws_status: v.meetingPausedSim
        ? "会议中已自动暂停"
        : v.wakeEnabled
          ? `在听 · ${phrases.join("、") || "嗨闪念"}`
          : "未开启",
      active_downloads: { ...previewDownloads },
    });
  },
  saveVoiceConfig: (voice: VoiceConfigPayload): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("save_voice_config", { voice });
    previewVoice = voice;
    if (voice.tts_voice) previewTtsVoice = voice.tts_voice;
    if (voice.active_tts_id) previewActiveTtsId = voice.active_tts_id;
    patchVoiceState({
      wakeEnabled: voice.wake_enabled,
      wakePhrases: voice.wake_phrases,
      sensitivity: voice.sensitivity as "strict" | "balanced" | "sensitive",
      pttEnabled: voice.ptt_enabled,
      pttHotkey: voice.ptt_hotkey as "Alt+V" | "RightAlt" | "Mouse4",
      asrIdleUnload: voice.asr_idle_unload,
      autoPauseInMeeting: voice.auto_pause_in_meeting,
      voiceSafeGuard: voice.voice_safe_guard,
      modelDir: voice.model_dir,
      activeKwsId: voice.active_kws_id,
      activeAsrId: voice.active_asr_id,
    });
    return api.getVoiceStatus();
  },
  downloadVoiceModel: (modelId: string): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("download_voice_model", { modelId });
    const entry = PREVIEW_VOICE_CATALOG.find((m) => m.id === modelId);
    const totalBytes = Math.round((entry?.size_mb ?? 100) * 1024 * 1024);
    if (previewDownloads[modelId] === undefined) {
      previewDownloads[modelId] = 0;
      const steps = [24, 52, 78, 96];
      steps.forEach((pct, idx) => {
        window.setTimeout(() => {
          previewDownloads[modelId] = pct;
          emitPreviewDownload({
            model_id: modelId,
            pct,
            downloaded_bytes: Math.round((totalBytes * pct) / 100),
            total_bytes: totalBytes,
            done: false,
            error: null,
          });
        }, (idx + 1) * 180);
      });
      window.setTimeout(() => {
        delete previewDownloads[modelId];
        const cur = getVoiceState();
        if (!cur.installedIds.includes(modelId)) {
          patchVoiceState({ installedIds: [...cur.installedIds, modelId] });
        }
        emitPreviewDownload({
          model_id: modelId,
          pct: 100,
          downloaded_bytes: totalBytes,
          total_bytes: totalBytes,
          done: true,
          error: null,
        });
      }, 920);
    }
    return api.getVoiceStatus();
  },
  uninstallVoiceModel: (modelId: string): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("uninstall_voice_model", { modelId });
    const cur = getVoiceState();
    patchVoiceState({ installedIds: cur.installedIds.filter((id) => id !== modelId) });
    return api.getVoiceStatus();
  },
  migrateVoiceModels: (targetDir: string): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("migrate_voice_models", { targetDir });
    patchVoiceState({ modelDir: targetDir });
    return api.getVoiceStatus();
  },
  openVoiceModelDir: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("open_voice_model_dir") : Promise.resolve(),
  voiceStart: (target: "assistant" | "dictation"): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("voice_start", { target });
    emitPreviewVoice({ phase: "listening", target, text: "", level: 0.25, hold: false });
    window.setTimeout(() => {
      emitPreviewVoice({
        phase: "listening",
        target,
        text: target === "dictation" ? "帮我把这段改成 Rust 异步实现" : "帮我看看今天还有什么提醒",
        level: 0.42,
        hold: false,
      });
    }, 320);
    window.setTimeout(() => {
      emitPreviewVoice({ phase: "thinking", target, text: "", level: 0, hold: false });
    }, 820);
    window.setTimeout(() => {
      emitPreviewVoice({
        phase: "final",
        target,
        text: target === "dictation" ? "帮我把这段改成 Rust 异步实现。" : "帮我看看今天还有什么提醒？",
        level: 0,
        deliver: target === "assistant" ? "panel" : undefined,
        hold: false,
      });
    }, 1180);
    return Promise.resolve();
  },
  voiceFinish: (): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("voice_finish");
    emitPreviewVoice({ phase: "idle", target: "assistant", text: "", level: 0, hold: false });
    return Promise.resolve();
  },
  voiceCancel: (): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("voice_cancel");
    emitPreviewVoice({ phase: "idle", target: "assistant", text: "", level: 0, hold: false });
    return Promise.resolve();
  },
  voiceSpeak: (text: string): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("voice_speak", { text });
    previewSpeaking = true;
    window.setTimeout(() => {
      previewSpeaking = false;
    }, 1600);
    return Promise.resolve();
  },
  voicePreviewTts: (text: string): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("voice_preview_tts", { text });
    previewSpeaking = true;
    window.setTimeout(() => {
      previewSpeaking = false;
    }, 1600);
    return Promise.resolve();
  },
  voiceIsSpeaking: (): Promise<boolean> =>
    isTauriRuntime() ? invoke<boolean>("voice_is_speaking") : Promise.resolve(previewSpeaking),
  voiceStopSpeaking: (): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("voice_stop_speaking");
    previewSpeaking = false;
    return Promise.resolve();
  },
  onVoice: (cb: (ev: VoiceEvent) => void): Promise<UnlistenFn> => {
    if (isTauriRuntime()) return safeListen<VoiceEvent>("glimpse://voice", cb);
    previewVoiceListeners.add(cb);
    return Promise.resolve(() => previewVoiceListeners.delete(cb));
  },
  onVoiceBrief: (cb: (ev: VoiceBriefEvent) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<VoiceBriefEvent>("glimpse://voice-brief", cb) : Promise.resolve(() => {}),
  voiceEndVisual: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_end_visual") : Promise.resolve(),
  onVoiceDownload: (cb: (ev: VoiceDownloadEvent) => void): Promise<UnlistenFn> => {
    if (isTauriRuntime()) return safeListen<VoiceDownloadEvent>("glimpse://voice-download", cb);
    previewDownloadListeners.add(cb);
    return Promise.resolve(() => previewDownloadListeners.delete(cb));
  },
  listMicDevices: (): Promise<string[]> =>
    isTauriRuntime() ? invoke<string[]>("list_mic_devices") : Promise.resolve(["系统默认麦克风"]),
  calibrateMicrophone: (deviceName?: string): Promise<MicCalibrationResult> =>
    isTauriRuntime()
      ? invoke<MicCalibrationResult>("calibrate_microphone", { deviceName: deviceName ?? null })
      : Promise.resolve({
          device: deviceName || "系统默认麦克风",
          noise_floor: 0.008,
          speech_peak: 0.24,
          snr_db: 29.5,
          recommended_sensitivity: "balanced",
          summary: "信噪比良好，推荐使用「均衡」模式",
        }),
  voiceRetranscribe: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_retranscribe") : Promise.resolve(),
  setVoiceDuplex: (active: boolean): Promise<boolean> =>
    isTauriRuntime() ? invoke<boolean>("set_voice_duplex", { active }) : Promise.resolve(active),
  voiceContinueDuplex: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_continue_duplex") : Promise.resolve(),
  startLiveTranscript: (source: string): Promise<string> =>
    isTauriRuntime() ? invoke<string>("start_live_transcript", { source }) : Promise.resolve("预览模式"),
  stopLiveTranscript: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("stop_live_transcript") : Promise.resolve(),
  readClipboardText: (): Promise<string | null> =>
    isTauriRuntime() ? invoke<string | null>("read_clipboard_text") : Promise.resolve(null),
  setOrbAnchor: (anchor: string): Promise<string> =>
    isTauriRuntime() ? invoke<string>("set_orb_anchor", { anchor }) : Promise.resolve(anchor),
  moveCapsuleFree: (x: number, y: number, grabX?: number, grabY?: number): Promise<void> =>
    isTauriRuntime()
      ? invoke<void>("move_capsule_free", { x, y, grabX: grabX ?? null, grabY: grabY ?? null })
      : Promise.resolve(),
  snapCapsuleCorner: (x: number, y: number): Promise<string> =>
    isTauriRuntime() ? invoke<string>("snap_capsule_corner", { x, y }) : Promise.resolve("bottom-left"),
  setInteractionMode: (mode: InteractionMode): Promise<StateSnapshot> =>
    isTauriRuntime()
      ? invoke<StateSnapshot>("set_interaction_mode", { mode })
      : Promise.reject("preview"),
  onInteractionMode: (cb: (mode: InteractionMode) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? safeListen<InteractionMode>("glimpse://interaction-mode", cb)
      : Promise.resolve(() => {}),
  getUseApiConfig: (): Promise<UseApiConfigView> =>
    isTauriRuntime()
      ? invoke<UseApiConfigView>("get_use_api_config")
      : Promise.resolve({
          enabled: false,
          backend: "cloud",
          cloud_provider: "OpenAiCompatible",
          cloud_base_url: "",
          cloud_model: "",
          has_cloud_api_key: false,
          cloud_api_key_masked: null,
          cloud_concurrency: 2,
          cloud_rate_limit_rpm: 30,
          local_base_url: "http://127.0.0.1:11434/v1",
          local_model: "",
          max_cost_usd_per_task: 1.0,
          max_steps_per_task: 30,
          show_control_mode_debug: false,
          routing_mode: "hybrid",
          safety_tier: "guarded_auto",
          sounds: false,
        }),
  saveUseApiConfig: (input: SaveUseApiInput): Promise<UseApiConfigView> =>
    isTauriRuntime()
      ? invoke<UseApiConfigView>("save_use_api_config", { input })
      : Promise.resolve({
          ...input,
          has_cloud_api_key: Boolean(input.cloud_api_key),
          cloud_api_key_masked: input.cloud_api_key ? "sk-••••" : null,
          routing_mode: input.routing_mode ?? "hybrid",
          safety_tier: input.safety_tier ?? "guarded_auto",
          sounds: input.sounds ?? false,
        }),
  testUseApiConnection: (): Promise<string> =>
    isTauriRuntime()
      ? invoke<string>("test_use_api_connection")
      : Promise.resolve("预览模式：UseAPI 连通性检测通过"),
  pauseComputerUseTask: (reason?: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("pause_computer_use_task", { reason: reason ?? null }) : Promise.resolve(),
  resumeComputerUseTask: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("resume_computer_use_task") : Promise.resolve(),
  abortComputerUseTask: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("abort_computer_use_task") : Promise.resolve(),
  /** `touched`: with a finger or a pen, which Windows does not count as a mouse. */
  respondComputerUseApproval: (approved: boolean, touched: boolean): Promise<void> =>
    isTauriRuntime() ? invoke<void>("respond_computer_use_approval", { approved, touched }) : Promise.resolve(),
  onLivePeer: (cb: (news: LivePeerNews) => void): Promise<UnlistenFn> => safeListen<LivePeerNews>("glimpse://live-peer", cb),
  livePeerWanted: (): Promise<number | null> => invoke<number | null>("live_peer_wanted"),
  livePeerAnswer: (id: number, offer: string): Promise<string> => invoke<string>("live_peer_answer", { id, offer }),
  livePeerUp: (id: number, room: number, error?: string): Promise<void> => invoke<void>("live_peer_up", { id, room, error: error ?? null }),
  livePeerHeard: (id: number, text: string): Promise<void> => invoke<void>("live_peer_heard", { id, text }),
  livePeerDown: (id: number): Promise<void> => invoke<void>("live_peer_down", { id }),
  getComputerUseStatus: (): Promise<ControlRunSnapshot> =>
    isTauriRuntime()
      ? invoke<ControlRunSnapshot>("get_computer_use_status")
      : Promise.resolve({
          run_id: "",
          source: "",
          goal: "",
          status: "idle",
          safety_tier: "guarded_auto",
          active_router_tier: "",
          voice_listening: false,
          step: 0,
          cost_usd: 0,
          message: "",
          pending_approval: null,
          history: [],
        }),
  listAnnotations: (): Promise<SkydiveScene> => invoke<SkydiveScene>("list_annotations"),
  onAnnotations: (cb: (scene: SkydiveScene) => void): Promise<UnlistenFn> => safeListen<SkydiveScene>("glimpse://annotate", cb),
  onSkydiveAct: (cb: (act: SkydiveAct) => void): Promise<UnlistenFn> => safeListen<SkydiveAct>("glimpse://annotate-act", cb),
  /** The pointer has left the cloud, or is back in it. */
  tellPointerOut: (out: boolean): Promise<void> => emitTo("skydive", "glimpse://skydive-pointer", out),
  startRecording: (): Promise<void> => (isTauriRuntime() ? invoke<void>("start_recording") : Promise.resolve()),
  stopRecording: (): Promise<Lesson> => invoke<Lesson>("stop_recording"),
  recordingState: (): Promise<RecordingView> =>
    isTauriRuntime() ? invoke<RecordingView>("recording_state") : Promise.resolve({ on: false, steps: 0, last: "" }),
  onRecording: (cb: (view: RecordingView) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<RecordingView>("glimpse://recording", cb) : Promise.resolve(() => {}),
  listLessons: (): Promise<Lesson[]> => (isTauriRuntime() ? invoke<Lesson[]>("list_lessons") : Promise.resolve([...previewLessons])),
  saveLesson: async (id: string, name: string, steps: LessonStep[]): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("save_lesson", { id, name, steps });
    previewLessons = previewLessons.map((l) => (l.id === id ? { ...l, name, steps } : l));
  },
  deleteLesson: async (id: string): Promise<void> => {
    if (isTauriRuntime()) return invoke<void>("delete_lesson", { id });
    previewLessons = previewLessons.filter((l) => l.id !== id);
  },
  runLesson: (name: string): Promise<void> => (isTauriRuntime() ? invoke<void>("run_lesson", { name }) : Promise.resolve()),
  onPointerOut: (cb: (out: boolean) => void): Promise<UnlistenFn> => safeListen<boolean>("glimpse://skydive-pointer", cb),
  onComputerUse: (cb: (snap: ControlRunSnapshot) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<ControlRunSnapshot>("glimpse://computer-use", cb) : Promise.resolve(() => {}),
  voiceRewriteApply: (text: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_rewrite_apply", { text }) : Promise.resolve(),
  onLiveTranscript: (cb: (ev: LiveTranscriptLine) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<LiveTranscriptLine>("glimpse://live-transcript", cb) : Promise.resolve(() => {}),
  onVoiceDuplex: (cb: (ev: VoiceDuplexEvent) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<VoiceDuplexEvent>("glimpse://voice-duplex", cb) : Promise.resolve(() => {}),
  onVoiceRewrite: (cb: (ev: VoiceRewriteEvent) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<VoiceRewriteEvent>("glimpse://voice-rewrite", cb) : Promise.resolve(() => {}),
  onOpenTranscript: (cb: () => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<void>("glimpse://open-transcript", () => cb()) : Promise.resolve(() => {}),
  onNewChat: (cb: () => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<void>("glimpse://new-chat", () => cb()) : Promise.resolve(() => {}),
  onCalendarUpdated: (cb: () => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<void>("glimpse://calendar-updated", () => cb()) : Promise.resolve(() => {}),
  listSyncAccounts: (): Promise<SyncAccountView[]> =>
    isTauriRuntime() ? invoke<SyncAccountView[]>("list_sync_accounts") : Promise.resolve([]),
  /** Who can be signed in to without a client ID of your own. */
  oneClickSignIns: (): Promise<SyncProvider[]> =>
    isTauriRuntime() ? invoke<SyncProvider[]>("one_click_sign_ins") : Promise.resolve(["google", "outlook"]),
  cancelOAuthConnect: (): Promise<void> => (isTauriRuntime() ? invoke<void>("cancel_oauth_connect") : Promise.resolve()),
  startOAuthConnect: (
    provider: "google" | "outlook",
    clientId?: string,
    clientSecret?: string,
    label?: string,
  ): Promise<SyncAccountView> =>
    isTauriRuntime()
      ? invoke<SyncAccountView>("start_oauth_connect", {
          provider,
          clientId: clientId ?? null,
          clientSecret: clientSecret ?? null,
          label: label ?? null,
        })
      : Promise.reject("请在桌面应用内连接外部日历账户"),
  connectIcloudAccount: (
    appleId: string,
    appPassword: string,
    caldavUrl?: string,
    label?: string,
  ): Promise<SyncAccountView> =>
    isTauriRuntime()
      ? invoke<SyncAccountView>("connect_icloud_account", {
          appleId,
          appPassword,
          caldavUrl: caldavUrl ?? null,
          label: label ?? null,
        })
      : Promise.reject("请在桌面应用内连接 iCloud / CalDAV"),
  disconnectSyncAccount: (accountId: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("disconnect_sync_account", { accountId }) : Promise.resolve(),
  updateSyncSelections: (
    accountId: string,
    calendarIds: string[],
    taskListIds: string[],
  ): Promise<SyncAccountView> =>
    isTauriRuntime()
      ? invoke<SyncAccountView>("update_sync_selections", { accountId, calendarIds, taskListIds })
      : Promise.reject("preview"),
  getDefaultSyncTargets: (): Promise<[string, string]> =>
    isTauriRuntime()
      ? invoke<[string, string]>("get_default_sync_targets")
      : Promise.resolve(["local", "local"]),
  setDefaultSyncTargets: (calendarSource: string, todoSource: string): Promise<[string, string]> =>
    isTauriRuntime()
      ? invoke<[string, string]>("set_default_sync_targets", { calendarSource, todoSource })
      : Promise.resolve([calendarSource, todoSource]),
  syncExternalAccount: (accountId: string): Promise<SyncAccountView> =>
    isTauriRuntime()
      ? invoke<SyncAccountView>("sync_external_account", { accountId })
      : Promise.reject("preview"),
  syncAllExternalAccounts: (): Promise<SyncAccountView[]> =>
    isTauriRuntime() ? invoke<SyncAccountView[]>("sync_all_external_accounts") : Promise.resolve([]),
  listSyncedTasks: (): Promise<SyncedItem[]> =>
    isTauriRuntime() ? invoke<SyncedItem[]>("list_synced_tasks") : Promise.resolve([]),
  getDomainPermissions: (): Promise<DomainPermissionsMatrix> =>
    isTauriRuntime()
      ? invoke<DomainPermissionsMatrix>("get_domain_permissions")
      : Promise.resolve({
          calendar_local: { read: "allow", create: "allow", update: "ask", delete: "ask" },
          calendar_google: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          calendar_outlook: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          calendar_icloud: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          todo_local: { read: "allow", create: "allow", update: "ask", delete: "ask" },
          todo_google: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          todo_outlook: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          todo_icloud: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          life: { read: "allow", create: "allow", update: "ask", delete: "ask" },
          memory: { read: "allow", create: "allow", update: "ask", delete: "ask" },
          knowledge: { read: "allow", create: "ask", update: "ask", delete: "deny" },
          routines: { read: "allow", create: "ask", update: "ask", delete: "ask" },
          browser: { read: "allow", create: "ask", update: "ask", delete: "ask" },
        } as Record<PermissionDomain, Record<CrudAction, PermDecision>>),
  saveDomainPermissions: (matrix: DomainPermissionsMatrix): Promise<DomainPermissionsMatrix> =>
    isTauriRuntime()
      ? invoke<DomainPermissionsMatrix>("save_domain_permissions", { matrix })
      : Promise.resolve(matrix),
  setMcpServerCrudRules: (
    server: string,
    category: CrudAction,
    rule: McpToolRule,
  ): Promise<number> =>
    isTauriRuntime()
      ? invoke<number>("set_mcp_server_crud_rules", { server, category, rule })
      : Promise.resolve(0),
  getSelectionMenuConfig: (): Promise<SelectionMenuConfig> =>
    isTauriRuntime()
      ? invoke<SelectionMenuConfig>("get_selection_menu_config")
      : Promise.resolve({
          enabled: true,
          trigger_mode: "direct",
          modifier: "alt",
          default_target_lang: "auto",
          engine_priority: "google_first",
          process_blacklist: ["1Password.exe", "Bitwarden.exe", "KeePass.exe", "KeePassXC.exe"],
          fullscreen_silent: true,
        }),
  saveSelectionMenuConfig: (config: SelectionMenuConfig): Promise<SelectionMenuConfig> =>
    isTauriRuntime()
      ? invoke<SelectionMenuConfig>("save_selection_menu_config", { config })
      : Promise.resolve(config),
  getBotsTalk: (): Promise<BotsTalkConfig> => (isTauriRuntime() ? invoke<BotsTalkConfig>("get_bots_talk") : Promise.resolve(previewBotsTalk)),
  saveBotsTalk: (config: BotsTalkConfig): Promise<BotsTalkConfig> =>
    isTauriRuntime() ? invoke<BotsTalkConfig>("save_bots_talk", { config }) : Promise.resolve((previewBotsTalk = config)),
  getNotifyConfig: (): Promise<NotifyConfig> =>
    isTauriRuntime() ? invoke<NotifyConfig>("get_notify_config") : Promise.resolve(previewNotify),
  saveNotifyConfig: (config: NotifyConfig): Promise<NotifyConfig> =>
    isTauriRuntime() ? invoke<NotifyConfig>("save_notify_config", { config }) : Promise.resolve((previewNotify = config)),
  /** Why Windows would not show a notification, if it would not. */
  notificationsBlocked: () => (isTauriRuntime() ? invoke<string | null>("notifications_blocked") : Promise.resolve(null)),
  tryNotification: () => (isTauriRuntime() ? invoke<void>("try_notification") : Promise.resolve()),
  openNotificationSettings: () => (isTauriRuntime() ? invoke<void>("open_notification_settings") : Promise.resolve()),
  testSelectionTranslateEngines: (): Promise<TranslateEngineCheck> =>
    isTauriRuntime()
      ? invoke<TranslateEngineCheck>("test_selection_translate_engines")
      : Promise.resolve({
          google_ok: true,
          google_detail: "可用 · 你好，世界",
          microsoft_ok: true,
          microsoft_detail: "可用 · 你好世界",
        }),
  selectionLatestPayload: (): Promise<SelectionPopupPayload | null> =>
    isTauriRuntime()
      ? invoke<SelectionPopupPayload | null>("selection_latest_payload")
      : Promise.resolve({
          id: 1,
          text: "The quick brown fox jumps over the lazy dog, and then it stops to look back at the road it came from.",
          app_name: "preview",
          x: 0,
          y: 0,
          theme: "system",
          default_target_lang: "auto",
          engine_priority: "google_first",
        }),
  selectionTranslate: (
    text: string,
    targetLang?: string,
    priority?: SelectionTranslatePriority,
  ): Promise<TranslateResult> =>
    isTauriRuntime()
      ? invoke<TranslateResult>("selection_translate", {
          text,
          targetLang: targetLang ?? null,
          priority: priority ?? null,
        })
      : Promise.resolve({
          translated_text: text,
          detected_lang: "auto",
          target_lang: targetLang ?? "zh-CN",
          provider: "Google",
        }),
  selectionAiStream: (
    requestId: string,
    mode: "ai_translate" | "explain",
    text: string,
    targetLang?: string,
  ): Promise<void> =>
    isTauriRuntime()
      ? invoke<void>("selection_ai_stream", {
          requestId,
          mode,
          text,
          targetLang: targetLang ?? null,
        })
      : Promise.resolve(),
  selectionResize: (width: number, height: number): Promise<void> =>
    isTauriRuntime() ? invoke<void>("selection_resize", { width, height }) : Promise.resolve(),
  selectionSetPinned: (pinned: boolean): Promise<void> =>
    isTauriRuntime() ? invoke<void>("selection_set_pinned", { pinned }) : Promise.resolve(),
  selectionHide: (force = true): Promise<void> =>
    isTauriRuntime() ? invoke<void>("selection_hide", { force }) : Promise.resolve(),
  selectionCopyText: (text: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("selection_copy_text", { text }) : Promise.resolve(),
  selectionOpenFollowup: (
    selectedText: string,
    answer: string,
    target: "panel" | "workspace" = "panel",
  ): Promise<void> =>
    isTauriRuntime()
      ? invoke<void>("selection_open_followup", { selectedText, answer, target })
      : Promise.resolve(),
  onSelectionPopup: (cb: (payload: SelectionPopupPayload) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<SelectionPopupPayload>("glimpse://selection-popup", cb) : Promise.resolve(() => {}),
  onSelectionAiDelta: (cb: (ev: SelectionAiDelta) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<SelectionAiDelta>("glimpse://selection-ai-delta", cb) : Promise.resolve(() => {}),
  onSelectionPinned: (cb: (pinned: boolean) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<boolean>("glimpse://selection-pinned", cb) : Promise.resolve(() => {}),
  startComputerUseWithTier: (goal: string, safetyTier?: ControlSafetyTier): Promise<ControlRunSnapshot> =>
    isTauriRuntime()
      ? invoke<ControlRunSnapshot>("start_computer_use_task_with_tier", {
          goal,
          safetyTier: safetyTier ?? null,
        })
      : Promise.reject("preview"),
  setControlSafetyTier: (safetyTier: ControlSafetyTier): Promise<void> =>
    isTauriRuntime() ? invoke<void>("set_control_safety_tier", { safetyTier }) : Promise.resolve(),
  toggleControlVoice: (active?: boolean): Promise<boolean> =>
    isTauriRuntime()
      ? invoke<boolean>("toggle_control_voice", { active: active ?? null })
      : Promise.resolve(Boolean(active)),
  resizeSkydiveBar: (width: number, height: number): Promise<void> =>
    isTauriRuntime() ? invoke<void>("resize_skydive_bar", { width, height }) : Promise.resolve(),
  closeSkydiveMode: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("close_skydive_mode") : Promise.resolve(),
  listControlAuditLogs: (runId?: string, sessionId?: string, limit = 40): Promise<ControlAuditEntry[]> =>
    isTauriRuntime()
      ? invoke<ControlAuditEntry[]>("list_control_audit_logs", {
          runId: runId ?? null,
          sessionId: sessionId ?? null,
          limit,
        })
      : Promise.resolve([]),
  onAgentComputerUse: (cb: (ev: AgentComputerUseProgress) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? safeListen<AgentComputerUseProgress>("glimpse://agent-computer-use", cb)
      : Promise.resolve(() => {}),
  onSkydiveVoice: (cb: (ev: { phase: string; text: string }) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? safeListen<{ phase: string; text: string }>("glimpse://skydive-voice", cb)
      : Promise.resolve(() => {}),
};
