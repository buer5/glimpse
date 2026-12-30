export type AppMode = "NormalScan" | "ManualOnly" | "PrivacyClosed";
export type ModelTier = "Light" | "Deep";
export type ProviderKind = "OpenAiCompatible" | "Gemini" | "Claude";
export type VisualState =
  | "Idle"
  | "Scanning"
  | "PrivacyClosed"
  | "UnreadResult"
  | "Chatting"
  | "Listening"
  | "Transcribing"
  | "Sleep";

export interface VoiceConfigPayload {
  wake_enabled: boolean;
  wake_phrases: string;
  sensitivity: string;
  ptt_enabled: boolean;
  ptt_hotkey: string;
  asr_idle_unload: boolean;
  auto_pause_in_meeting: boolean;
  voice_safe_guard: boolean;
  model_dir: string;
  active_kws_id: string;
  active_asr_id: string;
  /** Read answers aloud when the question came by voice. */
  speak_replies: boolean;
  tts_voice?: string;
  active_tts_id?: string;
  follow_up_secs?: number;
  barge_in_enabled?: boolean;
  aec_enabled?: boolean;
  silent_subtitle?: boolean;
  screen_vision_auto?: boolean;
  sentence_streaming_tts?: boolean;
  filler_cleanup?: boolean;
  tts_speed?: number;
  kokoro_speaker?: string;
  mic_device?: string;
  lexicon_rules?: string;
  hotkey_rewrite?: string;
  hotkey_duplex?: string;
  hotkey_transcript?: string;
  orb_anchor?: "bottom-left" | "bottom-right" | "top-left" | "top-right" | "mid-left" | string;
  orb_edge_pos?: number | null;
}

export interface VoiceModelEntry {
  id: string;
  kind: "kws" | "asr" | "tts";
  name: string;
  note: string;
  size_mb: number;
}

export interface TtsRouteStatus {
  last_route: "idle" | "cloud" | "local" | "sapi" | string;
  last_detail: string;
  fallback_active: boolean;
  cloud_cooldown_secs: number;
}

export interface VoiceStatusView {
  config: VoiceConfigPayload;
  catalog: VoiceModelEntry[];
  installed_ids: string[];
  /** Installed from an earlier, different download: offer to replace. */
  outdated_ids: string[];
  vad_ready: boolean;
  runtime_ready: boolean;
  free_mb: number;
  temp_dir: string;
  meeting_paused: boolean;
  kws_running: boolean;
  kws_status: string;
  active_downloads?: Record<string, number>;
  tts_route?: TtsRouteStatus;
  last_asr_ms?: number;
}

export interface VoiceDownloadEvent {
  model_id: string;
  pct: number;
  downloaded_bytes: number;
  total_bytes: number;
  done: boolean;
  error: string | null;
}

/** `glimpse://voice`: one listening request from start to finish. */
export interface VoiceEvent {
  phase: "listening" | "thinking" | "final" | "error" | "idle";
  /** `assistant` asks Glimpse; `dictation` types into the composer; `rewrite` alters active selection. */
  target: "assistant" | "dictation" | "rewrite";
  /** Transcript so far (listening), the final text, or the error. Empty on level-only updates. */
  text: string;
  level: number;
  /** For a finished question: the open panel sends it, or it was sent and the orb answers. */
  deliver?: "panel" | "orb";
  session_id?: string;
  /** The hotkey is held: release to send. */
  hold: boolean;
  meta?: string;
}

export interface LogicalRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Files attached to the next message: dropped, pasted or picked, all by path. */
/** A folder or file in the knowledge base. */
export interface KnowledgeSource {
  id: string;
  path: string;
  added_at: number;
  indexed_at: number | null;
  docs: number;
  /** Documents no text came out of (scans, encrypted files); they are found by name only. */
  without_text: number;
  /** What the last pass left out. */
  note: string | null;
  error: string | null;
}

export interface KnowledgeView {
  sources: KnowledgeSource[];
  progress: { source_id: string; done: number; total: number } | null;
}

export interface KnowledgeDebugHit {
  path: string;
  title: string;
  part: number;
  score: number;
  chunk_chars: number;
  doc_chars: number;
  share_pct: number;
  snippet: string;
  body: string;
}

export interface KnowledgeSourceDoc {
  path: string;
  title: string;
  mtime: number;
  size: number;
  chunks: number;
}

export interface McpToolDebugView {
  name: string;
  description: string;
  read_only: boolean;
  rule: McpToolRule;
  input_schema: Record<string, unknown>;
}

export interface McpServerDebugView {
  name: string;
  command: string;
  enabled: boolean;
  running: boolean;
  starting: boolean;
  start_ms: number | null;
  elapsed_ms: number | null;
  error: string | null;
  logs: string[];
  tools: McpToolDebugView[];
}

export interface McpTestResult {
  ok: boolean;
  elapsed_ms: number;
  output: string;
  error: string | null;
}

export interface McpCallLog {
  id: string;
  server: string;
  tool: string;
  args_preview: string;
  ok: boolean;
  elapsed_ms: number;
  output_preview: string;
  error: string | null;
  source: string;
  created_at: number;
}

export interface McpCatalogEntry {
  id: string;
  name: string;
  category: string;
  description: string;
  command: string;
  args: string[];
  arg_hint: string | null;
  env_keys: string[];
}

export interface SkillPack {
  id: string;
  slug: string;
  name: string;
  description: string;
  prompt: string;
  tools: string[];
  template: string;
  installed_agent: boolean;
  bot_ids: string[];
  builtin: boolean;
  created_at: number;
  updated_at: number;
}

export interface SkillPackInput {
  id?: string | null;
  slug: string;
  name: string;
  description: string;
  prompt: string;
  tools: string[];
  template: string;
  installed_agent: boolean;
}

export interface DroppedPayload {
  /** Content of the text files among `files`. */
  text: string;
  files: string[];
  /** The image files among `files`, encoded for vision. */
  images: { path: string; mime: string; base64: string }[];
}

export interface MessageItem {
  id: string;
  session_id: string;
  /** "tool": a tool call (agent or chat) whose content is a JSON `ToolCard`; "summary": auto-compacted earlier turns;
   *  "context": the agent's run settings (date, mode, goal), sent to the model and not shown. */
  role: "user" | "assistant" | "tool" | "summary" | "context";
  content: string;
  created_at: number;
}

export interface SendChatInput {
  session_id: string | null;
  /** The project a new conversation is started in. */
  project_id?: string;
  text: string;
  attach_screen: boolean;
  image_base64: string | null;
  image_mime: string | null;
  allow_web?: boolean;
  use_voice_model?: boolean;
  /** The window asking, when not the small one; its replies stream beside the small window's. */
  window?: string;
  /** When true, append recent silent screen scan summaries strictly to the trailing user turn (Layer 4). */
  attach_recent_scans?: boolean;
}

export interface ChatStreamEvent {
  request_id: string;
  session_id: string;
  delta: string;
  done: boolean;
  error: string | null;
  privacy_blocked: boolean;
  hook_phrase: string | null;
  usage: { input_tokens: number; output_tokens: number } | null;
  reset?: boolean;
  retry_notice?: string | null;
  /** The window that asked, when not the small one. */
  window?: string | null;
}

export interface ActionProposal {
  id: string;
  kind: "CopyToClipboard" | "OpenUrl" | "SaveMemory";
  label: string;
  payload: string;
  expires_at: number;
}

export type InteractionMode = "fast" | "deep" | "voice" | "control";
export type UseApiBackend = "cloud" | "local";
export type UseApiRoutingMode = "cloud_only" | "local_only" | "hybrid";
export type ControlSafetyTier = "dry_run" | "confirm_every" | "guarded_auto";

export interface UseApiConfigView {
  enabled: boolean;
  backend: UseApiBackend;
  cloud_provider: ProviderKind;
  cloud_base_url: string;
  cloud_model: string;
  has_cloud_api_key: boolean;
  cloud_api_key_masked: string | null;
  cloud_concurrency: number;
  cloud_rate_limit_rpm: number;
  local_base_url: string;
  local_model: string;
  max_cost_usd_per_task: number;
  max_steps_per_task: number;
  show_control_mode_debug: boolean;
  routing_mode: UseApiRoutingMode;
  safety_tier: ControlSafetyTier;
  /** Soft clicks as the pointer moves about. */
  sounds: boolean;
}

export type ControlRunStatus =
  | "idle"
  | "running"
  | "paused_takeover"
  | "waiting_approval"
  | "asking"
  | "aborted_kill_switch"
  | "blocked_privacy"
  | "stopped"
  | "completed"
  | "failed";

export interface ControlStepView {
  step: number;
  action: string;
  thought: string;
  dry_run: boolean;
  router_tier?: string;
  outcome: string;
}

/** Something Skydive drew on the screen. Places are fractions of the monitor. */
export interface Drawing {
  id: number;
  shape: "circle" | "box" | "underline" | "arrow" | "line" | "text" | "note" | "strike" | "range" | "score";
  /** Left, top, width, height. */
  at: [number, number, number, number];
  points: [number, number][];
  text: string;
  ink: "white" | "teal" | "blue" | "amber" | "red" | null;
  /** The number of a score. */
  count: number | null;
  /** Its words are crossed out. */
  struck: boolean;
}

/** All that is drawn now, and the middle of the cloud the pointer comes from. */
export interface SkydiveScene {
  drawn: Drawing[];
  home: [number, number];
}

/** Something Skydive does to the desktop. Places are fractions of the monitor. */
export interface SkydiveAct {
  kind: "click" | "double" | "scroll" | "drag" | "key" | "type" | "home";
  at: [number, number] | null;
  to: [number, number] | null;
  keys: string;
  typed: number;
  home: [number, number];
}

export interface ControlRunSnapshot {
  run_id: string;
  /** `control_mode` for a task from the Skydive bar, `agent_tool` for one from a conversation. */
  source: string;
  goal: string;
  status: ControlRunStatus;
  safety_tier: ControlSafetyTier;
  active_router_tier: string;
  voice_listening: boolean;
  step: number;
  cost_usd: number;
  message: string;
  pending_approval: { action: string; reason: string } | null;
  history: ControlStepView[];
}

export interface ControlAuditEntry {
  id: number;
  run_id: string;
  source: "control_mode" | "agent_tool" | string;
  session_id: string | null;
  step: number;
  goal: string;
  action_kind: string;
  target_window: string;
  target_label: string | null;
  coordinates: string | null;
  redacted_input: string | null;
  router_tier: string;
  duration_ms: number;
  outcome: string;
  created_at: number;
}

export interface AgentComputerUseProgress {
  session_id: string;
  run_id: string;
  step: number;
  action: string;
  router_tier: string;
  outcome: string;
  done: boolean;
  status: ControlRunStatus;
}

export interface SaveUseApiInput {
  enabled: boolean;
  backend: UseApiBackend;
  cloud_provider: ProviderKind;
  cloud_base_url: string;
  cloud_model: string;
  cloud_api_key: string | null;
  clear_cloud_api_key?: boolean;
  cloud_concurrency: number;
  cloud_rate_limit_rpm: number;
  local_base_url: string;
  local_model: string;
  max_cost_usd_per_task: number;
  max_steps_per_task: number;
  show_control_mode_debug: boolean;
  routing_mode?: UseApiRoutingMode;
  safety_tier?: ControlSafetyTier;
  sounds?: boolean;
}

/** What is said right away after a look at the screen: what cannot wait, that and the rest after a break, or everything. */
export type TipPace = "few" | "balanced" | "more";

export interface StateSnapshot {
  mode: AppMode;
  model_tier: ModelTier;
  visual_state: VisualState;
  hook_phrase: string | null;
  /** The phrase is a tip or small talk, which can be waved away. */
  hook_is_tip: boolean;
  docked: boolean;
  stealth_hidden: boolean;
  panel_open: boolean;
  panel_pinned: boolean;
  temp_privacy_until: number | null;
  theme: string;
  exclude_from_capture: boolean;
  has_dropped_payload: boolean;
  auto_stealth_reason: string | null;
  game_suppressed: boolean;
  video_dimmed: boolean;
  auto_privacy_closed: boolean;
  pending_approval: ActionProposal | null;
  unread_async_count: number;
  agent_status: AgentStatus;
  /** The conversations an agent is working in. */
  agent_running_sessions: string[];
  /** Agents mode is switched on in the panel (the orb keeps its agent look meanwhile). */
  agent_enabled: boolean;
  /** Unified 4-mode interaction routing state (`fast` / `deep` / `voice` / `control`). */
  interaction_mode?: InteractionMode;
  /** Whether the reserved `control` mode entry is shown for debugging. */
  show_control_mode_debug?: boolean;
  /** Thinking depth for chat and agent replies; null leaves the model's default. */
  thinking_level: ThinkingLevel | null;
  focus_until?: number | null;
  focus_label?: string | null;
  orb_anchor?: string;
  orb_edge_pos?: number | null;
  /** A conversation Glimpse filled on its own (insight, small talk, background task), parked
   * until the user opens it so the conversation in the panel stays where it is. */
  unread_session_id: string | null;
  unread_session_title: string | null;
}

export type ThinkingLevel = "low" | "medium" | "high";

export type AgentMode = "Plan" | "ReadOnly" | "Default" | "Auto" | "Turbo";
export type AgentStatus = "Off" | "Running" | "WaitingApproval";

/** One tool call; stored in history as a `role = "tool"` message with this JSON. */
export interface ToolCard {
  id: string;
  tool: string;
  summary: string;
  detail: string | null;
  status: "running" | "pending" | "done" | "error" | "denied" | "undone";
  output: string | null;
  note: string | null;
  /** Present on an addition the user can take back (`resolveToolCard(…, "undo")`). */
  undo?: unknown;
  /** Present on a chat change waiting for the user's confirmation. */
  confirm?: unknown;
}

/** A chat tool card as it runs (`glimpse://chat-tool`). */
export interface ChatToolEvent {
  request_id: string;
  session_id: string;
  card: ToolCard;
}

export type AgentEvent =
  | { kind: "delta"; session_id: string; step_id: string; text: string }
  | { kind: "tool"; session_id: string; card: ToolCard }
  /** `stopped`: you ended the run before it was through. */
  | { kind: "done"; session_id: string; error: string | null; stopped: boolean }
  | { kind: "compacted"; session_id: string; summary: string }
  | { kind: "step_text"; session_id: string; step_id: string; text: string }
  | {
      kind: "budget";
      session_id: string;
      tokens_used: number;
      max_tokens: number;
      cost_micros: number;
      max_cost_micros: number;
      step: number;
      worktree_branch: string | null;
    };

export interface LayerTokens {
  system: number;
  project: number;
  skills: number;
  session: number;
}

export interface AgentCheckpoint {
  session_id: string;
  run_id: string;
  session_title: string;
  task: string;
  mode: AgentMode;
  goal: string | null;
  workspace: string;
  worktree_path: string | null;
  worktree_branch: string | null;
  worktree_repo: string | null;
  worktree_base_commit: string | null;
  step: number;
  tokens_used: number;
  cost_micros: number;
  max_tokens: number;
  max_cost_micros: number;
  status: "running" | "interrupted" | "budget_paused" | string;
  updated_at: number;
}

/** One row of the agent's `Checklist`; the card's `detail` holds the JSON array. */
export interface TodoItem {
  content: string;
  status: "pending" | "in_progress" | "done";
}

export interface AgentRequest {
  session_id: string;
  task: string;
}

export interface ConfigView {
  mode: AppMode;
  model_tier: ModelTier;
  provider: ProviderKind;
  base_url: string;
  light_model: string;
  deep_model: string;
  voice_model?: string;
  has_api_key: boolean;
  api_key_masked: string | null;
  daily_token_limit: number;
  daily_call_limit: number;
  auto_downgrade_on_limit: boolean;
  hotkey_summon: string;
  hotkey_stealth: string;
  hotkey_control?: string;
  autostart_silent: boolean;
  exclude_from_capture: boolean;
  theme: string;
  blacklist_processes: string[];
  blacklist_keywords: string[];
  pause_trigger_secs: number;
  proactive_cooldown_secs: number;
  sound_enabled: boolean;
  auto_memory_extract: boolean;
  chat_per_hour: number;
  agent_workspace: string;
  /** Isolate each writable Agent run inside its own git worktree and merge back when done. */
  agent_worktree_isolation: boolean;
  /** Per-run token budget cap for Agent runs (`0` = unlimited). */
  agent_max_tokens_per_run: number;
  /** Per-run cost budget cap in USD for Agent runs (`0` = unlimited). */
  agent_max_cost_usd_per_run: number;
  /** A problem a scan has already noted, seen again, goes straight to the agent. */
  auto_agent_on_repeat: boolean;
  /** Unpinned conversations untouched this many days are deleted; 0 keeps them all. */
  history_retention_days: number;
  /** Scans also glance at windows on the user's other virtual desktops when they change. */
  scan_other_desktops: boolean;
  /** Background scans read code, terminal and document windows as text and send smaller pictures. */
  scan_saver: boolean;
  /** On the battery, background scans space out, and stop when the charge runs low. */
  battery_saver: boolean;
  tip_pace: TipPace;
  /** OTA update channel: `"stable"` or `"beta"` (includes GitHub Pre-releases). */
  update_channel?: "stable" | "beta";
  /** Minutes between two looks for a newer version; 0 looks only when asked. */
  update_check_minutes: number;
}

export interface SaveConfigInput {
  mode: AppMode;
  model_tier: ModelTier;
  provider: ProviderKind;
  base_url: string;
  light_model: string;
  deep_model: string;
  voice_model?: string;
  api_key: string | null;
  clear_api_key?: boolean;
  daily_token_limit: number;
  daily_call_limit: number;
  auto_downgrade_on_limit: boolean;
  hotkey_summon: string;
  hotkey_stealth: string;
  hotkey_control?: string;
  autostart_silent: boolean;
  exclude_from_capture: boolean;
  theme: string;
  blacklist_processes: string[];
  blacklist_keywords: string[];
  pause_trigger_secs: number;
  proactive_cooldown_secs: number;
  sound_enabled: boolean;
  auto_memory_extract: boolean;
  chat_per_hour: number;
  agent_workspace: string;
  agent_worktree_isolation: boolean;
  agent_max_tokens_per_run: number;
  agent_max_cost_usd_per_run: number;
  /** A problem a scan has already noted, seen again, goes straight to the agent. */
  auto_agent_on_repeat: boolean;
  /** Unpinned conversations untouched this many days are deleted; 0 keeps them all. */
  history_retention_days: number;
  /** Scans also glance at windows on the user's other virtual desktops when they change. */
  scan_other_desktops: boolean;
  /** Background scans read code, terminal and document windows as text and send smaller pictures. */
  scan_saver: boolean;
  /** On the battery, background scans space out, and stop when the charge runs low. */
  battery_saver: boolean;
  tip_pace: TipPace;
  /** OTA update channel: `"stable"` or `"beta"`. */
  update_channel?: "stable" | "beta";
  update_check_minutes: number;
}

/** "user": chats, double-click scans, deep tasks · "auto": background scan tips and small talk. */
export type SessionOrigin = "user" | "auto";

export interface SessionItem {
  id: string;
  title: string;
  scene_tag: string;
  source_app: string;
  origin: SessionOrigin;
  /** The project the conversation is in. */
  project?: string | null;
  pinned: boolean;
  /** An agent's task in it is not done: at work, stopped halfway, or out of budget. */
  unfinished?: boolean;
  preview: string;
  matched_snippet?: string | null;
  created_at: number;
  updated_at: number;
}

export interface MemoryItem {
  id: string;
  category: string;
  scene: string;
  content: string;
  source: string;
  created_at: number;
  updated_at: number;
}

export interface UsageSummary {
  date: string;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  vision_calls: number;
  /** Prompt tokens the provider served from its prompt cache (part of input_tokens). */
  cached_tokens: number;
}

/** Tokens of a call or a sum of calls, by kind (`storage::ledger::Kinds`). */
export interface TokenKinds {
  /** Prompt tokens neither read from nor written to the cache. */
  input: number;
  cache_write: number;
  cache_read: number;
  reasoning: number;
  /** Output tokens other than reasoning. */
  output: number;
}

export interface LedgerTally {
  calls: number;
  kinds: TokenKinds;
  cost_micros: number;
  /** Calls of models without a price; their cost is missing from cost_micros. */
  unpriced_calls: number;
}

export interface LedgerPoint extends LedgerTally {
  start: number;
}

export interface LedgerQuery {
  from: number;
  to: number;
  /** 900, 1800, 3600 or 86400 seconds. */
  step: number;
  source?: string | null;
  model?: string | null;
}

export interface LedgerStatistics {
  total: LedgerTally;
  points: LedgerPoint[];
  by_model: [string, LedgerTally][];
  by_source: [string, LedgerTally][];
  covered_from: number | null;
}

export interface LedgerHeatmap {
  first_day: string;
  cells: number[][];
}

export interface WeekdayCellModel {
  weekday: number;
  hour: number;
  model: string;
  tokens: number;
}

export interface LedgerWeekdayHeatmap {
  tokens: number[][];
  calls: number[][];
  max: number;
  cell_models: WeekdayCellModel[];
}

export interface LedgerSessionSummary {
  session_id: string;
  title: string;
  source: string;
  updated_at: number;
  calls: number;
  turns: number;
  kinds: TokenKinds;
  cost_micros: number;
  unpriced_calls: number;
  models: string[];
  context_peak: number;
  turn_bars: number[];
}

export interface LedgerSessionTurn {
  id: number;
  ts: number;
  source: string;
  provider: string;
  model: string;
  kinds: TokenKinds;
  cost_micros: number | null;
  new_tokens: number;
  context: number;
  compacted: boolean;
  cache_expired: boolean;
}

export interface LedgerSessionDetail {
  session_id: string;
  title: string;
  updated_at: number;
  total: LedgerTally;
  by_model: [string, LedgerTally][];
  turns: LedgerSessionTurn[];
  context_limit: number;
}

export interface ScreenScanSummary {
  id: number;
  timestamp: number;
  app_name: string;
  window_title: string;
  scene: string;
  summary: string;
  did_speak: boolean;
}

/** Micro-dollars per million tokens; reasoning is billed as output. */
export interface ModelPricing {
  /** A model name, or a prefix ending in `*`. */
  model: string;
  input_micros: number;
  cache_write_micros: number;
  cache_read_micros: number;
  output_micros: number;
}

export interface ModelProfileView {
  id: string;
  name: string;
  provider: ProviderKind;
  base_url: string;
  light_model: string;
  deep_model: string;
  has_key: boolean;
  /** The setup in use is exactly this one. */
  active: boolean;
  /** Asked when the main connection is out. */
  backup: boolean;
}

/** One step of a recording. `kind` and what goes with it is handed back as it came, but for the text. */
export interface LessonStep {
  says: string;
  kind: "click" | "double_click" | "drag" | "scroll" | "type" | "keys" | "yours";
  app: string;
  title: string;
  /** What is typed; empty when the user fills it in each time. */
  text?: string;
  [rest: string]: unknown;
}

/** Something the user showed once and can have done again. */
export interface Lesson {
  id: string;
  name: string;
  steps: LessonStep[];
  created_at: number;
  ran_at: number | null;
}

export interface RecordingView {
  on: boolean;
  steps: number;
  last: string;
}

export interface CaptureAttachedEvent {
  session_id: string;
  app_name: string;
  window_title: string;
  scope: string;
  width: number;
  height: number;
  preview_data_url: string;
}

/** The pages of the small window. */
export type PanelTab = "chat" | "life" | "history" | "schedule" | "memory";

/** The parts of the schedule page. */
export type ScheduleView = "events" | "reminders" | "routines" | "made";

export type EventRepeat = "daily" | "workdays" | "weekly" | "biweekly" | "monthly" | "yearly";

export interface EventFields {
  title: string;
  /** Local time `2026-12-08 15:00`, or `2026-12-08` for an all-day event. */
  start: string;
  /** Written like `start`; the last day, included, for an all-day event. */
  end: string | null;
  repeat: EventRepeat | null;
  /** Last day a repeating event may be on. */
  until: string | null;
  location: string | null;
  notes: string | null;
}

/** An event kept in Glimpse, as it was entered. */
export interface OwnEvent extends EventFields {
  id: string;
  end: string;
}

/** One occurrence of an event. */
export interface CalendarEvent {
  id: string;
  title: string;
  start: string;
  end: string;
  start_at: number;
  repeat: EventRepeat | null;
  location: string | null;
  notes: string | null;
  /** The subscribed calendar it comes from, where it is read-only. */
  calendar: string | null;
}

export interface CalendarFeed {
  id: string;
  name: string;
  host: string;
  checked_at: number;
  error: string | null;
}

export interface CalendarSettings {
  feeds: CalendarFeed[];
  /** Minutes before an event starts that it is announced; negative when it is not. */
  alert_minutes: number;
  /** Minutes between two syncs of subscriptions and accounts; 0 syncs only when asked. */
  sync_minutes: number;
}

/** Whether a connected tool waits for the user's yes, runs at once or is not offered to the model. */
export type McpToolRule = "ask" | "allow" | "off";

export interface McpToolView {
  name: string;
  description: string;
  read_only: boolean;
  rule: McpToolRule;
  crud_category: CrudAction;
}

/** An MCP server the user connected. */
export interface McpServerView {
  name: string;
  /** The command line that starts it, tokens masked. */
  command: string;
  /** Names of the environment variables it gets. */
  env: string[];
  enabled: boolean;
  starting: boolean;
  /** How a slow start is going: `已 35 秒 · <its last line>`. */
  progress: string | null;
  /** Why it did not start or went down, often several lines with the end of its stderr. */
  error: string | null;
  tools: McpToolView[];
  /** Roughly what its tools add to every request. */
  tokens: number;
}

export interface LifeNote {
  id: string;
  content: string;
  done: boolean;
  reminder_label?: string | null;
  created_at: number;
  /** `YYYY-MM-DD`, when the todo is due. */
  due_date: string | null;
  /** `HH:MM` on `due_date`. */
  due_time: string | null;
  /** 0 normal · 1 important · 2 urgent. */
  priority: number;
  /** The list it belongs to; `null` is the default list. */
  list_name: string | null;
  done_at: number | null;
}

export interface HabitItem {
  id: string;
  title: string;
  streak: number;
  done_today: boolean;
  last_done_day: string | null;
}

export interface CountdownItem {
  id: string;
  title: string;
  target_date: string; // YYYY-MM-DD
}

export interface EveningSummary {
  day: string;
  line: string;
  highlights: string[];
  generated_at: number;
}

export interface AutoCareItem {
  id: string;
  kind: "workspace" | "reminder" | "memory";
  title: string;
  detail?: string | null;
  workspace_path?: string | null;
  source_path?: string | null;
  preview?: string | null;
  apply_task?: string | null;
  created_at: number;
}

export interface LifeOverview {
  notes: LifeNote[];
  habits: HabitItem[];
  countdowns: CountdownItem[];
  evening_summary: EveningSummary | null;
  auto_care: AutoCareItem[];
}

export interface ReleaseItem {
  version: string;
  title: string;
  notes: string;
  page_url: string;
  installer_url: string | null;
  is_prerelease: boolean;
  published_at: string;
  is_current: boolean;
  newer: boolean;
}

export interface HardwareProfile {
  total_ram_gb: number;
  cpu_cores: number;
  gpu_name: string;
  vram_gb: number | null;
}

export interface LocalModelSpec {
  id: string;
  name: string;
  kind: "asr" | "kws" | "tts" | "vision" | "control";
  size_mb: number;
  min_ram_gb: number;
  min_vram_gb: number;
  source_url: string;
  sha256: string | null;
  recommendation: string;
  installed: boolean;
}

export interface LocalEndpointProbe {
  service: string;
  base_url: string;
  online: boolean;
  models: string[];
  latency_ms: number;
}

export interface UpdateCheckInfo {
  current: string;
  latest: string;
  newer: boolean;
  page_url: string;
  notes: string;
  installer_url: string | null;
  channel?: "stable" | "beta";
  is_prerelease?: boolean;
}

export type EntryTargetKind = "auto" | "event" | "note" | "habit" | "countdown" | "reminder" | "routine" | "project";

/** Something typed on another page for Glimpse to file. */
export interface AssistantEntryRequest {
  target: EntryTargetKind;
  rawText: string;
  whenHint?: string;
}

export type ReminderRepeat = "daily" | "workdays" | "weekly" | "monthly";

export interface ReminderItem {
  id: string;
  due_at: number;
  text: string;
  repeat?: ReminderRepeat | null;
  session_id?: string | null;
}

/** `watch` has no time: it runs when new documents land in the routine's folder. */
export type RoutineRepeat = "hourly" | "daily" | "workdays" | "weekends" | "weekly" | "monthly" | "watch";

/** `next_at` of a `watch` routine that is switched on. */
export const ROUTINE_WATCHING = 253_402_300_799;

/** A prompt the user scheduled; it runs on its own when it falls due. */
export interface Routine {
  id: string;
  name: string;
  prompt: string;
  /** The first run, local `YYYY-MM-DD HH:MM`; repeats keep its time, weekday or day. */
  start: string;
  /** `null` runs once. */
  repeat: RoutineRepeat | null;
  /** The schedule in words: `工作日 08:30`. */
  when: string;
  /** Unix seconds of the next run; `null` while switched off. */
  next_at: number | null;
  running: boolean;
  last_run_at: number | null;
  /** What came of the last run, in a few words. */
  last_note: string | null;
  last_failed: boolean;
  /** The conversation that holds the last result. */
  last_session_id: string | null;
  /** The folder a `watch` routine keeps an eye on. */
  folder: string | null;
  /** The colleague that runs it, in its own role. */
  bot_id: string | null;
  /** Optional webpage URL watched for content changes. */
  watch_url: string | null;
}

/** A finished piece a routine left in Make. */
export interface Artifact {
  id: string;
  title: string;
  /** Markdown. */
  body: string;
  routine_id: string | null;
  session_id: string | null;
  created_at: number;
  updated_at: number;
}

/** What a save sets; a missing field stays as it is. `at` takes 08:30, 明天 09:00, 周五 17:00 or a full date. */
export interface RoutineFields {
  name?: string | null;
  prompt?: string | null;
  at?: string | null;
  /** A `RoutineRepeat`, or `none` to run once. */
  repeat?: string | null;
  folder?: string | null;
  /** The colleague that runs it; empty hands it back to Glimpse. */
  bot_id?: string | null;
  /** Webpage URL to monitor; empty clears it. */
  watch_url?: string | null;
}

/** A city picked in Settings. */
export interface Place {
  name: string;
  region: string;
  lat: number;
  lon: number;
}

export interface PlaceInfo extends Place {
  /** Found from the IP address rather than picked in Settings. */
  auto: boolean;
}

export interface TodayWeather {
  temp: number;
  feels: number;
  humidity: number;
  wind: number;
  code: number;
  text: string;
  is_day: boolean;
  days: { date: string; code: number; text: string; max: number; min: number; rain: number | null }[];
  hours: { time: string; temp: number; code: number; rain: number | null }[];
  sunrise: string | null;
  sunset: string | null;
  uv_max: number | null;
  aqi: number | null;
  aqi_text: string | null;
  pm25: number | null;
}

export interface TodayInsight {
  line: string;
  tips: string[];
}

export interface TodayBrief {
  day: string;
  place: PlaceInfo | null;
  place_error: string | null;
  weather: TodayWeather | null;
  news: { items: string[]; link: string | null; source: string } | null;
  history: { year: string; title: string; link: string | null }[];
  quote: { text: string; from: string } | null;
  insight: TodayInsight | null;
  fetched_at: number;
}

/** A file the agent changed in its latest run. */
export interface FileChange {
  kind: "新建" | "修改" | "删除";
  path: string;
  added: number;
  removed: number;
}

export interface FocusTimerState {
  label: string;
  ends_at: number;
  total_secs?: number;
  dnd?: boolean;
}

export interface EntryReceipt {
  summary: string;
  targetTab: PanelTab;
}

export interface ChatWebStep {
  kind: "search" | "fetch";
  target: string;
  title?: string;
  url?: string;
  snippet?: string;
}

export interface ChatWebEvent {
  request_id: string;
  session_id: string;
  step: ChatWebStep;
}

export interface VoiceBriefEvent {
  session_id: string;
  delta: string;
  done: boolean;
  error: string | null;
  spoken_by_backend?: boolean;
  should_speak?: boolean;
}

export interface MicCalibrationResult {
  device: string;
  noise_floor: number;
  speech_peak: number;
  snr_db: number;
  recommended_sensitivity: "sensitive" | "balanced" | "strict" | string;
  summary: string;
}

export interface LiveTranscriptLine {
  id: string;
  time: string;
  speaker: string;
  text: string;
  action_item?: string | null;
  source_mode?: string;
}

export interface VoiceDuplexEvent {
  active: boolean;
  phase: "listening" | "speaking" | "interrupted" | "idle" | string;
  turns: number;
}

export interface VoiceRewriteEvent {
  original: string;
  instruction: string;
  rewritten: string;
  mode: string;
}

/** A change in some conversation that waits for the user to confirm it. */
export interface PendingCard {
  session_id: string;
  session_title: string;
  card: ToolCard;
  written_at: number;
}

/** Which apps were in front over a span, from window titles only. */
export interface ActivityPulse {
  active_secs: number;
  apps: { app: string; secs: number }[];
  first: number | null;
  last: number | null;
}

/** What a background scan concluded. */
export interface ScanDecision {
  ts: number;
  app: string;
  title: string;
  decision: "tip" | "aside" | "chat" | "silent" | "held" | "privacy" | "error";
  note: string | null;
}

/** A colleague called with `@handle` in Agents mode. */
export interface Bot {
  id: string;
  handle: string;
  /** The role in a word or two. */
  name: string;
  rules: string;
  tier: "light" | "deep" | string;
  /** The most it may do; a stricter mode the user chose wins. */
  mode: AgentMode;
  builtin: boolean;
  /** The avatar, `shape:color`; empty draws one from the handle. */
  look: string;
}

/** The built-in browser beside the conversation in the big window. */
export interface BrowserTab {
  id: string;
  url: string;
  title: string;
  loading: boolean;
  /** `"user"` or `"agent"`: isolated tabs so the user and Agent never fight over the same page. */
  owner: "user" | "agent" | string;
}

export interface BrowserState {
  url: string;
  title: string;
  loading: boolean;
  /** The panel should be open. */
  open: boolean;
  /** An agent has been working the page lately. */
  agent: boolean;
  /** The user has taken over; the agent waits. */
  paused: boolean;
  active_tab: string | null;
  agent_tab: string | null;
  tabs: BrowserTab[];
  /** Most recent completed download summary (saved to project folder & recorded as Artifact). */
  last_download: string | null;
}

export interface BrowserPageClip {
  url: string;
  title: string;
  text: string;
  selection: string;
}

/** Bots together: a goal the lead split into task cards for them, or a group that keeps talking. */
export interface Team {
  id: string;
  kind: "work" | "chat";
  /** The name, if it is a group. */
  goal: string;
  lead_id: string;
  members: string[];
  project_id?: string | null;
  status: "planning" | "running" | "summarizing" | "done" | "stopped" | "failed" | "open" | "talking";
  note: string;
  summary: string;
  summary_session: string | null;
  created_at: number;
  updated_at: number;
}

export interface TemplateImportReport {
  skills_imported: number;
  skills_skipped: number;
  bots_imported: number;
  bots_skipped: number;
  projects_imported: number;
  projects_skipped: number;
  routines_imported: number;
  routines_skipped: number;
}

export interface TeamTask {
  id: string;
  team_id: string;
  seq: number;
  subject: string;
  description: string;
  blocked_by: number[];
  assignee: string | null;
  status: "pending" | "in_progress" | "completed" | "failed";
  owner: string | null;
  session_id: string | null;
  result: string;
  updated_at: number;
}

export interface TeamMessage {
  id: string;
  team_id: string;
  sender: string;
  /** `null` is everyone. In a group it is private, and can be for several: ids with commas between them. */
  recipient: string | null;
  content: string;
  created_at: number;
  /** A bot began to talk here by itself. */
  opens: boolean;
  /** How many tools a bot used to say this. */
  did: number;
}

export interface TeamBoard {
  team: Team;
  tasks: TeamTask[];
  messages: TeamMessage[];
  /** The conversation each bot follows a group in. */
  seats: {
    bot_id: string;
    session_id: string;
    /** The private talk it is speaking in right now, by who is in it. */
    to: string | null;
  }[];
}

/** A colleague's own conversation and its last word. */
export interface BotThread {
  bot_id: string;
  session_id: string;
  updated_at: number;
  last_role: "user" | "assistant" | null;
  last_text: string | null;
}

/** Conversations grouped with their own folder, instructions and memory. */
export interface Project {
  id: string;
  name: string;
  workspace: string | null;
  instructions: string;
  /** Runs in the project also see the personal memory. */
  inherit_memory: boolean;
  archived: boolean;
  created_at: number;
  sessions: number;
}

export interface ProjectFields {
  id: string | null;
  name: string;
  workspace: string | null;
  instructions: string;
  inherit_memory: boolean;
}

export interface Backup {
  name: string;
  /** before-upgrade, weekly, manual or before-restore. */
  reason: string;
  created_at: number;
  bytes: number;
}

export interface ProjectMemory {
  id: string;
  project_id: string;
  content: string;
  created_at: number;
}

export interface RemoteNodeStatus {
  version: string;
  hostname: string;
  platform: string;
  uptime_secs: number;
  running_tasks: number;
  pending_sync_tasks: number;
  total_tasks: number;
  active_routines: number;
  active_watches: number;
  backup_count: number;
  backup_total_bytes: number;
  last_backup_at: number | null;
}

export interface RemoteNodeTask {
  id: string;
  kind: "dispatch" | "routine" | string;
  title: string;
  prompt: string;
  bot_handle: string | null;
  status: "queued" | "running" | "done" | "failed" | string;
  output: string | null;
  error: string | null;
  synced: boolean;
  created_at: number;
  finished_at: number | null;
}

export interface RemoteNodeBackup {
  name: string;
  bytes: number;
  uploaded_at: number;
}

export interface NodeView {
  enabled: boolean;
  url: string;
  has_token: boolean;
  token_masked: string | null;
  auto_sync_backup: boolean;
  auto_sync_routines: boolean;
  last_backup_synced: string | null;
  last_sync_at: number | null;
  online: boolean;
  error: string | null;
  status: RemoteNodeStatus | null;
  tasks: RemoteNodeTask[];
  backups: RemoteNodeBackup[];
}

export interface SaveNodeConfigInput {
  enabled: boolean;
  url: string;
  token?: string | null;
  clear_token?: boolean;
  auto_sync_backup: boolean;
  auto_sync_routines: boolean;
}

export interface MeetingMinutesResult {
  title: string;
  speakers: string[];
  todos_added: string[];
}

export type PermDecision = "deny" | "ask" | "allow";
export type CrudAction = "read" | "create" | "update" | "delete";

export type PermissionDomain =
  | "calendar_local"
  | "calendar_google"
  | "calendar_outlook"
  | "calendar_icloud"
  | "todo_local"
  | "todo_google"
  | "todo_outlook"
  | "todo_icloud"
  | "life"
  | "memory"
  | "knowledge"
  | "routines"
  | "browser";

export type DomainCrudRule = Record<CrudAction, PermDecision>;
export type DomainPermissionsMatrix = Record<PermissionDomain, DomainCrudRule>;

export type SyncProvider = "google" | "outlook" | "icloud";

export interface SyncCollection {
  id: string;
  name: string;
  kind: "calendar" | "tasks" | string;
  read_only: boolean;
  supports_vtodo: boolean;
}

export interface SyncAccountView {
  id: string;
  provider: SyncProvider;
  label: string;
  collections: SyncCollection[];
  selected_calendar_ids: string[];
  selected_task_list_ids: string[];
  vtodo_supported: boolean;
  vtodo_note: string | null;
  last_synced_at: number | null;
  sync_status: string;
  last_error: string | null;
  created_at: number;
}

export interface SyncedItem {
  id: string;
  account_id: string;
  provider: SyncProvider;
  item_kind: "event" | "task" | string;
  list_id: string;
  remote_id: string;
  title: string;
  notes: string | null;
  start_ts: number | null;
  end_ts: number | null;
  all_day: boolean;
  due_date: string | null;
  done: boolean;
  etag: string | null;
  raw_url: string | null;
  updated_at: number;
}

export type SelectionTriggerMode = "direct" | "modifier";
export type SelectionModifier = "ctrl" | "alt" | "shift";
/** `stable`: both at once, and the light model when neither answers. */
export type SelectionTranslatePriority = "stable" | "google_first" | "microsoft_first";

export interface SelectionMenuConfig {
  enabled: boolean;
  trigger_mode: SelectionTriggerMode;
  modifier: SelectionModifier;
  default_target_lang: string;
  engine_priority: SelectionTranslatePriority;
  process_blacklist: string[];
  fullscreen_silent: boolean;
}

export type NotifyWay = "system" | "orb" | "both" | "off";

export interface NotifyRule {
  way: NotifyWay;
  /** `away`: only while another program is in front. */
  when: "away" | "always";
}

export type NotifyTopic = "chat" | "agent" | "bots" | "team" | "group" | "routine" | "reminder" | "ask";

/** How and when each part of Glimpse tells you something. */
export type NotifyConfig = Record<NotifyTopic, NotifyRule> & {
  /** Work that was through sooner is not worth a word. */
  min_secs: number;
};

/** Whether and how often the bots begin to talk by themselves while nothing goes on. */
export interface BotsTalkConfig {
  on: boolean;
  every_minutes: number;
  /** How often they may speak up in a day. */
  per_day: number;
}

export interface SelectionPopupPayload {
  id: number;
  text: string;
  app_name: string;
  x: number;
  y: number;
  theme: string;
  default_target_lang: string;
  engine_priority: SelectionTranslatePriority;
}

export interface TranslateResult {
  translated_text: string;
  detected_lang: string;
  target_lang: string;
  provider: "Google" | "Microsoft" | string;
}

export interface SelectionAiDelta {
  request_id: string;
  delta: string;
  done: boolean;
  error: string | null;
  provider: string;
}

export interface TranslateEngineCheck {
  google_ok: boolean;
  google_detail: string;
  microsoft_ok: boolean;
  microsoft_detail: string;
}
