use crate::engine::approval::{ActionKind, ActionProposal};
use crate::storage::config::{load_config, AppConfig, AppMode, ModelTier};
use crate::storage::db::init_db;
use crate::win::overlay::{
    apply_capsule_region, apply_capture_affinity, ensure_panel_on_screen, ensure_window_topmost,
    position_capsule_bottom_left, show_window_no_activate, LogicalRect,
};
use chrono::Utc;
use reqwest::Client;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use crate::engine::agent::{AgentStatus, ToolCard};
use std::collections::{HashMap, HashSet};
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::time::Instant;
use tauri::{async_runtime::JoinHandle, AppHandle, Emitter, Manager};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum VisualState {
    Idle,
    Scanning,
    PrivacyClosed,
    UnreadResult,
    /// Small talk is on screen; unlike `UnreadResult` it fades back once the line expires.
    Chatting,
    Listening,
    Transcribing,
    Sleep,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DroppedPayload {
    /// Content of the text files among `files`, for the chat prompt.
    pub text: String,
    pub files: Vec<String>,
    /// The image files among `files`, encoded for vision.
    pub images: Vec<DroppedImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DroppedImage {
    pub path: String,
    pub mime: String,
    pub base64: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StateSnapshot {
    pub mode: AppMode,
    pub model_tier: ModelTier,
    pub visual_state: VisualState,
    pub hook_phrase: Option<String>,
    /// The phrase is a tip or small talk, which can be waved away.
    pub hook_is_tip: bool,
    pub docked: bool,
    pub stealth_hidden: bool,
    pub panel_open: bool,
    pub panel_pinned: bool,
    pub temp_privacy_until: Option<i64>,
    pub theme: String,
    pub exclude_from_capture: bool,
    pub has_dropped_payload: bool,
    pub auto_stealth_reason: Option<String>,
    pub game_suppressed: bool,
    pub video_dimmed: bool,
    pub auto_privacy_closed: bool,
    pub pending_approval: Option<ActionProposal>,
    pub unread_async_count: u32,
    pub agent_status: AgentStatus,
    /// The conversations an agent is working in.
    pub agent_running_sessions: Vec<String>,
    pub agent_enabled: bool,
    pub interaction_mode: crate::storage::config::InteractionMode,
    pub show_control_mode_debug: bool,
    pub thinking_level: Option<crate::llm::provider::ThinkingLevel>,
    pub focus_until: Option<i64>,
    pub focus_label: Option<String>,
    pub orb_anchor: String,
    pub orb_edge_pos: Option<f64>,
    pub unread_session_id: Option<String>,
    pub unread_session_title: Option<String>,
}

pub struct RuntimeState {
    pub config: AppConfig,
    pub visual_state: VisualState,
    pub hook_phrase: Option<String>,
    pub docked: bool,
    pub stealth_hidden: bool,
    pub auto_stealth_reason: Option<String>,
    pub game_suppressed: bool,
    pub video_dimmed: bool,
    pub auto_privacy_closed: bool,
    pub pending_approval: Option<ActionProposal>,
    pub approval_seq: u64,
    pub unread_async_count: u32,
    pub panel_open: bool,
    pub panel_pinned: bool,
    pub temp_privacy_until: Option<i64>,
    pub dropped_payload: Option<DroppedPayload>,
    pub silent_startup_until: i64,
    pub hook_seq: u64,
    pub privacy_seq: u64,
    pub focus_until: Option<i64>,
    pub focus_label: Option<String>,
    pub focus_seq: u64,
    /// The conversation the user is in. Only the user moves it (sending, opening a session, a new
    /// chat, a manual scan); results Glimpse produces on its own go to `unread_session`.
    pub active_session_id: Option<String>,
    /// The latest session Glimpse filled on its own (scan insight, small talk, background task,
    /// routine): `(id, title)`. It waits here so a follow-up about the current topic never lands
    /// in it; the orb or the chat banner opens it.
    pub unread_session: Option<(String, String)>,
    /// The conversation the phrase at the orb is about; a click on the orb opens it.
    pub hook_session: Option<String>,
    /// Set while the phrase is one of Glimpse's own after a look at the screen: when it showed, and whether it shows again.
    pub hook_tip: Option<(Instant, bool)>,
    /// The tip that has left the orb, until it is known whether the user was there to see it.
    pub tip_gone: Option<TipGone>,
    /// The dot of a result nobody opened was on when the look at the screen began.
    pub dot_waits: bool,
    /// The chat reply or screen scan being streamed; a new one replaces it.
    pub active_stream_task: Option<JoinHandle<()>>,
    /// Chat replies asked for in the big window, one per conversation, beside the small window's.
    pub side_streams: HashMap<String, JoinHandle<()>>,
    /// The running agent loops, one per conversation. Kept apart from chat and scans so they
    /// never cut a run short, and from each other so a run goes on while the user is elsewhere.
    pub agent_runs: HashMap<String, AgentRun>,
    pub active_proactive_task: Option<JoinHandle<()>>,
    /// Models that turned out not to take images this run; their screen requests send window
    /// text straight away instead of paying for a doomed image request first.
    pub text_only_models: HashSet<String>,
    pub agent_status: AgentStatus,
    /// Agents mode is switched on in the panel; the orb keeps its agent look the whole time.
    pub agent_enabled: bool,
    /// Tool calls of the agent and of chat replies waiting on the user, keyed by tool card id.
    pub agent_approvals: HashMap<String, Approval>,
    /// Per session, the files each agent run changed, newest last, for `/rewind`.
    pub agent_checkpoints: HashMap<String, Vec<crate::engine::agent::RunCheckpoint>>,
    /// Per session (chat ones keyed `chat:<id>`): the system prompt in use and a fingerprint of
    /// the inputs it was built from (memories aside). Reusing it keeps the cached prefix valid.
    pub agent_heads: HashMap<String, (u64, crate::llm::prompts::LayeredPrompt)>,
    /// Messages the user sent while the agent was working, picked up at its next step.
    pub agent_steer: Vec<(String, String)>,
}

/// System prompts kept for reuse; past this, the cache starts over (a dropped one is rebuilt).
const HEADS_KEPT: usize = 64;

impl RuntimeState {
    pub fn remember_head(&mut self, key: String, fingerprint: u64, head: crate::llm::prompts::LayeredPrompt) {
        if self.agent_heads.len() >= HEADS_KEPT && !self.agent_heads.contains_key(&key) {
            self.agent_heads.clear();
        }
        self.agent_heads.insert(key, (fingerprint, head));
    }

    /// The eyes narrow while a look at the screen is under way.
    pub fn begin_look(&mut self) {
        if self.visual_state != VisualState::Scanning {
            self.dot_waits = self.visual_state == VisualState::UnreadResult;
        }
        self.visual_state = VisualState::Scanning;
    }

    /// The look led to nothing: the orb goes back to what it showed before.
    pub fn end_look(&mut self) {
        self.visual_state = if self.dot_waits && self.unread_session.is_some() {
            VisualState::UnreadResult
        } else {
            derive_visual_state(self.config.mode, self.temp_privacy_until)
        };
    }

    /// Nothing here leads back to conversations that were deleted.
    fn forget_sessions(&mut self, ids: &[String]) {
        self.active_session_id.take_if(|id| ids.contains(id));
        self.hook_session.take_if(|id| ids.contains(id));
        self.unread_session.take_if(|(id, _)| ids.contains(id));
        self.tip_gone.take_if(|t| ids.contains(&t.session));
    }
}

pub struct TipGone {
    pub session: String,
    pub phrase: String,
    pub shown: Instant,
    /// It was shown a second time already.
    pub again: bool,
    /// Nobody was at the computer since.
    pub away: bool,
}

pub struct AppState {
    pub runtime: Mutex<RuntimeState>,
    pub db: Mutex<Connection>,
    pub hit_rects: Arc<Mutex<Vec<LogicalRect>>>,
    pub alt_passthrough: Arc<AtomicBool>,
    pub http_client: Client,
}

impl AppState {
    pub fn new(silent_startup: bool) -> Result<Self, String> {
        let config = load_config();
        let db = init_db()?;
        let visual_state = match config.mode {
            AppMode::PrivacyClosed => VisualState::PrivacyClosed,
            AppMode::ManualOnly => VisualState::Sleep,
            AppMode::NormalScan => VisualState::Idle,
        };
        let silent_startup_until = if silent_startup {
            Utc::now().timestamp() + 30
        } else {
            0
        };

        // Streaming replies can run for minutes, so there is no total deadline: a request fails
        // when connecting stalls or when the stream goes quiet for too long.
        let http_client = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .read_timeout(std::time::Duration::from_secs(90))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

        Ok(Self {
            runtime: Mutex::new(RuntimeState {
                config,
                visual_state,
                hook_phrase: None,
                docked: false,
                stealth_hidden: false,
                auto_stealth_reason: None,
                game_suppressed: false,
                video_dimmed: false,
                auto_privacy_closed: false,
                pending_approval: None,
                approval_seq: 0,
                unread_async_count: 0,
                panel_open: false,
                panel_pinned: false,
                temp_privacy_until: None,
                dropped_payload: None,
                silent_startup_until,
                hook_seq: 0,
                privacy_seq: 0,
                focus_until: None,
                focus_label: None,
                focus_seq: 0,
                active_session_id: None,
                unread_session: None,
                hook_session: None,
                hook_tip: None,
                tip_gone: None,
                dot_waits: false,
                active_stream_task: None,
                side_streams: HashMap::new(),
                agent_runs: HashMap::new(),
                active_proactive_task: None,
                text_only_models: HashSet::new(),
                agent_status: AgentStatus::Off,
                agent_enabled: false,
                agent_approvals: HashMap::new(),
                agent_checkpoints: HashMap::new(),
                agent_heads: HashMap::new(),
                agent_steer: Vec::new(),
            }),
            db: Mutex::new(db),
            hit_rects: Arc::new(Mutex::new(Vec::new())),
            alt_passthrough: Arc::new(AtomicBool::new(false)),
            http_client,
        })
    }

    pub fn is_text_only_model(&self, model: &str) -> bool {
        self.runtime.lock().unwrap().text_only_models.contains(model)
    }

    pub fn mark_text_only_model(&self, model: &str) {
        self.runtime.lock().unwrap().text_only_models.insert(model.to_string());
    }

    pub fn snapshot(&self) -> StateSnapshot {
        let rt = self.runtime.lock().unwrap();
        StateSnapshot {
            mode: rt.config.mode,
            model_tier: rt.config.model_tier,
            visual_state: rt.visual_state,
            hook_phrase: rt.hook_phrase.clone(),
            hook_is_tip: rt.hook_phrase.is_some() && rt.hook_tip.is_some(),
            docked: rt.docked,
            stealth_hidden: rt.stealth_hidden,
            panel_open: rt.panel_open,
            panel_pinned: rt.panel_pinned,
            temp_privacy_until: rt.temp_privacy_until,
            theme: rt.config.theme.clone(),
            exclude_from_capture: rt.config.exclude_from_capture,
            has_dropped_payload: rt.dropped_payload.is_some(),
            auto_stealth_reason: rt.auto_stealth_reason.clone(),
            game_suppressed: rt.game_suppressed,
            video_dimmed: rt.video_dimmed,
            auto_privacy_closed: rt.auto_privacy_closed,
            pending_approval: rt.pending_approval.clone(),
            unread_async_count: rt.unread_async_count,
            agent_status: rt.agent_status,
            agent_running_sessions: rt.agent_runs.keys().cloned().collect(),
            agent_enabled: rt.agent_enabled,
            interaction_mode: rt.config.interaction_mode,
            show_control_mode_debug: rt.config.use_api.show_control_mode_debug,
            thinking_level: rt.config.thinking_level,
            focus_until: rt.focus_until,
            focus_label: rt.focus_label.clone(),
            orb_anchor: rt.config.voice.orb_anchor.clone(),
            orb_edge_pos: rt.config.voice.orb_edge_pos,
            unread_session_id: rt.unread_session.as_ref().map(|(id, _)| id.clone()),
            unread_session_title: rt.unread_session.as_ref().map(|(_, t)| t.clone()),
        }
    }
}

/// Parks a session Glimpse filled on its own as the unread result, leaving the user's current
/// conversation (`active_session_id`) where it is.
pub fn set_unread_session(rt: &mut RuntimeState, session_id: String, title: &str) {
    rt.unread_session = Some((session_id, title.chars().take(28).collect()));
}

/// Conversations were deleted: neither Glimpse nor a window that has one open goes back to it.
pub fn sessions_deleted(app: &AppHandle, ids: &[String]) {
    app.state::<AppState>().runtime.lock().unwrap().forget_sessions(ids);
    emit_state(app);
    let _ = crate::events::sessions_deleted(app, ids);
}

/// A tool call waiting on the user's answer.
/// One agent loop and the run it belongs to; the handle arrives once the loop is spawned.
pub struct AgentRun {
    pub run_id: String,
    /// The words of the step under way, not stored yet.
    pub said: std::sync::Arc<Mutex<String>>,
    pub handle: Option<JoinHandle<()>>,
}

impl AgentRun {
    pub fn stop(self) {
        if let Some(handle) = self.handle {
            handle.abort();
        }
    }
}

pub struct Approval {
    /// The conversation its card is in.
    pub session_id: String,
    /// What the user is asked about.
    pub card: ToolCard,
    pub answer: Answer,
}

/// How the user answers a card that waits on them.
pub enum Answer {
    /// Agree or refuse a tool call.
    Approve(tokio::sync::oneshot::Sender<bool>),
    /// Reply to a question (`Ask`).
    Reply(tokio::sync::oneshot::Sender<String>),
}

/// What the orb says while a tool call waits on the user and the panel is closed.
pub const WAITING_HINT: &str = "待审批 · 点我查看";

/// Opens what the orb is calling attention to and makes it the conversation: an approval the
/// agent waits on first, then one a chat reply waits on, otherwise the parked background
/// result, otherwise the current chat (`open_panel_window` announces the active session to the
/// frontend).
pub fn open_unread_session(app: &AppHandle) {
    let page = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        let page = rt.hook_phrase.as_ref().and(rt.hook_session.clone()).filter(|key| key.contains(':'));
        if page.is_some() {
            rt.hook_phrase = None;
            rt.hook_session = None;
        }
        page
    };
    if page.is_some() {
        // A Bot or a Team, which only the big window has a page for.
        crate::engine::notify::open_big(app, page);
        emit_state(app);
        return;
    }
    let opened = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        // The phrase showing now names what the click is for; then a waiting approval, then the
        // parked result.
        let shown = rt.hook_phrase.as_ref().and(rt.hook_session.clone());
        let target = shown
            .or_else(|| rt.agent_approvals.values().next().map(|w| w.session_id.clone()))
            .or_else(|| rt.unread_session.as_ref().map(|(id, _)| id.clone()));
        if let Some(sid) = target.clone() {
            if rt.unread_session.as_ref().is_some_and(|(id, _)| *id == sid) {
                rt.unread_session = None;
            }
            rt.active_session_id = Some(sid);
        }
        target
    };
    if let Some(sid) = opened {
        note_opened(app, &sid);
    }
    open_panel_window(app, Some("chat"));
}

/// The user went to a conversation; when it holds a tip, that one was welcome.
pub fn note_opened(app: &AppHandle, session_id: &str) {
    let st = app.state::<AppState>();
    st.runtime.lock().unwrap().tip_gone.take_if(|t| t.session == session_id);
    let noted = crate::storage::tips::opened(&st.db.lock().unwrap(), session_id);
    if let Err(e) = noted {
        crate::storage::logs::append("app", &format!("tips: {e}"));
    }
}

pub fn emit_state(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppHandle>() {
        let _ = state;
    }
    if let Some(state) = app.try_state::<AppState>() {
        let snap = state.snapshot();
        let _ = app.emit("glimpse://state", snap);
    }
}

pub fn derive_visual_state(mode: AppMode, temp_privacy_until: Option<i64>) -> VisualState {
    if let Some(until) = temp_privacy_until {
        if Utc::now().timestamp() < until {
            return VisualState::PrivacyClosed;
        }
    }
    match mode {
        AppMode::NormalScan => VisualState::Idle,
        AppMode::ManualOnly => VisualState::Sleep,
        AppMode::PrivacyClosed => VisualState::PrivacyClosed,
    }
}

pub fn show_hook_phrase(app: &AppHandle, phrase: String, duration_secs: u64) {
    show_hook_for(app, phrase, duration_secs, None);
}

/// Shows `phrase` at the orb; a click on the orb while it shows opens `session`: a conversation, `bot:…` or `team:…`.
pub fn show_hook_for(app: &AppHandle, phrase: String, duration_secs: u64, session: Option<String>) {
    show_hook(app, phrase, duration_secs, session, None);
}

/// Shows a tip or small talk of Glimpse's own; whether the user was there to see it is found out afterwards (`tip_gone`).
/// Returns whether it showed.
pub fn show_tip(app: &AppHandle, phrase: String, duration_secs: u64, session: String, again: bool) -> bool {
    show_hook(app, phrase, duration_secs, Some(session), Some((Instant::now(), again)))
}

fn show_hook(app: &AppHandle, phrase: String, duration_secs: u64, session: Option<String>, tip: Option<(Instant, bool)>) -> bool {
    let seq = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        if Utc::now().timestamp() < rt.silent_startup_until || rt.stealth_hidden {
            return false;
        }
        rt.hook_seq += 1;
        rt.hook_phrase = Some(phrase);
        rt.hook_session = session;
        rt.hook_tip = tip;
        rt.hook_seq
    };
    emit_state(app);
    fade_hook(app, seq, duration_secs);
    true
}

/// The phrase stays while the pointer is on it, and a little longer.
pub fn hold_hook(app: &AppHandle, held: bool) {
    const AFTER_SECS: u64 = 3;
    // In case the pointer's leaving is never reported.
    const LONGEST_SECS: u64 = 60;
    let seq = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        if rt.hook_phrase.is_none() {
            return;
        }
        rt.hook_seq += 1;
        rt.hook_seq
    };
    fade_hook(app, seq, if held { LONGEST_SECS } else { AFTER_SECS });
}

/// Takes the tip at the orb away for good: less of the like from now on.
pub fn wave_tip_away(app: &AppHandle) {
    let st = app.state::<AppState>();
    let session = {
        let mut rt = st.runtime.lock().unwrap();
        if rt.hook_tip.take().is_none() {
            return;
        }
        rt.hook_seq += 1;
        rt.hook_phrase = None;
        let session = rt.hook_session.take();
        if rt.unread_session.as_ref().map(|(id, _)| id) == session.as_ref() {
            rt.unread_session = None;
        }
        if matches!(rt.visual_state, VisualState::UnreadResult | VisualState::Chatting) {
            rt.dot_waits = false;
            rt.end_look();
        }
        session
    };
    if let Some(session) = session {
        let conn = st.db.lock().unwrap();
        let noted = crate::storage::tips::less(&conn, &session).and_then(|tips| {
            tips.iter().try_for_each(|(scene, source_app, hook)| {
                crate::storage::feedback::record_feedback(&conn, scene, source_app, hook).map(|_| ())
            })
        });
        if let Err(e) = noted {
            crate::storage::logs::append("app", &format!("tips: {e}"));
        }
    }
    emit_state(app);
}

fn fade_hook(app: &AppHandle, seq: u64, duration_secs: u64) {
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(duration_secs)).await;
        let should_emit = {
            let state = app_clone.state::<AppState>();
            let mut rt = state.runtime.lock().unwrap();
            if rt.hook_seq == seq {
                let (phrase, session) = (rt.hook_phrase.take(), rt.hook_session.take());
                if let (Some((shown, again)), Some(phrase), Some(session)) = (rt.hook_tip.take(), phrase, session) {
                    rt.tip_gone = Some(TipGone { session, phrase, shown, again, away: false });
                }
                if rt.visual_state == VisualState::Chatting {
                    rt.end_look();
                }
                true
            } else {
                false
            }
        };
        if should_emit {
            emit_state(&app_clone);
        }
    });
}

pub fn open_panel_window(app: &AppHandle, active_tab: Option<&str>) {
    let pending_session = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        rt.panel_open = true;
        rt.hook_phrase = None;
        rt.hook_session = None;
        rt.unread_async_count = 0;
        rt.dot_waits = false;
        if matches!(rt.visual_state, VisualState::UnreadResult | VisualState::Chatting) {
            rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
        }
        rt.active_session_id.clone()
    };
    if let Some(capsule) = app.get_webview_window("capsule") {
        let _ = capsule.hide();
    }
    if let Some(panel) = app.get_webview_window("panel") {
        if panel.is_minimized().unwrap_or(false) {
            let _ = panel.unminimize();
        }
        ensure_panel_on_screen(&panel);
        let _ = panel.show();
        apply_capture_affinity(&panel);
        ensure_window_topmost(&panel);
        let _ = panel.set_focus();
        let _ = app.emit("glimpse://panel-anim", "open");
    }
    let _ = app.emit("glimpse://panel-tab", active_tab.unwrap_or("chat"));
    if let Some(sid) = pending_session {
        let _ = app.emit("glimpse://open-session", sid);
    }
    emit_state(app);
}

pub fn close_panel_window(app: &AppHandle) {
    let restore_capsule = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        rt.panel_open = false;
        // An approval left open in the panel must stay visible once only the orb remains.
        if rt.agent_status == AgentStatus::WaitingApproval || !rt.agent_approvals.is_empty() {
            rt.hook_phrase = Some(WAITING_HINT.to_string());
        }
        !rt.stealth_hidden && rt.auto_stealth_reason.is_none() && !rt.game_suppressed
    };
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    if restore_capsule {
        if let Some(capsule) = app.get_webview_window("capsule") {
            let state = app.state::<AppState>();
            state.alt_passthrough.store(false, std::sync::atomic::Ordering::Relaxed);
            let rects = state.hit_rects.lock().unwrap().clone();
            apply_capsule_region(&capsule, &rects, false);
            show_window_no_activate(&capsule);
        }
    }
    emit_state(app);
}

pub fn apply_docked_position(app: &AppHandle, docked: bool) {
    {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        rt.docked = docked;
    }
    if let Some(capsule) = app.get_webview_window("capsule") {
        position_capsule_bottom_left(&capsule, docked);
    }
    emit_state(app);
}

pub fn apply_stealth(app: &AppHandle, hidden: bool) {
    {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        rt.stealth_hidden = hidden;
        if hidden {
            rt.panel_open = false;
            rt.hook_phrase = None;
        }
    }
    if let Some(capsule) = app.get_webview_window("capsule") {
        if hidden {
            let _ = capsule.hide();
        } else {
            let state = app.state::<AppState>();
            state.alt_passthrough.store(false, std::sync::atomic::Ordering::Relaxed);
            let rects = state.hit_rects.lock().unwrap().clone();
            apply_capsule_region(&capsule, &rects, false);
            show_window_no_activate(&capsule);
        }
    }
    if hidden {
        if let Some(panel) = app.get_webview_window("panel") {
            let _ = panel.hide();
        }
    }
    emit_state(app);
}

/// Restores the floating capsule to the foreground at its resting corner, clearing transient
/// hidden/docked/passthrough flags so the user can always recover it from the tray.
pub fn restore_capsule_front(app: &AppHandle) {
    {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        rt.stealth_hidden = false;
        rt.docked = false;
        rt.panel_open = false;
        rt.auto_stealth_reason = None;
        rt.game_suppressed = false;
        state.alt_passthrough.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    if let Some(capsule) = app.get_webview_window("capsule") {
        let rects = app.state::<AppState>().hit_rects.lock().unwrap().clone();
        position_capsule_bottom_left(&capsule, false);
        apply_capsule_region(&capsule, &rects, false);
        show_window_no_activate(&capsule);
    }
    emit_state(app);
}

/// Surfaces a non-blocking `✓ / ✕` action proposal beside the capsule; auto-rejects on timeout.
pub fn propose_action(
    app: &AppHandle,
    kind: ActionKind,
    label: String,
    payload: String,
    timeout_secs: u64,
) {
    let (seq, id) = {
        let state = app.state::<AppState>();
        let mut rt = state.runtime.lock().unwrap();
        if Utc::now().timestamp() < rt.silent_startup_until || rt.stealth_hidden {
            return;
        }
        rt.approval_seq += 1;
        let id = Uuid::new_v4().to_string();
        rt.pending_approval = Some(ActionProposal {
            id: id.clone(),
            kind,
            label,
            payload,
            expires_at: Utc::now().timestamp() + timeout_secs as i64,
        });
        (rt.approval_seq, id)
    };
    emit_state(app);

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(timeout_secs)).await;
        let expired = {
            let st = app_clone.state::<AppState>();
            let mut rt = st.runtime.lock().unwrap();
            if rt.approval_seq == seq
                && rt.pending_approval.as_ref().is_some_and(|p| p.id == id)
            {
                rt.pending_approval = None;
                true
            } else {
                false
            }
        };
        if expired {
            emit_state(&app_clone);
        }
    });
}
