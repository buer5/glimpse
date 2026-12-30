use crate::win::crypto::{decrypt_secret, encrypt_secret, mask_secret};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum AppMode {
    NormalScan,
    ManualOnly,
    PrivacyClosed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ModelTier {
    Light,
    Deep,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProviderKind {
    OpenAiCompatible,
    Gemini,
    Claude,
}

/// First-class 4-mode interaction routing enum (`fast` / `deep` / `voice` / `control`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractionMode {
    #[default]
    Fast,
    Deep,
    Voice,
    Control,
}

impl InteractionMode {
    /// Maps legacy `sessions.agent` (`false`/`true`) to the corresponding first-class mode.
    pub fn from_legacy_agent(is_agent: bool) -> Self {
        if is_agent { Self::Deep } else { Self::Fast }
    }

    pub fn is_deep(self) -> bool {
        self == Self::Deep
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Deep => "deep",
            Self::Voice => "voice",
            Self::Control => "control",
        }
    }
}

/// Isolated backend type for Computer Use (`control` mode).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UseApiBackend {
    #[default]
    Cloud,
    Local,
}

/// Planner routing strategy for `UseAPI` & built-in `ComputerUse` tool.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UseApiRoutingMode {
    CloudOnly,
    LocalOnly,
    #[default]
    Hybrid,
}

/// Safety gate tier for desktop automation execution.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlSafetyTier {
    DryRun,
    ConfirmEvery,
    #[default]
    GuardedAuto,
}

fn default_hotkey_control() -> String {
    "Alt+Shift+C".to_string()
}

fn default_use_api_concurrency() -> u32 {
    2
}

fn default_use_api_rpm() -> u32 {
    30
}

fn default_use_api_local_url() -> String {
    "http://127.0.0.1:11434/v1".to_string()
}

fn default_use_api_max_cost_usd() -> f64 {
    1.0
}

fn default_use_api_max_steps() -> u32 {
    30
}

fn default_provider() -> ProviderKind {
    ProviderKind::OpenAiCompatible
}

/// Dedicated `UseAPI` configuration channel, decoupled from the main chat/agent API.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UseApiConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub backend: UseApiBackend,
    #[serde(default = "default_provider")]
    pub cloud_provider: ProviderKind,
    #[serde(default)]
    pub cloud_base_url: String,
    #[serde(default)]
    pub cloud_model: String,
    /// Encrypted independently via Windows DPAPI (`win::crypto::encrypt_secret`).
    #[serde(default)]
    pub cloud_api_key_encrypted: Option<String>,
    #[serde(default = "default_use_api_concurrency")]
    pub cloud_concurrency: u32,
    #[serde(default = "default_use_api_rpm")]
    pub cloud_rate_limit_rpm: u32,
    #[serde(default = "default_use_api_local_url")]
    pub local_base_url: String,
    #[serde(default)]
    pub local_model: String,
    #[serde(default = "default_use_api_max_cost_usd")]
    pub max_cost_usd_per_task: f64,
    #[serde(default = "default_use_api_max_steps")]
    pub max_steps_per_task: u32,
    /// Controls whether the reserved `control` mode entry is visible (marked as in-development).
    #[serde(default)]
    pub show_control_mode_debug: bool,
    /// Routing policy (`cloud_only` | `local_only` | `hybrid`).
    #[serde(default)]
    pub routing_mode: UseApiRoutingMode,
    /// Interactive safety tier (`dry_run` | `confirm_every` | `guarded_auto`).
    #[serde(default)]
    pub safety_tier: ControlSafetyTier,
    /// Soft clicks as Skydive's pointer moves about.
    #[serde(default)]
    pub sounds: bool,
}

impl Default for UseApiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: UseApiBackend::Cloud,
            cloud_provider: ProviderKind::OpenAiCompatible,
            cloud_base_url: String::new(),
            cloud_model: String::new(),
            cloud_api_key_encrypted: None,
            cloud_concurrency: default_use_api_concurrency(),
            cloud_rate_limit_rpm: default_use_api_rpm(),
            local_base_url: default_use_api_local_url(),
            local_model: String::new(),
            max_cost_usd_per_task: default_use_api_max_cost_usd(),
            max_steps_per_task: default_use_api_max_steps(),
            show_control_mode_debug: false,
            routing_mode: UseApiRoutingMode::Hybrid,
            safety_tier: ControlSafetyTier::GuardedAuto,
            sounds: false,
        }
    }
}

/// Safe DTO exposed to the frontend (never leaks raw encrypted or plaintext API key).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UseApiConfigView {
    pub enabled: bool,
    pub backend: UseApiBackend,
    pub cloud_provider: ProviderKind,
    pub cloud_base_url: String,
    pub cloud_model: String,
    pub has_cloud_api_key: bool,
    pub cloud_api_key_masked: Option<String>,
    pub cloud_concurrency: u32,
    pub cloud_rate_limit_rpm: u32,
    pub local_base_url: String,
    pub local_model: String,
    pub max_cost_usd_per_task: f64,
    pub max_steps_per_task: u32,
    pub show_control_mode_debug: bool,
    #[serde(default)]
    pub routing_mode: UseApiRoutingMode,
    #[serde(default)]
    pub safety_tier: ControlSafetyTier,
    #[serde(default)]
    pub sounds: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveUseApiInput {
    pub enabled: bool,
    pub backend: UseApiBackend,
    pub cloud_provider: ProviderKind,
    pub cloud_base_url: String,
    pub cloud_model: String,
    /// `Some(non_empty)` replaces the DPAPI-encrypted key; `None`/empty preserves it.
    pub cloud_api_key: Option<String>,
    pub clear_cloud_api_key: Option<bool>,
    pub cloud_concurrency: u32,
    pub cloud_rate_limit_rpm: u32,
    pub local_base_url: String,
    pub local_model: String,
    pub max_cost_usd_per_task: f64,
    pub max_steps_per_task: u32,
    pub show_control_mode_debug: bool,
    #[serde(default)]
    pub routing_mode: Option<UseApiRoutingMode>,
    #[serde(default)]
    pub safety_tier: Option<ControlSafetyTier>,
    #[serde(default)]
    pub sounds: Option<bool>,
}

impl UseApiConfig {
    pub fn to_view(&self) -> UseApiConfigView {
        let masked = self
            .cloud_api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|enc| decrypt_secret(enc).ok())
            .map(|plain| mask_secret(&plain));
        UseApiConfigView {
            enabled: self.enabled,
            backend: self.backend,
            cloud_provider: self.cloud_provider,
            cloud_base_url: self.cloud_base_url.clone(),
            cloud_model: self.cloud_model.clone(),
            has_cloud_api_key: masked.is_some(),
            cloud_api_key_masked: masked,
            cloud_concurrency: self.cloud_concurrency,
            cloud_rate_limit_rpm: self.cloud_rate_limit_rpm,
            local_base_url: self.local_base_url.clone(),
            local_model: self.local_model.clone(),
            max_cost_usd_per_task: self.max_cost_usd_per_task,
            max_steps_per_task: self.max_steps_per_task,
            show_control_mode_debug: self.show_control_mode_debug,
            routing_mode: self.routing_mode,
            safety_tier: self.safety_tier,
            sounds: self.sounds,
        }
    }

    pub fn apply_input(&mut self, input: SaveUseApiInput) -> Result<(), String> {
        self.enabled = input.enabled;
        self.backend = input.backend;
        self.cloud_provider = input.cloud_provider;
        self.cloud_base_url = input.cloud_base_url.trim().trim_end_matches('/').to_string();
        self.cloud_model = input.cloud_model.trim().to_string();
        self.cloud_concurrency = input.cloud_concurrency.clamp(1, 16);
        self.cloud_rate_limit_rpm = input.cloud_rate_limit_rpm.clamp(1, 600);
        self.local_base_url = input.local_base_url.trim().trim_end_matches('/').to_string();
        self.local_model = input.local_model.trim().to_string();
        self.max_cost_usd_per_task = if input.max_cost_usd_per_task.is_finite() && input.max_cost_usd_per_task > 0.0 {
            input.max_cost_usd_per_task.min(100.0)
        } else {
            0.0
        };
        self.max_steps_per_task = input.max_steps_per_task.min(500);
        self.show_control_mode_debug = input.show_control_mode_debug;
        if let Some(rm) = input.routing_mode {
            self.routing_mode = rm;
        }
        if let Some(st) = input.safety_tier {
            self.safety_tier = st;
        }
        if let Some(sounds) = input.sounds {
            self.sounds = sounds;
        }

        if input.clear_cloud_api_key.unwrap_or(false) {
            self.cloud_api_key_encrypted = None;
        } else if let Some(raw_key) = input.cloud_api_key {
            let trimmed = raw_key.trim();
            if !trimmed.is_empty() {
                self.cloud_api_key_encrypted = Some(encrypt_secret(trimmed)?);
            }
        }
        Ok(())
    }
}

/// A city picked in Settings for Today and weather lookups.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Place {
    pub name: String,
    /// `江苏 · 中国`, shown under the name.
    #[serde(default)]
    pub region: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VoiceConfig {
    #[serde(default)]
    pub wake_enabled: bool,
    #[serde(default = "default_wake_phrases")]
    pub wake_phrases: String,
    #[serde(default = "default_voice_sensitivity")]
    pub sensitivity: String,
    #[serde(default = "default_true")]
    pub ptt_enabled: bool,
    #[serde(default = "default_ptt_hotkey")]
    pub ptt_hotkey: String,
    #[serde(default = "default_true")]
    pub asr_idle_unload: bool,
    #[serde(default = "default_true")]
    pub auto_pause_in_meeting: bool,
    #[serde(default = "default_true")]
    pub voice_safe_guard: bool,
    #[serde(default = "default_voice_model_dir")]
    pub model_dir: String,
    #[serde(default = "default_active_kws_id")]
    pub active_kws_id: String,
    #[serde(default = "default_active_asr_id")]
    pub active_asr_id: String,
    /// Read answers aloud when the question came by voice.
    #[serde(default = "default_true")]
    pub speak_replies: bool,
    /// TTS voice: Edge Neural short name (`zh-CN-XiaoxiaoNeural`, etc.), `"local"`, or `"sapi"`.
    #[serde(default = "default_tts_voice")]
    pub tts_voice: String,
    #[serde(default = "default_active_tts_id")]
    pub active_tts_id: String,
    /// Continuous wake-free follow-up window after a voice reply (seconds; 0 disables).
    #[serde(default = "default_follow_up_secs")]
    pub follow_up_secs: u8,
    /// Allow speaking directly to interrupt active TTS playback.
    #[serde(default = "default_true")]
    pub barge_in_enabled: bool,
    /// Cancel speaker playback echo from microphone input during voice duplex and live meetings.
    #[serde(default = "default_true")]
    pub aec_enabled: bool,
    /// Show voice island subtitles silently without playing TTS audio.
    #[serde(default)]
    pub silent_subtitle: bool,
    /// Automatically attach active window screenshot when visual cues are spoken.
    #[serde(default = "default_true")]
    pub screen_vision_auto: bool,
    /// Stream Stage-1 reply sentences directly into TTS for low first-audio latency.
    #[serde(default = "default_true")]
    pub sentence_streaming_tts: bool,
    /// Remove spoken filler words such as "嗯 / 那个 / 就是说" from ASR output.
    #[serde(default = "default_true")]
    pub filler_cleanup: bool,
    /// TTS playback speed multiplier (`0.85..=1.3`).
    #[serde(default = "default_tts_speed")]
    pub tts_speed: f32,
    /// Kokoro speaker preset ID (`zf_xiaobei`, `zf_xiaoni`, `zm_yunjian`, `zm_yunxi`, `af_heart`).
    #[serde(default = "default_kokoro_speaker")]
    pub kokoro_speaker: String,
    /// Preferred microphone device name (empty uses Windows `WAVE_MAPPER`).
    #[serde(default)]
    pub mic_device: String,
    /// Personal voice lexicon rules (`from => to`, one per line).
    #[serde(default)]
    pub lexicon_rules: String,
    /// Global shortcut for select-to-rewrite / external dictation.
    #[serde(default = "default_hotkey_rewrite")]
    pub hotkey_rewrite: String,
    /// Global shortcut to toggle full-duplex voice call mode.
    #[serde(default = "default_hotkey_duplex")]
    pub hotkey_duplex: String,
    /// Global shortcut to open live dual-channel transcript view.
    #[serde(default = "default_hotkey_transcript")]
    pub hotkey_transcript: String,
    /// Capsule orb anchor edge (`left`, `right`, `top`, `bottom`, or legacy corner names).
    #[serde(default = "default_orb_anchor")]
    pub orb_anchor: String,
    /// Normalized position along the anchored screen edge (`0.0..=1.0`).
    #[serde(default)]
    pub orb_edge_pos: Option<f64>,
}

fn default_tts_voice() -> String {
    "zh-CN-XiaoxiaoNeural".to_string()
}

fn default_active_tts_id() -> String {
    "tts-kokoro-zh-en".to_string()
}

fn default_follow_up_secs() -> u8 {
    6
}

fn default_tts_speed() -> f32 {
    1.0
}

fn default_kokoro_speaker() -> String {
    "zf_xiaobei".to_string()
}

fn default_hotkey_rewrite() -> String {
    "Alt+D".to_string()
}

fn default_hotkey_duplex() -> String {
    "Alt+C".to_string()
}

fn default_hotkey_transcript() -> String {
    "Alt+M".to_string()
}

fn default_orb_anchor() -> String {
    "bottom-left".to_string()
}

fn default_wake_phrases() -> String {
    "嗨闪念, Hey Glimpse".to_string()
}

fn default_voice_sensitivity() -> String {
    "balanced".to_string()
}

fn default_ptt_hotkey() -> String {
    "Alt+V".to_string()
}

pub fn default_voice_model_dir() -> String {
    if std::path::Path::new("D:\\").exists() {
        "D:\\GlimpseModels".to_string()
    } else {
        app_data_dir().join("models").to_string_lossy().to_string()
    }
}

fn default_active_kws_id() -> String {
    "kws-bilingual-std".to_string()
}

fn default_active_asr_id() -> String {
    "asr-sensevoice-small".to_string()
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            wake_enabled: false,
            wake_phrases: default_wake_phrases(),
            sensitivity: default_voice_sensitivity(),
            ptt_enabled: true,
            ptt_hotkey: default_ptt_hotkey(),
            asr_idle_unload: true,
            auto_pause_in_meeting: true,
            voice_safe_guard: true,
            model_dir: default_voice_model_dir(),
            active_kws_id: default_active_kws_id(),
            active_asr_id: default_active_asr_id(),
            speak_replies: true,
            tts_voice: default_tts_voice(),
            active_tts_id: default_active_tts_id(),
            follow_up_secs: default_follow_up_secs(),
            barge_in_enabled: true,
            aec_enabled: true,
            silent_subtitle: false,
            screen_vision_auto: true,
            sentence_streaming_tts: true,
            filler_cleanup: true,
            tts_speed: default_tts_speed(),
            kokoro_speaker: default_kokoro_speaker(),
            mic_device: String::new(),
            lexicon_rules: String::new(),
            hotkey_rewrite: default_hotkey_rewrite(),
            hotkey_duplex: default_hotkey_duplex(),
            hotkey_transcript: default_hotkey_transcript(),
            orb_anchor: default_orb_anchor(),
            orb_edge_pos: None,
        }
    }
}

/// Configuration for the optional 24/7 lightweight Linux node (LAN / Tailscale only).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub token_encrypted: Option<String>,
    #[serde(default = "default_true")]
    pub auto_sync_backup: bool,
    #[serde(default = "default_true")]
    pub auto_sync_routines: bool,
    #[serde(default)]
    pub last_backup_synced: Option<String>,
    #[serde(default)]
    pub last_sync_at: Option<i64>,
}

impl Default for NodeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            token_encrypted: None,
            auto_sync_backup: true,
            auto_sync_routines: true,
            last_backup_synced: None,
            last_sync_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub mode: AppMode,
    pub model_tier: ModelTier,
    pub provider: ProviderKind,
    pub base_url: String,
    pub light_model: String,
    pub deep_model: String,
    #[serde(default)]
    pub voice_model: String,
    pub api_key_encrypted: Option<String>,
    pub daily_token_limit: u64,
    pub daily_call_limit: u32,
    pub auto_downgrade_on_limit: bool,
    pub hotkey_summon: String,
    pub hotkey_stealth: String,
    #[serde(default = "default_hotkey_control")]
    pub hotkey_control: String,
    pub autostart_silent: bool,
    pub exclude_from_capture: bool,
    pub theme: String,
    pub blacklist_processes: Vec<String>,
    pub blacklist_keywords: Vec<String>,
    #[serde(default = "default_pause_secs")]
    pub pause_trigger_secs: u32,
    #[serde(default = "default_cooldown_secs")]
    pub proactive_cooldown_secs: u32,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_memory_extract: bool,
    /// Upper bound of unprompted small-talk lines per hour; 0 turns small talk off.
    #[serde(default = "default_chat_per_hour")]
    pub chat_per_hour: u32,
    /// Agent Auto mode runs edits and commands freely only inside this folder.
    #[serde(default = "default_agent_workspace")]
    pub agent_workspace: String,
    /// Isolate each writable Agent run inside its own git worktree and merge back when done.
    #[serde(default = "default_true")]
    pub agent_worktree_isolation: bool,
    /// Per-run token budget cap for Agent runs (`0` = unlimited).
    #[serde(default)]
    pub agent_max_tokens_per_run: u64,
    /// Per-run cost budget cap in USD for Agent runs (`0.0` = unlimited).
    #[serde(default)]
    pub agent_max_cost_usd_per_run: f64,
    /// A problem a scan has already noted, seen again, goes straight to the agent.
    #[serde(default = "default_true")]
    pub auto_agent_on_repeat: bool,
    /// Scans also glance at windows on the user's other virtual desktops when they change.
    #[serde(default = "default_true")]
    pub scan_other_desktops: bool,
    /// Background scans read code, terminal and document windows as text and send other
    /// windows as smaller pictures.
    #[serde(default = "default_true")]
    pub scan_saver: bool,
    /// On the battery, background scans space out, and stop when the charge runs low.
    #[serde(default = "default_true")]
    pub battery_saver: bool,
    /// How readily a look at the screen turns into something said.
    #[serde(default)]
    pub tip_pace: TipPace,
    /// Saved model setups (`storage::profiles`).
    #[serde(default)]
    pub profiles: Vec<crate::storage::profiles::ModelProfile>,
    /// The saved setup that answers while the main connection is out (`llm::backup`); empty for none.
    #[serde(default)]
    pub backup_profile: String,
    /// Thinking depth for chat and agent replies; `None` leaves the model's default.
    #[serde(default)]
    pub thinking_level: Option<crate::llm::provider::ThinkingLevel>,
    /// Local date (YYYY-MM-DD) on which the daily limit paused normal scanning. The pause lasts
    /// for that day only; picking a mode by hand clears it.
    #[serde(default)]
    pub quota_paused_on: Option<String>,
    /// Where Today's weather is for; `None` follows the IP address.
    #[serde(default)]
    pub location: Option<Place>,
    /// Today opens by itself the first time the panel is opened each day; off until the user
    /// turns it on.
    #[serde(default)]
    pub today_on_open: bool,
    /// Which of the one-time changes in `migrate` this file has had; files from before it read 0.
    #[serde(default)]
    pub config_version: u32,
    /// Local date (YYYY-MM-DD) Today last opened by itself.
    #[serde(default)]
    pub today_shown_on: Option<String>,
    /// Offline voice wake-up, PTT, and custom local model storage settings.
    #[serde(default)]
    pub voice: VoiceConfig,
    /// Unpinned conversations untouched for this many days are deleted; 0 keeps them all.
    #[serde(default = "default_history_retention_days")]
    pub history_retention_days: u32,
    /// Calendar events are announced this many minutes before they start; negative turns it off.
    #[serde(default = "default_calendar_alert_minutes")]
    pub calendar_alert_minutes: i64,
    /// Minutes between two syncs of the subscriptions and accounts; 0 syncs only when asked.
    #[serde(default = "default_calendar_sync_minutes")]
    pub calendar_sync_minutes: u32,
    /// OTA update channel: `"stable"` (default) or `"beta"` (includes GitHub Pre-releases).
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    /// Minutes between two looks for a newer version; 0 looks only when asked.
    #[serde(default = "default_update_check_minutes")]
    pub update_check_minutes: u32,
    /// Last active 4-mode interaction routing state (`fast` / `deep` / `voice` / `control`).
    #[serde(default)]
    pub interaction_mode: InteractionMode,
    /// Isolated `UseAPI` configuration channel for Computer Use (`control` mode).
    #[serde(default)]
    pub use_api: UseApiConfig,
    /// Optional always-on 24/7 Linux node over LAN or Tailscale.
    #[serde(default)]
    pub node: NodeConfig,
    /// Tri-state CRUD permission matrix for non-file/non-command tool domains.
    #[serde(default)]
    pub domain_permissions: DomainPermissionsMatrix,
    /// Default target source for calendar operations when not explicitly specified (`local` | `google` | `outlook` | `icloud`).
    #[serde(default = "default_sync_source")]
    pub default_calendar_source: String,
    /// Default target source for todo/task operations when not explicitly specified (`local` | `google` | `outlook` | `icloud`).
    #[serde(default = "default_sync_source")]
    pub default_todo_source: String,
    /// Global mouse text selection floating toolbar & translate/explain settings.
    #[serde(default)]
    pub selection_menu: SelectionMenuConfig,
    /// How the user is told that something is through.
    #[serde(default)]
    pub notify: NotifyConfig,
    /// Whether the bots begin to talk by themselves while nothing goes on.
    #[serde(default)]
    pub bots_talk: BotsTalkConfig,
}

/// What the user hears of right away after a look at the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipPace {
    /// Only what cannot wait; the rest is there when they look.
    Few,
    /// What cannot wait, and the rest once they are back from a break.
    #[default]
    Balanced,
    /// Everything useful.
    More,
}

/// How often the bots look whether one of them has something worth saying, while nothing goes on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotsTalkConfig {
    pub on: bool,
    pub every_minutes: u32,
    /// How often they may speak up in a day.
    pub per_day: u32,
}

impl Default for BotsTalkConfig {
    fn default() -> Self {
        Self { on: true, every_minutes: 120, per_day: 5 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyWay {
    /// A notification of Windows.
    System,
    /// A line at the orb.
    Orb,
    Both,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyWhen {
    /// Only while another program is in front.
    Away,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyRule {
    pub way: NotifyWay,
    pub when: NotifyWhen,
}

/// How and when each part of Glimpse tells the user something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotifyConfig {
    pub chat: NotifyRule,
    pub agent: NotifyRule,
    pub bots: NotifyRule,
    pub team: NotifyRule,
    pub group: NotifyRule,
    pub routine: NotifyRule,
    pub reminder: NotifyRule,
    /// Something waits for the user's answer.
    pub ask: NotifyRule,
    /// Work that was through sooner is not worth a word.
    pub min_secs: u64,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        let done = NotifyRule { way: NotifyWay::System, when: NotifyWhen::Away };
        let due = NotifyRule { way: NotifyWay::Both, when: NotifyWhen::Always };
        Self { chat: done, agent: done, bots: done, team: done, group: done, routine: due, reminder: due, ask: done, min_secs: 0 }
    }
}

impl NotifyConfig {
    pub fn rule(&self, topic: crate::engine::notify::Topic) -> NotifyRule {
        use crate::engine::notify::Topic;
        match topic {
            Topic::Chat => self.chat,
            Topic::Agent => self.agent,
            Topic::Bots => self.bots,
            Topic::Team => self.team,
            Topic::Group => self.group,
            Topic::Routine => self.routine,
            Topic::Reminder => self.reminder,
            Topic::Ask => self.ask,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionTriggerMode {
    Direct,
    Modifier,
}

impl Default for SelectionTriggerMode {
    fn default() -> Self {
        Self::Direct
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionModifier {
    Ctrl,
    Alt,
    Shift,
}

impl Default for SelectionModifier {
    fn default() -> Self {
        Self::Alt
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionTranslatePriority {
    /// Both at once, and the light model when neither answers.
    Stable,
    GoogleFirst,
    MicrosoftFirst,
}

impl Default for SelectionTranslatePriority {
    fn default() -> Self {
        Self::GoogleFirst
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionMenuConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub trigger_mode: SelectionTriggerMode,
    #[serde(default)]
    pub modifier: SelectionModifier,
    #[serde(default = "default_selection_target_lang")]
    pub default_target_lang: String,
    #[serde(default)]
    pub engine_priority: SelectionTranslatePriority,
    #[serde(default = "default_selection_blacklist")]
    pub process_blacklist: Vec<String>,
    #[serde(default = "default_true")]
    pub fullscreen_silent: bool,
}

fn default_selection_target_lang() -> String {
    "auto".to_string()
}

fn default_selection_blacklist() -> Vec<String> {
    vec![
        "1Password.exe".to_string(),
        "Bitwarden.exe".to_string(),
        "KeePass.exe".to_string(),
        "KeePassXC.exe".to_string(),
        "LastPass.exe".to_string(),
        "Dashlane.exe".to_string(),
        "Enpass.exe".to_string(),
        "RoboForm.exe".to_string(),
    ]
}

impl Default for SelectionMenuConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger_mode: SelectionTriggerMode::Direct,
            modifier: SelectionModifier::Alt,
            default_target_lang: default_selection_target_lang(),
            engine_priority: SelectionTranslatePriority::GoogleFirst,
            process_blacklist: default_selection_blacklist(),
            fullscreen_silent: true,
        }
    }
}

impl SelectionMenuConfig {
    /// Checks whether `proc_name` matches a blacklisted entry (case-insensitive, with or without `.exe`)
    /// or Glimpse's own executable.
    pub fn is_process_blacklisted(&self, proc_name: &str) -> bool {
        let p = proc_name.trim().to_ascii_lowercase();
        if p.is_empty() {
            return false;
        }
        let p_stem = p.strip_suffix(".exe").unwrap_or(&p);
        if p_stem == "glimpse" {
            return true;
        }
        self.process_blacklist.iter().any(|entry| {
            let e = entry.trim().to_ascii_lowercase();
            if e.is_empty() {
                return false;
            }
            let e_stem = e.strip_suffix(".exe").unwrap_or(&e);
            p == e || p_stem == e_stem
        })
    }
}

fn default_sync_source() -> String {
    "local".to_string()
}

/// Tri-state authorization policy for non-file/non-command tool domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermDecision {
    Deny,
    Ask,
    Allow,
}

impl PermDecision {
    /// Returns the stricter decision (`Deny` > `Ask` > `Allow`).
    pub fn stricter(a: Self, b: Self) -> Self {
        match (a, b) {
            (Self::Deny, _) | (_, Self::Deny) => Self::Deny,
            (Self::Ask, _) | (_, Self::Ask) => Self::Ask,
            (Self::Allow, Self::Allow) => Self::Allow,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Deny => "deny",
            Self::Ask => "ask",
            Self::Allow => "allow",
        }
    }
}

/// Standard CRUD action axis for capability domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrudAction {
    Read,
    Create,
    Update,
    Delete,
}

impl CrudAction {
    pub const ALL: [Self; 4] = [Self::Read, Self::Create, Self::Update, Self::Delete];
}

/// Non-file, non-command capability domains governed by the tri-state matrix.
/// File system (`Read`/`List`/`Glob`/`Search`/`Write`/`Edit`) and terminal (`Command`)
/// strictly remain on `AgentMode` (`agent_tools::decide`) and are never routed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDomain {
    CalendarLocal,
    CalendarGoogle,
    CalendarOutlook,
    CalendarIcloud,
    TodoLocal,
    TodoGoogle,
    TodoOutlook,
    TodoIcloud,
    Life,
    Memory,
    Knowledge,
    Routines,
    Browser,
}

impl PermissionDomain {
    pub const ALL: [Self; 13] = [
        Self::CalendarLocal,
        Self::CalendarGoogle,
        Self::CalendarOutlook,
        Self::CalendarIcloud,
        Self::TodoLocal,
        Self::TodoGoogle,
        Self::TodoOutlook,
        Self::TodoIcloud,
        Self::Life,
        Self::Memory,
        Self::Knowledge,
        Self::Routines,
        Self::Browser,
    ];

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "calendar_local" => Some(Self::CalendarLocal),
            "calendar_google" => Some(Self::CalendarGoogle),
            "calendar_outlook" => Some(Self::CalendarOutlook),
            "calendar_icloud" => Some(Self::CalendarIcloud),
            "todo_local" => Some(Self::TodoLocal),
            "todo_google" => Some(Self::TodoGoogle),
            "todo_outlook" => Some(Self::TodoOutlook),
            "todo_icloud" => Some(Self::TodoIcloud),
            "life" => Some(Self::Life),
            "memory" => Some(Self::Memory),
            "knowledge" => Some(Self::Knowledge),
            "routines" => Some(Self::Routines),
            "browser" => Some(Self::Browser),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::CalendarLocal => "calendar_local",
            Self::CalendarGoogle => "calendar_google",
            Self::CalendarOutlook => "calendar_outlook",
            Self::CalendarIcloud => "calendar_icloud",
            Self::TodoLocal => "todo_local",
            Self::TodoGoogle => "todo_google",
            Self::TodoOutlook => "todo_outlook",
            Self::TodoIcloud => "todo_icloud",
            Self::Life => "life",
            Self::Memory => "memory",
            Self::Knowledge => "knowledge",
            Self::Routines => "routines",
            Self::Browser => "browser",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::CalendarLocal => "本地日历",
            Self::CalendarGoogle => "Google 日历",
            Self::CalendarOutlook => "Outlook 日历",
            Self::CalendarIcloud => "iCloud 日历",
            Self::TodoLocal => "本地待办",
            Self::TodoGoogle => "Google Tasks",
            Self::TodoOutlook => "Outlook To Do",
            Self::TodoIcloud => "iCloud 提醒事项",
            Self::Life => "随手记 / 习惯 / 倒数日",
            Self::Memory => "记忆本与项目记忆",
            Self::Knowledge => "知识库",
            Self::Routines => "例行任务与成品",
            Self::Browser => "内置浏览器",
        }
    }

    pub fn default_rule(self) -> DomainCrudRule {
        match self {
            Self::CalendarLocal | Self::TodoLocal | Self::Life | Self::Memory => DomainCrudRule {
                read: PermDecision::Allow,
                create: PermDecision::Allow,
                update: PermDecision::Ask,
                delete: PermDecision::Ask,
            },
            Self::CalendarGoogle
            | Self::CalendarOutlook
            | Self::CalendarIcloud
            | Self::TodoGoogle
            | Self::TodoOutlook
            | Self::TodoIcloud => DomainCrudRule {
                read: PermDecision::Allow,
                create: PermDecision::Ask,
                update: PermDecision::Ask,
                delete: PermDecision::Ask,
            },
            Self::Knowledge => DomainCrudRule {
                read: PermDecision::Allow,
                create: PermDecision::Ask,
                update: PermDecision::Ask,
                delete: PermDecision::Deny,
            },
            Self::Routines | Self::Browser => DomainCrudRule {
                read: PermDecision::Allow,
                create: PermDecision::Ask,
                update: PermDecision::Ask,
                delete: PermDecision::Ask,
            },
        }
    }
}

/// Four-action CRUD rule for a single capability domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainCrudRule {
    pub read: PermDecision,
    pub create: PermDecision,
    pub update: PermDecision,
    pub delete: PermDecision,
}

impl DomainCrudRule {
    pub fn get(self, action: CrudAction) -> PermDecision {
        match action {
            CrudAction::Read => self.read,
            CrudAction::Create => self.create,
            CrudAction::Update => self.update,
            CrudAction::Delete => self.delete,
        }
    }

    pub fn set(&mut self, action: CrudAction, decision: PermDecision) {
        match action {
            CrudAction::Read => self.read = decision,
            CrudAction::Create => self.create = decision,
            CrudAction::Update => self.update = decision,
            CrudAction::Delete => self.delete = decision,
        }
    }
}

/// Persistent tri-state CRUD matrix across all non-file/non-command capability domains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainPermissionsMatrix {
    #[serde(default = "default_rule_calendar_local")]
    pub calendar_local: DomainCrudRule,
    #[serde(default = "default_rule_cloud")]
    pub calendar_google: DomainCrudRule,
    #[serde(default = "default_rule_cloud")]
    pub calendar_outlook: DomainCrudRule,
    #[serde(default = "default_rule_cloud")]
    pub calendar_icloud: DomainCrudRule,
    #[serde(default = "default_rule_todo_local")]
    pub todo_local: DomainCrudRule,
    #[serde(default = "default_rule_cloud")]
    pub todo_google: DomainCrudRule,
    #[serde(default = "default_rule_cloud")]
    pub todo_outlook: DomainCrudRule,
    #[serde(default = "default_rule_cloud")]
    pub todo_icloud: DomainCrudRule,
    #[serde(default = "default_rule_life")]
    pub life: DomainCrudRule,
    #[serde(default = "default_rule_memory")]
    pub memory: DomainCrudRule,
    #[serde(default = "default_rule_knowledge")]
    pub knowledge: DomainCrudRule,
    #[serde(default = "default_rule_routines")]
    pub routines: DomainCrudRule,
    #[serde(default = "default_rule_browser")]
    pub browser: DomainCrudRule,
}

fn default_rule_calendar_local() -> DomainCrudRule {
    PermissionDomain::CalendarLocal.default_rule()
}
fn default_rule_todo_local() -> DomainCrudRule {
    PermissionDomain::TodoLocal.default_rule()
}
fn default_rule_cloud() -> DomainCrudRule {
    PermissionDomain::CalendarGoogle.default_rule()
}
fn default_rule_life() -> DomainCrudRule {
    PermissionDomain::Life.default_rule()
}
fn default_rule_memory() -> DomainCrudRule {
    PermissionDomain::Memory.default_rule()
}
fn default_rule_knowledge() -> DomainCrudRule {
    PermissionDomain::Knowledge.default_rule()
}
fn default_rule_routines() -> DomainCrudRule {
    PermissionDomain::Routines.default_rule()
}
fn default_rule_browser() -> DomainCrudRule {
    PermissionDomain::Browser.default_rule()
}

impl Default for DomainPermissionsMatrix {
    fn default() -> Self {
        Self {
            calendar_local: default_rule_calendar_local(),
            calendar_google: default_rule_cloud(),
            calendar_outlook: default_rule_cloud(),
            calendar_icloud: default_rule_cloud(),
            todo_local: default_rule_todo_local(),
            todo_google: default_rule_cloud(),
            todo_outlook: default_rule_cloud(),
            todo_icloud: default_rule_cloud(),
            life: default_rule_life(),
            memory: default_rule_memory(),
            knowledge: default_rule_knowledge(),
            routines: default_rule_routines(),
            browser: default_rule_browser(),
        }
    }
}

impl DomainPermissionsMatrix {
    pub fn default_policy() -> Self {
        Self::default()
    }

    pub fn rule(&self, domain: PermissionDomain) -> DomainCrudRule {
        match domain {
            PermissionDomain::CalendarLocal => self.calendar_local,
            PermissionDomain::CalendarGoogle => self.calendar_google,
            PermissionDomain::CalendarOutlook => self.calendar_outlook,
            PermissionDomain::CalendarIcloud => self.calendar_icloud,
            PermissionDomain::TodoLocal => self.todo_local,
            PermissionDomain::TodoGoogle => self.todo_google,
            PermissionDomain::TodoOutlook => self.todo_outlook,
            PermissionDomain::TodoIcloud => self.todo_icloud,
            PermissionDomain::Life => self.life,
            PermissionDomain::Memory => self.memory,
            PermissionDomain::Knowledge => self.knowledge,
            PermissionDomain::Routines => self.routines,
            PermissionDomain::Browser => self.browser,
        }
    }

    pub fn rule_mut(&mut self, domain: PermissionDomain) -> &mut DomainCrudRule {
        match domain {
            PermissionDomain::CalendarLocal => &mut self.calendar_local,
            PermissionDomain::CalendarGoogle => &mut self.calendar_google,
            PermissionDomain::CalendarOutlook => &mut self.calendar_outlook,
            PermissionDomain::CalendarIcloud => &mut self.calendar_icloud,
            PermissionDomain::TodoLocal => &mut self.todo_local,
            PermissionDomain::TodoGoogle => &mut self.todo_google,
            PermissionDomain::TodoOutlook => &mut self.todo_outlook,
            PermissionDomain::TodoIcloud => &mut self.todo_icloud,
            PermissionDomain::Life => &mut self.life,
            PermissionDomain::Memory => &mut self.memory,
            PermissionDomain::Knowledge => &mut self.knowledge,
            PermissionDomain::Routines => &mut self.routines,
            PermissionDomain::Browser => &mut self.browser,
        }
    }

    pub fn get(&self, domain: PermissionDomain, action: CrudAction) -> PermDecision {
        self.rule(domain).get(action)
    }

    pub fn set(&mut self, domain: PermissionDomain, action: CrudAction, decision: PermDecision) {
        self.rule_mut(domain).set(action, decision);
    }
}

/// Today's local date as stored in `quota_paused_on`.
pub fn local_day() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// `~/.glimpse/workspace`, created when the agent first runs.
fn default_agent_workspace() -> String {
    app_data_dir().join("workspace").to_string_lossy().to_string()
}

fn default_chat_per_hour() -> u32 {
    2
}

fn default_history_retention_days() -> u32 {
    30
}

fn default_calendar_alert_minutes() -> i64 {
    10
}

fn default_update_check_minutes() -> u32 {
    60
}

fn default_calendar_sync_minutes() -> u32 {
    15
}

pub fn normalize_update_channel(raw: &str) -> &'static str {
    if raw.trim().eq_ignore_ascii_case("beta") {
        "beta"
    } else {
        "stable"
    }
}

fn default_update_channel() -> String {
    "stable".to_string()
}

fn default_pause_secs() -> u32 {
    4
}

fn default_cooldown_secs() -> u32 {
    30
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: AppMode::NormalScan,
            model_tier: ModelTier::Light,
            provider: ProviderKind::OpenAiCompatible,
            base_url: "https://api.openai.com/v1".to_string(),
            light_model: "gpt-4o-mini".to_string(),
            deep_model: "gpt-4o".to_string(),
            voice_model: String::new(),
            api_key_encrypted: None,
            daily_token_limit: 200_000,
            daily_call_limit: 120,
            auto_downgrade_on_limit: true,
            hotkey_summon: "Alt+Space".to_string(),
            hotkey_stealth: "Ctrl+Shift+H".to_string(),
            hotkey_control: default_hotkey_control(),
            autostart_silent: true,
            exclude_from_capture: false,
            theme: "system".to_string(),
            blacklist_processes: vec![
                "WeChat.exe".to_string(),
                "Weixin.exe".to_string(),
                "QQ.exe".to_string(),
                "Telegram.exe".to_string(),
                "1Password.exe".to_string(),
                "Bitwarden.exe".to_string(),
                "KeePass.exe".to_string(),
            ],
            blacklist_keywords: vec![
                "密码".to_string(),
                "银行".to_string(),
                "支付".to_string(),
                "Password".to_string(),
                "InPrivate".to_string(),
                "Incognito".to_string(),
            ],
            pause_trigger_secs: 4,
            proactive_cooldown_secs: 30,
            sound_enabled: true,
            auto_memory_extract: true,
            chat_per_hour: default_chat_per_hour(),
            thinking_level: None,
            quota_paused_on: None,
            auto_agent_on_repeat: true,
            scan_other_desktops: true,
            scan_saver: true,
            battery_saver: true,
            tip_pace: TipPace::default(),
            profiles: Vec::new(),
            backup_profile: String::new(),
            agent_workspace: default_agent_workspace(),
            agent_worktree_isolation: true,
            agent_max_tokens_per_run: 0,
            agent_max_cost_usd_per_run: 0.0,
            location: None,
            today_on_open: false,
            config_version: CONFIG_VERSION,
            today_shown_on: None,
            voice: VoiceConfig::default(),
            history_retention_days: default_history_retention_days(),
            calendar_alert_minutes: default_calendar_alert_minutes(),
            calendar_sync_minutes: default_calendar_sync_minutes(),
            update_channel: default_update_channel(),
            update_check_minutes: default_update_check_minutes(),
            interaction_mode: InteractionMode::Fast,
            use_api: UseApiConfig::default(),
            node: NodeConfig::default(),
            domain_permissions: DomainPermissionsMatrix::default(),
            default_calendar_source: default_sync_source(),
            default_todo_source: default_sync_source(),
            selection_menu: SelectionMenuConfig::default(),
            notify: NotifyConfig::default(),
            bots_talk: BotsTalkConfig::default(),
        }
    }
}

/// Safe DTO exposed to the frontend (never includes plaintext or raw encrypted API key).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigView {
    pub mode: AppMode,
    pub model_tier: ModelTier,
    pub provider: ProviderKind,
    pub base_url: String,
    pub light_model: String,
    pub deep_model: String,
    #[serde(default)]
    pub voice_model: String,
    pub has_api_key: bool,
    pub api_key_masked: Option<String>,
    pub daily_token_limit: u64,
    pub daily_call_limit: u32,
    pub auto_downgrade_on_limit: bool,
    pub hotkey_summon: String,
    pub hotkey_stealth: String,
    #[serde(default = "default_hotkey_control")]
    pub hotkey_control: String,
    pub autostart_silent: bool,
    pub exclude_from_capture: bool,
    pub theme: String,
    pub blacklist_processes: Vec<String>,
    pub blacklist_keywords: Vec<String>,
    #[serde(default = "default_pause_secs")]
    pub pause_trigger_secs: u32,
    #[serde(default = "default_cooldown_secs")]
    pub proactive_cooldown_secs: u32,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_memory_extract: bool,
    #[serde(default = "default_chat_per_hour")]
    pub chat_per_hour: u32,
    #[serde(default = "default_agent_workspace")]
    pub agent_workspace: String,
    #[serde(default = "default_true")]
    pub agent_worktree_isolation: bool,
    #[serde(default)]
    pub agent_max_tokens_per_run: u64,
    #[serde(default)]
    pub agent_max_cost_usd_per_run: f64,
    /// A problem a scan has already noted, seen again, goes straight to the agent.
    #[serde(default = "default_true")]
    pub auto_agent_on_repeat: bool,
    #[serde(default = "default_history_retention_days")]
    pub history_retention_days: u32,
    #[serde(default = "default_true")]
    pub scan_other_desktops: bool,
    #[serde(default = "default_true")]
    pub scan_saver: bool,
    #[serde(default = "default_true")]
    pub battery_saver: bool,
    /// How readily a look at the screen turns into something said.
    #[serde(default)]
    pub tip_pace: TipPace,
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    /// Minutes between two looks for a newer version; 0 looks only when asked.
    #[serde(default = "default_update_check_minutes")]
    pub update_check_minutes: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveConfigInput {
    pub mode: AppMode,
    pub model_tier: ModelTier,
    pub provider: ProviderKind,
    pub base_url: String,
    pub light_model: String,
    pub deep_model: String,
    #[serde(default)]
    pub voice_model: String,
    /// If `Some(non_empty)`, encrypts and replaces the stored API key; if `None` or empty, keeps existing.
    pub api_key: Option<String>,
    pub clear_api_key: Option<bool>,
    pub daily_token_limit: u64,
    pub daily_call_limit: u32,
    pub auto_downgrade_on_limit: bool,
    pub hotkey_summon: String,
    pub hotkey_stealth: String,
    #[serde(default = "default_hotkey_control")]
    pub hotkey_control: String,
    pub autostart_silent: bool,
    pub exclude_from_capture: bool,
    pub theme: String,
    pub blacklist_processes: Vec<String>,
    pub blacklist_keywords: Vec<String>,
    #[serde(default = "default_pause_secs")]
    pub pause_trigger_secs: u32,
    #[serde(default = "default_cooldown_secs")]
    pub proactive_cooldown_secs: u32,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_memory_extract: bool,
    #[serde(default = "default_chat_per_hour")]
    pub chat_per_hour: u32,
    #[serde(default = "default_agent_workspace")]
    pub agent_workspace: String,
    #[serde(default = "default_true")]
    pub agent_worktree_isolation: bool,
    #[serde(default)]
    pub agent_max_tokens_per_run: u64,
    #[serde(default)]
    pub agent_max_cost_usd_per_run: f64,
    /// A problem a scan has already noted, seen again, goes straight to the agent.
    #[serde(default = "default_true")]
    pub auto_agent_on_repeat: bool,
    #[serde(default = "default_history_retention_days")]
    pub history_retention_days: u32,
    #[serde(default = "default_true")]
    pub scan_other_desktops: bool,
    #[serde(default = "default_true")]
    pub scan_saver: bool,
    #[serde(default = "default_true")]
    pub battery_saver: bool,
    /// How readily a look at the screen turns into something said.
    #[serde(default)]
    pub tip_pace: TipPace,
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    /// Minutes between two looks for a newer version; 0 looks only when asked.
    #[serde(default = "default_update_check_minutes")]
    pub update_check_minutes: u32,
}

impl AppConfig {
    /// Returns the dedicated voice-tier model when configured, falling back to `light_model`.
    pub fn effective_voice_model(&self) -> String {
        let trimmed = self.voice_model.trim();
        if trimmed.is_empty() {
            self.light_model.clone()
        } else {
            trimmed.to_string()
        }
    }

    pub fn to_view(&self) -> ConfigView {
        let masked = self
            .api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|enc| decrypt_secret(enc).ok())
            .map(|plain| mask_secret(&plain));

        ConfigView {
            mode: self.mode,
            model_tier: self.model_tier,
            provider: self.provider,
            base_url: self.base_url.clone(),
            light_model: self.light_model.clone(),
            deep_model: self.deep_model.clone(),
            voice_model: self.voice_model.clone(),
            has_api_key: masked.is_some(),
            api_key_masked: masked,
            daily_token_limit: self.daily_token_limit,
            daily_call_limit: self.daily_call_limit,
            auto_downgrade_on_limit: self.auto_downgrade_on_limit,
            hotkey_summon: self.hotkey_summon.clone(),
            hotkey_stealth: self.hotkey_stealth.clone(),
            hotkey_control: self.hotkey_control.clone(),
            autostart_silent: self.autostart_silent,
            exclude_from_capture: self.exclude_from_capture,
            theme: self.theme.clone(),
            blacklist_processes: self.blacklist_processes.clone(),
            blacklist_keywords: self.blacklist_keywords.clone(),
            pause_trigger_secs: self.pause_trigger_secs,
            proactive_cooldown_secs: self.proactive_cooldown_secs,
            sound_enabled: self.sound_enabled,
            auto_memory_extract: self.auto_memory_extract,
            chat_per_hour: self.chat_per_hour,
            agent_workspace: self.agent_workspace.clone(),
            agent_worktree_isolation: self.agent_worktree_isolation,
            agent_max_tokens_per_run: self.agent_max_tokens_per_run,
            agent_max_cost_usd_per_run: self.agent_max_cost_usd_per_run,
            auto_agent_on_repeat: self.auto_agent_on_repeat,
            history_retention_days: self.history_retention_days,
            scan_other_desktops: self.scan_other_desktops,
            scan_saver: self.scan_saver,
            battery_saver: self.battery_saver,
            tip_pace: self.tip_pace,
            update_channel: normalize_update_channel(&self.update_channel).to_string(),
            update_check_minutes: self.update_check_minutes,
        }
    }

    pub fn apply_input(&mut self, input: SaveConfigInput) -> Result<(), String> {
        self.mode = input.mode;
        self.model_tier = input.model_tier;
        self.provider = input.provider;
        self.base_url = input.base_url.trim().to_string();
        self.light_model = input.light_model.trim().to_string();
        self.deep_model = input.deep_model.trim().to_string();
        self.voice_model = input.voice_model.trim().to_string();
        self.daily_token_limit = input.daily_token_limit;
        self.daily_call_limit = input.daily_call_limit;
        self.auto_downgrade_on_limit = input.auto_downgrade_on_limit;
        self.hotkey_summon = input.hotkey_summon.trim().to_string();
        self.hotkey_stealth = input.hotkey_stealth.trim().to_string();
        self.hotkey_control = input.hotkey_control.trim().to_string();
        self.autostart_silent = input.autostart_silent;
        self.exclude_from_capture = input.exclude_from_capture;
        self.theme = input.theme;
        self.blacklist_processes = input.blacklist_processes;
        self.blacklist_keywords = input.blacklist_keywords;
        self.pause_trigger_secs = input.pause_trigger_secs.clamp(2, 30);
        self.proactive_cooldown_secs = input.proactive_cooldown_secs.clamp(5, 300);
        self.sound_enabled = input.sound_enabled;
        self.auto_memory_extract = input.auto_memory_extract;
        self.chat_per_hour = input.chat_per_hour.min(6);
        self.auto_agent_on_repeat = input.auto_agent_on_repeat;
        self.scan_other_desktops = input.scan_other_desktops;
        self.scan_saver = input.scan_saver;
        self.battery_saver = input.battery_saver;
        self.tip_pace = input.tip_pace;
        self.update_channel = normalize_update_channel(&input.update_channel).to_string();
        // Every ten minutes at most: GitHub answers only so many anonymous questions an hour.
        self.update_check_minutes = match input.update_check_minutes {
            0 => 0,
            n => n.clamp(10, 7 * 24 * 60),
        };
        self.history_retention_days = input.history_retention_days.min(3650);
        let ws = input.agent_workspace.trim();
        if !std::path::Path::new(ws).is_absolute() {
            return Err("工作区要写完整路径，例如 D:\\Work\\Agent".to_string());
        }
        self.agent_workspace = ws.trim_end_matches(['\\', '/']).to_string();
        self.agent_worktree_isolation = input.agent_worktree_isolation;
        self.agent_max_tokens_per_run = input.agent_max_tokens_per_run;
        self.agent_max_cost_usd_per_run = if input.agent_max_cost_usd_per_run.is_finite() && input.agent_max_cost_usd_per_run > 0.0 {
            input.agent_max_cost_usd_per_run.min(1000.0)
        } else {
            0.0
        };

        if input.clear_api_key.unwrap_or(false) {
            self.api_key_encrypted = None;
        } else if let Some(raw_key) = input.api_key {
            let trimmed = raw_key.trim();
            if !trimmed.is_empty() {
                self.api_key_encrypted = Some(encrypt_secret(trimmed)?);
            }
        }
        Ok(())
    }
}

/// Everything Glimpse keeps (config, conversations, memories, logs) lives in `~/.glimpse`, or
/// in the folder named by `GLIMPSE_HOME` when that is set.
pub fn app_data_dir() -> PathBuf {
    if let Some(custom) = std::env::var_os("GLIMPSE_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    match dirs::home_dir() {
        Some(home) => home.join(".glimpse"),
        None => std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(".glimpse")))
            .unwrap_or_else(|| PathBuf::from(".glimpse")),
    }
}

/// Earlier versions kept their data in `%APPDATA%\Glimpse`. On the first start with the new
/// location, config and conversations are copied over; the old folder stays as it was.
pub fn migrate_legacy_data_dir() {
    let new_dir = app_data_dir();
    let Some(old_dir) = dirs::config_dir().map(|d| d.join("Glimpse")) else { return };
    if new_dir.join("config.json").exists() || !old_dir.join("config.json").exists() {
        return;
    }
    if fs::create_dir_all(&new_dir).is_err() {
        return;
    }
    for name in ["config.json", "glimpse.db", "glimpse.db-wal", "glimpse.db-shm"] {
        let from = old_dir.join(name);
        if from.exists() {
            let _ = fs::copy(&from, new_dir.join(name));
        }
    }
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

/// The newest step of `migrate`.
const CONFIG_VERSION: u32 = 3;

/// One-time changes to a config written by an older version; `true` when something changed.
fn migrate(cfg: &mut AppConfig) -> bool {
    if cfg.config_version >= CONFIG_VERSION {
        return false;
    }
    if cfg.config_version < 1 {
        // 2.0.1: Today no longer opens by itself unless the user turns it back on.
        cfg.today_on_open = false;
    }
    // 4.0.0-beta.12: early betas wrote "only show what it would do" into every config, so Skydive never did anything.
    // It can still be picked in the settings.
    if cfg.config_version < 2 && cfg.use_api.safety_tier == ControlSafetyTier::DryRun {
        cfg.use_api.safety_tier = ControlSafetyTier::GuardedAuto;
    }
    // 4.0.1: WeChat 4 runs as Weixin.exe. Whoever keeps WeChat off the screen reading means that one too.
    let listed = |name: &str| cfg.blacklist_processes.iter().any(|p| p.eq_ignore_ascii_case(name));
    if listed("WeChat.exe") && !listed("Weixin.exe") {
        cfg.blacklist_processes.push("Weixin.exe".into());
    }
    cfg.config_version = CONFIG_VERSION;
    true
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(content.trim_start_matches('\u{feff}')) {
            // Settings added since the file was written are stored with their defaults.
            if migrate(&mut cfg) || !content.contains("\"agent_workspace\"") {
                let _ = save_config_to_disk(&cfg);
            }
            return cfg;
        }
        // Keep an unreadable config (hand-edited, half-written) for the user before starting fresh.
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let _ = fs::copy(&path, path.with_file_name(format!("config.unreadable-{stamp}.json")));
    }
    let default_cfg = AppConfig::default();
    let _ = save_config_to_disk(&default_cfg);
    default_cfg
}

pub fn save_config_to_disk(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write config: {e}"))?;
    crate::llm::backup::follow(cfg);
    Ok(())
}

pub fn get_domain_permissions() -> DomainPermissionsMatrix {
    load_config().domain_permissions
}

pub fn save_domain_permissions(matrix: DomainPermissionsMatrix) -> Result<DomainPermissionsMatrix, String> {
    let mut cfg = load_config();
    cfg.domain_permissions = matrix.clone();
    save_config_to_disk(&cfg)?;
    Ok(matrix)
}

pub fn set_default_sync_targets(
    calendar_source: &str,
    todo_source: &str,
) -> Result<(String, String), String> {
    fn normalize(s: &str) -> Result<String, String> {
        let low = s.trim().to_ascii_lowercase();
        match low.as_str() {
            "" | "local" => Ok("local".into()),
            "google" | "outlook" | "icloud" => Ok(low),
            other => Err(format!("Unsupported sync target source: {other}")),
        }
    }
    let cal = normalize(calendar_source)?;
    let todo = normalize(todo_source)?;
    let mut cfg = load_config();
    cfg.default_calendar_source = cal.clone();
    cfg.default_todo_source = todo.clone();
    save_config_to_disk(&cfg)?;
    Ok((cal, todo))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wechat_is_kept_out_under_both_its_names() {
        let list = |names: &[&str]| {
            let mut cfg = AppConfig { config_version: 2, blacklist_processes: names.iter().map(|n| n.to_string()).collect(), ..AppConfig::default() };
            assert!(migrate(&mut cfg));
            cfg.blacklist_processes
        };
        assert_eq!(list(&["wechat.exe", "QQ.exe"]), ["wechat.exe", "QQ.exe", "Weixin.exe"]);
        assert_eq!(list(&["WeChat.exe", "weixin.exe"]).len(), 2);
        assert_eq!(list(&["QQ.exe"]), ["QQ.exe"]);
        assert!(AppConfig::default().blacklist_processes.contains(&"Weixin.exe".to_string()));
    }

    #[test]
    fn an_older_config_has_today_switched_off_once() {
        // A file from before the field reads it as 0.
        let mut old = AppConfig { today_on_open: true, config_version: 0, ..AppConfig::default() };
        assert!(migrate(&mut old));
        assert!(!old.today_on_open);
        assert_eq!(old.config_version, CONFIG_VERSION);
        // Turned back on by the user, it stays on.
        old.today_on_open = true;
        assert!(!migrate(&mut old));
        assert!(old.today_on_open);
        // A choice made since the first step is left alone by the second, but for a Skydive that only pretends.
        let mut newer = AppConfig { today_on_open: true, config_version: 1, ..AppConfig::default() };
        newer.use_api.safety_tier = ControlSafetyTier::DryRun;
        assert!(migrate(&mut newer));
        assert!(newer.today_on_open);
        assert_eq!(newer.use_api.safety_tier, ControlSafetyTier::GuardedAuto);
        newer.use_api.safety_tier = ControlSafetyTier::DryRun;
        assert!(!migrate(&mut newer));
        // Picked again after that step, it stays.
        newer.config_version = 2;
        assert!(migrate(&mut newer));
        assert_eq!(newer.use_api.safety_tier, ControlSafetyTier::DryRun);
        let mut fresh = AppConfig::default();
        assert!(!fresh.today_on_open);
        assert!(!migrate(&mut fresh));
    }

    #[test]
    fn config_view_never_leaks_plaintext_key() {
        let mut cfg = AppConfig::default();
        let input = SaveConfigInput {
            mode: cfg.mode,
            model_tier: cfg.model_tier,
            provider: cfg.provider,
            base_url: cfg.base_url.clone(),
            light_model: cfg.light_model.clone(),
            deep_model: cfg.deep_model.clone(),
            voice_model: cfg.voice_model.clone(),
            api_key: Some("sk-secret-key-987654321".to_string()),
            clear_api_key: None,
            daily_token_limit: cfg.daily_token_limit,
            daily_call_limit: cfg.daily_call_limit,
            auto_downgrade_on_limit: cfg.auto_downgrade_on_limit,
            hotkey_summon: cfg.hotkey_summon.clone(),
            hotkey_stealth: cfg.hotkey_stealth.clone(),
            hotkey_control: cfg.hotkey_control.clone(),
            autostart_silent: cfg.autostart_silent,
            exclude_from_capture: cfg.exclude_from_capture,
            theme: cfg.theme.clone(),
            blacklist_processes: cfg.blacklist_processes.clone(),
            blacklist_keywords: cfg.blacklist_keywords.clone(),
            pause_trigger_secs: cfg.pause_trigger_secs,
            proactive_cooldown_secs: cfg.proactive_cooldown_secs,
            sound_enabled: cfg.sound_enabled,
            auto_memory_extract: cfg.auto_memory_extract,
            chat_per_hour: cfg.chat_per_hour,
            agent_workspace: cfg.agent_workspace.clone(),
            agent_worktree_isolation: cfg.agent_worktree_isolation,
            agent_max_tokens_per_run: cfg.agent_max_tokens_per_run,
            agent_max_cost_usd_per_run: cfg.agent_max_cost_usd_per_run,
            auto_agent_on_repeat: cfg.auto_agent_on_repeat,
            history_retention_days: cfg.history_retention_days,
            scan_other_desktops: cfg.scan_other_desktops,
            scan_saver: cfg.scan_saver,
            battery_saver: cfg.battery_saver,
            tip_pace: cfg.tip_pace,
            update_channel: cfg.update_channel.clone(),
            update_check_minutes: cfg.update_check_minutes,
        };
        cfg.apply_input(input).unwrap();
        let view = cfg.to_view();
        assert!(view.has_api_key);
        let serialized = serde_json::to_string(&view).unwrap();
        assert!(!serialized.contains("sk-secret-key-987654321"));
    }

    #[test]
    fn voice_config_migrates_from_v179_json_with_defaults() {
        let legacy_json = r#"{
            "wake_enabled": true,
            "wake_phrases": "嗨闪念",
            "sensitivity": "balanced",
            "ptt_enabled": true,
            "ptt_hotkey": "Alt+V",
            "asr_idle_unload": true,
            "auto_pause_in_meeting": true,
            "voice_safe_guard": true,
            "model_dir": "D:\\GlimpseModels",
            "active_kws_id": "kws-bilingual-std",
            "active_asr_id": "asr-sensevoice-small",
            "speak_replies": true,
            "tts_voice": "zh-CN-XiaoxiaoNeural",
            "active_tts_id": "tts-kokoro-zh-en"
        }"#;
        let parsed: VoiceConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(parsed.wake_enabled);
        assert_eq!(parsed.follow_up_secs, 6);
        assert!(parsed.barge_in_enabled);
        assert!(!parsed.silent_subtitle);
        assert!(parsed.screen_vision_auto);
        assert!(parsed.sentence_streaming_tts);
        assert!(parsed.filler_cleanup);
        assert!((parsed.tts_speed - 1.0).abs() < f32::EPSILON);
        assert_eq!(parsed.kokoro_speaker, "zf_xiaobei");
        assert_eq!(parsed.mic_device, "");
        assert_eq!(parsed.lexicon_rules, "");
        assert_eq!(parsed.hotkey_rewrite, "Alt+D");
        assert_eq!(parsed.hotkey_duplex, "Alt+C");
        assert_eq!(parsed.hotkey_transcript, "Alt+M");
        assert_eq!(parsed.orb_anchor, "bottom-left");
    }

    #[test]
    fn effective_voice_model_falls_back_to_light_model() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.effective_voice_model(), "gpt-4o-mini");
        cfg.voice_model = "  gpt-4o-realtime-preview  ".to_string();
        assert_eq!(cfg.effective_voice_model(), "gpt-4o-realtime-preview");
    }

    #[test]
    fn use_api_dpapi_and_four_mode_legacy_upgrade() {
        let legacy: AppConfig = serde_json::from_str(r#"{"mode":"NormalScan","model_tier":"Light","provider":"OpenAiCompatible","base_url":"","light_model":"m","deep_model":"d","daily_token_limit":0,"daily_call_limit":0,"auto_downgrade_on_limit":false,"hotkey_summon":"Alt+Shift+G","hotkey_stealth":"Alt+Shift+H","autostart_silent":false,"exclude_from_capture":false,"theme":"dark","blacklist_processes":[],"blacklist_keywords":[]}"#).unwrap();
        assert_eq!(legacy.interaction_mode, InteractionMode::Fast);
        assert_eq!(legacy.use_api.backend, UseApiBackend::Cloud);
        assert_eq!(InteractionMode::from_legacy_agent(true), InteractionMode::Deep);
        assert_eq!(InteractionMode::from_legacy_agent(false), InteractionMode::Fast);

        let mut cfg = legacy.use_api;
        cfg.apply_input(SaveUseApiInput {
            enabled: true,
            backend: UseApiBackend::Cloud,
            cloud_provider: ProviderKind::OpenAiCompatible,
            cloud_base_url: "https://api.example.com/v1/".into(),
            cloud_model: "computer-use-preview".into(),
            cloud_api_key: Some("sk-test-useapi-1234567890".into()),
            clear_cloud_api_key: None,
            cloud_concurrency: 99,
            cloud_rate_limit_rpm: 0,
            local_base_url: "http://127.0.0.1:11434/v1/".into(),
            local_model: "ui-tars".into(),
            max_cost_usd_per_task: 2.5,
            max_steps_per_task: 40,
            show_control_mode_debug: true,
            routing_mode: Some(UseApiRoutingMode::Hybrid),
            safety_tier: Some(ControlSafetyTier::GuardedAuto),
            sounds: None,
        })
        .unwrap();
        assert_eq!(cfg.cloud_base_url, "https://api.example.com/v1");
        assert_eq!(cfg.cloud_concurrency, 16);
        assert_eq!(cfg.cloud_rate_limit_rpm, 1);
        assert!(cfg.cloud_api_key_encrypted.as_deref().unwrap() != "sk-test-useapi-1234567890");
        let view = cfg.to_view();
        assert!(view.has_cloud_api_key);
        assert!(view.show_control_mode_debug);
    }

    #[test]
    fn domain_permissions_defaults_and_stricter_precedence() {
        let m = DomainPermissionsMatrix::default_policy();
        assert_eq!(m.get(PermissionDomain::CalendarLocal, CrudAction::Read), PermDecision::Allow);
        assert_eq!(m.get(PermissionDomain::CalendarLocal, CrudAction::Create), PermDecision::Allow);
        assert_eq!(m.get(PermissionDomain::CalendarLocal, CrudAction::Update), PermDecision::Ask);
        assert_eq!(m.get(PermissionDomain::CalendarLocal, CrudAction::Delete), PermDecision::Ask);

        assert_eq!(m.get(PermissionDomain::CalendarGoogle, CrudAction::Read), PermDecision::Allow);
        assert_eq!(m.get(PermissionDomain::CalendarGoogle, CrudAction::Create), PermDecision::Ask);
        assert_eq!(m.get(PermissionDomain::TodoOutlook, CrudAction::Update), PermDecision::Ask);
        assert_eq!(m.get(PermissionDomain::TodoIcloud, CrudAction::Delete), PermDecision::Ask);
        assert_eq!(m.get(PermissionDomain::Knowledge, CrudAction::Delete), PermDecision::Deny);

        assert_eq!(PermDecision::stricter(PermDecision::Deny, PermDecision::Allow), PermDecision::Deny);
        assert_eq!(PermDecision::stricter(PermDecision::Allow, PermDecision::Ask), PermDecision::Ask);
        assert_eq!(PermDecision::stricter(PermDecision::Ask, PermDecision::Deny), PermDecision::Deny);
        assert_eq!(PermDecision::stricter(PermDecision::Allow, PermDecision::Allow), PermDecision::Allow);
    }

    #[test]
    fn selection_menu_defaults_and_blacklist_filter() {
        let cfg = SelectionMenuConfig::default();
        assert!(cfg.enabled);
        assert_eq!(cfg.trigger_mode, SelectionTriggerMode::Direct);
        assert_eq!(cfg.modifier, SelectionModifier::Alt);
        assert_eq!(cfg.engine_priority, SelectionTranslatePriority::GoogleFirst);
        assert!(cfg.fullscreen_silent);
        assert!(cfg.is_process_blacklisted("1Password.exe"));
        assert!(cfg.is_process_blacklisted("bitwarden"));
        assert!(cfg.is_process_blacklisted("Glimpse.exe"));
        assert!(!cfg.is_process_blacklisted("msedge.exe"));
        assert!(!cfg.is_process_blacklisted("Code.exe"));
    }

    #[test]
    fn an_older_config_gets_the_usual_notifications() {
        let cfg: AppConfig = serde_json::from_str("{\"notify\":{\"chat\":{\"way\":\"off\",\"when\":\"always\"}}}").unwrap_or_default();
        assert_eq!(cfg.notify.agent, NotifyConfig::default().agent);
        assert_eq!(serde_json::from_str::<NotifyConfig>("{\"min_secs\":30}").unwrap(), NotifyConfig { min_secs: 30, ..Default::default() });
    }

    #[test]
    fn shortcuts_round_trip_serialize_and_deserialize() {
        let mut cfg = AppConfig::default();
        cfg.hotkey_summon = "Ctrl+Alt+G".into();
        cfg.hotkey_stealth = "Ctrl+Alt+H".into();
        cfg.hotkey_control = "Ctrl+Alt+C".into();
        cfg.voice.ptt_hotkey = "Ctrl+Alt+V".into();
        cfg.voice.hotkey_rewrite = "Ctrl+Alt+D".into();
        cfg.voice.hotkey_duplex = "Ctrl+Alt+X".into();
        cfg.voice.hotkey_transcript = "Ctrl+Alt+M".into();

        let json = serde_json::to_string_pretty(&cfg).unwrap();
        let loaded: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.hotkey_summon, "Ctrl+Alt+G");
        assert_eq!(loaded.hotkey_stealth, "Ctrl+Alt+H");
        assert_eq!(loaded.hotkey_control, "Ctrl+Alt+C");
        assert_eq!(loaded.voice.ptt_hotkey, "Ctrl+Alt+V");
        assert_eq!(loaded.voice.hotkey_rewrite, "Ctrl+Alt+D");
        assert_eq!(loaded.voice.hotkey_duplex, "Ctrl+Alt+X");
        assert_eq!(loaded.voice.hotkey_transcript, "Ctrl+Alt+M");
    }
}
