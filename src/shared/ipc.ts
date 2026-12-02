import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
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
import type {
  AgentEvent,
  AgentMode,
  AgentRequest,
  AppMode,
  CaptureAttachedEvent,
  ChatStreamEvent,
  ChatWebEvent,
  ConfigView,
  CountdownItem,
  DroppedPayload,
  EveningSummary,
  HabitItem,
  LifeNote,
  LifeOverview,
  LogicalRect,
  MemoryItem,
  MessageItem,
  ModelTier,
  PanelTab,
  ReminderItem,
  ReminderRepeat,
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
  UpdateCheckInfo,
  VoiceBriefEvent,
  VoiceConfigPayload,
  VoiceDownloadEvent,
  VoiceEvent,
  VoiceStatusView,
} from "./types";
import { getDriveFreeMb, getVoiceState, patchVoiceState } from "./voiceCatalog";

const noopUnlisten: UnlistenFn = () => {};

function safeListen<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return Promise.resolve(noopUnlisten);
  return listen<T>(event, (e) => cb(e.payload));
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
  syncPanelTheme: (dark: boolean) =>
    isTauriRuntime() ? invoke<void>("sync_panel_theme", { dark }) : Promise.resolve(),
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
  stageDroppedPaths: (paths: string[]) => invoke<StateSnapshot>("stage_dropped_paths", { paths }),
  clipboardFilePaths: () => invoke<string[]>("clipboard_file_paths"),
  savePastedImage: (base64: string, mime: string) => invoke<string>("save_pasted_image", { base64, mime }),

  sendChatMessage: (input: SendChatInput) => invoke<string>("send_chat_message", { input }),
  stopChatStream: () => (isTauriRuntime() ? invoke<void>("stop_chat_stream") : Promise.resolve()),
  sendAgentMessage: (sessionId: string | null, text: string, mode: AgentMode, goal: string | null) =>
    invoke<string>("send_agent_message", { sessionId, text, mode, goal }),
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
      ? invoke<{ system_chars: number; conversation_chars: number; tool_chars: number; messages: number; compact_at_chars: number }>(
          "context_usage",
          { sessionId, agent }
        )
      : Promise.resolve({
          system_chars: agent ? 4100 : 2800,
          conversation_chars: 1420,
          tool_chars: 0,
          messages: 4,
          compact_at_chars: 60000,
        }),
  respondAgentTool: (id: string, approve: boolean) => invoke<void>("respond_agent_tool", { id, approve }),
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
      : Promise.resolve({ location: null, today_on_open: true }),
  setTodayLocation: (place: Place | null) =>
    isTauriRuntime() ? invoke<void>("set_today_location", { place }) : Promise.resolve(),
  setTodayOnOpen: (enabled: boolean) =>
    isTauriRuntime() ? invoke<void>("set_today_on_open", { enabled }) : Promise.resolve(),
  searchPlaces: (query: string) =>
    isTauriRuntime() ? invoke<Place[]>("search_places", { query }) : Promise.resolve([]),
  detectPlace: () => invoke<PlaceInfo>("detect_place"),
  checkUpdate: () =>
    isTauriRuntime()
      ? invoke<{ current: string; latest: string; newer: boolean; page_url: string; notes: string; installer_url: string | null }>(
          "check_update"
        )
      : Promise.resolve(getPreviewUpdate()),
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
    isTauriRuntime() ? safeListen<string>("glimpse://session-updated", cb) : Promise.resolve(() => {}),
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
    isTauriRuntime() ? safeListen<void>("glimpse://life-updated", () => cb()) : Promise.resolve(onPreviewLifeChange(cb)),
  onTodayUpdated: (cb: (brief: TodayBrief) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<TodayBrief>("glimpse://today-updated", cb) : Promise.resolve(() => {}),
  onUpdateAvailable: (cb: (info: UpdateCheckInfo) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<UpdateCheckInfo>("glimpse://update-available", cb) : Promise.resolve(() => {}),

  getVoiceStatus: (): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("get_voice_status");
    const v = getVoiceState();
    const trimmed = v.modelDir.trim().replace(/[\\/]+$/, "") || "D:\\GlimpseModels";
    return Promise.resolve({
      config: {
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
        speak_replies: true,
      },
      catalog: [],
      installed_ids: v.installedIds,
      outdated_ids: [],
      vad_ready: true,
      runtime_ready: true,
      free_mb: getDriveFreeMb(v.modelDir),
      temp_dir: `${trimmed}\\.downloads`,
      meeting_paused: v.meetingPausedSim,
      kws_running: v.wakeEnabled,
      kws_status: v.wakeEnabled ? "离线监听中" : "未开启",
    });
  },
  saveVoiceConfig: (voice: VoiceConfigPayload): Promise<VoiceStatusView> => {
    if (isTauriRuntime()) return invoke<VoiceStatusView>("save_voice_config", { voice });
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
  downloadVoiceModel: (modelId: string): Promise<VoiceStatusView> =>
    invoke<VoiceStatusView>("download_voice_model", { modelId }),
  uninstallVoiceModel: (modelId: string): Promise<VoiceStatusView> =>
    invoke<VoiceStatusView>("uninstall_voice_model", { modelId }),
  migrateVoiceModels: (targetDir: string): Promise<VoiceStatusView> =>
    invoke<VoiceStatusView>("migrate_voice_models", { targetDir }),
  openVoiceModelDir: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("open_voice_model_dir") : Promise.resolve(),
  voiceStart: (target: "assistant" | "dictation"): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_start", { target }) : Promise.resolve(),
  voiceFinish: (): Promise<void> => (isTauriRuntime() ? invoke<void>("voice_finish") : Promise.resolve()),
  voiceCancel: (): Promise<void> => (isTauriRuntime() ? invoke<void>("voice_cancel") : Promise.resolve()),
  voiceSpeak: (text: string): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_speak", { text }) : Promise.resolve(),
  voiceIsSpeaking: (): Promise<boolean> =>
    isTauriRuntime() ? invoke<boolean>("voice_is_speaking") : Promise.resolve(false),
  voiceStopSpeaking: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_stop_speaking") : Promise.resolve(),
  onVoice: (cb: (ev: VoiceEvent) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<VoiceEvent>("glimpse://voice", cb) : Promise.resolve(() => {}),
  onVoiceBrief: (cb: (ev: VoiceBriefEvent) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<VoiceBriefEvent>("glimpse://voice-brief", cb) : Promise.resolve(() => {}),
  voiceEndVisual: (): Promise<void> =>
    isTauriRuntime() ? invoke<void>("voice_end_visual") : Promise.resolve(),
  onVoiceDownload: (cb: (ev: VoiceDownloadEvent) => void): Promise<UnlistenFn> =>
    isTauriRuntime() ? safeListen<VoiceDownloadEvent>("glimpse://voice-download", cb) : Promise.resolve(() => {}),
};
