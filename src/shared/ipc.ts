import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentEvent,
  AgentMode,
  AgentRequest,
  AppMode,
  CaptureAttachedEvent,
  ChatStreamEvent,
  ConfigView,
  DroppedPayload,
  LogicalRect,
  MemoryItem,
  MessageItem,
  ModelTier,
  PanelTab,
  SaveConfigInput,
  SendChatInput,
  SessionItem,
  SessionOrigin,
  ThinkingLevel,
  StateSnapshot,
  UsageSummary,
  VisualState,
  FileChange,
  Place,
  PlaceInfo,
  TodayBrief,
  TodayInsight,
} from "./types";

export const api = {
  getState: () => invoke<StateSnapshot>("get_state"),
  setMode: (mode: AppMode) => invoke<StateSnapshot>("set_mode", { mode }),
  setModelTier: (tier: ModelTier) => invoke<StateSnapshot>("set_model_tier", { tier }),
  setDocked: (docked: boolean) => invoke<StateSnapshot>("set_docked", { docked }),
  togglePanel: (tab?: PanelTab) => invoke<StateSnapshot>("toggle_panel", { tab: tab ?? null }),
  closePanel: () => invoke<StateSnapshot>("close_panel"),
  syncPanelTheme: (dark: boolean) => invoke<void>("sync_panel_theme", { dark }),
  setPanelPinned: (pinned: boolean) => invoke<StateSnapshot>("set_panel_pinned", { pinned }),
  setTempPrivacy: (minutes: number) => invoke<StateSnapshot>("set_temp_privacy", { minutes }),
  clearTempPrivacy: () => invoke<StateSnapshot>("clear_temp_privacy"),
  toggleStealth: () => invoke<StateSnapshot>("toggle_stealth"),
  triggerManualScan: () => invoke<StateSnapshot>("trigger_manual_scan"),
  dismissHook: () => invoke<StateSnapshot>("dismiss_hook"),
  previewCapsuleState: (visualState: VisualState, hookPhrase: string | null) =>
    invoke<StateSnapshot>("preview_capsule_state", { visualState, hookPhrase }),
  updateCapsuleHitRects: (rects: LogicalRect[]) =>
    invoke<void>("update_capsule_hit_rects", { rects }),
  setCapsuleWindowSize: (width: number, height: number, rects?: LogicalRect[]) =>
    invoke<void>("set_capsule_window_size", { width, height, rects: rects ?? null }),
  consumeDroppedInput: () => invoke<DroppedPayload | null>("consume_dropped_input"),
  stageDroppedPaths: (paths: string[]) => invoke<StateSnapshot>("stage_dropped_paths", { paths }),
  clipboardFilePaths: () => invoke<string[]>("clipboard_file_paths"),
  savePastedImage: (base64: string, mime: string) => invoke<string>("save_pasted_image", { base64, mime }),

  sendChatMessage: (input: SendChatInput) => invoke<string>("send_chat_message", { input }),
  stopChatStream: () => invoke<void>("stop_chat_stream"),
  sendAgentMessage: (sessionId: string | null, text: string, mode: AgentMode, goal: string | null) =>
    invoke<string>("send_agent_message", { sessionId, text, mode, goal }),
  steerAgent: (sessionId: string, text: string) => invoke<void>("steer_agent", { sessionId, text }),
  rewindSession: (sessionId: string) => invoke<string[]>("rewind_session", { sessionId }),
  sessionChanges: (sessionId: string) => invoke<string[]>("session_changes", { sessionId }),
  lastRunChanges: (sessionId: string) => invoke<FileChange[]>("last_run_changes", { sessionId }),
  sideQuestion: (sessionId: string | null, question: string) => invoke<string>("side_question", { sessionId, question }),
  contextUsage: (sessionId: string | null, agent: boolean) =>
    invoke<{ system_chars: number; conversation_chars: number; tool_chars: number; messages: number; compact_at_chars: number }>(
      "context_usage",
      { sessionId, agent }
    ),
  respondAgentTool: (id: string, approve: boolean) => invoke<void>("respond_agent_tool", { id, approve }),
  listWorkspaceFiles: (query: string) => invoke<string[]>("list_workspace_files", { query }),
  setThinkingLevel: (level: ThinkingLevel | null) => invoke<StateSnapshot>("set_thinking_level", { level }),
  setAgentEnabled: (enabled: boolean, sessionId: string | null) =>
    invoke<StateSnapshot>("set_agent_enabled", { enabled, sessionId }),
  addReminder: (when: string, text: string, sessionId: string | null) =>
    invoke<string>("add_reminder", { when, text, sessionId }),
  listReminders: () => invoke<{ id: string; due_at: number; text: string }[]>("list_reminders"),
  cancelReminders: (id: string | null) => invoke<number>("cancel_reminders", { id }),
  onReminder: (cb: (text: string) => void) =>
    listen<{ text: string }>("glimpse://reminder", (e) => cb(e.payload.text)),
  onReminderSet: (cb: (sessionId: string, text: string) => void) =>
    listen<{ session_id: string; text: string }>("glimpse://reminder-set", (e) => cb(e.payload.session_id, e.payload.text)),
  todayBrief: (force: boolean) => invoke<TodayBrief>("today_brief", { force }),
  todayInsight: (force: boolean) => invoke<TodayInsight>("today_insight", { force }),
  todayShouldOpen: () => invoke<boolean>("today_should_open"),
  todaySettings: () => invoke<{ location: Place | null; today_on_open: boolean }>("today_settings"),
  setTodayLocation: (place: Place | null) => invoke<void>("set_today_location", { place }),
  setTodayOnOpen: (enabled: boolean) => invoke<void>("set_today_on_open", { enabled }),
  searchPlaces: (query: string) => invoke<Place[]>("search_places", { query }),
  detectPlace: () => invoke<PlaceInfo>("detect_place"),
  checkUpdate: () =>
    invoke<{ current: string; latest: string; newer: boolean; page_url: string; notes: string; installer_url: string | null }>(
      "check_update"
    ),
  installUpdate: (url: string) => invoke<void>("install_update", { url }),
  detailAnswer: (sessionId: string) => invoke<string>("detail_answer", { sessionId }),
  sessionAgent: (sessionId: string) => invoke<boolean>("session_agent", { sessionId }),
  getSessionMessages: (sessionId: string) =>
    invoke<MessageItem[]>("get_session_messages_cmd", { sessionId }),

  getConfig: () => invoke<ConfigView>("get_config"),
  saveConfig: (input: SaveConfigInput) => invoke<ConfigView>("save_config", { input }),

  listSessions: (sceneTag?: string, query?: string, origin?: SessionOrigin) =>
    invoke<SessionItem[]>("list_sessions_cmd", {
      sceneTag: sceneTag ?? null,
      query: query ?? null,
      origin: origin ?? null,
    }),
  toggleSessionPin: (id: string) => invoke<boolean>("toggle_session_pin_cmd", { id }),
  deleteSession: (id: string) => invoke<void>("delete_session_cmd", { id }),

  listMemories: (category?: string) =>
    invoke<MemoryItem[]>("list_memories_cmd", { category: category ?? null }),
  upsertMemory: (input: { id?: string; category: string; scene: string; content: string }) =>
    invoke<MemoryItem>("upsert_memory_cmd", {
      input: {
        id: input.id ?? null,
        category: input.category,
        scene: input.scene,
        content: input.content,
      },
    }),
  deleteMemory: (id: string) => invoke<void>("delete_memory_cmd", { id }),
  getTodayUsage: () => invoke<UsageSummary>("get_today_usage_cmd"),

  respondApproval: (id: string, approve: boolean) =>
    invoke<string>("respond_approval", { id, approve }),
  previewApprovalProposal: () => invoke<StateSnapshot>("preview_approval_proposal"),
  dispatchAsyncDeepTask: (prompt: string, attachScreen: boolean) =>
    invoke<string>("dispatch_async_deep_task", { prompt, attachScreen }),
  submitNegativeFeedback: (scene: string, sourceApp: string, summary: string) =>
    invoke<void>("submit_negative_feedback", { scene, sourceApp, summary }),

  onState: (cb: (state: StateSnapshot) => void): Promise<UnlistenFn> =>
    listen<StateSnapshot>("glimpse://state", (e) => cb(e.payload)),
  onAltPassthrough: (cb: (active: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("glimpse://alt-passthrough", (e) => cb(e.payload)),
  onPanelTab: (cb: (tab: PanelTab) => void): Promise<UnlistenFn> =>
    listen<PanelTab>("glimpse://panel-tab", (e) => cb(e.payload)),
  onPanelAnim: (cb: (kind: string) => void): Promise<UnlistenFn> =>
    listen<string>("glimpse://panel-anim", (e) => cb(e.payload)),
  onChatStream: (cb: (ev: ChatStreamEvent) => void): Promise<UnlistenFn> =>
    listen<ChatStreamEvent>("glimpse://chat-stream", (e) => cb(e.payload)),
  /** Files dragged over this window (registered natively in win/drop_target.rs). */
  onFileDrag: (cb: (ev: { kind: "enter" | "leave" | "drop"; paths: string[] }) => void): Promise<UnlistenFn> =>
    listen<{ kind: "enter" | "leave" | "drop"; paths: string[] }>("glimpse://file-drag", (e) => cb(e.payload)),
  compactSession: (sessionId: string) => invoke<string>("compact_session", { sessionId }),
  exportSession: (sessionId: string) => invoke<string>("export_session", { sessionId }),
  onAgentEvent: (cb: (ev: AgentEvent) => void): Promise<UnlistenFn> =>
    listen<AgentEvent>("glimpse://agent", (e) => cb(e.payload)),
  onAgentRequest: (cb: (req: AgentRequest) => void): Promise<UnlistenFn> =>
    listen<AgentRequest>("glimpse://agent-request", (e) => cb(e.payload)),
  onOpenSession: (cb: (sessionId: string) => void): Promise<UnlistenFn> =>
    listen<string>("glimpse://open-session", (e) => cb(e.payload)),
  onScanError: (cb: (err: string) => void): Promise<UnlistenFn> =>
    listen<string>("glimpse://scan-error", (e) => cb(e.payload)),
  onCaptureAttached: (cb: (ev: CaptureAttachedEvent) => void): Promise<UnlistenFn> =>
    listen<CaptureAttachedEvent>("glimpse://capture-attached", (e) => cb(e.payload)),
};
