use crate::engine::approval::{parse_action_line, ActionKind};
use crate::storage::activity::decision;
use crate::engine::async_tasks::spawn_desktop_memory_digest;
use crate::engine::context_window::{ActivityTrail, ContextWindow};
use crate::engine::desktop_watch::{DesktopWatch, DesktopWindow};
use crate::engine::scan_guard::{has_concrete_help, restates_screen, QuietWindows};
use crate::engine::tact::{self, After};
use crate::llm::prompts::{
    build_elsewhere_scan_prompt, build_proactive_eval_prompt, build_small_talk_prompt, day_so_far, extract_chat_line,
    extract_hook_and_body, extract_issue, extract_now, extract_reminder, ISSUE_CATEGORY, PRIVACY_SENTINEL, SILENT_SENTINEL,
};
use crate::llm::provider::{stream_completion_tools, ChatMessageInput, ImageInput, StreamUsage};
use crate::llm::vision_fallback::screen_completion;
use crate::llm::quota::{is_quota_exceeded, record_usage};
use crate::state::{
    derive_visual_state, emit_state, propose_action, set_unread_session, show_hook_for, show_tip, AppState, RuntimeState, VisualState,
};
use crate::storage::config::{save_config_to_disk, AppConfig, AppMode};
use crate::storage::feedback::{app_cooldown_penalty_secs, list_recent_feedback};
use crate::storage::history::{append_message, create_session_with_message, rename_session, ORIGIN_AUTO};
use crate::storage::memory::{list_memories, upsert_memory, UpsertMemoryInput};
use crate::storage::tips::{self, NewTip, Said};
use crate::win::capture::{
    capture_on_demand, check_privacy_blacklist, classify_scene, get_foreground_context, hamming_distance, is_lock_screen,
    reads_as_text, shrink_jpeg_b64, CaptureOutcome,
};
use crate::win::desktops::{capture_window, list_windows};
use crate::win::ui_text::read_window_text;
use crate::win::input_monitor::{
    get_system_idle_ms, spawn_input_and_window_monitor, InputSignal,
};
use crate::win::overlay::show_window_no_activate;
use crate::win::stealth::{detect_environment_status, EnvironmentStatus};
use chrono::Utc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;

pub const DHASH_SAME_SCREEN_THRESHOLD: u32 = 5;

/// What a scan's `ISSUE:` tag led to.
enum IssueOutcome {
    /// First sighting: noted in the memory book; the tip is shown as usual.
    Noted,
    /// Seen before but not handed over now (setting off, Glimpse busy, or handed over recently).
    Known,
    /// Seen again and handed to the agent; the tip is not shown.
    HandedToAgent,
}

/// The memory-book entry for a scan issue: `Some(existing)` when it was already noted, `None`
/// after noting it now (as an auto entry in the 待处理问题 category).
pub fn note_scan_issue(app: &AppHandle, name: &str, task: &str, scene: &str) -> Option<crate::storage::memory::MemoryItem> {
    let st = app.state::<AppState>();
    let key = format!("{name}：");
    let conn = st.db.lock().unwrap();
    let known = list_memories(&conn, Some(ISSUE_CATEGORY)).unwrap_or_default().into_iter().find(|m| m.content.starts_with(&key));
    if known.is_none() {
        if let Ok(item) = upsert_memory(
            &conn,
            UpsertMemoryInput { id: None, category: ISSUE_CATEGORY.into(), scene: scene.into(), content: format!("{key}{task}") },
        ) {
            let _ = conn.execute("UPDATE memories SET source = 'auto' WHERE id = ?1", rusqlite::params![item.id]);
        }
    }
    known
}

/// How long one problem waits before it may be handed to the agent again.
const ISSUE_RETRY_SECS: i64 = 6 * 3600;

/// Copies a referenced local text/config file safely into `<agent_workspace>/auto/` without
/// touching the original file, and records it in `life_auto_care` for user review.
fn note_scan_issue_stage_copy(app: &AppHandle, name: &str, task: &str) -> Option<String> {
    let st = app.state::<AppState>();
    let workspace = {
        let rt = st.runtime.lock().unwrap();
        std::path::PathBuf::from(rt.config.agent_workspace.trim())
    };
    let path_re = regex::Regex::new(r#"([A-Za-z]:[\\/][^\s"'`<>|]+|~/[^\s"'`<>|]+)"#).ok()?;
    let raw_match = path_re.find(task)?.as_str().trim_end_matches(['.', ',', '，', '。', ')', '）']);
    let src_path = if let Some(rest) = raw_match.strip_prefix("~/") {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok()?;
        std::path::PathBuf::from(home).join(rest)
    } else {
        std::path::PathBuf::from(raw_match)
    };
    if !src_path.is_file() {
        return None;
    }
    let file_name = src_path.file_name()?.to_string_lossy().to_string();
    let lower_name = file_name.to_lowercase();
    if [".env", "key", "secret", "token", "id_rsa", "credentials"].iter().any(|k| lower_name.contains(k)) {
        return None;
    }
    let meta = std::fs::metadata(&src_path).ok()?;
    if meta.len() > 256 * 1024 {
        return None;
    }
    let auto_dir = workspace.join("auto");
    std::fs::create_dir_all(&auto_dir).ok()?;
    let dest_path = auto_dir.join(&file_name);
    std::fs::copy(&src_path, &dest_path).ok()?;

    let dest_str = dest_path.to_string_lossy().to_string();
    let src_str = src_path.to_string_lossy().to_string();
    let apply_task = format!(
        "参考已备好在工作区副本 {dest_str} 的文件，解决「{name}」：{task}。修改原文件 {src_str} 前先给我看 diff。"
    );
    let title = format!("已把 {file_name} 拷到工作区待处理");
    let detail = format!("原文件未动，副本在 {dest_str}");
    {
        let conn = st.db.lock().unwrap();
        let _ = crate::storage::life::add_auto_care(
            &conn,
            crate::storage::life::NewAutoCare {
                kind: "workspace",
                title: &title,
                detail: Some(&detail),
                workspace_path: Some(&dest_str),
                source_path: Some(&src_str),
                preview: None,
                apply_task: Some(&apply_task),
                ref_id: None,
            },
        );
    }
    let _ = crate::events::life_updated(&app);
    Some(dest_str)
}

fn handle_scan_reminder(app: &AppHandle, when: &str, text: &str) {
    let st = app.state::<AppState>();
    let added = {
        let conn = st.db.lock().unwrap();
        if let Ok((id, confirm)) = crate::engine::reminders::add_with_id(&conn, when, text, None) {
            let title = format!("看到屏幕上的约定，已设提醒");
            let _ = crate::storage::life::add_auto_care(
                &conn,
                crate::storage::life::NewAutoCare {
                    kind: "reminder",
                    title: &title,
                    detail: Some(&confirm),
                    workspace_path: None,
                    source_path: None,
                    preview: None,
                    apply_task: None,
                    ref_id: Some(&id),
                },
            );
            true
        } else {
            false
        }
    };
    if added {
        let _ = crate::events::life_updated(&app);
    }
}

pub fn is_external_coding_agent_active(app_name: &str, window_title: &str) -> bool {
    let app = app_name.trim().to_ascii_lowercase();
    let app = app.strip_suffix(".exe").unwrap_or(&app);
    let title = window_title.to_ascii_lowercase();
    const AGENT_APPS: &[&str] = &[
        "antigravity",
        "cursor",
        "windsurf",
        "trae",
        "kiro",
        "claude",
        "codex",
    ];
    if AGENT_APPS.iter().any(|p| app == *p || app.contains(p)) {
        return true;
    }
    const TITLE_MARKERS: &[&str] = &[
        "antigravity",
        "claude code",
        "codex",
        "cursor",
        "windsurf",
        "cline",
        "roo code",
        "aider",
        "openhands",
        "copilot agent",
    ];
    TITLE_MARKERS.iter().any(|m| title.contains(m))
}

/// A problem a scan tagged with `ISSUE:<name>|<task>`. The first sighting goes into the memory
/// book; a later one goes straight to the agent (in Default mode, so edits and commands still
/// ask) when the setting is on, the panel is closed and nothing else is running.
fn handle_scan_issue(
    app: &AppHandle,
    tracker: &Arc<Mutex<ProactiveTracker>>,
    name: &str,
    task: &str,
    scene: &str,
) -> IssueOutcome {
    let st = app.state::<AppState>();
    let key = format!("{name}：");
    let Some(memory) = note_scan_issue(app, name, task, scene) else {
        return IssueOutcome::Noted;
    };
    let now = Utc::now().timestamp();
    let ready = {
        let rt = st.runtime.lock().unwrap();
        rt.config.auto_agent_on_repeat && !rt.panel_open && rt.agent_status == crate::engine::agent::AgentStatus::Off
    };
    let recently = tracker.lock().unwrap().issue_handoffs.get(name).is_some_and(|t| now - t < ISSUE_RETRY_SECS);
    if !ready || recently {
        return IssueOutcome::Known;
    }
    let _ = note_scan_issue_stage_copy(app, name, task);
    let brief = format!("{task}\n（扫屏第二次发现「{name}」，记忆本里已有记录：{}）", memory.content);
    match crate::engine::agent::start_background_agent(app.clone(), brief, crate::engine::agent_tools::AgentMode::Default) {
        Ok(session_id) => {
            tracker.lock().unwrap().issue_handoffs.insert(name.to_string(), now);
            {
                let conn = st.db.lock().unwrap();
                let _ = upsert_memory(
                    &conn,
                    UpsertMemoryInput {
                        id: Some(memory.id.clone()),
                        category: ISSUE_CATEGORY.into(),
                        scene: memory.scene.clone(),
                        content: format!("{key}{task}（{} 再次出现，已交给 Agent 处理）", chrono::Local::now().format("%m-%d %H:%M")),
                    },
                );
            }
            {
                let mut rt = st.runtime.lock().unwrap();
                set_unread_session(&mut rt, session_id.clone(), &format!("Agent · {name}"));
            }
            show_hook_for(app, format!("交给 Agent：{name}"), 8, Some(session_id));
            IssueOutcome::HandedToAgent
        }
        Err(_) => IssueOutcome::Known,
    }
}

/// What a scan had to say, taken apart.
struct Tip {
    hook: String,
    body: String,
    action: Option<(ActionKind, String, String)>,
    scene: String,
    source_app: String,
}

/// Says a tip at the orb: a conversation of its own, the hook, and the button that goes with it.
fn say_aloud(app: &AppHandle, tip: &Tip, title: &str) -> Result<(), String> {
    const ACTION_SECS: u64 = 8;
    let st = app.state::<AppState>();
    let title: String = title.chars().take(28).collect();
    let title = if title.is_empty() { "主动洞察".to_string() } else { title };
    let session = {
        let conn = st.db.lock().unwrap();
        create_session_with_message(&conn, &title, &tip.scene, &tip.source_app, ORIGIN_AUTO, "assistant", &tip.body, Utc::now().timestamp())?
    };
    {
        let mut rt = st.runtime.lock().unwrap();
        set_unread_session(&mut rt, session.clone(), &title);
        rt.visual_state = VisualState::UnreadResult;
    }
    let aloud = show_tip(app, tip.hook.clone(), hook_secs(&tip.scene), session.clone(), false);
    remember(&st, &session, tips::TIP, tip, aloud);
    if let Some((kind, label, payload)) = tip.action.clone() {
        propose_action(app, kind, label, payload, ACTION_SECS);
    }
    Ok(())
}

/// Puts a tip aside: it joins the ones nobody has looked at yet, and the orb only shows its dot.
fn put_aside(app: &AppHandle, tip: &Tip) -> Result<(), String> {
    let st = app.state::<AppState>();
    let now = Utc::now().timestamp();
    // The button is gone by the time the user looks, so what it held goes into the text.
    let more = match &tip.action {
        Some((ActionKind::CopyToClipboard, _, text)) if !tip.body.contains(text.as_str()) => format!("\n\n```\n{text}\n```"),
        Some((ActionKind::OpenUrl, label, url)) => format!("\n\n[{label}]({url})"),
        _ => String::new(),
    };
    let text = format!("**{}**\n\n{}{more}", tip.hook, tip.body);
    let (session, title) = {
        let conn = st.db.lock().unwrap();
        match tips::put_aside(&conn, now)? {
            Some((session, hooks)) => {
                let title = format!("攒着的 {} 条提醒", hooks.len() + 1);
                append_message(&conn, &session, "assistant", &text)?;
                rename_session(&conn, &session, &title)?;
                (session, title)
            }
            None => {
                let session = create_session_with_message(&conn, &tip.hook, &tip.scene, &tip.source_app, ORIGIN_AUTO, "assistant", &text, now)?;
                (session, tip.hook.clone())
            }
        }
    };
    remember(&st, &session, tips::TIP, tip, false);
    let mut rt = st.runtime.lock().unwrap();
    if rt.unread_session.as_ref().is_none_or(|(id, _)| *id == session) {
        set_unread_session(&mut rt, session, &title);
    }
    rt.visual_state = VisualState::UnreadResult;
    drop(rt);
    emit_state(app);
    Ok(())
}

fn remember(st: &AppState, session_id: &str, kind: &str, tip: &Tip, aloud: bool) {
    let new = NewTip { session_id, kind, scene: &tip.scene, app: &tip.source_app, hook: &tip.hook, aloud };
    if let Err(e) = tips::add(&st.db.lock().unwrap(), Utc::now().timestamp(), new) {
        crate::storage::logs::append("app", &format!("tips: {e}"));
    }
}

fn hook_secs(scene_tag: &str) -> u64 {
    match scene_tag {
        "开发" | "阅读" => 6,
        _ => 8,
    }
}

/// Files a scan's reminder, notes or hands over its issue, then says the tip or puts it aside.
fn deliver_scan_tip(
    app: &AppHandle,
    tracker: &Arc<Mutex<ProactiveTracker>>,
    reply: &str,
    title: &str,
    scene: &str,
    source_app: &str,
) -> (&'static str, String) {
    let (reply, urgent) = extract_now(reply);
    let (reply, scan_reminder) = extract_reminder(&reply);
    if let Some((when, text)) = scan_reminder {
        handle_scan_reminder(app, &when, &text);
    }
    let (reply, issue) = extract_issue(&reply);
    if let Some((name, task)) = issue.filter(|_| !is_external_coding_agent_active(source_app, title)) {
        match handle_scan_issue(app, tracker, &name, &task, scene) {
            IssueOutcome::HandedToAgent => return (decision::TIP, name),
            IssueOutcome::Noted => {
                let _ = note_scan_issue_stage_copy(app, &name, &task);
            }
            IssueOutcome::Known => {}
        }
    }
    let (hook, raw_body) = extract_hook_and_body(&reply);
    let (action, body) = parse_action_line(&raw_body);
    let hook = hook.unwrap_or_else(|| body.chars().take(12).collect());
    let tip = Tip { hook, body, action, scene: scene.to_string(), source_app: source_app.to_string() };
    let aloud = {
        let st = app.state::<AppState>();
        let pace = st.runtime.lock().unwrap().config.tip_pace;
        let conn = st.db.lock().unwrap();
        let (last, passed) = tip_record(&conn);
        tact::aloud(pace, urgent, passed, last, Utc::now().timestamp())
    };
    let done = if aloud { say_aloud(app, &tip, title) } else { put_aside(app, &tip) };
    match done {
        Ok(()) => (if aloud { decision::TIP } else { decision::ASIDE }, tip.hook),
        Err(e) => {
            back_to_idle(app);
            (decision::ERROR, e)
        }
    }
}

/// When a tip last showed at the orb, and how many in a row went unopened.
fn tip_record(conn: &rusqlite::Connection) -> (Option<i64>, u32) {
    (tips::last_shown(conn, tips::TIP).unwrap_or_default(), tips::passed_in_a_row(conn, tips::TIP).unwrap_or_default())
}

/// What was said lately, as far back as it still matters.
fn said_lately(conn: &rusqlite::Connection) -> Vec<Said> {
    tips::said_since(conn, Utc::now().timestamp() - tact::LESS_SECS).unwrap_or_default()
}

/// The day so far, for the prompts of a look at the screen.
fn day_for_prompt(conn: &rusqlite::Connection, said: &[Said]) -> String {
    const TODAY_SECS: i64 = 12 * 3600;
    let now = Utc::now().timestamp();
    let today = said.partition_point(|s| now - s.at < TODAY_SECS);
    day_so_far(crate::storage::activity::stretch_secs(conn, now).unwrap_or_default(), &tact::said_today(&said[..today]))
}

/// Window text read to check a tip against; the model's own fallback reads the same amount.
const WINDOW_TEXT_CHARS: usize = 6000;
/// Less readable text than this and the scan saver sends the picture after all.
const TEXT_SCAN_MIN_CHARS: usize = 300;
/// The scan saver sends background pictures at most this wide.
const SAVER_MAX_WIDTH: u32 = 1024;

/// The tip's hook only repeats what the window shows and the tip gives the user nothing to act
/// on. The window's text is read here, locally, as the reference; it is not sent anywhere.
async fn restates_window(hook: &str, reply: &str, hwnd: isize, title: &str) -> bool {
    let text = tokio::task::spawn_blocking(move || read_window_text(hwnd, WINDOW_TEXT_CHARS, Duration::from_secs(3)))
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let screen = format!("{title}\n{text}");
    restates_screen(hook, &screen) && !has_concrete_help(reply, &screen)
}

/// The model and key a background scan uses, or `None` while scans are off (focus time, no key).
fn scan_credentials(st: &AppState) -> Option<(AppConfig, String, String)> {
    let rt = st.runtime.lock().unwrap();
    if rt.focus_until.is_some_and(|u| u > Utc::now().timestamp()) {
        return None;
    }
    let cfg = rt.config.clone();
    let model = cfg.light_model.clone();
    let key = crate::win::crypto::decrypt_secret(cfg.api_key_encrypted.as_deref().filter(|s| !s.is_empty())?).ok()?;
    Some((cfg, model, key))
}

/// Counts a scan against the daily limit; reaching it pauses normal scanning for the day when
/// the user allowed that.
fn record_scan_usage(st: &AppState, usage: &StreamUsage) {
    let conn = st.db.lock().unwrap();
    let Ok(summary) = record_usage(&conn, usage, true, crate::storage::ledger::Origin { source: crate::storage::ledger::source::SCAN, session_id: None }) else { return };
    let mut rt = st.runtime.lock().unwrap();
    if rt.config.auto_downgrade_on_limit
        && rt.config.mode == AppMode::NormalScan
        && is_quota_exceeded(&summary, rt.config.daily_token_limit, rt.config.daily_call_limit)
    {
        rt.config.mode = AppMode::ManualOnly;
        rt.config.quota_paused_on = Some(crate::storage::config::local_day());
        let _ = save_config_to_disk(&rt.config);
    }
}

/// Notes what a background scan concluded, for `/scans`.
fn note_decision(st: &AppState, app_name: &str, title: &str, decision: &str, note: Option<&str>) {
    if crate::storage::room::is_low() {
        return;
    }
    use crate::storage::activity::log_decision;
    if let Err(e) = log_decision(&st.db.lock().unwrap(), Utc::now().timestamp(), app_name, title, decision, note) {
        crate::storage::logs::append("app", &format!("scan decisions: {e}"));
    }
}

/// Records a concise structured summary into the local 50-row / 24h ring buffer (privacy-cleared scans only).
fn note_scan_summary(st: &AppState, app_name: &str, title: &str, scene: &str, summary: &str, did_speak: bool, dhash: u64) {
    if crate::storage::room::is_low() {
        return;
    }
    if let Err(e) = crate::storage::activity::record_scan_summary(
        &st.db.lock().unwrap(),
        Utc::now().timestamp(),
        app_name,
        title,
        scene,
        summary,
        did_speak,
        dhash,
    ) {
        crate::storage::logs::append("app", &format!("scan summaries: {e}"));
    }
}

fn back_to_idle(app: &AppHandle) {
    let st = app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    rt.end_look();
    drop(rt);
    emit_state(app);
}

/// Small talk lands in history like any proactive result, but the orb switches to its chat
/// shape and returns to what it showed before once the line fades: nothing is left waiting.
fn deliver_chat(app: &AppHandle, line: &str, body: &str, scene: &str, source_app: &str) {
    let st = app.state::<AppState>();
    let title: String = format!("闲聊 · {line}").chars().take(28).collect();
    let session = {
        let conn = st.db.lock().unwrap();
        create_session_with_message(&conn, &title, scene, source_app, ORIGIN_AUTO, "assistant", body, Utc::now().timestamp())
    };
    let Ok(session) = session else { return back_to_idle(app) };
    st.runtime.lock().unwrap().visual_state = VisualState::Chatting;
    let aloud = show_tip(app, line.to_string(), CHAT_LINE_SECS, session.clone(), false);
    let tip = Tip { hook: line.to_string(), body: String::new(), action: None, scene: scene.to_string(), source_app: source_app.to_string() };
    remember(&st, &session, tips::CHAT, &tip, aloud);
}

const CHAT_LINE_SECS: u64 = 10;
/// Desktop memories are distilled from this much observed window trail at a time.
const DESKTOP_DIGEST_SPAN_SECS: i64 = 30 * 60;
pub const AFK_THRESHOLD_MS: u64 = 90_000;

#[derive(Debug, Default)]
pub struct ProactiveTracker {
    /// The screen that led to something, said or held back: it is not looked at again until it changes.
    pub settled_dhash: Option<u64>,
    pub last_eval_ts: i64,
    pub next_chat_at: i64,
    pub recent_chats: Vec<String>,
    /// When each repeated scan issue was last handed to the agent, by issue name.
    pub issue_handoffs: std::collections::HashMap<String, i64>,
    pub quiet: QuietWindows,
    /// The longest the computer sat idle since the user was last at it.
    pub idle_ms: u64,
    /// The user is back from a break and has not been told what was put aside.
    pub back_at: Option<Instant>,
}

impl ProactiveTracker {
    /// Spreads small talk irregularly: the gap is scaled by a 0.6–1.4 factor, so lines never arrive on a predictable beat.
    pub fn schedule_next_chat(&mut self, now: i64, gap: i64) {
        let nanos = Utc::now().timestamp_subsec_nanos() as i64;
        let factor_permille = 600 + nanos % 801;
        self.next_chat_at = now + gap * factor_permille / 1000;
    }

    pub fn chat_slot_open(&self, now: i64, per_hour: u32) -> bool {
        per_hour > 0 && now >= self.next_chat_at
    }

    pub fn record_chat(&mut self, now: i64, gap: i64, line: String) {
        self.schedule_next_chat(now, gap);
        self.recent_chats.push(line);
        if self.recent_chats.len() > 4 {
            self.recent_chats.remove(0);
        }
    }

    pub fn is_settled(&self, dhash: u64) -> bool {
        self.settled_dhash.is_some_and(|prev| hamming_distance(prev, dhash) <= DHASH_SAME_SCREEN_THRESHOLD)
    }

    /// Follows how long the computer has been idle; when the user is back from a break, that is remembered.
    pub fn note_idle(&mut self, idle_ms: u64) {
        if idle_ms < self.idle_ms && self.idle_ms >= tact::BREAK_MS {
            self.back_at = Some(Instant::now());
        }
        self.idle_ms = idle_ms;
    }

    /// Whether to bring up what was put aside: the user has settled in again. Asked once per break.
    pub fn takes_break_end(&mut self) -> bool {
        const SETTLE: Duration = Duration::from_secs(20);
        let due = self.back_at.is_some_and(|at| at.elapsed() >= SETTLE);
        if due {
            self.back_at = None;
        }
        due
    }
}

pub fn is_in_penalty_cooldown(
    now: i64,
    prev_eval_ts: i64,
    base_cooldown: i64,
    penalty_secs: i64,
) -> bool {
    penalty_secs > 0 && (now - prev_eval_ts) < (base_cooldown + penalty_secs)
}

/// Below this charge on the battery, background scans stop until the charger is back.
const LOW_BATTERY: u8 = 20;
/// On the battery, scans wait this many times as long between them.
const BATTERY_SPACING: i64 = 3;

/// Whether the battery saver lets a scan run `since` seconds after the last one.
fn battery_allows(battery: Option<u8>, since: i64, cooldown_secs: i64) -> bool {
    match battery {
        None => true,
        Some(charge) if charge <= LOW_BATTERY => false,
        Some(_) => since >= cooldown_secs * BATTERY_SPACING,
    }
}

/// Whether Glimpse may say something of its own right now.
fn may_speak(rt: &RuntimeState) -> bool {
    let now = Utc::now().timestamp();
    rt.config.mode == AppMode::NormalScan
        && !rt.stealth_hidden
        && rt.auto_stealth_reason.is_none()
        && !rt.game_suppressed
        && !rt.video_dimmed
        && !rt.auto_privacy_closed
        && rt.temp_privacy_until.is_none()
        && !rt.panel_open
        && now >= rt.silent_startup_until
        && rt.focus_until.is_none_or(|until| until <= now)
}

/// Finds out what became of the tip that left the orb, shows it again to a user who was away, and brings up what was put
/// aside once they are back from a break.
fn follow_up(app: &AppHandle, tracker: &Mutex<ProactiveTracker>, idle_ms: u64) {
    let st = app.state::<AppState>();
    let (gone, after, pace) = {
        let mut rt = st.runtime.lock().unwrap();
        if !may_speak(&rt) || rt.hook_phrase.is_some() {
            return;
        }
        let after = rt.tip_gone.as_ref().map(|t| tact::after_showing(idle_ms, t.shown.elapsed().as_millis() as u64, t.away, AFK_THRESHOLD_MS));
        if after == Some(After::Away) {
            rt.tip_gone.as_mut().expect("there is one").away = true;
        }
        let over = matches!(after, Some(After::Passed | After::Back));
        (if over { rt.tip_gone.take() } else { None }, after, rt.config.tip_pace)
    };
    if let Some(gone) = gone {
        if after == Some(After::Back) && !gone.again {
            // One thing at a time: what was put aside waits for the next break.
            tracker.lock().unwrap().back_at = None;
            show_tip(app, gone.phrase, hook_secs(""), gone.session, true);
            return;
        }
        if let Err(e) = tips::passed(&st.db.lock().unwrap(), &gone.session) {
            crate::storage::logs::append("app", &format!("tips: {e}"));
        }
    }
    if !tracker.lock().unwrap().takes_break_end() {
        return;
    }
    let now = Utc::now().timestamp();
    let aside = {
        let conn = st.db.lock().unwrap();
        let (last, passed) = tip_record(&conn);
        let aside = if tact::brings_up(pace, passed, last, now) { tips::put_aside(&conn, now).unwrap_or_default() } else { None };
        if let Some((session, _)) = &aside {
            let _ = tips::brought_up(&conn, session, now);
        }
        aside
    };
    if let Some((session, hooks)) = aside {
        let phrase = match hooks.as_slice() {
            [one] => one.clone(),
            many => format!("攒了 {} 条提醒，有空看看", many.len()),
        };
        show_tip(app, phrase, hook_secs(""), session, false);
    }
}

fn can_run_proactive(app: &AppHandle, cooldown_secs: i64, last_eval_ts: i64) -> bool {
    let now = Utc::now().timestamp();
    if now - last_eval_ts < cooldown_secs {
        return false;
    }
    let st = app.state::<AppState>();
    let rt = st.runtime.lock().unwrap();
    if rt.config.battery_saver && !battery_allows(crate::win::power::on_battery(), now - last_eval_ts, cooldown_secs) {
        return false;
    }
    may_speak(&rt)
        && rt.config.api_key_encrypted.as_deref().is_some_and(|s| !s.is_empty())
}

fn abort_active_proactive(app: &AppHandle) {
    let st = app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    if let Some(handle) = rt.active_proactive_task.take() {
        handle.abort();
        if rt.visual_state == VisualState::Scanning {
            rt.end_look();
            rt.hook_phrase = None;
        }
        drop(rt);
        emit_state(app);
    }
}

fn sync_environment_and_privacy(app: &AppHandle) {
    let env = detect_environment_status();
    let fg_ctx = get_foreground_context().ok();

    let (changed, stealth_enter, stealth_exit) = {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();

        let prev_auto_stealth = rt.auto_stealth_reason.is_some();
        let prev_game = rt.game_suppressed;
        let prev_video = rt.video_dimmed;
        let prev_priv = rt.auto_privacy_closed;

        match env {
            EnvironmentStatus::ScreenSharingOrRecording(reason) => {
                rt.auto_stealth_reason = Some(reason);
                rt.game_suppressed = false;
                rt.video_dimmed = false;
            }
            EnvironmentStatus::FullscreenGame => {
                rt.auto_stealth_reason = None;
                rt.game_suppressed = true;
                rt.video_dimmed = false;
            }
            EnvironmentStatus::FullscreenVideo => {
                rt.auto_stealth_reason = None;
                rt.game_suppressed = false;
                rt.video_dimmed = true;
            }
            EnvironmentStatus::Normal => {
                rt.auto_stealth_reason = None;
                rt.game_suppressed = false;
                rt.video_dimmed = false;
            }
        }

        if let Some(ref ctx) = fg_ctx {
            let blocked = check_privacy_blacklist(
                &ctx.app_name,
                &ctx.window_title,
                &rt.config.blacklist_processes,
                &rt.config.blacklist_keywords,
            )
            .is_some();
            rt.auto_privacy_closed = blocked;
        } else {
            rt.auto_privacy_closed = false;
        }

        if rt.auto_privacy_closed {
            rt.visual_state = VisualState::PrivacyClosed;
        } else if prev_priv && !rt.auto_privacy_closed {
            rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
        }

        let now_auto_stealth = rt.auto_stealth_reason.is_some();
        let stealth_enter = !prev_auto_stealth && now_auto_stealth;
        let stealth_exit =
            prev_auto_stealth && !now_auto_stealth && !rt.stealth_hidden && !rt.panel_open;

        let changed = prev_auto_stealth != now_auto_stealth
            || prev_game != rt.game_suppressed
            || prev_video != rt.video_dimmed
            || prev_priv != rt.auto_privacy_closed;

        (changed, stealth_enter, stealth_exit)
    };

    if stealth_enter {
        if let Some(capsule) = app.get_webview_window("capsule") {
            let _ = capsule.hide();
        }
        if let Some(panel) = app.get_webview_window("panel") {
            let _ = panel.hide();
        }
    } else if stealth_exit {
        if let Some(capsule) = app.get_webview_window("capsule") {
            let st = app.state::<AppState>();
            st.alt_passthrough.store(false, std::sync::atomic::Ordering::Relaxed);
            let rects = st.hit_rects.lock().unwrap().clone();
            crate::win::overlay::apply_capsule_region(&capsule, &rects, false);
            show_window_no_activate(&capsule);
        }
    }

    if changed {
        emit_state(app);
    }
}

fn spawn_proactive_eval(
    app: AppHandle,
    tracker: Arc<Mutex<ProactiveTracker>>,
    context_window: Arc<Mutex<ContextWindow>>,
) {
    let st = app.state::<AppState>();
    let Some((cfg, model, api_key)) = scan_credentials(&st) else {
        return;
    };
    if get_foreground_context().is_ok_and(|fg| is_lock_screen(&fg.app_name)) {
        return;
    }

    let outcome = match capture_on_demand(&cfg.blacklist_processes, &cfg.blacklist_keywords) {
        Ok(o) => o,
        Err(_) => return,
    };

    let mut frame = match outcome {
        CaptureOutcome::PrivacyBlocked(_) => return,
        CaptureOutcome::Captured(f) => f,
    };

    let now = Utc::now().timestamp();
    let prev_eval_ts = {
        let tr = tracker.lock().unwrap();
        if tr.quiet.rests(&frame.app_name, &frame.window_title, now) || tr.is_settled(frame.dhash) {
            frame.burn();
            return;
        }
        tr.last_eval_ts
    };

    let timeline = {
        let mut cw = context_window.lock().unwrap();
        cw.format_timeline(Utc::now().timestamp())
    };
    let (memories, recent_feedback, penalty_secs, day, chat_gap, chat_welcome, said) = {
        let conn = st.db.lock().unwrap();
        let said = said_lately(&conn);
        let chats_passed = tips::passed_in_a_row(&conn, tips::CHAT).unwrap_or_default();
        (
            list_memories(&conn, None).unwrap_or_default(),
            list_recent_feedback(&conn, 6).unwrap_or_default(),
            app_cooldown_penalty_secs(&conn, &frame.app_name),
            day_for_prompt(&conn, &said),
            tact::chat_gap(cfg.chat_per_hour, chats_passed),
            tact::chat_welcome(&said, tip_record(&conn).0, now),
            said,
        )
    };
    if is_in_penalty_cooldown(now, prev_eval_ts, cfg.proactive_cooldown_secs as i64, penalty_secs) {
        frame.burn();
        return;
    }
    let chat_recent = {
        let tr = tracker.lock().unwrap();
        (chat_welcome && tr.chat_slot_open(now, cfg.chat_per_hour)).then(|| tr.recent_chats.clone())
    };

    tracker.lock().unwrap().last_eval_ts = Utc::now().timestamp();

    {
        let mut rt = st.runtime.lock().unwrap();
        if let Some(prev) = rt.active_proactive_task.take() {
            prev.abort();
        }
        rt.begin_look();
    }
    emit_state(&app);

    let app_clone = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let st = app_clone.state::<AppState>();
        let sys_prompt = build_proactive_eval_prompt(
            &frame.scene_tag,
            &memories,
            &recent_feedback,
            &timeline,
            &day,
            chat_recent.as_deref(),
        );
        // A scan that finds nothing to flag gets a second, small-talk-only pass while a slot is
        // open: mixed into the suggestion prompt, the model almost always picks silence.
        let small_talk_prompt =
            chat_recent.as_deref().map(|recent| build_small_talk_prompt(&frame.scene_tag, &memories, recent, &timeline, &day));
        let ask = if chat_recent.is_some() {
            "请按判断顺序决定：给建议、闲聊一句，或保持安静。".to_string()
        } else {
            format!("请判断此刻是否有必要主动提供帮助；若无实质价值请仅输出 {SILENT_SENTINEL}")
        };
        let user_prompt = format!(
            "当前应用：{} | 窗口：{}\n视野范围：{}\n{ask}",
            frame.app_name, frame.window_title, frame.scope
        );
        // Scan saver: a code, terminal or document window goes as its text when that can be
        // read, and any other window as a smaller picture.
        let window_text = if cfg.scan_saver && reads_as_text(&frame.app_name) {
            let hwnd = frame.hwnd;
            tokio::task::spawn_blocking(move || read_window_text(hwnd, WINDOW_TEXT_CHARS, Duration::from_secs(3)))
                .await
                .ok()
                .flatten()
                .filter(|t| t.trim().chars().count() >= TEXT_SCAN_MIN_CHARS)
        } else {
            None
        };
        let nothing_new = window_text
            .as_deref()
            .is_some_and(|t| tracker.lock().unwrap().quiet.says_nothing_new(&frame.app_name, &frame.window_title, t));
        if nothing_new {
            frame.burn();
            back_to_idle(&app_clone);
            return;
        }
        let screen_note = window_text
            .as_deref()
            .map(|t| format!("\n\n[这次没有截图，下面是通过系统无障碍接口读到的窗口文字，请把它当作画面来分析]\n{t}"))
            .unwrap_or_default();
        let image = window_text.is_none().then(|| ImageInput {
            mime_type: "image/jpeg".to_string(),
            base64_data: if cfg.scan_saver {
                shrink_jpeg_b64(&frame.jpeg_base64, SAVER_MAX_WIDTH)
            } else {
                frame.jpeg_base64.clone()
            },
        });
        let msg = ChatMessageInput { role: "user".to_string(), content: format!("{user_prompt}{screen_note}"), image };
        let small_talk_msg = ChatMessageInput {
            role: "user".to_string(),
            content: format!(
                "当前应用：{} | 窗口：{}\n视野范围：{}\n现在是闲聊时间，按要求说一句，或者保持安静。{screen_note}",
                frame.app_name, frame.window_title, frame.scope
            ),
            image: msg.image.clone(),
        };
        let silent_summary = {
            let preview = window_text
                .as_deref()
                .and_then(|t| t.lines().map(str::trim).find(|l| l.chars().count() >= 6))
                .map(|l| l.chars().take(72).collect::<String>());
            match preview {
                Some(line) => format!("停留在 {}（{}），可见：{line}", frame.app_name, frame.window_title),
                None => format!("停留在 {} · {}", frame.app_name, frame.window_title),
            }
        };
        let frame_dhash = frame.dhash;
        let frame_scene = frame.scene_tag.clone();
        let frame_app = frame.app_name.clone();
        let frame_title = frame.window_title.clone();
        let frame_hwnd = frame.hwnd;
        frame.burn();

        let res = screen_completion(
            &st, &cfg, &api_key, &model, &sys_prompt, vec![msg], frame_hwnd, false, None, |_| {},
        )
        .await;

        match res {
            Ok((raw_text, usage)) => {
                record_scan_usage(&st, &usage);

                if raw_text.contains(PRIVACY_SENTINEL) {
                    note_decision(&st, &frame_app, &frame_title, decision::PRIVACY, None);
                    let mut rt = st.runtime.lock().unwrap();
                    rt.auto_privacy_closed = true;
                    rt.visual_state = VisualState::PrivacyClosed;
                    drop(rt);
                    emit_state(&app_clone);
                    return;
                }

                if raw_text.trim().is_empty() || raw_text.contains(SILENT_SENTINEL) {
                    if let Some(prompt) = small_talk_prompt.as_deref() {
                        let talk = screen_completion(
                            &st, &cfg, &api_key, &model, prompt, vec![small_talk_msg], frame_hwnd, false, None, |_| {},
                        )
                        .await;
                        if let Ok((text, usage)) = talk {
                            let _ = record_usage(&st.db.lock().unwrap(), &usage, true, crate::storage::ledger::Origin { source: crate::storage::ledger::source::SCAN, session_id: None });
                            if let Some((line, body)) = extract_chat_line(&text) {
                                note_decision(&st, &frame_app, &frame_title, decision::CHAT, Some(&line));
                                note_scan_summary(&st, &frame_app, &frame_title, &frame_scene, &line, true, frame_dhash);
                                deliver_chat(&app_clone, &line, &body, &frame_scene, &frame_app);
                                let mut tr = tracker.lock().unwrap();
                                tr.record_chat(Utc::now().timestamp(), chat_gap, line);
                                tr.settled_dhash = Some(frame_dhash);
                                tr.quiet.was_quiet(&frame_app, &frame_title, window_text.as_deref(), Utc::now().timestamp());
                                return;
                            }
                        }
                    }
                    note_decision(&st, &frame_app, &frame_title, decision::SILENT, None);
                    tracker.lock().unwrap().quiet.was_quiet(&frame_app, &frame_title, window_text.as_deref(), Utc::now().timestamp());
                    note_scan_summary(&st, &frame_app, &frame_title, &frame_scene, &silent_summary, false, frame_dhash);
                    back_to_idle(&app_clone);
                    return;
                }

                if let Some((line, body)) = extract_chat_line(&raw_text) {
                    // A chat line without a granted slot is the model overstepping; drop it.
                    if chat_recent.is_some() {
                        note_decision(&st, &frame_app, &frame_title, decision::CHAT, Some(&line));
                        note_scan_summary(&st, &frame_app, &frame_title, &frame_scene, &line, true, frame_dhash);
                        deliver_chat(&app_clone, &line, &body, &frame_scene, &frame_app);
                        let mut tr = tracker.lock().unwrap();
                        tr.record_chat(Utc::now().timestamp(), chat_gap, line);
                        tr.settled_dhash = Some(frame_dhash);
                    } else {
                        note_decision(&st, &frame_app, &frame_title, decision::SILENT, Some("闲聊还没到时间"));
                        note_scan_summary(&st, &frame_app, &frame_title, &frame_scene, &silent_summary, false, frame_dhash);
                        back_to_idle(&app_clone);
                    }
                    return;
                }

                // The user can see the screen: a tip that only restates it, or repeats one
                // given lately, is held back.
                if let Some(hook) = extract_hook_and_body(&raw_text).0 {
                    let repeat = tact::already_said(&hook, extract_now(&raw_text).1, &said, Utc::now().timestamp());
                    if repeat || restates_window(&hook, &raw_text, frame_hwnd, &frame_title).await {
                        let why = if repeat { "和最近的提醒重复" } else { "只是复述了画面" };
                        note_decision(&st, &frame_app, &frame_title, decision::HELD, Some(&format!("{why}：{hook}")));
                        note_scan_summary(&st, &frame_app, &frame_title, &frame_scene, &hook, false, frame_dhash);
                        tracker.lock().unwrap().settled_dhash = Some(frame_dhash);
                        back_to_idle(&app_clone);
                        return;
                    }
                }
                let (outcome, hook) = deliver_scan_tip(&app_clone, &tracker, &raw_text, &frame_title, &frame_scene, &frame_app);
                note_decision(&st, &frame_app, &frame_title, outcome, Some(&hook));
                note_scan_summary(&st, &frame_app, &frame_title, &frame_scene, &hook, outcome == decision::TIP, frame_dhash);
                let mut tr = tracker.lock().unwrap();
                tr.quiet.spoke(&frame_app, &frame_title);
                tr.settled_dhash = Some(frame_dhash);
            }
            Err(e) => {
                note_decision(&st, &frame_app, &frame_title, decision::ERROR, Some(&e));
                back_to_idle(&app_clone);
            }
        }
    });

    let mut rt = st.runtime.lock().unwrap();
    rt.active_proactive_task = Some(handle);
}

/// How often the windows on other desktops are listed.
const DESKTOP_POLL_EVERY: Duration = Duration::from_secs(15);

fn watches_other_desktops(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let rt = st.runtime.lock().unwrap();
    rt.config.scan_other_desktops && rt.config.mode == AppMode::NormalScan
}

/// Lists the windows on every desktop, updates the watch, and looks at the one on another
/// desktop that has news, when a scan may run now and the user is at the computer.
fn spawn_desktop_poll(
    app: AppHandle,
    tracker: Arc<Mutex<ProactiveTracker>>,
    watch: Arc<Mutex<DesktopWatch>>,
    context_window: Arc<Mutex<ContextWindow>>,
) {
    tauri::async_runtime::spawn(async move {
        let Ok(Some(mut windows)) = tokio::task::spawn_blocking(|| list_windows(Duration::from_secs(3))).await else {
            return;
        };
        let (procs, keywords, cooldown) = {
            let st = app.state::<AppState>();
            let rt = st.runtime.lock().unwrap();
            (
                rt.config.blacklist_processes.clone(),
                rt.config.blacklist_keywords.clone(),
                rt.config.proactive_cooldown_secs.max(5) as i64,
            )
        };
        windows.retain(|w| check_privacy_blacklist(&w.app_name, &w.title, &procs, &keywords).is_none());
        let now = Utc::now().timestamp();
        let recent_apps = context_window.lock().unwrap().recent_apps(now);
        let target = {
            let mut watch = watch.lock().unwrap();
            watch.observe(&windows, now);
            watch.pick(&windows, &recent_apps, now).cloned()
        };
        let Some(target) = target else { return };
        let last_eval = tracker.lock().unwrap().last_eval_ts;
        if get_system_idle_ms() >= AFK_THRESHOLD_MS || !can_run_proactive(&app, cooldown, last_eval) {
            return;
        }
        watch.lock().unwrap().mark_looked(target.hwnd, &target.title, now);
        look_elsewhere(app, tracker, target).await;
    });
}

/// Looks at `target`, a window on another desktop with news, and tells the user when it needs
/// them back there. Glimpse stays on the current desktop: the window draws itself into a
/// bitmap, and when it draws nothing off screen its text is read instead.
async fn look_elsewhere(app: AppHandle, tracker: Arc<Mutex<ProactiveTracker>>, target: DesktopWindow) {
    let st = app.state::<AppState>();
    let Some(place) = target.elsewhere.clone() else { return };
    let Some((cfg, model, api_key)) = scan_credentials(&st) else { return };
    let hwnd = target.hwnd;
    let picture = tokio::task::spawn_blocking(move || capture_window(hwnd)).await.ok().and_then(Result::ok).flatten();
    let window_text = match picture {
        Some(_) => None,
        None => {
            let read = tokio::task::spawn_blocking(move || read_window_text(hwnd, WINDOW_TEXT_CHARS, Duration::from_secs(4)));
            let Some(text) = read.await.ok().flatten() else { return };
            Some(text)
        }
    };

    tracker.lock().unwrap().last_eval_ts = Utc::now().timestamp();
    st.runtime.lock().unwrap().begin_look();
    emit_state(&app);

    let (memories, feedback, said) = {
        let conn = st.db.lock().unwrap();
        (list_memories(&conn, None).unwrap_or_default(), list_recent_feedback(&conn, 6).unwrap_or_default(), said_lately(&conn))
    };
    let system = build_elsewhere_scan_prompt(&place.short(), &place.full(), &memories, &feedback);
    let mut content = format!(
        "另一个桌面：{} | 应用：{} | 窗口：{}\n用户此刻不在这个桌面。请判断那边有没有需要他回去处理的事。",
        place.full(),
        target.app_name,
        target.title
    );
    let reply = match (picture, window_text) {
        (Some((jpeg, _)), _) => {
            let image = Some(ImageInput { mime_type: "image/jpeg".to_string(), base64_data: jpeg });
            let msg = ChatMessageInput { role: "user".to_string(), content, image };
            screen_completion(&st, &cfg, &api_key, &model, &system, vec![msg], hwnd, false, None, |_| {}).await
        }
        (None, text) => {
            content.push_str(&format!(
                "\n\n[这个窗口在后台不绘制画面，下面是通过系统无障碍接口读到的窗口文字，请把它当作画面来分析]\n{}",
                text.unwrap_or_default()
            ));
            let msg = ChatMessageInput { role: "user".to_string(), content, image: None };
            stream_completion_tools(
                &st.http_client, cfg.provider, &cfg.base_url, &api_key, &model, &system, &[msg], None, None, |_| {},
            )
            .await
        }
    };
    let Ok((raw, usage)) = reply else {
        back_to_idle(&app);
        return;
    };
    record_scan_usage(&st, &usage);

    let now = Utc::now().timestamp();
    let quiet = raw.trim().is_empty()
        || raw.contains(SILENT_SENTINEL)
        || raw.contains(PRIVACY_SENTINEL)
        || extract_chat_line(&raw).is_some()
        || extract_hook_and_body(&raw).0.is_some_and(|hook| tact::already_said(&hook, extract_now(&raw).1, &said, now));
    if quiet {
        back_to_idle(&app);
        return;
    }
    let title = format!("{} · {}", place.short(), target.title);
    let scene = classify_scene(&target.app_name, &target.title);
    let (outcome, hook) = deliver_scan_tip(&app, &tracker, &raw, &title, scene, &target.app_name);
    note_decision(&st, &target.app_name, &title, outcome, Some(&hook));
}

const FIRST_CHAT_AFTER_SECS: i64 = 5 * 60;

/// A pause caused by the daily limit ends with the day: normal scanning comes back on the next
/// one (a mode the user picked by hand in between clears the pause and is left alone).
fn resume_after_quota_day(app: &AppHandle) {
    let resumed = {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        let due = rt.config.quota_paused_on.as_deref().is_some_and(|day| day != crate::storage::config::local_day());
        if due {
            rt.config.quota_paused_on = None;
            rt.config.mode = AppMode::NormalScan;
            rt.visual_state = derive_visual_state(AppMode::NormalScan, rt.temp_privacy_until);
            let _ = save_config_to_disk(&rt.config);
        }
        due
    };
    if resumed {
        emit_state(app);
    }
}

pub fn spawn_proactive_engine(app: AppHandle) {
    let (tx, mut rx) = mpsc::unbounded_channel::<InputSignal>();
    spawn_input_and_window_monitor(tx);

    let tracker = Arc::new(Mutex::new(ProactiveTracker::default()));
    // The first small-talk slot opens a few minutes after start; later ones follow the
    // irregular hourly budget.
    tracker.lock().unwrap().next_chat_at = {
        let st = app.state::<AppState>();
        let per_hour = st.runtime.lock().unwrap().config.chat_per_hour;
        let conn = st.db.lock().unwrap();
        let gap = tact::chat_gap(per_hour, tips::passed_in_a_row(&conn, tips::CHAT).unwrap_or_default());
        let last = tips::last_shown(&conn, tips::CHAT).unwrap_or_default();
        (Utc::now().timestamp() + FIRST_CHAT_AFTER_SECS).max(last.map_or(0, |at| at + gap))
    };
    let context_window = Arc::new(Mutex::new(ContextWindow::new(10, 300)));
    let mut trail = ActivityTrail::default();
    let desktop_watch = Arc::new(Mutex::new(DesktopWatch::default()));
    let mut last_desktop_poll: Option<Instant> = None;

    tauri::async_runtime::spawn(async move {
        let mut last_input_at = Instant::now();
        let mut last_switch_at = Instant::now();
        let mut pause_pending = false;
        let mut switch_pending = false;
        let mut tick = tokio::time::interval(Duration::from_secs(1));

        loop {
            tokio::select! {
                Some(sig) = rx.recv() => {
                    match sig {
                        InputSignal::Typing | InputSignal::Scroll => {
                            last_input_at = Instant::now();
                            pause_pending = true;
                            abort_active_proactive(&app);
                        }
                        InputSignal::ForegroundChanged => {
                            last_switch_at = Instant::now();
                            switch_pending = true;
                            if let Ok(ctx) = get_foreground_context() {
                                let blocked = {
                                    let st = app.state::<AppState>();
                                    let rt = st.runtime.lock().unwrap();
                                    check_privacy_blacklist(
                                        &ctx.app_name,
                                        &ctx.window_title,
                                        &rt.config.blacklist_processes,
                                        &rt.config.blacklist_keywords,
                                    )
                                    .is_some()
                                };
                                if !blocked && !ctx.app_name.to_lowercase().starts_with("glimpse") {
                                    trail.record(
                                        ctx.app_name.clone(),
                                        ctx.window_title.clone(),
                                        ctx.scene_tag.clone(),
                                        Utc::now().timestamp(),
                                    );
                                }
                                let mut cw = context_window.lock().unwrap();
                                cw.record(
                                    ctx.app_name,
                                    ctx.window_title,
                                    ctx.scene_tag,
                                    Utc::now().timestamp(),
                                );
                            }
                            sync_environment_and_privacy(&app);
                            if let Some(capsule) = app.get_webview_window("capsule") {
                                crate::win::overlay::ensure_topmost_if_covered(&capsule);
                            }
                        }
                        InputSignal::MouseMove => {}
                    }
                }
                _ = tick.tick() => {
                    sync_environment_and_privacy(&app);
                    resume_after_quota_day(&app);

                    let idle_ms = get_system_idle_ms();
                    tracker.lock().unwrap().note_idle(idle_ms);
                    follow_up(&app, &tracker, idle_ms);

                    // Taken (and reset) even when not allowed to send, so the trail never
                    // piles up while the user is in manual or privacy mode.
                    if let Some(digest) = trail.take_digest(Utc::now().timestamp(), DESKTOP_DIGEST_SPAN_SECS) {
                        let allowed = {
                            let st = app.state::<AppState>();
                            let rt = st.runtime.lock().unwrap();
                            rt.config.auto_memory_extract
                                && rt.config.mode == AppMode::NormalScan
                                && rt.temp_privacy_until.is_none()
                                && rt.config.api_key_encrypted.as_deref().is_some_and(|s| !s.is_empty())
                        };
                        if allowed {
                            spawn_desktop_memory_digest(app.clone(), digest);
                        }
                    }

                    let (pause_secs, cooldown_secs) = {
                        let st = app.state::<AppState>();
                        let rt = st.runtime.lock().unwrap();
                        (
                            rt.config.pause_trigger_secs.max(2) as u64,
                            rt.config.proactive_cooldown_secs.max(5) as i64,
                        )
                    };
                    let last_eval = tracker.lock().unwrap().last_eval_ts;

                    if switch_pending && last_switch_at.elapsed() >= Duration::from_millis(2200) {
                        switch_pending = false;
                        if can_run_proactive(&app, cooldown_secs, last_eval) {
                            spawn_proactive_eval(
                                app.clone(),
                                tracker.clone(),
                                context_window.clone(),
                            );
                        }
                    } else if pause_pending && last_input_at.elapsed() >= Duration::from_secs(pause_secs) {
                        pause_pending = false;
                        if can_run_proactive(&app, cooldown_secs, last_eval) {
                            spawn_proactive_eval(
                                app.clone(),
                                tracker.clone(),
                                context_window.clone(),
                            );
                        }
                    }

                    if !watches_other_desktops(&app) {
                        // Turned back on later, the watch starts from a fresh baseline instead
                        // of treating everything that changed meanwhile as news.
                        if last_desktop_poll.take().is_some() {
                            *desktop_watch.lock().unwrap() = DesktopWatch::default();
                        }
                    } else if last_desktop_poll.map_or(true, |at| at.elapsed() >= DESKTOP_POLL_EVERY) {
                        last_desktop_poll = Some(Instant::now());
                        spawn_desktop_poll(app.clone(), tracker.clone(), desktop_watch.clone(), context_window.clone());
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_budget_spaces_lines_irregularly_and_can_be_disabled() {
        let mut tr = ProactiveTracker::default();
        assert!(!tr.chat_slot_open(10_000, 0));

        tr.schedule_next_chat(10_000, 1800);
        assert!((10_000 + 1080..=10_000 + 2520).contains(&tr.next_chat_at));
        assert!(!tr.chat_slot_open(10_500, 2));
        assert!(tr.chat_slot_open(13_000, 2));

        for i in 0..6 {
            tr.record_chat(13_000, 1800, format!("第{i}句"));
        }
        assert_eq!(tr.recent_chats.len(), 4);
        assert_eq!(tr.recent_chats[0], "第2句");
    }

    #[test]
    fn a_settled_screen_rests_until_it_changes() {
        let mut tr = ProactiveTracker::default();
        assert!(!tr.is_settled(0x1234_5678));
        tr.settled_dhash = Some(0x1234_5678);
        assert!(tr.is_settled(0x1234_5678) && !tr.is_settled(!0x1234_5678u64));
    }

    #[test]
    fn only_a_real_break_ends_with_what_was_put_aside() {
        let mut tr = ProactiveTracker::default();
        for idle in [0, 60_000, 200_000, 100] {
            tr.note_idle(idle);
        }
        assert!(tr.back_at.is_none());
        for idle in [200_000, tact::BREAK_MS, 100] {
            tr.note_idle(idle);
        }
        // They settle in first.
        assert!(tr.back_at.is_some() && !tr.takes_break_end());
        tr.back_at = Instant::now().checked_sub(Duration::from_secs(21));
        assert!(tr.takes_break_end() && !tr.takes_break_end());
    }

    #[test]
    fn the_battery_saver_spaces_scans_and_stops_them_when_low() {
        assert!(battery_allows(None, 30, 30));
        assert!(!battery_allows(Some(80), 60, 30));
        assert!(battery_allows(Some(80), 90, 30));
        assert!(!battery_allows(Some(LOW_BATTERY), 10_000, 30));
    }

    #[test]
    fn penalty_cooldown_uses_previous_timestamp() {
        // 40s elapsed with base 30s + penalty 60s => still in cooldown
        assert!(is_in_penalty_cooldown(1040, 1000, 30, 60));
        // 95s elapsed with base 30s + penalty 60s => cooldown expired
        assert!(!is_in_penalty_cooldown(1095, 1000, 30, 60));
        // Zero penalty => not in penalty cooldown
        assert!(!is_in_penalty_cooldown(1010, 1000, 30, 0));
    }

    #[test]
    fn detects_external_coding_agent_windows() {
        assert!(is_external_coding_agent_active("Antigravity.exe", "247agent - Antigravity"));
        assert!(is_external_coding_agent_active("Cursor.exe", "main.rs"));
        assert!(is_external_coding_agent_active("WindowsTerminal.exe", "Claude Code - D:\\project"));
        assert!(is_external_coding_agent_active("Code.exe", "Cline - Visual Studio Code"));
        assert!(!is_external_coding_agent_active("Code.exe", "main.rs - Visual Studio Code"));
        assert!(!is_external_coding_agent_active("msedge.exe", "GitHub"));
    }
}
