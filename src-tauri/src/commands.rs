use crate::engine::approval::{execute_proposal, parse_action_line, ActionKind};
use crate::engine::async_tasks::{spawn_async_deep_task, spawn_auto_memory_extract};
use crate::engine::agent::{self, to_llm_messages};
use crate::engine::agent_tools::AgentMode;
use crate::engine::calendar::{self, EventFields, EventItem, OwnEvent};
use crate::engine::knowledge_index;
use crate::engine::notify::Topic;
use crate::llm::prompts::{
    build_chat_prompt, build_system_prompt, extract_hook_and_body, implied_agent_request, now_line,
    strip_silent_lines, AUTO_TITLE_PROMPT, PRIVACY_SENTINEL, SILENT_SENTINEL,
};
use crate::llm::provider::{
    stream_completion_thinking, ChatMessageInput, ImageInput, StreamEventPayload,
};
use crate::llm::quota::{is_quota_exceeded, record_usage};
use crate::llm::vision_fallback::screen_completion;
use crate::state::{DroppedImage, 
    apply_docked_position, apply_stealth, close_panel_window, derive_visual_state, emit_state,
    open_panel_window, propose_action, show_hook_phrase, AppState, DroppedPayload, StateSnapshot,
    VisualState,
};
use crate::storage::config::{
    save_config_to_disk, AppMode, ConfigView, ModelTier, SaveConfigInput,
};
use crate::storage::db::{get_today_usage, UsageSummary};
use crate::storage::feedback::record_feedback;
use crate::storage::history::{
    append_message, create_session_with_message, delete_session, get_session_messages,
    list_sessions, rename_session, toggle_session_pin, truncate_session_messages, MessageItem,
    SessionItem, ORIGIN_USER,
};
use crate::storage::knowledge;
use crate::storage::memory::{
    delete_memory, list_memories, upsert_memory, MemoryItem, UpsertMemoryInput,
};
use crate::win::capture::{capture_on_demand_with_mode, CaptureOutcome};
use crate::win::crypto::decrypt_secret;
use crate::win::overlay::{
    apply_capsule_region, resize_and_anchor_capsule, set_exclude_from_capture, LogicalRect,
};
use chrono::Utc;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendChatInput {
    pub session_id: Option<String>,
    /// The project a new conversation is started in.
    #[serde(default)]
    pub project_id: Option<String>,
    pub text: String,
    pub attach_screen: bool,
    pub image_base64: Option<String>,
    pub image_mime: Option<String>,
    #[serde(default = "default_true")]
    pub allow_web: bool,
    /// When true, the user turn was already stored in `session_id`; skip appending a duplicate.
    #[serde(default)]
    pub skip_append_user: bool,
    /// When set, update this placeholder voice-brief assistant message with the full answer
    /// quietly in the background without emitting `glimpse://chat-stream`.
    #[serde(default)]
    pub voice_brief_msg_id: Option<String>,
    #[serde(default)]
    pub voice_brief_text: Option<String>,
    #[serde(default)]
    pub use_voice_model: bool,
    /// The window asking, when not the small one; its replies stream beside the small window's.
    #[serde(default)]
    pub window: Option<String>,
    /// When true, append recent silent screen scan summaries strictly to the trailing user turn (Layer 4).
    #[serde(default)]
    pub attach_recent_scans: bool,
}

pub(crate) fn resolve_model_and_key(state: &AppState) -> Result<(crate::storage::config::AppConfig, String, String), String> {
    let rt = state.runtime.lock().unwrap();
    let cfg = rt.config.clone();
    let model = match cfg.model_tier {
        ModelTier::Light => cfg.light_model.clone(),
        ModelTier::Deep => cfg.deep_model.clone(),
    };
    let enc = cfg
        .api_key_encrypted
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "尚未配置 API Key，请先在「设置」中填写".to_string())?;
    let api_key = decrypt_secret(enc)?;
    if api_key.trim().is_empty() {
        return Err("API Key 为空，请先在「设置」中填写".to_string());
    }
    Ok((cfg, model, api_key))
}

fn maybe_auto_downgrade(app: &AppHandle, state: &AppState, usage: &UsageSummary) {
    let should_emit = {
        let mut rt = state.runtime.lock().unwrap();
        if rt.config.auto_downgrade_on_limit
            && rt.config.mode == AppMode::NormalScan
            && is_quota_exceeded(usage, rt.config.daily_token_limit, rt.config.daily_call_limit)
        {
            rt.config.mode = AppMode::ManualOnly;
            rt.config.quota_paused_on = Some(crate::storage::config::local_day());
            rt.visual_state = derive_visual_state(AppMode::ManualOnly, rt.temp_privacy_until);
            let _ = save_config_to_disk(&rt.config);
            true
        } else {
            false
        }
    };
    if should_emit {
        show_hook_phrase(app, "今日额度用完 · 明天恢复扫描".to_string(), 6);
        emit_state(app);
    }
}

#[tauri::command]
pub fn get_state(state: State<'_, AppState>) -> StateSnapshot {
    state.snapshot()
}

#[tauri::command]
pub fn set_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: AppMode,
) -> Result<StateSnapshot, String> {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.mode = mode;
        rt.config.quota_paused_on = None;
        rt.temp_privacy_until = None;
        rt.visual_state = derive_visual_state(mode, None);
        rt.hook_phrase = None;
        save_config_to_disk(&rt.config)?;
    }
    emit_state(&app);
    Ok(state.snapshot())
}

#[tauri::command]
pub fn set_thinking_level(
    app: AppHandle,
    state: State<'_, AppState>,
    level: Option<crate::llm::provider::ThinkingLevel>,
) -> Result<StateSnapshot, String> {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.thinking_level = level;
        save_config_to_disk(&rt.config)?;
    }
    emit_state(&app);
    Ok(state.snapshot())
}

#[tauri::command]
pub fn set_model_tier(
    app: AppHandle,
    state: State<'_, AppState>,
    tier: ModelTier,
) -> Result<StateSnapshot, String> {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.model_tier = tier;
        save_config_to_disk(&rt.config)?;
    }
    emit_state(&app);
    Ok(state.snapshot())
}

#[tauri::command]
pub fn set_docked(app: AppHandle, docked: bool) -> StateSnapshot {
    apply_docked_position(&app, docked);
    app.state::<AppState>().snapshot()
}

#[tauri::command]
pub fn toggle_panel(app: AppHandle, state: State<'_, AppState>, tab: Option<String>) -> StateSnapshot {
    let is_open = { state.runtime.lock().unwrap().panel_open };
    if is_open && tab.is_none() {
        close_panel_window(&app);
    } else {
        open_panel_window(&app, tab.as_deref());
    }
    state.snapshot()
}

#[tauri::command]
pub fn close_panel(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    close_panel_window(&app);
    state.snapshot()
}

#[tauri::command]
pub fn open_unread_session(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    crate::state::open_unread_session(&app);
    state.snapshot()
}

#[tauri::command]
pub fn dismiss_unread_session(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    let left = {
        let mut rt = state.runtime.lock().unwrap();
        rt.dot_waits = false;
        rt.unread_session.take()
    };
    if let Some((session, _)) = left {
        if let Err(e) = crate::storage::tips::passed(&state.db.lock().unwrap(), &session) {
            crate::storage::logs::append("app", &format!("tips: {e}"));
        }
    }
    emit_state(&app);
    state.snapshot()
}

/// The pointer came onto the phrase at the orb, or left it.
#[tauri::command]
pub fn hold_hook(app: AppHandle, held: bool) {
    crate::state::hold_hook(&app, held);
}

#[tauri::command]
pub fn wave_tip_away(app: AppHandle) {
    crate::state::wave_tip_away(&app);
}

#[tauri::command]
pub fn set_panel_pinned(app: AppHandle, state: State<'_, AppState>, pinned: bool) -> StateSnapshot {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.panel_pinned = pinned;
    }
    emit_state(&app);
    state.snapshot()
}

#[tauri::command]
pub fn set_temp_privacy(app: AppHandle, state: State<'_, AppState>, minutes: u32) -> StateSnapshot {
    let seq = {
        let mut rt = state.runtime.lock().unwrap();
        rt.privacy_seq += 1;
        let until = Utc::now().timestamp() + (minutes as i64) * 60;
        rt.temp_privacy_until = Some(until);
        rt.visual_state = VisualState::PrivacyClosed;
        rt.hook_phrase = None;
        rt.privacy_seq
    };
    emit_state(&app);

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs((minutes as u64) * 60)).await;
        let should_emit = {
            let st = app_clone.state::<AppState>();
            let mut rt = st.runtime.lock().unwrap();
            if rt.privacy_seq == seq {
                rt.temp_privacy_until = None;
                rt.visual_state = derive_visual_state(rt.config.mode, None);
                true
            } else {
                false
            }
        };
        if should_emit {
            emit_state(&app_clone);
        }
    });

    state.snapshot()
}

#[tauri::command]
pub fn clear_temp_privacy(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.privacy_seq += 1;
        rt.temp_privacy_until = None;
        rt.visual_state = derive_visual_state(rt.config.mode, None);
    }
    emit_state(&app);
    state.snapshot()
}

#[tauri::command]
pub fn toggle_stealth(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    let next = { !state.runtime.lock().unwrap().stealth_hidden };
    apply_stealth(&app, next);
    state.snapshot()
}

#[tauri::command]
pub fn trigger_manual_scan(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    let is_hidden = { state.runtime.lock().unwrap().stealth_hidden };
    if is_hidden {
        return state.snapshot();
    }

    let (cfg, model, api_key) = match resolve_model_and_key(&state) {
        Ok(v) => v,
        Err(_) => {
            show_hook_phrase(&app, "请先配置密钥".to_string(), 4);
            let app_ws = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::win::window_coordinator::open_workspace_settings(&app_ws, Some("model".into()));
            });
            return state.snapshot();
        }
    };

    let outcome = match capture_on_demand_with_mode(
        &cfg.blacklist_processes,
        &cfg.blacklist_keywords,
        true,
    ) {
        Ok(o) => o,
        Err(err) => {
            let _ = app.emit("glimpse://scan-error", err);
            show_hook_phrase(&app, "截屏受限".to_string(), 3);
            return state.snapshot();
        }
    };

    let mut frame = match outcome {
        CaptureOutcome::PrivacyBlocked(reason) => {
            {
                let mut rt = state.runtime.lock().unwrap();
                rt.visual_state = VisualState::PrivacyClosed;
                rt.hook_phrase = Some("隐私已闭眼".to_string());
            }
            let _ = app.emit("glimpse://scan-error", format!("隐私保护已拦截截屏：{reason}"));
            emit_state(&app);
            return state.snapshot();
        }
        CaptureOutcome::Captured(f) => f,
    };

    let memories = {
        let conn = state.db.lock().unwrap();
        list_memories(&conn, None).unwrap_or_default()
    };

    {
        let mut rt = state.runtime.lock().unwrap();
        if let Some(prev) = rt.active_stream_task.take() {
            prev.abort();
        }
        rt.visual_state = VisualState::Scanning;
        rt.hook_phrase = Some("正在扫一眼".to_string());
    }
    emit_state(&app);

    let app_clone = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let st = app_clone.state::<AppState>();
        let sys_prompt = build_system_prompt(&frame.scene_tag, &memories, true);
        let user_prompt = format!(
            "当前应用：{} | 窗口：{}\n视野范围：{}\n请评估当前画面，按格式给出极短钩子短语和核心洞察；如果画面里确实没有值得给的建议，只输出 {SILENT_SENTINEL}。",
            frame.app_name, frame.window_title, frame.scope
        );
        let msg = ChatMessageInput {
            role: "user".to_string(),
            content: user_prompt.clone(),
            image: Some(ImageInput {
                mime_type: "image/jpeg".to_string(),
                base64_data: frame.jpeg_base64.clone(),
            }),
        };
        // Immediately scrub screenshot bytes from memory once cloned into request
        frame.burn();

        let res = screen_completion(
            &st,
            &cfg,
            &api_key,
            &model,
            &sys_prompt,
            vec![msg],
            frame.hwnd,
            false,
            None,
            |_delta| {},
        )
        .await;

        match res {
            Ok((raw_text, usage)) => {
                if raw_text.contains(PRIVACY_SENTINEL) {
                    {
                        let mut rt = st.runtime.lock().unwrap();
                        rt.visual_state = VisualState::PrivacyClosed;
                    }
                    show_hook_phrase(&app_clone, "敏感画面闭眼".to_string(), 4);
                    return;
                }

                if raw_text.trim().is_empty() || raw_text.contains(SILENT_SENTINEL) {
                    {
                        let conn = st.db.lock().unwrap();
                        let _ = record_usage(&conn, &usage, true, crate::storage::ledger::Origin { source: crate::storage::ledger::source::SCAN, session_id: None });
                        let mut rt = st.runtime.lock().unwrap();
                        rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
                        rt.hook_phrase = None;
                    }
                    emit_state(&app_clone);
                    return;
                }

                let (raw_text, issue) = crate::llm::prompts::extract_issue(&raw_text);
                if let Some((name, task)) = issue {
                    if !crate::engine::state_machine::is_external_coding_agent_active(&frame.app_name, &frame.window_title) {
                        crate::engine::state_machine::note_scan_issue(&app_clone, &name, &task, &frame.scene_tag);
                    }
                }
                let (hook_opt, raw_body) = extract_hook_and_body(&raw_text);
                let (action_opt, body) = parse_action_line(&raw_body);
                let title: String = frame.window_title.chars().take(28).collect();
                let session_title = if title.is_empty() {
                    format!("{} 扫屏洞察", frame.scene_tag)
                } else {
                    title
                };

                let session_id = {
                    let conn = st.db.lock().unwrap();
                    let sid = create_session_with_message(
                        &conn,
                        &session_title,
                        &frame.scene_tag,
                        &frame.app_name,
                        ORIGIN_USER,
                        "assistant",
                        &body,
                        Utc::now().timestamp(),
                    )
                    .ok();
                    if let Ok(summary) =
                        record_usage(&conn, &usage, true, crate::storage::ledger::Origin { source: crate::storage::ledger::source::SCAN, session_id: None })
                    {
                        maybe_auto_downgrade(&app_clone, &st, &summary);
                    }
                    sid
                };

                let panel_is_open = {
                    let mut rt = st.runtime.lock().unwrap();
                    if let Some(ref sid) = session_id {
                        rt.active_session_id = Some(sid.clone());
                    }
                    if rt.panel_open {
                        rt.visual_state =
                            derive_visual_state(rt.config.mode, rt.temp_privacy_until);
                    } else {
                        rt.visual_state = VisualState::UnreadResult;
                    }
                    rt.panel_open
                };

                if panel_is_open {
                    if let Some(sid) = session_id {
                        let _ = app_clone.emit("glimpse://open-session", sid);
                    }
                    emit_state(&app_clone);
                } else if let Some(phrase) = hook_opt {
                    crate::state::show_hook_for(&app_clone, phrase, 7, session_id);
                } else {
                    // No summary phrase means nothing worth popping up; the unread dot is enough.
                    emit_state(&app_clone);
                }
                // The user asked for this scan, so the approval gets longer than the
                // 8s a background tip gets before it expires.
                if let Some((kind, label, payload)) = action_opt {
                    propose_action(&app_clone, kind, label, payload, 20);
                }
            }
            Err(err) => {
                {
                    let mut rt = st.runtime.lock().unwrap();
                    rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
                }
                let _ = app_clone.emit("glimpse://scan-error", err);
                show_hook_phrase(&app_clone, "模型请求失败".to_string(), 4);
            }
        }
    });

    {
        let mut rt = state.runtime.lock().unwrap();
        rt.active_stream_task = Some(handle);
    }

    state.snapshot()
}

#[tauri::command]
pub fn send_chat_message(
    app: AppHandle,
    state: State<'_, AppState>,
    mut input: SendChatInput,
) -> Result<String, String> {
    let user_text = input.text.trim().to_string();
    if user_text.is_empty() && input.image_base64.is_none() && !input.attach_screen {
        return Err("消息内容不能为空".to_string());
    }

    let (cfg, tier_model, api_key) = resolve_model_and_key(&state)?;
    let model = if input.use_voice_model {
        cfg.effective_voice_model()
    } else {
        tier_model
    };

    let mut attached_frame = if input.attach_screen {
        match capture_on_demand_with_mode(&cfg.blacklist_processes, &cfg.blacklist_keywords, true)? {
            CaptureOutcome::PrivacyBlocked(reason) => return Err(reason),
            CaptureOutcome::Captured(f) => Some(f),
        }
    } else {
        None
    };

    let scene_tag = attached_frame
        .as_ref()
        .map(|f| f.scene_tag.clone())
        .unwrap_or_else(|| "杂活".to_string());
    let source_app = attached_frame
        .as_ref()
        .map(|f| f.app_name.clone())
        .unwrap_or_else(|| "Glimpse".to_string());

    let allow_web = input.allow_web;
    let voice_brief_msg_id = input.voice_brief_msg_id.clone();
    let voice_brief_text = input.voice_brief_text.clone();
    let is_voice_background = voice_brief_msg_id.is_some();
    input.session_id = crate::storage::history::still_there(&state.db.lock().unwrap(), input.session_id.take())?;
    let mut is_new_session = input.session_id.is_none();

    let (session_id, history_msgs, memories, connected) = {
        let conn = state.db.lock().unwrap();
        let sid = if let Some(existing) = input.session_id {
            if !input.skip_append_user {
                append_message(&conn, &existing, "user", &user_text)?;
                crate::storage::history::sync_session_on_user_turn(&conn, &existing, &user_text, false)?;
            }
            existing
        } else {
            let title: String = user_text.chars().take(26).collect();
            let sid = create_session_with_message(
                &conn,
                if title.is_empty() { "视觉对话" } else { &title },
                &scene_tag,
                &source_app,
                ORIGIN_USER,
                "user",
                &user_text,
                Utc::now().timestamp(),
            )?;
            if let Some(project) = input.project_id.as_deref() {
                crate::storage::projects::assign(&conn, &sid, Some(project))?;
            }
            sid
        };
        let mut msgs = get_session_messages(&conn, &sid)?;
        if let Some(ref mid) = voice_brief_msg_id {
            msgs.retain(|m| m.id != *mid);
        }
        if is_voice_background && msgs.len() <= 1 {
            is_new_session = true;
        }
        let mems = crate::storage::projects::memories_for_session(&conn, Some(&sid))?;
        let connected = crate::engine::connectors::Toolset::load(&conn)?.scoped(&sid);
        (sid, msgs, mems, connected)
    };

    let request_id = Uuid::new_v4().to_string();
    let req_id_clone = request_id.clone();
    let sid_clone = session_id.clone();

    let dropped_img = input.image_base64.take().map(|b64| ImageInput {
        mime_type: input
            .image_mime
            .take()
            .unwrap_or_else(|| "image/png".to_string()),
        base64_data: b64,
    });

    let has_vision = attached_frame.is_some() || dropped_img.is_some();

    let mut llm_messages: Vec<ChatMessageInput> = to_llm_messages(&history_msgs);
    // For recovering an Agents-mode request the model agreed to without calling the tool.
    let asked_text = user_text.clone();
    let previous_reply = history_msgs.iter().rev().find(|m| m.role == "assistant").map(|m| m.content.clone());

    if let Some(last) = llm_messages.iter_mut().rev().find(|m| m.role == "user") {
        last.content.push_str("\n\n");
        last.content.push_str(&now_line());
        if input.attach_recent_scans {
            let summaries = {
                let conn = state.db.lock().unwrap();
                crate::storage::activity::list_recent_summaries(&conn, 12, None, None).unwrap_or_default()
            };
            if !summaries.is_empty() {
                last.content.push_str("\n\n[最近后台扫屏摘要 · 仅随本次提问附带]\n");
                last.content.push_str(&crate::storage::activity::format_scan_summaries(&summaries));
            }
        }
        if let Some(ref frame) = attached_frame {
            last.content = format!(
                "[已附带当前屏幕截图 · 应用: {} | 窗口: {} | 视野: {}]\n{}",
                frame.app_name, frame.window_title, frame.scope, last.content
            );
            last.image = Some(ImageInput {
                mime_type: "image/jpeg".to_string(),
                base64_data: frame.jpeg_base64.clone(),
            });
            let _ = app.emit(
                "glimpse://capture-attached",
                serde_json::json!({
                    "session_id": session_id,
                    "app_name": frame.app_name,
                    "window_title": frame.window_title,
                    "scope": frame.scope,
                    "width": frame.width,
                    "height": frame.height,
                    "preview_data_url": format!("data:image/jpeg;base64,{}", frame.jpeg_base64),
                }),
            );
        } else if let Some(img) = dropped_img {
            last.image = Some(img);
        }
    }
    // Only a captured screen can fall back to window text; a dropped image has no window.
    let screen_hwnd = attached_frame.as_ref().map(|f| f.hwnd);
    if let Some(ref mut frame) = attached_frame {
        frame.burn();
    }

    let side = input.window.is_some();
    if side {
        if let Some(prev) = state.runtime.lock().unwrap().side_streams.remove(&session_id) {
            prev.abort();
        }
    } else if !is_voice_background {
        let mut rt = state.runtime.lock().unwrap();
        if let Some(prev) = rt.active_stream_task.take() {
            prev.abort();
        }
        rt.active_session_id = Some(session_id.clone());
    }

    // Frozen per conversation like the agent's: memories learned between turns would otherwise
    // rewrite the prompt prefix and void the provider's cache on every message.
    let sys_prompt = {
        use std::hash::{Hash, Hasher};
        let tools = connected.prompt();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        build_chat_prompt(&[], "", &tools).hash(&mut h);
        let fingerprint = h.finish();
        let key = format!("chat:{session_id}");
        let mut rt = state.runtime.lock().unwrap();
        match rt.agent_heads.get(&key) {
            Some((f, head)) if *f == fingerprint => head.render(),
            _ => {
                let head = build_chat_prompt(&memories, &asked_text, &tools);
                rt.remember_head(key, fingerprint, crate::llm::prompts::LayeredPrompt::single(head.clone()));
                head
            }
        }
    };
    let keep_last: Vec<String> = history_msgs
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.id.clone())
        .into_iter()
        .chain(voice_brief_msg_id.clone())
        .collect();
    let window_tag = input.window.clone();
    // What is read out needs no other word that it is there.
    let spoken = input.use_voice_model || is_voice_background;
    let asked_at = std::time::Instant::now();
    let app_clone = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let st = app_clone.state::<AppState>();
        let mut llm_messages = llm_messages;

        let emit_delta = |delta: &str| {
            if is_voice_background {
                return;
            }
            let _ = app_clone.emit(
                "glimpse://chat-stream",
                StreamEventPayload {
                    request_id: req_id_clone.clone(),
                    window: window_tag.clone(),
                    session_id: sid_clone.clone(),
                    delta: delta.to_string(),
                    done: false,
                    error: None,
                    privacy_blocked: false,
                    hook_phrase: None,
                    usage: None,
                    reset: false,
                    retry_notice: None,
                },
            );
        };
        // The big window knows a reply only by its events: without one now it would show nothing until the first word.
        if side {
            emit_delta("");
        }
        crate::engine::agent_tools::attach_linked_pages(&mut llm_messages).await;
        let turn = crate::engine::chat_turn::Turn {
            app: &app_clone,
            cfg: &cfg,
            api_key: &api_key,
            model: &model,
            system: &sys_prompt,
            session_id: &sid_clone,
            request_id: &req_id_clone,
            screen_hwnd,
            web: allow_web,
            surface: crate::engine::assistant::Surface::Chat,
            announce: !is_voice_background,
            keep_last,
            connected,
        };
        let reply = match crate::engine::chat_turn::run(turn, llm_messages, emit_delta).await {
            Ok(reply) => reply,
            Err(err) => {
                if let Some(ref mid) = voice_brief_msg_id {
                    crate::engine::voice::log_voice(&format!("voice stage2 full answer failed: {err}"));
                    let brief = voice_brief_text.as_deref().unwrap_or("");
                    let fallback = crate::storage::history::format_voice_reply(brief, Some(brief));
                    let _ = crate::storage::history::update_message_content(&st.db.lock().unwrap(), mid, &sid_clone, &fallback);
                    let _ = crate::events::session_updated(&app_clone, sid_clone.clone());
                    let _ = crate::events::life_updated(&app_clone);
                    return;
                }
                if !spoken {
                    crate::engine::notify::answered(&app_clone, Topic::Chat, &sid_clone, !side, Some(err.clone()), asked_at.elapsed());
                }
                let _ = app_clone.emit(
                    "glimpse://chat-stream",
                    StreamEventPayload {
                        request_id: req_id_clone,
                        window: window_tag.clone(),
                        session_id: sid_clone.clone(),
                        delta: String::new(),
                        done: true,
                        error: Some(err),
                        privacy_blocked: false,
                        hook_phrase: None,
                        usage: None,
                        reset: false,
                        retry_notice: None,
                    },
                );
                // Rounds that ran before the failure are saved; show them.
                let _ = crate::events::session_updated(&app_clone, sid_clone);
                return;
            }
        };
        if reply.privacy_blocked {
            {
                let mut rt = st.runtime.lock().unwrap();
                rt.visual_state = VisualState::PrivacyClosed;
            }
            emit_state(&app_clone);
            let _ = app_clone.emit(
                "glimpse://chat-stream",
                StreamEventPayload {
                    request_id: req_id_clone,
                    window: window_tag.clone(),
                    session_id: sid_clone,
                    delta: String::new(),
                    done: true,
                    error: Some("检测到敏感隐私画面，已自动闭眼停止分析。".to_string()),
                    privacy_blocked: true,
                    hook_phrase: None,
                    usage: None,
                    reset: false,
                    retry_notice: None,
                },
            );
            return;
        }

        let usage = reply.usage;
        let agent_task =
            reply.agent_task.or_else(|| implied_agent_request(&reply.text, &asked_text, previous_reply.as_deref()));
        let clean_db_text = strip_silent_lines(&reply.text);
        {
            let conn = st.db.lock().unwrap();
            if let Some(ref mid) = voice_brief_msg_id {
                // The spoken brief answers the whole turn, so it goes after the tool rounds.
                if reply.saved_rounds {
                    let _ = crate::storage::history::move_message_to_end(&conn, mid);
                }
                let brief = voice_brief_text.as_deref().unwrap_or("");
                let combined = crate::storage::history::format_voice_reply(brief, Some(&clean_db_text));
                let _ = crate::storage::history::update_message_content(&conn, mid, &sid_clone, &combined);
            } else if !clean_db_text.trim().is_empty() || !reply.saved_rounds {
                let _ = append_message(&conn, &sid_clone, "assistant", &clean_db_text);
            }
            if let Ok(summary) = record_usage(&conn, &usage, has_vision, crate::storage::ledger::Origin { source: crate::storage::ledger::source::CHAT, session_id: Some(&sid_clone) }) {
                maybe_auto_downgrade(&app_clone, &st, &summary);
            }
        }
        let _ = crate::events::session_updated(&app_clone, sid_clone.clone());
        let _ = crate::events::life_updated(&app_clone);
        if is_new_session {
            spawn_auto_title(app_clone.clone(), sid_clone.clone(), asked_text.clone(), clean_db_text.clone());
        }
        spawn_auto_memory_extract(app_clone.clone(), sid_clone.clone());
        match &agent_task {
            Some(task) if !is_voice_background => crate::engine::notify::asks(&app_clone, &sid_clone, false, &format!("交给 Agent：{task}")),
            _ if !spoken => crate::engine::notify::answered(&app_clone, Topic::Chat, &sid_clone, !side, None, asked_at.elapsed()),
            _ => {}
        }
        // The model may only ask; the panel shows an approval card before any agent runs.
        if !is_voice_background {
            if let Some(task) = agent_task {
                let _ = app_clone.emit(
                    "glimpse://agent-request",
                    serde_json::json!({ "session_id": sid_clone, "task": task }),
                );
            }

            let _ = app_clone.emit(
                "glimpse://chat-stream",
                StreamEventPayload {
                    request_id: req_id_clone,
                    window: window_tag.clone(),
                    session_id: sid_clone,
                    delta: String::new(),
                    done: true,
                    error: None,
                    privacy_blocked: false,
                    hook_phrase: None,
                    usage: Some(usage.clone()),
                    reset: false,
                    retry_notice: None,
                },
            );
        }
    });

    if side {
        state.runtime.lock().unwrap().side_streams.insert(session_id.clone(), handle);
    } else if !is_voice_background {
        let mut rt = state.runtime.lock().unwrap();
        rt.active_stream_task = Some(handle);
    }

    Ok(session_id)
}

fn spawn_auto_title(app: AppHandle, session_id: String, user_text: String, reply_text: String) {
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let Ok((cfg, _, api_key)) = resolve_model_and_key(&st) else { return };
        let snippet_u: String = user_text.chars().take(240).collect();
        let snippet_a: String = reply_text.chars().take(240).collect();
        let msg = ChatMessageInput {
            role: "user".into(),
            content: format!("用户：{snippet_u}\n助手：{snippet_a}"),
            image: None,
        };
        if let Ok((title, usage)) = stream_completion_thinking(
            &st.http_client,
            cfg.provider,
            &cfg.base_url,
            &api_key,
            &cfg.light_model,
            AUTO_TITLE_PROMPT,
            &[msg],
            None,
            |_| {},
        )
        .await
        {
            let _ = record_usage(&st.db.lock().unwrap(), &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::UPKEEP, session_id: Some(&session_id) });
            let clean: String = title
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches(['"', '\'', '「', '」', '《', '》', '。'])
                .chars()
                .take(18)
                .collect();
            if !clean.is_empty() {
                let conn = st.db.lock().unwrap();
                if rename_session(&conn, &session_id, &clean).is_ok() {
                    drop(conn);
                    let _ = crate::events::life_updated(&app);
                }
            }
        }
    });
}

/// Stops the chat reply being streamed, and the agent working in `session_id` when one is given;
/// agents in other conversations go on.
#[tauri::command]
pub fn stop_chat_stream(app: AppHandle, state: State<'_, AppState>, session_id: Option<String>) {
    if let Some(handle) = state.runtime.lock().unwrap().active_stream_task.take() {
        handle.abort();
    }
    if let Some(sid) = session_id {
        agent::stop_run(&app, &sid);
    }
}

/// Stops a reply streaming in the big window, or an agent running in `session_id`.
#[tauri::command]
pub fn stop_side_stream(app: AppHandle, state: State<'_, AppState>, session_id: String) {
    if let Some(handle) = state.runtime.lock().unwrap().side_streams.remove(&session_id) {
        handle.abort();
    }
    agent::stop_run(&app, &session_id);
}

#[tauri::command]
pub fn send_agent_message(
    app: AppHandle,
    session_id: Option<String>,
    text: String,
    mode: AgentMode,
    goal: Option<String>,
    max_tokens: Option<u64>,
    max_cost_usd: Option<f64>,
) -> Result<String, String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("任务内容不能为空".to_string());
    }
    agent::start_agent_with_budget(
        app,
        session_id,
        text,
        mode,
        goal.filter(|g| !g.trim().is_empty()),
        max_tokens,
        max_cost_usd,
    )
}

#[tauri::command]
pub fn list_agent_checkpoints(state: State<'_, AppState>) -> Result<Vec<agent::AgentCheckpoint>, String> {
    agent::list_checkpoints(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn resume_agent_checkpoint(
    app: AppHandle,
    session_id: String,
    extra_tokens: Option<u64>,
    extra_cost_usd: Option<f64>,
) -> Result<String, String> {
    agent::resume_checkpoint(app, session_id, extra_tokens, extra_cost_usd)
}

#[tauri::command]
pub fn dismiss_agent_checkpoint(app: AppHandle, session_id: String) -> Result<(), String> {
    agent::dismiss_checkpoint(&app, &session_id)
}

/// `/btw`: a quick side question answered from the recent conversation. Nothing is stored and
/// no tools run, so it neither interrupts nor grows the conversation.
#[tauri::command]
pub async fn side_question(
    state: State<'_, AppState>,
    session_id: Option<String>,
    question: String,
) -> Result<String, String> {
    ephemeral_answer(&state, session_id, &format!("[顺口一问] {}", question.trim()), SIDE_QUESTION_RULE, 10).await
}

const SIDE_QUESTION_RULE: &str = "<side_question>\n用户顺口问了一个旁支问题：它不会打断正在进行的事，也不会记进对话。依据已有对话和常识简短回答，2 到 5 句话。\n</side_question>";
const DETAIL_RULE: &str = "<detail>\n用户要看上一次答复的详细版本：这份详细版只给用户看，不会记进对话。依据对话里的工具结果和原始数据，把过程、依据、具体数字、涉及的文件和命令、每条建议的理由都写全，用小标题和列表组织。只写对话里确实出现过的事实。\n</detail>";

/// Compares this build with the latest GitHub release.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<crate::engine::updater::UpdateInfo, String> {
    crate::engine::updater::check(&app).await
}

#[tauri::command]
pub async fn list_update_releases(app: AppHandle) -> Result<Vec<crate::engine::updater::ReleaseItem>, String> {
    crate::engine::updater::list_releases(&app).await
}

/// Downloads and starts the installer, then quits so it can replace the program.
#[tauri::command]
pub async fn install_update(app: AppHandle, url: String) -> Result<(), String> {
    crate::engine::updater::install(&app, &url).await
}

/// `/detail`: the last answer written out in full, shown once and kept out of the conversation.
#[tauri::command]
pub async fn detail_answer(state: State<'_, AppState>, session_id: String) -> Result<String, String> {
    ephemeral_answer(&state, Some(session_id), "[详细版] 把你上一次的答复展开成详细版本。", DETAIL_RULE, 40).await
}

/// Answers `asked` against the tail of the conversation without storing anything.
async fn ephemeral_answer(
    state: &State<'_, AppState>,
    session_id: Option<String>,
    asked: &str,
    rule: &str,
    tail: usize,
) -> Result<String, String> {
    let (cfg, model, api_key) = resolve_model_and_key(state)?;
    let (history, memories) = {
        let conn = state.db.lock().unwrap();
        let history = match session_id.as_deref() {
            Some(sid) => get_session_messages(&conn, sid)?,
            None => Vec::new(),
        };
        (history, crate::storage::projects::memories_for_session(&conn, session_id.as_deref())?)
    };
    // The tail of the conversation is enough context and keeps the side question cheap.
    let mut msgs = to_llm_messages(&history);
    let mut msgs = msgs.split_off(msgs.len().saturating_sub(tail));
    while msgs.first().is_some_and(|m| m.role != "user") {
        msgs.remove(0);
    }
    let asked = asked.to_string();
    match msgs.last_mut() {
        Some(last) if last.role == "user" => last.content.push_str(&format!("\n\n{asked}")),
        _ => msgs.push(ChatMessageInput { role: "user".into(), content: asked, image: None }),
    }
    let system = format!("{}\n{rule}\n", build_system_prompt("杂活", &memories, false));
    let (answer, usage) =
        stream_completion_thinking(&state.http_client, cfg.provider, &cfg.base_url, &api_key, &model, &system, &msgs, None, |_| {})
            .await?;
    let _ = record_usage(&state.db.lock().unwrap(), &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::CHAT, session_id: None });
    Ok(answer.trim().to_string())
}

/// `/context`: what the next request of this conversation would carry.
#[tauri::command]
pub fn context_usage(app: AppHandle, session_id: Option<String>, agent: bool) -> Result<agent::ContextUsage, String> {
    agent::context_usage(&app, session_id.as_deref(), agent)
}

/// `/rewind`: undoes the file changes of the session's latest agent run.
#[tauri::command]
pub fn rewind_session(app: AppHandle, session_id: String) -> Result<Vec<String>, String> {
    agent::rewind_last_run(&app, &session_id)
}

/// `/remind 30m 喝水`: returns the confirmation line.
#[tauri::command]
pub fn add_reminder(
    app: AppHandle,
    state: State<'_, AppState>,
    when: String,
    text: String,
    session_id: Option<String>,
    repeat: Option<String>,
) -> Result<String, String> {
    let (_, out) = crate::engine::reminders::add_with_repeat(
        &state.db.lock().unwrap(),
        &when,
        &text,
        session_id.as_deref(),
        repeat.as_deref(),
    )?;
    let _ = crate::events::life_updated(&app);
    Ok(out)
}

#[tauri::command]
pub fn set_reminder_repeat(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    repeat: Option<String>,
) -> Result<(), String> {
    crate::engine::reminders::set_repeat(&state.db.lock().unwrap(), &id, repeat.as_deref())?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[derive(serde::Serialize)]
pub struct CompleteReminderResult {
    pub rotated: bool,
    pub next_due_at: Option<i64>,
}

#[tauri::command]
pub fn complete_reminder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<CompleteReminderResult, String> {
    let (rotated, next_due_at) = crate::engine::reminders::complete(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(CompleteReminderResult { rotated, next_due_at })
}

#[tauri::command]
pub fn list_reminders(state: State<'_, AppState>) -> Result<Vec<crate::engine::reminders::Reminder>, String> {
    crate::engine::reminders::pending(&state.db.lock().unwrap())
}

/// Cancels one reminder, or all pending ones without an id.
#[tauri::command]
pub fn cancel_reminders(app: AppHandle, state: State<'_, AppState>, id: Option<String>) -> Result<usize, String> {
    let cancelled = crate::engine::reminders::cancel(&state.db.lock().unwrap(), id.as_deref())?;
    let _ = crate::events::life_updated(&app);
    Ok(cancelled)
}

#[tauri::command]
pub fn snooze_reminder(app: AppHandle, state: State<'_, AppState>, id: String, minutes: i64) -> Result<(), String> {
    crate::engine::reminders::snooze(&state.db.lock().unwrap(), &id, minutes)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn update_reminder(app: AppHandle, state: State<'_, AppState>, id: String, text: String) -> Result<(), String> {
    crate::engine::reminders::update_text(&state.db.lock().unwrap(), &id, &text)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn list_routines(state: State<'_, AppState>) -> Result<Vec<crate::engine::routines::Routine>, String> {
    crate::engine::routines::list(&state.db.lock().unwrap())
}

/// Adds a routine, or edits the one `id` names.
#[tauri::command]
pub fn save_routine(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
    fields: crate::engine::routines::RoutineFields,
) -> Result<crate::engine::routines::Routine, String> {
    let now = chrono::Local::now();
    let saved = {
        let conn = state.db.lock().unwrap();
        match id {
            Some(id) => crate::engine::routines::update(&conn, &id, &fields, now),
            None => crate::engine::routines::add(&conn, &fields, now),
        }
    }?;
    let _ = crate::events::life_updated(&app);
    Ok(saved)
}

#[tauri::command]
pub fn set_routine_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<crate::engine::routines::Routine, String> {
    let saved = crate::engine::routines::set_enabled(&state.db.lock().unwrap(), &id, enabled, chrono::Local::now())?;
    let _ = crate::events::life_updated(&app);
    Ok(saved)
}

#[tauri::command]
pub fn delete_routine(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::engine::routines::delete(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

/// Runs a routine now, in the background; its result arrives like a scheduled run's.
#[tauri::command]
pub fn run_routine(app: AppHandle, id: String) -> Result<(), String> {
    crate::engine::routines::start(&app, &id, true)
}

/// The finished pieces routines left in Make, last touched first.
#[tauri::command]
pub fn list_artifacts(state: State<'_, AppState>) -> Result<Vec<crate::storage::artifacts::Artifact>, String> {
    crate::storage::artifacts::list(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn save_artifact(app: AppHandle, state: State<'_, AppState>, id: String, title: String, body: String) -> Result<(), String> {
    crate::storage::artifacts::update(&state.db.lock().unwrap(), &id, &title, &body, chrono::Local::now().timestamp())?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_artifact(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::artifacts::delete(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

/// Today's brief: weather, news, this day in history and a line to read.
#[tauri::command]
pub async fn today_brief(state: State<'_, AppState>, force: bool) -> Result<crate::engine::today::TodayBrief, String> {
    let manual = state.runtime.lock().unwrap().config.location.clone();
    Ok(crate::engine::today::brief(manual, force).await)
}

pub async fn refresh_today_insight_inner(
    state: &AppState,
    force: bool,
) -> Result<crate::engine::today::Insight, String> {
    use crate::engine::today;
    let manual = state.runtime.lock().unwrap().config.location.clone();
    let brief = today::brief(manual, false).await;
    if let Some(existing) = brief.insight.clone().filter(|_| !force) {
        return Ok(existing);
    }
    let (cfg, model, api_key) = resolve_model_and_key(state)?;
    let today = chrono::Local::now().date_naive();
    let (memories, plan) = {
        let conn = state.db.lock().unwrap();
        (list_memories(&conn, None)?, crate::engine::assistant::agenda(&conn, today, 1, today, false)?)
    };
    let material = format!("{}\n\n今天的安排：\n{plan}", today::brief_text(&brief));
    let system = format!("{}{}", build_system_prompt("杂活", &memories, false), crate::llm::prompts::TODAY_INSIGHT_RULE);
    let msgs = vec![ChatMessageInput { role: "user".into(), content: format!("[今日资料]\n{material}"), image: None }];
    let (reply, usage) =
        stream_completion_thinking(&state.http_client, cfg.provider, &cfg.base_url, &api_key, &model, &system, &msgs, None, |_| {}).await?;
    let _ = record_usage(&state.db.lock().unwrap(), &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::UPKEEP, session_id: None });
    let insight = today::parse_insight(&reply).ok_or("模型这次没有按格式写，稍后再刷新一次")?;
    today::set_insight(insight.clone());
    Ok(insight)
}

/// The model's opening line and suggestions for today, written once a day (or on `force`).
#[tauri::command]
pub async fn today_insight(state: State<'_, AppState>, force: bool) -> Result<crate::engine::today::Insight, String> {
    refresh_today_insight_inner(&state, force).await
}

/// True the first time the panel opens on a new day (when Today opening by itself is on);
/// the day is recorded so it opens once.
#[tauri::command]
pub fn today_should_open(state: State<'_, AppState>) -> bool {
    let mut rt = state.runtime.lock().unwrap();
    let day = crate::storage::config::local_day();
    if !rt.config.today_on_open || rt.config.today_shown_on.as_deref() == Some(day.as_str()) {
        return false;
    }
    rt.config.today_shown_on = Some(day);
    let _ = save_config_to_disk(&rt.config);
    true
}

#[derive(serde::Serialize)]
pub struct TodaySettings {
    location: Option<crate::storage::config::Place>,
    today_on_open: bool,
}

#[tauri::command]
pub fn today_settings(state: State<'_, AppState>) -> TodaySettings {
    let rt = state.runtime.lock().unwrap();
    TodaySettings { location: rt.config.location.clone(), today_on_open: rt.config.today_on_open }
}

/// Picks the city for Today and weather lookups; `None` goes back to following the IP.
#[tauri::command]
pub fn set_today_location(state: State<'_, AppState>, place: Option<crate::storage::config::Place>) -> Result<(), String> {
    let mut rt = state.runtime.lock().unwrap();
    rt.config.location = place;
    save_config_to_disk(&rt.config)
}

#[tauri::command]
pub fn set_today_on_open(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let mut rt = state.runtime.lock().unwrap();
    rt.config.today_on_open = enabled;
    save_config_to_disk(&rt.config)
}

#[tauri::command]
pub async fn search_places(query: String) -> Result<Vec<crate::storage::config::Place>, String> {
    crate::engine::today::search_places(&query).await
}

/// Where the IP address says the user is, for the automatic option in Settings.
#[tauri::command]
pub async fn detect_place() -> Result<crate::engine::today::PlaceInfo, String> {
    crate::engine::today::current_place(None).await
}

/// The mode a conversation reopens in: Agents if it was last used with the agent.
#[tauri::command]
pub fn session_agent(state: State<'_, AppState>, session_id: String) -> Result<bool, String> {
    crate::storage::history::session_agent(&state.db.lock().unwrap(), &session_id)
}

/// The files the latest agent run in this session changed.
#[tauri::command]
pub fn last_run_changes(app: AppHandle, session_id: String) -> Vec<agent::FileChange> {
    agent::last_run_changes(&app, &session_id)
}

/// `/diff`: files the agent changed in this session.
#[tauri::command]
pub fn session_changes(app: AppHandle, session_id: String) -> Vec<String> {
    agent::session_changes(&app, &session_id)
}

/// A message typed while the agent is working: it joins the current task at the next step.
#[tauri::command]
pub fn steer_agent(app: AppHandle, session_id: String, text: String) -> Result<(), String> {
    agent::steer_agent(&app, &session_id, text.trim())
}

/// Candidates for the composer's `@` file picker. Async so the folder walk stays off the UI thread.
#[tauri::command]
pub async fn list_workspace_files(state: State<'_, AppState>, query: String) -> Result<Vec<String>, String> {
    let workspace = std::path::PathBuf::from(state.runtime.lock().unwrap().config.agent_workspace.trim());
    tokio::task::spawn_blocking(move || agent::mention_candidates(&workspace, &query))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn compact_session(app: AppHandle, session_id: String) -> Result<String, String> {
    agent::compact_session(app, session_id).await
}

#[tauri::command]
pub fn export_session(app: AppHandle, session_id: String) -> Result<String, String> {
    agent::export_session(&app, &session_id)
}

#[tauri::command]
pub fn set_agent_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    session_id: Option<String>,
) -> StateSnapshot {
    // Switching modes inside a conversation is remembered for it.
    if let Some(sid) = session_id {
        let _ = crate::storage::history::set_session_agent(&state.db.lock().unwrap(), &sid, enabled);
    }
    state.runtime.lock().unwrap().agent_enabled = enabled;
    emit_state(&app);
    state.snapshot()
}

#[tauri::command]
pub fn respond_agent_tool(app: AppHandle, id: String, approve: bool) -> Result<(), String> {
    if agent::respond(&app, &id, approve) {
        Ok(())
    } else {
        Err("这条审批已失效（任务已停止或已处理）".to_string())
    }
}

#[tauri::command]
pub fn reply_agent_question(app: AppHandle, id: String, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("先选一项或写下你的回答".into());
    }
    if agent::reply(&app, &id, text) {
        Ok(())
    } else {
        Err("这个问题已经过期（回复已停止或已回答）".to_string())
    }
}

/// A change waiting on a card this long is no longer carried out.
const CARD_EXPIRES_SECS: i64 = 24 * 60 * 60;

/// A change in some conversation that waits for the user to confirm it.
#[derive(serde::Serialize)]
pub struct PendingCard {
    pub session_id: String,
    pub session_title: String,
    pub card: agent::ToolCard,
    pub written_at: i64,
}

/// The changes still waiting for the user across conversations, newest first; ones past 24
/// hours are left out, as they would no longer run.
#[tauri::command]
pub fn list_pending_cards(state: State<'_, AppState>) -> Result<Vec<PendingCard>, String> {
    let since = chrono::Utc::now().timestamp() - CARD_EXPIRES_SECS;
    let rows = crate::storage::history::pending_card_messages(&state.db.lock().unwrap(), since)?;
    Ok(rows
        .into_iter()
        .filter_map(|(session_id, session_title, content, written_at)| {
            let card = serde_json::from_str::<agent::ToolCard>(&content).ok()?;
            (card.status == "pending" && card.confirm.is_some()).then_some(PendingCard { session_id, session_title, card, written_at })
        })
        .collect())
}

#[tauri::command]
pub fn list_projects(state: State<'_, AppState>) -> Result<Vec<crate::storage::projects::Project>, String> {
    crate::storage::projects::list(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn save_project(
    app: AppHandle,
    state: State<'_, AppState>,
    fields: crate::storage::projects::ProjectFields,
) -> Result<crate::storage::projects::Project, String> {
    let saved = crate::storage::projects::save(&state.db.lock().unwrap(), &fields, Utc::now().timestamp())?;
    let _ = crate::events::life_updated(&app);
    Ok(saved)
}

#[tauri::command]
pub fn set_project_archived(state: State<'_, AppState>, id: String, archived: bool) -> Result<(), String> {
    crate::storage::projects::set_archived(&state.db.lock().unwrap(), &id, archived)
}

#[tauri::command]
pub fn delete_project(state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::projects::delete(&state.db.lock().unwrap(), &id)
}

/// Puts a conversation in the project named `project` (made if new), or takes it out with `None`.
/// Returns the project.
#[tauri::command]
pub fn assign_session_project(
    state: State<'_, AppState>,
    session_id: String,
    project: Option<String>,
) -> Result<Option<crate::storage::projects::Project>, String> {
    use crate::storage::projects;
    let conn = state.db.lock().unwrap();
    let target = match project.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(name) => Some(match projects::find_by_name(&conn, name)? {
            Some(p) => p,
            None => projects::save(&conn, &projects::ProjectFields { name: name.into(), inherit_memory: true, ..Default::default() }, Utc::now().timestamp())?,
        }),
        None => None,
    };
    projects::assign(&conn, &session_id, target.as_ref().map(|p| p.id.as_str()))?;
    Ok(target)
}

#[tauri::command]
pub fn list_project_memories(state: State<'_, AppState>, project_id: String) -> Result<Vec<crate::storage::projects::ProjectMemory>, String> {
    crate::storage::projects::memories(&state.db.lock().unwrap(), &project_id)
}

#[tauri::command]
pub fn add_project_memory(state: State<'_, AppState>, project_id: String, content: String) -> Result<(), String> {
    crate::storage::projects::remember(&state.db.lock().unwrap(), &project_id, &content, Utc::now().timestamp()).map(|_| ())
}

#[tauri::command]
pub fn forget_project_memory(state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::projects::forget(&state.db.lock().unwrap(), &id)
}

#[tauri::command]
pub fn list_backups() -> Result<Vec<crate::storage::backup::Backup>, String> {
    crate::storage::backup::list()
}

#[tauri::command]
pub fn delete_backup(name: String) -> Result<(), String> {
    crate::storage::backup::delete(&name)
}

#[tauri::command]
pub fn detect_hardware() -> crate::engine::model_manager::HardwareProfile {
    crate::engine::model_manager::detect_hardware()
}

#[tauri::command]
pub fn list_local_models() -> Vec<crate::engine::model_manager::LocalModelSpec> {
    crate::engine::model_manager::builtin_catalog()
}

#[tauri::command]
pub async fn probe_local_model_endpoints() -> Vec<crate::engine::model_manager::LocalEndpointProbe> {
    crate::engine::model_manager::probe_local_endpoints().await
}

#[tauri::command]
pub fn read_ui_elements_cmd(hwnd: isize, max_elements: Option<usize>) -> Vec<crate::win::ui_text::UiElementNode> {
    crate::win::ui_text::read_ui_elements(hwnd, max_elements.unwrap_or(80), std::time::Duration::from_secs(3))
}

#[tauri::command]
pub fn create_backup(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let name = crate::storage::backup::create(&state.db.lock().unwrap(), crate::storage::backup::reason::MANUAL)?;
    crate::engine::node::spawn_backup_sync_if_enabled(app);
    Ok(name)
}

#[tauri::command]
pub async fn node_view(app: AppHandle) -> crate::engine::node::NodeView {
    crate::engine::node::view(&app).await
}

#[tauri::command]
pub async fn node_save_config(
    app: AppHandle,
    input: crate::engine::node::SaveNodeConfigInput,
) -> Result<crate::engine::node::NodeView, String> {
    crate::engine::node::save_config(&app, input)?;
    Ok(crate::engine::node::view(&app).await)
}

#[tauri::command]
pub async fn node_dispatch_task(
    app: AppHandle,
    prompt: String,
    bot_id: Option<String>,
) -> Result<String, String> {
    crate::engine::node::dispatch_task(&app, prompt, bot_id).await
}

#[tauri::command]
pub async fn node_sync_results(app: AppHandle) -> Result<usize, String> {
    crate::engine::node::sync_results(&app).await
}

#[tauri::command]
pub async fn node_sync_routines(app: AppHandle) -> Result<usize, String> {
    crate::engine::node::sync_routines(&app).await
}

#[tauri::command]
pub async fn node_sync_backup(app: AppHandle) -> Result<String, String> {
    crate::engine::node::sync_latest_backup(&app, true).await
}

/// Puts a backup back: marks it, then restarts so it is copied in before the database opens.
#[tauri::command]
pub fn restore_backup(app: AppHandle, name: String) -> Result<(), String> {
    crate::storage::backup::schedule_restore(&name)?;
    app.restart()
}

/// Opens the small window on a conversation.
#[tauri::command]
pub fn open_session_in_panel(app: AppHandle, state: State<'_, AppState>, session_id: String) {
    state.runtime.lock().unwrap().active_session_id = Some(session_id);
    crate::state::open_panel_window(&app, Some("chat"));
}

/// The user moved to another conversation in the small window, or to a new one. It opens there again,
/// and a question asked aloud goes on from there.
#[tauri::command]
pub fn set_active_session(app: AppHandle, state: State<'_, AppState>, session_id: Option<String>) {
    state.runtime.lock().unwrap().active_session_id = session_id.clone();
    if let Some(session) = session_id {
        crate::state::note_opened(&app, &session);
    }
}

/// Shows the big window (Glimpse Studio), building it if needed, on `session_id` when given.
/// Async so it runs off the main thread: building a window inside a synchronous command's IPC
/// callback deadlocks the event loop on Windows.
#[tauri::command]
pub async fn open_workspace(app: AppHandle, session_id: Option<String>) -> Result<(), String> {
    crate::win::window_coordinator::open_workspace_on(&app, session_id)
}

/// The conversation handed to the big window, once.
#[tauri::command]
pub fn take_workspace_session() -> Option<String> {
    crate::win::window_coordinator::take_handoff()
}

/// Async so window creation runs off the Windows UI thread and never deadlocks the small window.
#[tauri::command]
pub async fn open_panel_settings(app: AppHandle) {
    let _ = crate::win::window_coordinator::open_workspace_settings(&app, None);
}

/// Async so window creation runs off the Windows UI thread and never deadlocks the small window.
#[tauri::command]
pub async fn open_workspace_settings(app: AppHandle, section: Option<String>) -> Result<(), String> {
    crate::win::window_coordinator::open_workspace_settings(&app, section)
}

#[tauri::command]
pub fn take_workspace_settings() -> Option<String> {
    crate::win::window_coordinator::take_settings_handoff()
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MeetingMinutesResult {
    pub title: String,
    pub speakers: Vec<String>,
    pub todos_added: Vec<String>,
}

/// Extracts distinct speaker labels in appearance order from timestamped transcript lines
/// such as `[14:02:11] 说话人 1: ...` or `[14:02:11] 张三：...`.
pub(crate) fn extract_transcript_speakers(transcript: &str) -> Vec<String> {
    let mut speakers: Vec<String> = Vec::new();
    for raw_line in transcript.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((_, after)) = rest.split_once(']') {
                line = after.trim();
            }
        }
        let colon_pos = line
            .find('：')
            .into_iter()
            .chain(line.find(':'))
            .min();
        if let Some(pos) = colon_pos {
            let speaker = line[..pos].trim();
            let char_count = speaker.chars().count();
            if !speaker.is_empty() && char_count <= 16 && !speakers.iter().any(|s| s == speaker) {
                speakers.push(speaker.to_string());
            }
        }
    }
    speakers
}

fn find_iso_date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=bytes.len() - 10 {
        let s = &bytes[i..i + 10];
        if s[0].is_ascii_digit()
            && s[1].is_ascii_digit()
            && s[2].is_ascii_digit()
            && s[3].is_ascii_digit()
            && s[4] == b'-'
            && s[5].is_ascii_digit()
            && s[6].is_ascii_digit()
            && s[7] == b'-'
            && s[8].is_ascii_digit()
            && s[9].is_ascii_digit()
        {
            if let Ok(candidate) = std::str::from_utf8(s) {
                if chrono::NaiveDate::parse_from_str(candidate, "%Y-%m-%d").is_ok() {
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

/// Parses unchecked action-item lines (`- [ ] ...`) from generated meeting minutes Markdown,
/// returning `(content, optional YYYY-MM-DD due_date)` pairs.
pub(crate) fn extract_minutes_todos(markdown: &str) -> Vec<(String, Option<String>)> {
    let mut in_todo_section = false;
    let mut section_todos: Vec<(String, Option<String>)> = Vec::new();
    let mut fallback_todos: Vec<(String, Option<String>)> = Vec::new();

    for raw in markdown.lines() {
        let line = raw.trim();
        if line.starts_with("##") {
            let heading = line.trim_start_matches('#').trim();
            in_todo_section = heading.contains("待办") || heading.to_ascii_lowercase().contains("todo") || heading.to_ascii_lowercase().contains("action");
            continue;
        }
        let body = line
            .strip_prefix("- [ ] ")
            .or_else(|| line.strip_prefix("* [ ] "))
            .or_else(|| line.strip_prefix("- [ ]"))
            .or_else(|| line.strip_prefix("* [ ]"))
            .or_else(|| {
                if in_todo_section {
                    line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
                } else {
                    None
                }
            });
        let Some(item) = body else {
            continue;
        };
        let clean = item.trim().trim_matches('`').trim();
        if clean.is_empty()
            || matches!(clean, "无" | "暂无" | "无待办" | "None" | "none" | "-")
            || clean.chars().count() < 2
        {
            continue;
        }
        let due = find_iso_date(clean);
        if in_todo_section {
            section_todos.push((clean.to_string(), due));
        } else {
            fallback_todos.push((clean.to_string(), due));
        }
    }

    if !section_todos.is_empty() {
        section_todos
    } else {
        fallback_todos
    }
}

/// Turns a meeting transcript into speaker-attributed minutes (summary, speaker points,
/// decisions, action items, open questions), saves them as an artifact, and automatically
/// extracts action items into the todo list.
#[tauri::command]
pub async fn save_meeting_minutes(
    app: AppHandle,
    state: State<'_, AppState>,
    transcript: String,
) -> Result<MeetingMinutesResult, String> {
    const TRANSCRIPT_CHARS: usize = 30_000;
    let chars: Vec<char> = transcript.trim().chars().collect();
    if chars.is_empty() {
        return Err("还没有转录内容".into());
    }
    let tail: String = chars[chars.len().saturating_sub(TRANSCRIPT_CHARS)..].iter().collect();
    let speakers = extract_transcript_speakers(&tail);
    let (cfg, model, api_key) = resolve_model_and_key(&state)?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let system = format!(
        "你把会议转录整理成纪要（今天是 {today}）。用 Markdown，依次写五个小节：\n\
         ## 摘要（三到五句）\n\
         ## 发言要点（按说话人分组列出各人核心观点，忠实沿用转录中的说话人名称）\n\
         ## 已拍板\n\
         ## 待办（每条严格写成「- [ ] 负责人：具体事项（YYYY-MM-DD）」，未知截止日期则省略括号；如无明确待办则写「无」）\n\
         ## 未决问题\n\
         去掉口水词和重复，只写转录里出现过的内容，某一节没有内容就写「无」。只输出纪要本身。"
    );
    let msg = ChatMessageInput { role: "user".into(), content: tail, image: None };
    let (body, usage) = crate::llm::provider::stream_completion(
        &state.http_client,
        cfg.provider,
        &cfg.base_url,
        &api_key,
        &model,
        &system,
        &[msg],
        |_| {},
    )
    .await?;
    let title = format!("会议纪要 · {}", chrono::Local::now().format("%m-%d %H:%M"));
    let extracted_todos = extract_minutes_todos(&body);
    let mut todos_added = Vec::new();
    {
        let conn = state.db.lock().unwrap();
        let origin = crate::storage::ledger::Origin { source: crate::storage::ledger::source::VOICE, session_id: None };
        record_usage(&conn, &usage, false, origin)?;
        crate::storage::artifacts::add(&conn, &title, body.trim(), None, None, Utc::now().timestamp())?;

        if !extracted_todos.is_empty() {
            let existing: std::collections::HashSet<String> = crate::storage::life::list_notes(&conn)
                .unwrap_or_default()
                .into_iter()
                .filter(|n| !n.done)
                .map(|n| n.content.trim().to_string())
                .collect();
            for (todo_text, due_date) in extracted_todos {
                let labeled = format!("[会议] {todo_text}");
                if existing.contains(&labeled) || existing.contains(&todo_text) {
                    continue;
                }
                let fields = crate::storage::life::TodoFields {
                    content: Some(labeled),
                    due_date,
                    due_time: None,
                    priority: Some(1),
                    list_name: Some("会议".to_string()),
                };
                if crate::storage::life::add_todo(&conn, &fields).is_ok() {
                    todos_added.push(todo_text);
                }
            }
        }
    }
    let _ = crate::events::life_updated(&app);
    Ok(MeetingMinutesResult {
        title,
        speakers,
        todos_added,
    })
}

/// The colleagues, built-in ones first.
#[tauri::command]
pub fn list_bots(state: State<'_, AppState>) -> Result<Vec<crate::storage::bots::Bot>, String> {
    crate::storage::bots::list(&state.db.lock().unwrap())
}

/// Each colleague's own conversation, for the Bots roster.
#[tauri::command]
pub fn list_bot_threads(state: State<'_, AppState>) -> Result<Vec<crate::storage::bots::Thread>, String> {
    crate::storage::bots::threads(&state.db.lock().unwrap())
}

/// Gives a colleague work from its page: it runs in the colleague's own conversation, in its
/// role and at most its mode. Returns that conversation.
#[tauri::command]
pub fn send_to_bot(app: AppHandle, state: State<'_, AppState>, bot_id: String, text: String) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("要写清让它做什么".into());
    }
    let (bot, thread) = {
        let conn = state.db.lock().unwrap();
        let bot = crate::storage::bots::get(&conn, &bot_id)?;
        let thread = crate::storage::bots::thread_of(&conn, &bot_id)?;
        (bot, thread)
    };
    let text = crate::storage::bots::addressed_to(&bot, &text);
    let session = agent::start_agent(app, thread.clone(), text, bot.mode, None)?;
    if thread.is_none() {
        crate::storage::bots::set_thread(&state.db.lock().unwrap(), &session, &bot.id)?;
    }
    Ok(session)
}

#[tauri::command]
pub async fn browser_open(app: AppHandle, url: String) -> Result<(), String> {
    crate::engine::browser::open(&app, &url).await
}

#[tauri::command]
pub async fn browser_bounds(app: AppHandle, x: f64, y: f64, width: f64, height: f64, visible: bool) -> Result<(), String> {
    crate::engine::browser::set_bounds(&app, x, y, width, height, visible)
}

#[tauri::command]
pub async fn browser_navigate(app: AppHandle, action: String) -> Result<(), String> {
    crate::engine::browser::navigate(&app, &action)
}

#[tauri::command]
pub fn browser_state() -> crate::engine::browser::BrowserState {
    crate::engine::browser::state()
}

#[tauri::command]
pub fn browser_panel(app: AppHandle, open: bool) {
    crate::engine::browser::set_panel(&app, open);
}

#[tauri::command]
pub fn browser_takeover(app: AppHandle, paused: bool) {
    crate::engine::browser::set_paused(&app, paused);
}

#[tauri::command]
pub async fn browser_new_tab(app: AppHandle, url: Option<String>) -> Result<String, String> {
    crate::engine::browser::new_tab(&app, url.as_deref()).await
}

#[tauri::command]
pub fn browser_switch_tab(app: AppHandle, id: String) -> Result<(), String> {
    crate::engine::browser::switch_tab(&app, &id)
}

#[tauri::command]
pub fn browser_close_tab(app: AppHandle, id: String) -> Result<(), String> {
    crate::engine::browser::close_tab(&app, &id)
}

#[tauri::command]
pub async fn browser_extract(app: AppHandle) -> Result<crate::engine::browser::BrowserPageClip, String> {
    crate::engine::browser::extract_page(&app).await
}

#[tauri::command]
pub async fn browser_clip_knowledge(app: AppHandle, selection_only: Option<bool>) -> Result<String, String> {
    crate::engine::browser::clip_to_knowledge(&app, selection_only.unwrap_or(false)).await
}

#[tauri::command]
pub async fn browser_clip_note(app: AppHandle, selection_only: Option<bool>) -> Result<String, String> {
    crate::engine::browser::clip_to_note(&app, selection_only.unwrap_or(false)).await
}

#[tauri::command]
pub fn browser_set_context(session_id: Option<String>) {
    crate::engine::browser::set_context(session_id);
}

#[tauri::command]
pub fn browser_open_external(url: String) -> Result<(), String> {
    crate::engine::browser::open_external(&url)
}

#[tauri::command]
pub fn start_team(
    app: AppHandle,
    goal: String,
    member_ids: Vec<String>,
    project_id: Option<String>,
) -> Result<String, String> {
    crate::engine::team::start(&app, &goal, &member_ids, project_id.as_deref())
}

#[tauri::command]
pub fn stop_team(app: AppHandle, id: String) -> Result<(), String> {
    crate::engine::team::stop(&app, &id)
}

#[tauri::command]
pub fn delete_team(app: AppHandle, id: String) -> Result<(), String> {
    crate::engine::team::delete(&app, &id)
}

#[tauri::command]
pub fn open_group(app: AppHandle, text: String, member_ids: Vec<String>, project_id: Option<String>) -> Result<String, String> {
    crate::engine::team::group::open(&app, &text, &member_ids, project_id.as_deref())
}

#[tauri::command]
pub fn say_in_group(app: AppHandle, id: String, text: String, to: Vec<String>) -> Result<(), String> {
    crate::engine::team::group::say(&app, &id, &text, &to)
}

#[tauri::command]
pub fn change_group(app: AppHandle, id: String, name: String, member_ids: Vec<String>) -> Result<(), String> {
    crate::engine::team::group::change(&app, &id, &name, &member_ids)
}

#[tauri::command]
pub fn steer_team(
    app: AppHandle,
    id: String,
    content: String,
    recipient: Option<String>,
) -> Result<String, String> {
    crate::engine::team::steer(&app, &id, &content, recipient.as_deref())
}

#[tauri::command]
pub fn retry_team_task(
    app: AppHandle,
    team_id: String,
    task_id: String,
    assignee: Option<String>,
) -> Result<(), String> {
    crate::engine::team::retry_task(&app, &team_id, &task_id, assignee)
}

#[tauri::command]
pub fn save_team_artifact(app: AppHandle, id: String) -> Result<String, String> {
    crate::engine::team::save_as_artifact(&app, &id)
}

#[tauri::command]
pub fn export_template_pack(
    state: State<'_, AppState>,
    include_skills: Option<bool>,
    include_bots: bool,
    include_projects: bool,
    include_routines: bool,
) -> Result<String, String> {
    let pack = crate::storage::templates::export_pack(
        &state.db.lock().unwrap(),
        include_skills.unwrap_or(true),
        include_bots,
        include_projects,
        include_routines,
    )?;
    serde_json::to_string_pretty(&pack).map_err(|e| format!("序列化模板包失败：{e}"))
}

#[tauri::command]
pub fn export_skill_pack(state: State<'_, AppState>, skill_id: String) -> Result<String, String> {
    let pack = crate::storage::templates::export_single_skill(&state.db.lock().unwrap(), &skill_id)?;
    serde_json::to_string_pretty(&pack).map_err(|e| format!("序列化技能包失败：{e}"))
}

#[tauri::command]
pub fn list_skills(state: State<'_, AppState>) -> Result<Vec<crate::storage::skills::SkillPack>, String> {
    crate::storage::skills::list(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn save_skill(
    state: State<'_, AppState>,
    input: crate::storage::skills::SkillPackInput,
) -> Result<crate::storage::skills::SkillPack, String> {
    crate::storage::skills::save(&state.db.lock().unwrap(), &input, chrono::Utc::now().timestamp())
}

#[tauri::command]
pub fn delete_skill(state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::skills::delete(&state.db.lock().unwrap(), &id)
}

#[tauri::command]
pub fn set_skill_agent_installed(
    state: State<'_, AppState>,
    id: String,
    installed: bool,
) -> Result<crate::storage::skills::SkillPack, String> {
    crate::storage::skills::set_agent_installed(&state.db.lock().unwrap(), &id, installed, chrono::Utc::now().timestamp())
}

#[tauri::command]
pub fn set_bot_skill_installed(
    state: State<'_, AppState>,
    bot_id: String,
    skill_id: String,
    installed: bool,
) -> Result<(), String> {
    crate::storage::skills::set_bot_installed(&state.db.lock().unwrap(), &bot_id, &skill_id, installed)
}

#[tauri::command]
pub fn set_bot_skills(
    state: State<'_, AppState>,
    bot_id: String,
    skill_ids: Vec<String>,
) -> Result<(), String> {
    crate::storage::skills::set_bot_skills(&state.db.lock().unwrap(), &bot_id, &skill_ids)
}

#[tauri::command]
pub fn import_template_pack(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<crate::storage::templates::ImportReport, String> {
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("读取模板包失败：{e}"))?;
    let report = crate::storage::templates::import_pack(
        &state.db.lock().unwrap(),
        &raw,
        chrono::Utc::now().timestamp(),
    )?;
    let _ = crate::events::life_updated(&app);
    Ok(report)
}

#[tauri::command]
pub fn list_teams(state: State<'_, AppState>) -> Result<Vec<crate::storage::team::Team>, String> {
    crate::storage::team::list(&state.db.lock().unwrap(), 30)
}

#[tauri::command]
pub fn team_board(state: State<'_, AppState>, id: String) -> Result<crate::storage::team::Board, String> {
    let mut board = crate::storage::team::board(&state.db.lock().unwrap(), &id)?;
    crate::engine::team::group::tell_private(&mut board.seats);
    Ok(board)
}

#[tauri::command]
pub fn save_bot(state: State<'_, AppState>, bot: crate::storage::bots::Bot) -> Result<crate::storage::bots::Bot, String> {
    crate::storage::bots::save(&state.db.lock().unwrap(), &bot, chrono::Utc::now().timestamp())
}

#[tauri::command]
pub fn delete_bot(state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::bots::delete(&state.db.lock().unwrap(), &id)
}

/// Which apps were in front between `from` and `to`, and for how long.
#[tauri::command]
pub fn activity_pulse(state: State<'_, AppState>, from: i64, to: i64) -> Result<crate::storage::activity::Pulse, String> {
    crate::storage::activity::pulse(&state.db.lock().unwrap(), from, to)
}

/// What the latest background scans concluded, newest first.
#[tauri::command]
pub fn scan_decisions(state: State<'_, AppState>, limit: u32) -> Result<Vec<crate::storage::activity::ScanDecision>, String> {
    crate::storage::activity::recent_decisions(&state.db.lock().unwrap(), limit.clamp(1, 100))
}

/// The user's answer to a chat tool card: `confirm` runs a change that was waiting for them,
/// `cancel` drops it, `undo` takes back an addition. Returns the updated card.
#[tauri::command]
pub async fn resolve_tool_card(
    app: AppHandle,
    session_id: String,
    card_id: String,
    action: String,
) -> Result<agent::ToolCard, String> {
    use crate::engine::assistant;
    let st = app.state::<AppState>();
    let save = |msg_id: &str, card: &agent::ToolCard| -> Result<(), String> {
        let json = serde_json::to_string(card).map_err(|e| e.to_string())?;
        crate::storage::history::update_message_content(&st.db.lock().unwrap(), msg_id, &session_id, &json)
    };
    // With when the card was written.
    let find = |conn: &rusqlite::Connection| -> Result<(String, agent::ToolCard, i64), String> {
        get_session_messages(conn, &session_id)?
            .into_iter()
            .filter(|m| m.role == "tool")
            .find_map(|m| {
                serde_json::from_str::<agent::ToolCard>(&m.content)
                    .ok()
                    .filter(|c| c.id == card_id)
                    .map(|c| (m.id, c, m.created_at))
            })
            .ok_or_else(|| "找不到这张卡片".to_string())
    };
    // A reply still waiting on this card takes the answer and goes on with the call itself.
    let approve = action == "confirm";
    if matches!(action.as_str(), "confirm" | "cancel") && agent::respond(&app, &card_id, approve) {
        let (_, mut card, _) = find(&st.db.lock().unwrap())?;
        card.confirm = None;
        card.status = if approve { "running" } else { "denied" }.into();
        return Ok(card);
    }
    // Claimed under the lock, so a double click cannot run the same change twice.
    let (msg_id, mut card, confirmed) = {
        let conn = st.db.lock().unwrap();
        let (msg_id, mut card, written_at) = find(&conn)?;
        let confirmed = match action.as_str() {
            "confirm" | "cancel" if card.status != "pending" => return Err("这张卡片已经处理过了".into()),
            // What it would change may have moved on since; the user asks again instead.
            "confirm" if chrono::Utc::now().timestamp() - written_at > CARD_EXPIRES_SECS => {
                card.confirm = None;
                card.status = "denied".into();
                card.output = Some("这张卡片超过 24 小时了，要改的内容可能已经变了，所以没有执行；还需要的话请再说一次。".into());
                None
            }
            "confirm" => {
                let call = card.confirm.take().ok_or("这张卡片没有待确认的操作")?;
                card.status = "running".into();
                let json = serde_json::to_string(&card).map_err(|e| e.to_string())?;
                crate::storage::history::update_message_content(&conn, &msg_id, &session_id, &json)?;
                Some(call)
            }
            _ => None,
        };
        (msg_id, card, confirmed)
    };
    match action.as_str() {
        "confirm" if confirmed.is_none() => {}
        "confirm" => {
            let json = confirmed.expect("claimed above");
            let result = match assistant::parse(&json) {
                Some(Ok(call)) => assistant::run(&app, Some(&session_id), &call).await,
                Some(Err(e)) => Err(e),
                None => {
                    let connected = crate::engine::connectors::Toolset::load(&st.db.lock().unwrap()).map(|t| t.parse(&json));
                    match connected {
                        Ok(Some(call)) => crate::engine::connectors::run(&app, &call)
                            .await
                            .map(|output| assistant::Outcome { output, undo: None }),
                        Ok(None) => Err("这个外部工具已经不在了：它所在的服务被移除或停用了。".into()),
                        Err(e) => Err(e),
                    }
                }
            };
            match result {
                Ok(out) => {
                    card.status = "done".into();
                    card.output = Some(out.output);
                    card.undo = out.undo;
                }
                Err(e) => {
                    card.status = "error".into();
                    card.output = Some(e);
                }
            }
        }
        "cancel" => {
            card.confirm = None;
            card.status = "denied".into();
            card.output = Some("用户取消了这次修改。".into());
        }
        "undo" => {
            let undo = card.undo.take().filter(|_| card.status == "done").ok_or("这张卡片没有可撤销的内容")?;
            card.output = Some(assistant::undo(&app, &undo)?);
            card.status = "undone".into();
        }
        other => return Err(format!("未知操作 {other}")),
    }
    save(&msg_id, &card)?;
    let _ = crate::events::session_updated(&app, session_id.clone());
    Ok(card)
}

#[tauri::command]
pub fn get_session_messages_cmd(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<MessageItem>, String> {
    let messages = {
        let conn = state.db.lock().unwrap();
        crate::storage::history::still_there(&conn, Some(session_id.clone()))?.ok_or("这段对话已经删掉了")?;
        get_session_messages(&conn, &session_id)?
    };
    Ok(agent::with_waiting(messages, &session_id, &state.runtime.lock().unwrap().agent_approvals))
}

#[tauri::command]
pub fn dismiss_hook(app: AppHandle, state: State<'_, AppState>) -> StateSnapshot {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.hook_phrase = None;
    }
    emit_state(&app);
    state.snapshot()
}

#[tauri::command]
pub fn preview_capsule_state(
    app: AppHandle,
    state: State<'_, AppState>,
    visual_state: VisualState,
    hook_phrase: Option<String>,
) -> StateSnapshot {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.visual_state = visual_state;
        rt.hook_phrase = hook_phrase.clone();
    }
    emit_state(&app);
    if let Some(phrase) = hook_phrase {
        show_hook_phrase(&app, phrase, 5);
    }
    state.snapshot()
}

#[tauri::command]
pub fn update_capsule_hit_rects(app: AppHandle, state: State<'_, AppState>, rects: Vec<LogicalRect>) {
    {
        let mut guard = state.hit_rects.lock().unwrap();
        *guard = rects.clone();
    }
    let dodging = state
        .alt_passthrough
        .load(std::sync::atomic::Ordering::Relaxed);
    if let Some(capsule) = app.get_webview_window("capsule") {
        apply_capsule_region(&capsule, &rects, dodging);
    }
}

#[tauri::command]
pub fn set_capsule_window_size(
    app: AppHandle,
    state: State<'_, AppState>,
    width: f64,
    height: f64,
    rects: Option<Vec<LogicalRect>>,
) {
    let w = width.clamp(14.0, 360.0);
    let h = height.clamp(48.0, 480.0);
    if let Some(capsule) = app.get_webview_window("capsule") {
        resize_and_anchor_capsule(&capsule, w, h);
        let active_rects = if let Some(explicit) = rects {
            *state.hit_rects.lock().unwrap() = explicit.clone();
            explicit
        } else if w > 84.0 || h > 88.0 {
            let full = vec![LogicalRect {
                x: 0.0,
                y: 0.0,
                width: w,
                height: h,
            }];
            *state.hit_rects.lock().unwrap() = full.clone();
            full
        } else {
            state.hit_rects.lock().unwrap().clone()
        };
        let dodging = state
            .alt_passthrough
            .load(std::sync::atomic::Ordering::Relaxed);
        apply_capsule_region(&capsule, &active_rects, dodging);
    }
}

/// Files dropped on the orb or the panel, or pasted into the composer, by path. Images travel
/// as base64 (for vision, at most `MAX_IMAGES`), documents and text files contribute their text,
/// and every path is kept so the agent can open them. The chat picks the result up as staged
/// attachments. Async so reading a long PDF stays off the UI thread.
#[tauri::command]
pub async fn stage_dropped_paths(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> Result<StateSnapshot, String> {
    let payload = tokio::task::spawn_blocking(move || read_dropped(paths)).await.map_err(|e| e.to_string())?;
    state.runtime.lock().unwrap().dropped_payload = Some(payload);
    open_panel_window(&app, Some("chat"));
    Ok(state.snapshot())
}

fn read_dropped(paths: Vec<String>) -> DroppedPayload {
    const IMAGE_MAX: u64 = 4 * 1024 * 1024;
    const MAX_IMAGES: usize = 6;
    const TEXT_FILE_MAX: u64 = 5 * 1024 * 1024;
    /// Characters of file text one message carries, shared by its files.
    const TEXT_BUDGET: usize = 30_000;
    let mut room = TEXT_BUDGET;
    let mut text = String::new();
    let mut images: Vec<DroppedImage> = Vec::new();
    for p in &paths {
        let path = std::path::Path::new(p);
        let Ok(meta) = std::fs::metadata(path) else { continue };
        if !meta.is_file() {
            continue;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mime = match ext.as_str() {
            "png" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "gif" => Some("image/gif"),
            "webp" => Some("image/webp"),
            "bmp" => Some("image/bmp"),
            _ => None,
        };
        if let Some(mime) = mime {
            if images.len() < MAX_IMAGES && meta.len() <= IMAGE_MAX {
                if let Ok(bytes) = std::fs::read(path) {
                    use base64::Engine as _;
                    images.push(DroppedImage {
                        path: p.clone(),
                        mime: mime.to_string(),
                        base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                    });
                }
            }
            continue;
        }
        if meta.len() > TEXT_FILE_MAX && !knowledge::is_document(path) {
            continue;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let part = match knowledge::read_text(path) {
            Ok(None) => continue,
            Err(e) => format!("（读不出内容：{e}）"),
            Ok(Some(_)) if room == 0 => "（前面的附件已经很长，这个没有附上内容）".to_string(),
            Ok(Some(content)) => {
                let total = content.chars().count();
                let shown: String = content.chars().take(room).collect();
                let note = if total > room { format!("\n（太长，只附上了前 {room} 字，全文 {total} 字）") } else { String::new() };
                room = room.saturating_sub(total);
                format!("{shown}{note}")
            }
        };
        text.push_str(&format!("### {name}\n{part}\n\n"));
    }
    DroppedPayload { text: text.trim_end().to_string(), files: paths, images }
}

/// Runs `work` on the knowledge database, off the UI thread, and returns the folders as they are then.
async fn with_knowledge(
    work: impl FnOnce(&rusqlite::Connection) -> Result<(), String> + Send + 'static,
) -> Result<knowledge_index::View, String> {
    tokio::task::spawn_blocking(move || {
        let conn = knowledge::open()?;
        work(&conn)?;
        knowledge_index::view(&conn)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
pub struct CalendarSettings {
    feeds: Vec<calendar::Feed>,
    /// Minutes before an event starts that it is announced; negative when it is not.
    alert_minutes: i64,
    sync_minutes: u32,
}

#[tauri::command]
pub fn calendar_settings(state: State<'_, AppState>) -> Result<CalendarSettings, String> {
    let (alert_minutes, sync_minutes) = {
        let rt = state.runtime.lock().unwrap();
        (rt.config.calendar_alert_minutes, rt.config.calendar_sync_minutes)
    };
    let feeds = calendar::list_feeds(&state.db.lock().unwrap())?;
    Ok(CalendarSettings { feeds, alert_minutes, sync_minutes })
}

#[tauri::command]
pub fn set_calendar_sync(state: State<'_, AppState>, minutes: u32) -> Result<CalendarSettings, String> {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.calendar_sync_minutes = if minutes == 0 { 0 } else { minutes.clamp(5, 24 * 60) };
        save_config_to_disk(&rt.config)?;
    }
    calendar_settings(state)
}

#[tauri::command]
pub fn set_calendar_alert(state: State<'_, AppState>, minutes: i64) -> Result<CalendarSettings, String> {
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.calendar_alert_minutes = minutes.clamp(-1, 24 * 60);
        save_config_to_disk(&rt.config)?;
    }
    calendar_settings(state)
}

#[tauri::command]
pub async fn add_calendar_feed(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    name: String,
) -> Result<CalendarSettings, String> {
    calendar::add_feed(&app, &url, &name).await?;
    calendar_settings(state)
}

#[tauri::command]
pub fn remove_calendar_feed(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<CalendarSettings, String> {
    calendar::remove_feed(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    calendar_settings(state)
}

#[tauri::command]
pub async fn refresh_calendar_feeds(app: AppHandle, state: State<'_, AppState>) -> Result<CalendarSettings, String> {
    calendar::refresh_feeds(&app).await?;
    calendar_settings(state)
}

#[tauri::command]
pub fn mcp_servers(app: AppHandle) -> Result<Vec<crate::engine::connectors::ServerView>, String> {
    crate::engine::connectors::view(&app)
}

#[tauri::command]
pub fn mcp_debug_view(app: AppHandle) -> Result<Vec<crate::engine::connectors::McpServerDebugView>, String> {
    crate::engine::connectors::debug_view(&app)
}

#[tauri::command]
pub async fn mcp_test_tool(
    app: AppHandle,
    server: String,
    tool: String,
    arguments: serde_json::Value,
) -> Result<crate::engine::connectors::McpTestResult, String> {
    crate::engine::connectors::test_tool(&app, &server, &tool, arguments).await
}

/// Connects the servers in a pasted JSON config or command line. Returns the names of the remote
/// servers it had to leave out.
#[tauri::command]
pub async fn add_mcp_servers(app: AppHandle, text: String) -> Result<Vec<String>, String> {
    crate::engine::connectors::add(&app, &text).await
}

#[tauri::command]
pub async fn set_mcp_server_enabled(
    app: AppHandle,
    name: String,
    enabled: bool,
) -> Result<Vec<crate::engine::connectors::ServerView>, String> {
    crate::engine::connectors::set_enabled(&app, &name, enabled).await?;
    crate::engine::connectors::view(&app)
}

#[tauri::command]
pub async fn remove_mcp_server(app: AppHandle, name: String) -> Result<Vec<crate::engine::connectors::ServerView>, String> {
    crate::engine::connectors::remove(&app, &name).await?;
    crate::engine::connectors::view(&app)
}

/// Starts a server afresh and reads its tools again.
#[tauri::command]
pub async fn restart_mcp_server(app: AppHandle, name: String) -> Result<Vec<crate::engine::connectors::ServerView>, String> {
    crate::engine::connectors::refresh(&app, &name).await?;
    crate::engine::connectors::view(&app)
}

#[tauri::command]
pub fn set_mcp_tool_rule(
    app: AppHandle,
    server: String,
    tool: String,
    rule: crate::engine::connectors::Rule,
) -> Result<Vec<crate::engine::connectors::ServerView>, String> {
    crate::engine::connectors::set_rule(&app, &server, &tool, rule)?;
    crate::engine::connectors::view(&app)
}

#[tauri::command]
pub fn mcp_catalog() -> Vec<crate::engine::connectors::McpCatalogEntry> {
    crate::engine::connectors::catalog()
}

#[tauri::command]
pub async fn install_mcp_catalog_server(
    app: AppHandle,
    name: String,
    command: String,
    args: Vec<String>,
    env: std::collections::BTreeMap<String, String>,
) -> Result<Vec<crate::engine::connectors::ServerView>, String> {
    crate::engine::connectors::install_structured(&app, name, command, args, env).await?;
    crate::engine::connectors::view(&app)
}

#[tauri::command]
pub async fn stop_mcp_server(
    app: AppHandle,
    name: String,
) -> Result<Vec<crate::engine::connectors::McpServerDebugView>, String> {
    crate::engine::connectors::stop_server(&app, &name).await?;
    crate::engine::connectors::debug_view(&app)
}

#[tauri::command]
pub fn mcp_call_logs(
    state: State<'_, AppState>,
    server: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<crate::engine::connectors::McpCallLog>, String> {
    crate::engine::connectors::list_call_logs(
        &state.db.lock().unwrap(),
        server.as_deref(),
        limit.unwrap_or(100) as usize,
    )
}

#[tauri::command]
pub fn clear_mcp_call_logs(state: State<'_, AppState>, server: Option<String>) -> Result<(), String> {
    crate::engine::connectors::clear_call_logs(&state.db.lock().unwrap(), server.as_deref())
}

/// "以后直接执行" on an approval: the connected tool `tool` (the name the model calls it by)
/// runs without asking from now on.
#[tauri::command]
pub fn always_allow_tool(app: AppHandle, tool: String) -> Result<(), String> {
    crate::engine::connectors::always_allow(&app, &tool)
}

/// Occurrences that touch the `days` days from `from` (YYYY-MM-DD), subscribed calendars included.
#[tauri::command]
pub fn calendar_events(state: State<'_, AppState>, from: String, days: i64) -> Result<Vec<EventItem>, String> {
    let from = calendar::Moment::read(&from)?.date();
    calendar::between(&state.db.lock().unwrap(), from, days.clamp(1, 366))
}

/// An event of the user's own as it was entered: for a repeating one, its first occurrence.
#[tauri::command]
pub fn calendar_event(state: State<'_, AppState>, id: String) -> Result<OwnEvent, String> {
    calendar::own_event(&state.db.lock().unwrap(), &id)
}

#[tauri::command]
pub fn save_calendar_event(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
    event: EventFields,
) -> Result<OwnEvent, String> {
    let saved = {
        let conn = state.db.lock().unwrap();
        match id {
            Some(id) => calendar::update_event(&conn, &id, &event)?,
            None => calendar::add_event(&conn, &event)?,
        }
    };
    let _ = crate::events::life_updated(&app);
    Ok(saved)
}

/// Deletes an event, or calls off only the occurrence of a repeating one on `day` (YYYY-MM-DD).
#[tauri::command]
pub fn delete_calendar_event(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    day: Option<String>,
) -> Result<(), String> {
    {
        let conn = state.db.lock().unwrap();
        match day {
            Some(day) => calendar::skip_day(&conn, &id, calendar::Moment::read(&day)?.date())?,
            None => calendar::delete_event(&conn, &id)?,
        };
    }
    let _ = crate::events::life_updated(&app);
    Ok(())
}

/// The knowledge base's folders and files, with the indexing under way.
#[tauri::command]
pub async fn knowledge_view() -> Result<knowledge_index::View, String> {
    with_knowledge(|_| Ok(())).await
}

#[tauri::command]
pub async fn add_knowledge_sources(paths: Vec<String>) -> Result<knowledge_index::View, String> {
    with_knowledge(move |conn| {
        for path in &paths {
            knowledge::add_source(conn, path)?;
        }
        knowledge_index::wake();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn remove_knowledge_source(id: String) -> Result<knowledge_index::View, String> {
    with_knowledge(move |conn| {
        knowledge::remove_source(conn, &id)?;
        knowledge_index::wake();
        Ok(())
    })
    .await
}

/// Looks for new and changed files now instead of at the next pass.
#[tauri::command]
pub fn refresh_knowledge() {
    knowledge_index::wake();
}

#[tauri::command]
pub async fn knowledge_search_debug(query: String, limit: Option<usize>) -> Result<Vec<knowledge::DebugHit>, String> {
    let limit = limit.unwrap_or(12).clamp(1, 30);
    tokio::task::spawn_blocking(move || {
        let conn = knowledge::open()?;
        knowledge::search_debug(&conn, &query, limit)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn knowledge_list_docs(source_id: String, limit: Option<usize>) -> Result<Vec<knowledge::SourceDoc>, String> {
    let limit = limit.unwrap_or(200).clamp(1, 500);
    tokio::task::spawn_blocking(move || {
        let conn = knowledge::open()?;
        knowledge::list_source_docs(&conn, &source_id, limit)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn knowledge_rebuild_source(source_id: String) -> Result<knowledge_index::View, String> {
    with_knowledge(move |conn| {
        knowledge::reset_source_docs(conn, &source_id)?;
        knowledge_index::wake();
        Ok(())
    })
    .await
}

/// Saves an image pasted from the clipboard (a screenshot has no file behind it) so it can be
/// attached by path like any other file. Returns the new file's path.
#[tauri::command]
pub fn save_pasted_image(base64: String, mime: String) -> Result<String, String> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64.trim()).map_err(|e| format!("图片数据无效：{e}"))?;
    let ext = match mime.as_str() {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        _ => "png",
    };
    let dir = crate::storage::config::app_data_dir().join("pasted");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建临时目录：{e}"))?;
    let path = dir.join(format!("粘贴的图片-{}.{ext}", chrono::Local::now().format("%H%M%S%3f")));
    std::fs::write(&path, bytes).map_err(|e| format!("保存图片失败：{e}"))?;
    Ok(path.to_string_lossy().to_string())
}

/// Paths of the files on the clipboard (Explorer's Copy), empty when it holds none.
#[tauri::command]
pub fn clipboard_file_paths() -> Vec<String> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
        use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
        const CF_HDROP: u32 = 15;
        if IsClipboardFormatAvailable(CF_HDROP).is_err() || OpenClipboard(HWND::default()).is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Ok(handle) = GetClipboardData(CF_HDROP) {
            let hdrop = HDROP(handle.0);
            for i in 0..DragQueryFileW(hdrop, u32::MAX, None) {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                out.push(String::from_utf16_lossy(&buf[..len]));
            }
        }
        let _ = CloseClipboard();
        out
    }
    #[cfg(not(windows))]
    Vec::new()
}

#[tauri::command]
pub fn consume_dropped_input(app: AppHandle, state: State<'_, AppState>) -> Option<DroppedPayload> {
    let payload = {
        let mut rt = state.runtime.lock().unwrap();
        rt.dropped_payload.take()
    };
    emit_state(&app);
    payload
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> ConfigView {
    let rt = state.runtime.lock().unwrap();
    rt.config.to_view()
}

/// Writes or removes the login `Run` entry so it always points at the running executable.
/// Debug builds are skipped: their exe loads the UI from the Vite dev server, which is not
/// running at login, so registering them would leave a broken window after every boot.
pub fn sync_autostart(enabled: bool) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| format!("无法定位程序路径: {e}"))?;
    // Quoted so install directories containing spaces still launch; CurrentUser keeps the
    // entry in HKCU even when Glimpse happens to run elevated.
    let autolaunch = auto_launch::AutoLaunchBuilder::new()
        .set_app_name("Glimpse")
        .set_app_path(&format!("\"{}\"", exe.display()))
        .set_args(&["--silent"])
        .set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser)
        .build()
        .map_err(|e| format!("开机自启初始化失败: {e}"))?;
    if enabled {
        autolaunch.enable().map_err(|e| format!("注册开机自启失败: {e}"))
    } else if autolaunch.is_enabled().unwrap_or(false) {
        autolaunch.disable().map_err(|e| format!("取消开机自启失败: {e}"))
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    input: SaveConfigInput,
) -> Result<ConfigView, String> {
    let (view, exclude, autostart_silent, old_summon, old_stealth, old_control, new_summon, new_stealth, new_control) = {
        let mut rt = state.runtime.lock().unwrap();
        let old_summon = rt.config.hotkey_summon.clone();
        let old_stealth = rt.config.hotkey_stealth.clone();
        let old_control = rt.config.hotkey_control.clone();
        rt.config.apply_input(input)?;
        rt.config.hotkey_summon = crate::canonical_shortcut(&rt.config.hotkey_summon);
        rt.config.hotkey_stealth = crate::canonical_shortcut(&rt.config.hotkey_stealth);
        rt.config.hotkey_control = crate::canonical_shortcut(&rt.config.hotkey_control);
        save_config_to_disk(&rt.config)?;
        rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
        (
            rt.config.to_view(),
            rt.config.exclude_from_capture,
            rt.config.autostart_silent,
            old_summon,
            old_stealth,
            old_control,
            rt.config.hotkey_summon.clone(),
            rt.config.hotkey_stealth.clone(),
            rt.config.hotkey_control.clone(),
        )
    };

    if old_summon != new_summon || old_stealth != new_stealth || old_control != new_control {
        if let Err(err) = crate::register_all_shortcuts_checked(&app) {
            {
                let mut rt = state.runtime.lock().unwrap();
                rt.config.hotkey_summon = old_summon;
                rt.config.hotkey_stealth = old_stealth;
                rt.config.hotkey_control = old_control;
                let _ = save_config_to_disk(&rt.config);
            }
            crate::register_all_shortcuts(&app);
            return Err(err);
        }
    }

    if let Some(capsule) = app.get_webview_window("capsule") {
        set_exclude_from_capture(&capsule, exclude);
    }
    if let Some(panel) = app.get_webview_window("panel") {
        set_exclude_from_capture(&panel, exclude);
    }
    crate::win::window_coordinator::follow_theme(&app);

    sync_autostart(autostart_silent)?;
    // A shorter retention takes effect now rather than at the next daily pass.
    let expired = crate::storage::db::apply_history_retention(&state.db.lock().unwrap(), view.history_retention_days)?;
    crate::state::sessions_deleted(&app, &expired);

    emit_state(&app);
    Ok(view)
}

#[tauri::command]
pub fn list_sessions_cmd(
    state: State<'_, AppState>,
    scene_tag: Option<String>,
    query: Option<String>,
    origin: Option<String>,
) -> Result<Vec<SessionItem>, String> {
    let conn = state.db.lock().unwrap();
    list_sessions(&conn, scene_tag.as_deref(), query.as_deref(), origin.as_deref())
}

#[tauri::command]
pub fn toggle_session_pin_cmd(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let pinned = toggle_session_pin(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::session_updated(&app, id);
    Ok(pinned)
}

/// Deletes a conversation with what goes on in it: the reply being written, and the agent at work
/// with its unfinished task.
#[tauri::command]
pub fn delete_session_cmd(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    stop_side_stream(app.clone(), state.clone(), id.clone());
    agent::dismiss_checkpoint(&app, &id)?;
    delete_session(&state.db.lock().unwrap(), &id)?;
    crate::state::sessions_deleted(&app, &[id]);
    Ok(())
}

#[tauri::command]
pub fn rename_session_cmd(app: AppHandle, state: State<'_, AppState>, id: String, title: String) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    rename_session(&conn, &id, &title)?;
    drop(conn);
    let _ = crate::events::session_updated(&app, id);
    Ok(())
}

#[tauri::command]
pub fn truncate_session_messages_cmd(
    state: State<'_, AppState>,
    session_id: String,
    keep_count: usize,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    truncate_session_messages(&conn, &session_id, keep_count)
}

#[tauri::command]
pub fn set_focus_timer(
    app: AppHandle,
    state: State<'_, AppState>,
    minutes: Option<u32>,
    label: Option<String>,
) -> StateSnapshot {
    let (seq, clean_label) = {
        let mut rt = state.runtime.lock().unwrap();
        rt.focus_seq += 1;
        if let Some(mins) = minutes.filter(|&m| m > 0) {
            let mins = mins.min(180);
            let lbl = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("专注")
                .to_string();
            rt.focus_until = Some(Utc::now().timestamp() + (mins as i64) * 60);
            rt.focus_label = Some(lbl.clone());
            (Some((rt.focus_seq, mins)), lbl)
        } else {
            rt.focus_until = None;
            rt.focus_label = None;
            (None, String::new())
        }
    };
    emit_state(&app);

    if let Some((seq, mins)) = seq {
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs((mins as u64) * 60)).await;
            let (should_notify, speak_opts) = {
                let st = app_clone.state::<AppState>();
                let mut rt = st.runtime.lock().unwrap();
                if rt.focus_seq == seq {
                    rt.focus_until = None;
                    rt.focus_label = None;
                    let sound = rt.config.sound_enabled
                        && !rt.stealth_hidden
                        && rt.auto_stealth_reason.is_none()
                        && !rt.game_suppressed;
                    let opts = (rt.config.voice.speak_replies && !rt.config.voice.silent_subtitle && sound)
                        .then(|| crate::win::tts::TtsOptions {
                            voice: rt.config.voice.tts_voice.clone(),
                            model_dir: rt.config.voice.model_dir.clone(),
                            active_tts_id: rt.config.voice.active_tts_id.clone(),
                            kokoro_speaker: rt.config.voice.kokoro_speaker.clone(),
                            speed: rt.config.voice.tts_speed,
                        });
                    (true, opts)
                } else {
                    (false, None)
                }
            };
            if should_notify {
                crate::engine::notify::due(&app_clone, Topic::Reminder, &format!("{clean_label}结束"), "起来活动下", None);
                if let Some(opts) = speak_opts {
                    crate::win::tts::speak_with_options(&format!("{clean_label}结束，起来活动一下。"), opts);
                }
                emit_state(&app_clone);
            }
        });
    }

    state.snapshot()
}

#[tauri::command]
pub fn save_markdown_export(path: String, content: String) -> Result<(), String> {
    let clean = path.trim();
    if clean.is_empty() {
        return Err("导出路径不能为空".into());
    }
    std::fs::write(clean, content).map_err(|e| format!("保存 Markdown 失败：{e}"))
}

#[tauri::command]
pub fn list_memories_cmd(
    state: State<'_, AppState>,
    category: Option<String>,
) -> Result<Vec<MemoryItem>, String> {
    let conn = state.db.lock().unwrap();
    list_memories(&conn, category.as_deref())
}

#[tauri::command]
pub fn upsert_memory_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    input: UpsertMemoryInput,
) -> Result<MemoryItem, String> {
    let saved = upsert_memory(&state.db.lock().unwrap(), input)?;
    let _ = crate::events::life_updated(&app);
    Ok(saved)
}

#[tauri::command]
pub fn delete_memory_cmd(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    delete_memory(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn get_today_usage_cmd(state: State<'_, AppState>) -> Result<UsageSummary, String> {
    let conn = state.db.lock().unwrap();
    get_today_usage(&conn)
}

#[tauri::command]
pub fn ledger_query_statistics(
    state: State<'_, AppState>,
    query: crate::storage::ledger::LedgerQuery,
) -> Result<crate::storage::ledger::Statistics, String> {
    crate::storage::ledger::statistics(&state.db.lock().unwrap(), &query)
}

#[tauri::command]
pub fn ledger_query_heatmap(state: State<'_, AppState>, days: Option<usize>) -> Result<crate::storage::ledger::Heatmap, String> {
    let days = days.unwrap_or(30).clamp(1, 31);
    crate::storage::ledger::heatmap(&state.db.lock().unwrap(), chrono::Utc::now().timestamp(), days)
}

#[tauri::command]
pub fn ledger_weekday_heatmap(
    state: State<'_, AppState>,
    from: i64,
    to: i64,
    source: Option<String>,
) -> Result<crate::storage::ledger::WeekdayHeatmap, String> {
    crate::storage::ledger::weekday_heatmap(&state.db.lock().unwrap(), from, to, source.as_deref())
}

#[tauri::command]
pub fn ledger_session_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
    search: Option<String>,
    source: Option<String>,
) -> Result<Vec<crate::storage::ledger::SessionSummary>, String> {
    crate::storage::ledger::session_summaries(
        &state.db.lock().unwrap(),
        limit.unwrap_or(100),
        search.as_deref(),
        source.as_deref(),
    )
}

#[tauri::command]
pub fn ledger_session_detail(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<crate::storage::ledger::SessionDetail, String> {
    crate::storage::ledger::session_detail(&state.db.lock().unwrap(), &session_id)
}

#[tauri::command]
pub fn get_recent_screen_scans(
    state: State<'_, AppState>,
    limit: Option<u32>,
    since_ts: Option<i64>,
    app_filter: Option<String>,
) -> Result<Vec<crate::storage::activity::ScreenScanSummary>, String> {
    crate::storage::activity::list_recent_summaries(
        &state.db.lock().unwrap(),
        limit.unwrap_or(20),
        since_ts,
        app_filter.as_deref(),
    )
}

/// Tokens of the last two hours, for how soon today's limit is reached at this pace.
#[tauri::command]
pub fn ledger_recent_tokens(state: State<'_, AppState>) -> Result<u64, String> {
    crate::storage::ledger::recent_tokens(&state.db.lock().unwrap(), chrono::Utc::now().timestamp())
}

/// The calls of the last 31 days as CSV.
#[tauri::command]
pub fn ledger_export(state: State<'_, AppState>) -> Result<String, String> {
    crate::storage::ledger::export_csv(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn pricing_list(state: State<'_, AppState>) -> Result<Vec<crate::storage::ledger::Pricing>, String> {
    crate::storage::ledger::list_pricing(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn pricing_builtin() -> Vec<crate::storage::ledger::Pricing> {
    crate::storage::ledger::builtin_pricing()
}

#[tauri::command]
pub fn pricing_upsert(state: State<'_, AppState>, pricing: crate::storage::ledger::Pricing) -> Result<(), String> {
    crate::storage::ledger::upsert_pricing(&state.db.lock().unwrap(), &pricing)
}

#[tauri::command]
pub fn pricing_delete(state: State<'_, AppState>, model: String) -> Result<(), String> {
    crate::storage::ledger::delete_pricing(&state.db.lock().unwrap(), &model)
}

#[tauri::command]
pub fn list_model_profiles(state: State<'_, AppState>) -> Vec<crate::storage::profiles::ProfileView> {
    crate::storage::profiles::list(&state.runtime.lock().unwrap().config)
}

/// Saves the model setup in use under `name`.
#[tauri::command]
pub fn save_model_profile(state: State<'_, AppState>, name: String) -> Result<Vec<crate::storage::profiles::ProfileView>, String> {
    let mut rt = state.runtime.lock().unwrap();
    crate::storage::profiles::save_current(&mut rt.config, &name)?;
    save_config_to_disk(&rt.config)?;
    Ok(crate::storage::profiles::list(&rt.config))
}

/// Puts a saved model setup in use.
#[tauri::command]
pub fn switch_model_profile(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Vec<crate::storage::profiles::ProfileView>, String> {
    let profiles = {
        let mut rt = state.runtime.lock().unwrap();
        crate::storage::profiles::switch(&mut rt.config, &id)?;
        save_config_to_disk(&rt.config)?;
        crate::storage::profiles::list(&rt.config)
    };
    emit_state(&app);
    Ok(profiles)
}

/// The saved setup that answers while the main connection is out; `None` for none.
#[tauri::command]
pub fn set_backup_profile(state: State<'_, AppState>, id: Option<String>) -> Result<Vec<crate::storage::profiles::ProfileView>, String> {
    let mut rt = state.runtime.lock().unwrap();
    rt.config.backup_profile = id.unwrap_or_default();
    save_config_to_disk(&rt.config)?;
    Ok(crate::storage::profiles::list(&rt.config))
}

#[tauri::command]
pub fn delete_model_profile(state: State<'_, AppState>, id: String) -> Result<Vec<crate::storage::profiles::ProfileView>, String> {
    let mut rt = state.runtime.lock().unwrap();
    crate::storage::profiles::delete(&mut rt.config, &id);
    save_config_to_disk(&rt.config)?;
    Ok(crate::storage::profiles::list(&rt.config))
}

#[tauri::command]
pub fn respond_approval(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    approve: bool,
) -> Result<String, String> {
    let proposal = {
        let mut rt = state.runtime.lock().unwrap();
        let current = rt.pending_approval.take();
        if let Some(p) = current {
            if p.id != id {
                rt.pending_approval = Some(p);
                return Err("审批已过期".to_string());
            }
            p
        } else {
            return Err("暂无待审批动作".to_string());
        }
    };
    emit_state(&app);

    if !approve {
        return Ok("已拒绝".to_string());
    }
    let conn = state.db.lock().unwrap();
    let msg = execute_proposal(&app, &conn, &proposal)?;
    show_hook_phrase(&app, msg.clone(), 3);
    Ok(msg)
}

#[tauri::command]
pub fn preview_approval_proposal(app: AppHandle) -> StateSnapshot {
    propose_action(
        &app,
        ActionKind::CopyToClipboard,
        "复制测试命令".to_string(),
        "echo Glimpse-Verified".to_string(),
        8,
    );
    app.state::<AppState>().snapshot()
}

#[tauri::command]
pub fn dispatch_async_deep_task(
    app: AppHandle,
    prompt: String,
    attach_screen: bool,
) -> Result<String, String> {
    spawn_async_deep_task(app, prompt, attach_screen)
}

#[tauri::command]
pub fn submit_negative_feedback(
    state: State<'_, AppState>,
    scene: String,
    source_app: String,
    summary: String,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    record_feedback(&conn, &scene, &source_app, &summary)?;
    Ok(())
}

#[tauri::command]
pub fn get_life_overview(state: State<'_, AppState>) -> Result<crate::storage::life::LifeOverview, String> {
    crate::storage::life::get_life_overview(&state.db.lock().unwrap())
}

#[tauri::command]
pub fn add_life_note(app: AppHandle, state: State<'_, AppState>, content: String) -> Result<crate::storage::life::LifeNote, String> {
    let item = crate::storage::life::add_note(&state.db.lock().unwrap(), &content)?;
    let _ = crate::events::life_updated(&app);
    Ok(item)
}

#[tauri::command]
pub fn toggle_life_note(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Vec<crate::storage::life::LifeNote>, String> {
    let items = crate::storage::life::toggle_note(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

#[tauri::command]
pub fn clear_done_life_notes(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    crate::storage::life::clear_done_notes(&state.db.lock().unwrap())?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_life_note(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::life::delete_note(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn update_life_note(app: AppHandle, state: State<'_, AppState>, id: String, content: String) -> Result<Vec<crate::storage::life::LifeNote>, String> {
    let items = crate::storage::life::update_note(&state.db.lock().unwrap(), &id, &content)?;
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

/// Sets a todo's due date (`YYYY-MM-DD`, optionally followed by ` HH:MM`; empty clears it),
/// priority (0 normal · 1 important · 2 urgent) and list (empty for the default list).
#[tauri::command]
pub fn update_life_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    due: String,
    priority: i64,
    list: String,
) -> Result<Vec<crate::storage::life::LifeNote>, String> {
    if !(0..=2).contains(&priority) {
        return Err(format!("不支持的优先级：{priority}"));
    }
    let (due_date, due_time) = match due.trim() {
        "" => (String::new(), String::new()),
        raw => {
            let (day, time) = crate::engine::assistant::parse_due(raw, chrono::Local::now().date_naive())?;
            (day, time.unwrap_or_default())
        }
    };
    let conn = state.db.lock().unwrap();
    crate::storage::life::update_todo(
        &conn,
        &id,
        &crate::storage::life::TodoFields {
            content: None,
            due_date: Some(due_date),
            due_time: Some(due_time),
            priority: Some(priority),
            list_name: Some(list),
        },
    )?;
    let items = crate::storage::life::list_notes(&conn)?;
    drop(conn);
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

#[tauri::command]
pub fn convert_note_to_reminder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    when: String,
    text: String,
    label: String,
) -> Result<String, String> {
    let conn = state.db.lock().unwrap();
    crate::engine::reminders::add(&conn, &when, &text, None)?;
    crate::storage::life::mark_note_reminder(&conn, &id, &label)?;
    drop(conn);
    let _ = crate::events::life_updated(&app);
    Ok(label)
}

#[tauri::command]
pub fn add_habit(app: AppHandle, state: State<'_, AppState>, title: String) -> Result<crate::storage::life::HabitItem, String> {
    let item = crate::storage::life::add_habit(&state.db.lock().unwrap(), &title)?;
    let _ = crate::events::life_updated(&app);
    Ok(item)
}

#[tauri::command]
pub fn toggle_habit(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Vec<crate::storage::life::HabitItem>, String> {
    let items = crate::storage::life::toggle_habit(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

#[tauri::command]
pub fn delete_habit(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::life::delete_habit(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn update_habit(app: AppHandle, state: State<'_, AppState>, id: String, title: String) -> Result<Vec<crate::storage::life::HabitItem>, String> {
    let items = crate::storage::life::update_habit(&state.db.lock().unwrap(), &id, &title)?;
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

#[tauri::command]
pub fn add_countdown(
    app: AppHandle,
    state: State<'_, AppState>,
    title: String,
    target_date: String,
) -> Result<crate::storage::life::CountdownItem, String> {
    let item = crate::storage::life::add_countdown(&state.db.lock().unwrap(), &title, &target_date)?;
    let _ = crate::events::life_updated(&app);
    Ok(item)
}

#[tauri::command]
pub fn delete_countdown(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::life::delete_countdown(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn update_countdown(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    title: String,
    target_date: String,
) -> Result<Vec<crate::storage::life::CountdownItem>, String> {
    let items = crate::storage::life::update_countdown(&state.db.lock().unwrap(), &id, &title, &target_date)?;
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

#[tauri::command]
pub fn roll_countdown_next_month(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<crate::storage::life::CountdownItem>, String> {
    let items = crate::storage::life::roll_countdown_next_month(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(items)
}

#[tauri::command]
pub fn dismiss_auto_care(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::life::dismiss_auto_care(&state.db.lock().unwrap(), &id)?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

pub async fn generate_evening_summary_inner(
    app: &AppHandle,
    state: &AppState,
) -> Result<crate::storage::life::EveningSummary, String> {
    let (ov, pending_reminders, today_titles, tomorrow) = {
        let conn = state.db.lock().unwrap();
        let ov = crate::storage::life::get_life_overview(&conn)?;
        let today = chrono::Local::now().date_naive();
        let tomorrow = crate::engine::assistant::agenda(&conn, today + chrono::Duration::days(1), 1, today, false)?;
        let reminders = crate::engine::reminders::pending(&conn).unwrap_or_default();
        let start_of_day = chrono::Local::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|dt| dt.and_local_timezone(chrono::Local).single())
            .map(|dt| dt.timestamp())
            .unwrap_or(0);
        let sessions = list_sessions(&conn, None, None, Some(ORIGIN_USER)).unwrap_or_default();
        let titles: Vec<String> = sessions
            .into_iter()
            .filter(|s| s.updated_at >= start_of_day)
            .take(5)
            .map(|s| s.title)
            .collect();
        (ov, reminders.len(), titles, tomorrow)
    };

    let done_habits: Vec<String> = ov
        .habits
        .iter()
        .filter(|h| h.done_today)
        .map(|h| h.title.clone())
        .collect();
    let open_notes = ov.notes.iter().filter(|n| !n.done).count();

    let mut fallback_highlights = Vec::new();
    if !done_habits.is_empty() {
        fallback_highlights.push(format!("今日已打卡：{}", done_habits.join("、")));
    } else if !ov.habits.is_empty() {
        fallback_highlights.push("今日习惯还未打卡，睡前挑一件轻松的完成吧".to_string());
    }
    if !ov.auto_care.is_empty() {
        fallback_highlights.push(format!("后台替你留心了 {} 件事", ov.auto_care.len()));
    } else if !today_titles.is_empty() {
        fallback_highlights.push(format!("今天主要聊了：{}", today_titles.join("、")));
    }
    if pending_reminders > 0 {
        fallback_highlights.push(format!("还有 {pending_reminders} 条待办提醒在排队"));
    }

    let fallback_line = if !done_habits.is_empty() {
        format!("今天完成了 {} 项习惯，还有 {open_notes} 条随手记留着慢慢看。", done_habits.len())
    } else {
        format!("今天先收个尾吧，还有 {open_notes} 条随手记记在清单里，明天接着来。")
    };

    let (line, highlights) = match resolve_model_and_key(&state) {
        Ok((cfg, _, api_key)) => {
            let model = cfg.light_model.clone();
            let material = format!(
                "已打卡习惯：{}\n未完成随手记：{open_notes} 条\n今日对话主题：{}\n替你留心：{} 项\n待办提醒：{pending_reminders} 条\n明天的安排：\n{tomorrow}",
                if done_habits.is_empty() { "无".into() } else { done_habits.join("、") },
                if today_titles.is_empty() { "无".into() } else { today_titles.join("、") },
                ov.auto_care.len()
            );
            let sys = "你是 Glimpse，用一句温暖、平实的话做今日收尾（第一行 `LINE:<30字以内的一句话>`），再附 2 条极简事实要点（每行 `- <25字以内>`）；明天有安排时，其中一条写明天最早的一件和时间。不要客套和说教。";
            let msg = ChatMessageInput { role: "user".into(), content: material, image: None };
            match stream_completion_thinking(
                &state.http_client,
                cfg.provider,
                &cfg.base_url,
                &api_key,
                &model,
                sys,
                &[msg],
                None,
                |_| {},
            )
            .await
            {
                Ok((reply, usage)) => {
                    let _ = record_usage(&state.db.lock().unwrap(), &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::UPKEEP, session_id: None });
                    let parsed_line = reply
                        .lines()
                        .find_map(|l| l.trim().strip_prefix("LINE:").or_else(|| l.trim().strip_prefix("LINE：")))
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| fallback_line.clone());
                    let parsed_hl: Vec<String> = reply
                        .lines()
                        .filter_map(|l| l.trim().strip_prefix("- ").or_else(|| l.trim().strip_prefix("· ")))
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .take(3)
                        .collect();
                    (
                        parsed_line,
                        if parsed_hl.is_empty() { fallback_highlights } else { parsed_hl },
                    )
                }
                Err(_) => (fallback_line, fallback_highlights),
            }
        }
        Err(_) => (fallback_line, fallback_highlights),
    };

    let summary = crate::storage::life::save_evening_summary(&state.db.lock().unwrap(), &line, highlights)?;
    let _ = crate::events::life_updated(&app);
    Ok(summary)
}

#[tauri::command]
pub async fn generate_evening_summary(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::storage::life::EveningSummary, String> {
    generate_evening_summary_inner(&app, &state).await
}

#[tauri::command]
pub fn get_voice_status(state: State<'_, AppState>) -> crate::engine::voice::VoiceStatusView {
    crate::engine::voice::build_status_view(&state)
}

#[tauri::command]
pub fn save_voice_config(
    app: AppHandle,
    state: State<'_, AppState>,
    mut voice: crate::storage::config::VoiceConfig,
) -> Result<crate::engine::voice::VoiceStatusView, String> {
    voice.ptt_hotkey = crate::canonical_shortcut(&voice.ptt_hotkey);
    voice.hotkey_rewrite = crate::canonical_shortcut(&voice.hotkey_rewrite);
    voice.hotkey_duplex = crate::canonical_shortcut(&voice.hotkey_duplex);
    voice.hotkey_transcript = crate::canonical_shortcut(&voice.hotkey_transcript);
    let (old_voice, shortcuts_changed, needs_mic_sync, anchor_changed, docked, tts_changed, should_preload_tts) = {
        let mut rt = state.runtime.lock().unwrap();
        let prev = rt.config.voice.clone();
        let mic_changed = prev.wake_enabled != voice.wake_enabled
            || prev.wake_phrases != voice.wake_phrases
            || prev.sensitivity != voice.sensitivity
            || prev.active_kws_id != voice.active_kws_id
            || prev.active_asr_id != voice.active_asr_id
            || prev.model_dir != voice.model_dir
            || prev.mic_device != voice.mic_device;
        let hk_changed = prev.ptt_enabled != voice.ptt_enabled
            || prev.ptt_hotkey != voice.ptt_hotkey
            || prev.hotkey_rewrite != voice.hotkey_rewrite
            || prev.hotkey_duplex != voice.hotkey_duplex
            || prev.hotkey_transcript != voice.hotkey_transcript;
        let anchor_diff = prev.orb_anchor != voice.orb_anchor;
        let tts_diff = prev.tts_voice != voice.tts_voice || prev.active_tts_id != voice.active_tts_id;
        let preload_tts = voice.speak_replies
            && !voice.silent_subtitle
            && !voice.model_dir.trim().is_empty()
            && (voice.tts_voice.eq_ignore_ascii_case("local") || prev.active_tts_id != voice.active_tts_id);
        rt.config.voice = voice.clone();
        save_config_to_disk(&rt.config)?;
        (prev, hk_changed, mic_changed, anchor_diff, rt.docked, tts_diff, preload_tts)
    };
    if tts_changed {
        crate::win::tts::reset_cloud_cooldown();
    }
    if should_preload_tts {
        crate::win::tts::preload_local(&voice.model_dir, &voice.active_tts_id);
    }
    if shortcuts_changed {
        if let Err(err) = crate::register_all_shortcuts_checked(&app) {
            {
                let mut rt = state.runtime.lock().unwrap();
                rt.config.voice = old_voice;
                let _ = save_config_to_disk(&rt.config);
            }
            crate::register_all_shortcuts(&app);
            return Err(err);
        }
    }
    if anchor_changed {
        crate::win::overlay::set_orb_anchor_mode(&voice.orb_anchor);
        if let Some(capsule) = app.get_webview_window("capsule") {
            crate::win::overlay::position_capsule_bottom_left(&capsule, docked);
        }
        if let Some(panel) = app.get_webview_window("panel") {
            crate::win::overlay::position_panel_above_capsule(&panel);
        }
        crate::state::emit_state(&app);
    }
    if needs_mic_sync {
        crate::engine::voice_live::sync(&app);
    }
    crate::state::emit_state(&app);
    Ok(crate::engine::voice::build_status_view(&state))
}

#[tauri::command]
pub async fn download_voice_model(
    app: AppHandle,
    model_id: String,
) -> Result<crate::engine::voice::VoiceStatusView, String> {
    crate::engine::voice::download_model(app, model_id).await
}

#[tauri::command]
pub fn uninstall_voice_model(
    app: AppHandle,
    state: State<'_, AppState>,
    model_id: String,
) -> Result<crate::engine::voice::VoiceStatusView, String> {
    let _ = crate::engine::voice::uninstall_model(&state, &model_id)?;
    crate::engine::voice_live::sync(&app);
    Ok(crate::engine::voice::build_status_view(&state))
}

#[tauri::command]
pub fn migrate_voice_models(
    app: AppHandle,
    state: State<'_, AppState>,
    target_dir: String,
) -> Result<crate::engine::voice::VoiceStatusView, String> {
    let _ = crate::engine::voice::migrate_models(&state, &target_dir)?;
    crate::engine::voice_live::sync(&app);
    Ok(crate::engine::voice::build_status_view(&state))
}

#[tauri::command]
pub fn open_voice_model_dir(state: State<'_, AppState>) -> Result<(), String> {
    crate::engine::voice::open_model_dir(&state)
}

/// Starts listening: `assistant` asks Glimpse, `dictation` types into the composer. Pressing
/// again while listening sends what was said.
#[tauri::command]
pub fn voice_start(app: AppHandle, target: crate::engine::voice_live::Target) {
    crate::engine::voice_live::start(&app, target);
}

/// Stops listening now and transcribes what was said.
#[tauri::command]
pub fn voice_finish(app: AppHandle) {
    crate::engine::voice_live::finish(&app);
}

#[tauri::command]
pub fn voice_cancel(app: AppHandle) {
    crate::engine::voice_live::cancel(&app);
}

/// Reads a reply aloud when the request came by voice and reading is on.
#[tauri::command]
pub fn voice_speak(state: State<'_, AppState>, text: String) {
    let opts = {
        let rt = state.runtime.lock().unwrap();
        if !rt.config.voice.speak_replies || rt.config.voice.silent_subtitle {
            return;
        }
        crate::win::tts::TtsOptions {
            voice: rt.config.voice.tts_voice.clone(),
            model_dir: rt.config.voice.model_dir.clone(),
            active_tts_id: rt.config.voice.active_tts_id.clone(),
            kokoro_speaker: rt.config.voice.kokoro_speaker.clone(),
            speed: rt.config.voice.tts_speed,
        }
    };
    crate::win::tts::speak_with_options(&text, opts);
}

/// Tests the currently configured TTS voice immediately, bypassing cooldown and silent-subtitle guard.
#[tauri::command]
pub fn voice_preview_tts(state: State<'_, AppState>, text: String) {
    crate::win::tts::reset_cloud_cooldown();
    let opts = {
        let rt = state.runtime.lock().unwrap();
        crate::win::tts::TtsOptions {
            voice: rt.config.voice.tts_voice.clone(),
            model_dir: rt.config.voice.model_dir.clone(),
            active_tts_id: rt.config.voice.active_tts_id.clone(),
            kokoro_speaker: rt.config.voice.kokoro_speaker.clone(),
            speed: rt.config.voice.tts_speed,
        }
    };
    crate::win::tts::speak_with_options(&text, opts);
}

#[tauri::command]
pub fn voice_is_speaking() -> bool {
    crate::win::tts::is_speaking()
}

#[tauri::command]
pub fn voice_stop_speaking() {
    crate::engine::voice_live::interrupt_reply();
}

#[tauri::command]
pub fn voice_end_visual(app: AppHandle) {
    crate::engine::voice_live::clear_chatting_visual(&app);
}

#[tauri::command]
pub fn list_mic_devices() -> Vec<String> {
    crate::win::audio_tools::list_mic_devices()
}

#[tauri::command]
pub async fn calibrate_microphone(
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> Result<crate::win::audio_tools::MicCalibrationResult, String> {
    let dev = device_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| state.runtime.lock().unwrap().config.voice.mic_device.clone());
    tokio::task::spawn_blocking(move || crate::win::audio_tools::calibrate_microphone(&dev))
        .await
        .map_err(|e| format!("声学自检任务异常：{e}"))?
}

#[tauri::command]
pub fn voice_retranscribe(app: AppHandle) -> Result<(), String> {
    crate::engine::voice_live::retranscribe_last(&app)
}

#[tauri::command]
pub fn set_voice_duplex(app: AppHandle, active: bool) -> bool {
    crate::engine::voice_live::set_duplex_mode(&app, active)
}

#[tauri::command]
pub fn voice_continue_duplex(app: AppHandle) {
    crate::engine::voice_live::continue_duplex(&app);
}

#[tauri::command]
pub fn start_live_transcript(app: AppHandle, source: String) -> Result<String, String> {
    crate::engine::live_transcript::start(&app, source)
}

#[tauri::command]
pub fn stop_live_transcript(app: AppHandle) {
    crate::engine::live_transcript::stop(&app);
}

#[tauri::command]
pub fn read_clipboard_text() -> Option<String> {
    crate::win::audio_tools::read_clipboard_text()
}

#[tauri::command]
pub fn set_orb_anchor(
    app: AppHandle,
    state: State<'_, AppState>,
    anchor: String,
) -> Result<String, String> {
    let normalized = crate::win::overlay::normalize_orb_anchor(&anchor).to_string();
    let docked = {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.voice.orb_anchor = normalized.clone();
        save_config_to_disk(&rt.config)?;
        rt.docked
    };
    crate::win::overlay::set_orb_anchor_mode(&normalized);
    if let Some(capsule) = app.get_webview_window("capsule") {
        crate::win::overlay::position_capsule_bottom_left(&capsule, docked);
    }
    if let Some(panel) = app.get_webview_window("panel") {
        crate::win::overlay::position_panel_above_capsule(&panel);
    }
    crate::state::emit_state(&app);
    Ok(normalized)
}

#[tauri::command]
pub fn move_capsule_free(
    app: AppHandle,
    x: i32,
    y: i32,
    grab_x: Option<i32>,
    grab_y: Option<i32>,
) {
    if let Some(capsule) = app.get_webview_window("capsule") {
        if let (Some(gx), Some(gy)) = (grab_x, grab_y) {
            crate::win::overlay::move_capsule_to_cursor(&capsule, gx, gy);
        } else {
            crate::win::overlay::move_capsule_free_to(&capsule, x, y);
        }
    }
}

#[tauri::command]
pub fn snap_capsule_corner(
    app: AppHandle,
    state: State<'_, AppState>,
    x: i32,
    y: i32,
) -> Result<String, String> {
    let (sx, sy) = crate::win::overlay::current_cursor_pos().unwrap_or((x, y));
    let (edge, pos) = crate::win::overlay::nearest_edge_for_point(sx, sy);
    let normalized = edge.to_string();
    let docked = {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.voice.orb_anchor = normalized.clone();
        rt.config.voice.orb_edge_pos = Some(pos);
        save_config_to_disk(&rt.config)?;
        rt.docked
    };
    crate::win::overlay::set_orb_anchor_mode(&normalized);
    crate::win::overlay::set_orb_edge_pos(Some(pos));
    if let Some(capsule) = app.get_webview_window("capsule") {
        crate::win::overlay::position_capsule_bottom_left(&capsule, docked);
    }
    if let Some(panel) = app.get_webview_window("panel") {
        crate::win::overlay::position_panel_above_capsule(&panel);
    }
    crate::state::emit_state(&app);
    Ok(normalized)
}

/// Switches the active 4-mode interaction routing (`fast` / `deep` / `voice` / `control`)
/// and keeps legacy `agent_enabled` plus both windows synchronized.
/// Async so the Skydive window is built off the main thread, see `open_workspace`.
#[tauri::command]
pub async fn set_interaction_mode(app: AppHandle, mode: crate::storage::config::InteractionMode) -> Result<StateSnapshot, String> {
    switch_interaction_mode(app, mode)
}

/// Not for the main thread: it may build a window.
pub fn switch_interaction_mode(app: AppHandle, mode: crate::storage::config::InteractionMode) -> Result<StateSnapshot, String> {
    let state = app.state::<AppState>();
    let prev_mode = {
        let mut rt = state.runtime.lock().unwrap();
        let prev = rt.config.interaction_mode;
        rt.config.interaction_mode = mode;
        rt.agent_enabled = mode.is_deep();
        save_config_to_disk(&rt.config)?;
        prev
    };
    if mode == crate::storage::config::InteractionMode::Control {
        // Treat Skydive as an independent surface: pause Glimpse's own voice session on entry.
        if prev_mode != crate::storage::config::InteractionMode::Control {
            crate::engine::voice_live::cancel(&app);
            if crate::engine::voice_live::is_duplex_active() {
                crate::engine::voice_live::set_duplex_mode(&app, false);
            }
            crate::engine::computer_use::set_voice_listening_flag(&app, false);
        }
        crate::win::skydive_bar::show_bar(&app)?;
    } else {
        if prev_mode == crate::storage::config::InteractionMode::Control {
            crate::engine::computer_use::abort_run(&app);
            if crate::engine::voice_live::is_duplex_active()
                && mode != crate::storage::config::InteractionMode::Voice
            {
                crate::engine::voice_live::set_duplex_mode(&app, false);
                crate::engine::computer_use::set_voice_listening_flag(&app, false);
            }
        }
        crate::win::skydive_bar::hide_bar(&app);
    }
    let _ = app.emit("glimpse://interaction-mode", mode);
    crate::state::emit_state(&app);
    Ok(state.snapshot())
}

#[tauri::command]
pub fn get_use_api_config(state: State<'_, AppState>) -> crate::storage::config::UseApiConfigView {
    state.runtime.lock().unwrap().config.use_api.to_view()
}

#[tauri::command]
pub fn save_use_api_config(
    app: AppHandle,
    state: State<'_, AppState>,
    input: crate::storage::config::SaveUseApiInput,
) -> Result<crate::storage::config::UseApiConfigView, String> {
    let view = {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.use_api.apply_input(input)?;
        save_config_to_disk(&rt.config)?;
        rt.config.use_api.to_view()
    };
    crate::state::emit_state(&app);
    Ok(view)
}

/// Lightweight connectivity probe for the isolated `UseAPI` channel (cloud or local).
#[tauri::command]
pub async fn test_use_api_connection(state: State<'_, AppState>) -> Result<String, String> {
    use crate::storage::config::UseApiBackend;
    let (cfg, key) = crate::engine::computer_use::model_channel(&state.runtime.lock().unwrap().config)?;
    let client = crate::engine::agent_tools::proxied_client(std::time::Duration::from_secs(12));
    let (base, model, api_key) = match cfg.backend {
        UseApiBackend::Local => (cfg.local_base_url, cfg.local_model, None),
        UseApiBackend::Cloud => (cfg.cloud_base_url, cfg.cloud_model, Some(key.ok_or("还没有填 API Key")?)),
    };
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("还没有填地址".to_string());
    }
    let models_url = if base.ends_with("/models") { base.to_string() } else { format!("{base}/models") };
    let started = std::time::Instant::now();
    let mut req = client.get(&models_url);
    if let Some(key) = api_key {
        req = match cfg.cloud_provider {
            crate::storage::config::ProviderKind::Claude => req.header("x-api-key", key),
            crate::storage::config::ProviderKind::Gemini => req.header("x-goog-api-key", key),
            crate::storage::config::ProviderKind::OpenAiCompatible => req.bearer_auth(key),
        };
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("连不上 {models_url}：{e}"))?;
    let status = resp.status();
    let ms = started.elapsed().as_millis();
    if status.is_success() || status.as_u16() == 404 {
        let label = match cfg.backend {
            UseApiBackend::Local => "本机服务",
            UseApiBackend::Cloud => "云端接口",
        };
        let model_note = if model.trim().is_empty() { String::new() } else { format!(" · 模型 {}", model.trim()) };
        Ok(format!("{label}连上了（HTTP {} · {ms}ms{model_note}）", status.as_u16()))
    } else {
        Err(format!("接口返回了 HTTP {}", status.as_u16()))
    }
}

#[tauri::command]
pub fn voice_rewrite_apply(text: String) -> Result<(), String> {
    crate::win::audio_tools::paste_text_into_active_window(&text)
}

#[tauri::command]
pub fn pause_computer_use_task(app: AppHandle, reason: Option<String>) {
    crate::engine::computer_use::pause_run(&app, reason.as_deref());
}

#[tauri::command]
pub fn resume_computer_use_task(app: AppHandle) {
    crate::engine::computer_use::resume_run(&app);
}

#[tauri::command]
pub fn abort_computer_use_task(app: AppHandle) {
    crate::engine::computer_use::abort_run(&app);
}

#[tauri::command]
pub fn respond_computer_use_approval(app: AppHandle, approved: bool, touched: bool) -> Result<(), String> {
    crate::engine::computer_use::respond_approval(&app, approved, touched)
}

/// The page of the Skydive bar holds the WebRTC connection of a live session; these are its side of it.
#[tauri::command]
pub fn live_peer_wanted() -> Option<u64> {
    crate::engine::computer_use::transport::peer_wanted()
}

#[tauri::command]
pub async fn live_peer_answer(id: u64, offer: String) -> Result<String, String> {
    crate::engine::computer_use::transport::peer_answer(id, offer).await
}

#[tauri::command]
pub fn live_peer_up(id: u64, room: usize, error: Option<String>) {
    crate::engine::computer_use::transport::peer_up(id, error.map_or(Ok(room), Err));
}

#[tauri::command]
pub fn live_peer_heard(id: u64, text: String) {
    crate::engine::computer_use::transport::peer_heard(id, text);
}

#[tauri::command]
pub fn live_peer_down(id: u64) {
    crate::engine::computer_use::transport::peer_down(id);
}

#[tauri::command]
pub fn get_computer_use_status() -> crate::engine::computer_use::ControlRunSnapshot {
    crate::engine::computer_use::current_snapshot()
}

#[tauri::command]
pub fn list_annotations(app: AppHandle) -> crate::win::annotate::Scene {
    crate::win::annotate::scene(&app)
}

#[tauri::command]
pub fn start_computer_use_task_with_tier(
    app: AppHandle,
    goal: String,
    safety_tier: Option<crate::storage::config::ControlSafetyTier>,
) -> Result<crate::engine::computer_use::ControlRunSnapshot, String> {
    crate::engine::computer_use::start_task_with_tier(app, goal, safety_tier)
}

/// Opens the bar, which has to be made off the main thread.
#[tauri::command]
pub async fn start_recording(app: AppHandle) -> Result<(), String> {
    crate::engine::computer_use::lesson::start(&app)
}

#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> Result<crate::engine::computer_use::lesson::LessonView, String> {
    crate::engine::computer_use::lesson::stop(&app)
}

#[tauri::command]
pub fn recording_state() -> crate::engine::computer_use::lesson::RecordingView {
    crate::engine::computer_use::lesson::view()
}

#[tauri::command]
pub fn list_lessons(state: State<'_, AppState>) -> Result<Vec<crate::engine::computer_use::lesson::LessonView>, String> {
    let all = crate::storage::lessons::list(&state.db.lock().unwrap())?;
    Ok(all.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn save_lesson(state: State<'_, AppState>, id: String, name: String, steps: Vec<crate::storage::lessons::LessonStep>) -> Result<(), String> {
    crate::storage::lessons::change(&state.db.lock().unwrap(), &id, &name, &steps)
}

#[tauri::command]
pub fn delete_lesson(state: State<'_, AppState>, id: String) -> Result<(), String> {
    crate::storage::lessons::delete(&state.db.lock().unwrap(), &id)
}

/// Does a recording again, with the bar there to show and stop it.
#[tauri::command]
pub async fn run_lesson(app: AppHandle, name: String) -> Result<(), String> {
    if crate::engine::computer_use::is_busy() {
        return Err("等手上的操作做完再来".into());
    }
    crate::win::skydive_bar::show_bar(&app)?;
    // A question left open would take the name for its answer.
    crate::engine::computer_use::abort_run(&app);
    crate::engine::computer_use::start_task_with_tier(app, name, None).map(|_| ())
}

#[tauri::command]
pub fn set_control_safety_tier(
    app: AppHandle,
    state: State<'_, AppState>,
    safety_tier: crate::storage::config::ControlSafetyTier,
) -> Result<(), String> {
    crate::engine::computer_use::set_safety_tier_live(&app, safety_tier)?;
    {
        let mut rt = state.runtime.lock().unwrap();
        rt.config.use_api.safety_tier = safety_tier;
        save_config_to_disk(&rt.config)?;
    }
    crate::state::emit_state(&app);
    Ok(())
}

#[tauri::command]
pub fn toggle_control_voice(app: AppHandle, active: Option<bool>) -> Result<bool, String> {
    let next = active.unwrap_or_else(|| !crate::engine::voice_live::is_duplex_active());
    let live = crate::engine::voice_live::set_duplex_mode(&app, next);
    crate::engine::computer_use::set_voice_listening_flag(&app, live);
    Ok(live)
}

#[tauri::command]
pub fn resize_skydive_bar(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    crate::win::skydive_bar::resize_bar(&app, width, height)
}

#[tauri::command]
pub fn close_skydive_mode(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    crate::engine::computer_use::abort_run(&app);
    if crate::engine::computer_use::lesson::is_recording() {
        let _ = crate::engine::computer_use::lesson::stop(&app);
    }
    if crate::engine::voice_live::is_duplex_active() {
        crate::engine::voice_live::set_duplex_mode(&app, false);
    }
    crate::engine::computer_use::set_voice_listening_flag(&app, false);
    crate::win::skydive_bar::hide_bar(&app);
    {
        let mut rt = state.runtime.lock().unwrap();
        if rt.config.interaction_mode == crate::storage::config::InteractionMode::Control {
            rt.config.interaction_mode = crate::storage::config::InteractionMode::Fast;
            rt.agent_enabled = false;
            save_config_to_disk(&rt.config)?;
        }
    }
    let _ = app.emit(
        "glimpse://interaction-mode",
        crate::storage::config::InteractionMode::Fast,
    );
    crate::state::emit_state(&app);
    Ok(())
}

#[tauri::command]
pub fn list_control_audit_logs(
    state: State<'_, AppState>,
    run_id: Option<String>,
    session_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<crate::engine::computer_use::audit::ControlAuditEntry>, String> {
    let conn = state.db.lock().unwrap();
    crate::engine::computer_use::audit::list_entries(
        &conn,
        run_id.as_deref(),
        session_id.as_deref(),
        limit.unwrap_or(40),
    )
}

// ---------------------------------------------------------------------------
// 3.13.3 Bidirectional Sync Connectors & Tri-State Domain Permissions
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_sync_accounts(
    state: State<'_, AppState>,
) -> Result<Vec<crate::storage::sync_accounts::SyncAccountView>, String> {
    let conn = state.db.lock().unwrap();
    crate::storage::sync_accounts::list_account_views(&conn)
}

#[tauri::command]
pub fn one_click_sign_ins() -> Vec<crate::storage::sync_accounts::SyncProvider> {
    crate::engine::sync_connectors::oauth::one_click_providers()
}

#[tauri::command]
pub fn cancel_oauth_connect() {
    crate::engine::sync_connectors::oauth::cancel_sign_in();
}

#[tauri::command]
pub async fn start_oauth_connect(
    app: AppHandle,
    provider: String,
    client_id: Option<String>,
    client_secret: Option<String>,
    label: Option<String>,
) -> Result<crate::storage::sync_accounts::SyncAccountView, String> {
    let prov = crate::storage::sync_accounts::SyncProvider::from_str(&provider)
        .ok_or_else(|| format!("不支持的同步提供方：{provider}"))?;
    crate::engine::sync_connectors::oauth::connect_oauth_pkce(
        &app,
        prov,
        client_id,
        client_secret,
        label,
    )
    .await
}

#[tauri::command]
pub async fn connect_icloud_account(
    app: AppHandle,
    apple_id: String,
    app_password: String,
    caldav_url: Option<String>,
    label: Option<String>,
) -> Result<crate::storage::sync_accounts::SyncAccountView, String> {
    crate::engine::sync_connectors::connect_icloud(&app, apple_id, app_password, caldav_url, label)
        .await
}

#[tauri::command]
pub fn disconnect_sync_account(app: AppHandle, account_id: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    {
        let conn = st.db.lock().unwrap();
        crate::storage::sync_accounts::delete_account(&conn, &account_id)?;
    }
    let _ = crate::events::calendar_updated(&app);
    let _ = crate::events::life_updated(&app);
    Ok(())
}

#[tauri::command]
pub async fn update_sync_selections(
    app: AppHandle,
    account_id: String,
    calendar_ids: Vec<String>,
    task_list_ids: Vec<String>,
) -> Result<crate::storage::sync_accounts::SyncAccountView, String> {
    {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        crate::storage::sync_accounts::update_selections(
            &conn,
            &account_id,
            &calendar_ids,
            &task_list_ids,
        )?;
    }
    crate::engine::sync_connectors::sync_account(&app, &account_id).await
}

#[tauri::command]
pub fn get_default_sync_targets(state: State<'_, AppState>) -> (String, String) {
    let rt = state.runtime.lock().unwrap();
    (
        rt.config.default_calendar_source.clone(),
        rt.config.default_todo_source.clone(),
    )
}

#[tauri::command]
pub fn set_default_sync_targets(
    state: State<'_, AppState>,
    calendar_source: String,
    todo_source: String,
) -> Result<(String, String), String> {
    let (cal, todo) =
        crate::storage::config::set_default_sync_targets(&calendar_source, &todo_source)?;
    let mut rt = state.runtime.lock().unwrap();
    rt.config.default_calendar_source = cal.clone();
    rt.config.default_todo_source = todo.clone();
    Ok((cal, todo))
}

#[tauri::command]
pub async fn sync_external_account(
    app: AppHandle,
    account_id: String,
) -> Result<crate::storage::sync_accounts::SyncAccountView, String> {
    crate::engine::sync_connectors::sync_account(&app, &account_id).await
}

#[tauri::command]
pub async fn sync_all_external_accounts(
    app: AppHandle,
) -> Vec<crate::storage::sync_accounts::SyncAccountView> {
    crate::engine::sync_connectors::sync_all_accounts(&app).await
}

#[tauri::command]
pub fn list_synced_tasks(
    state: State<'_, AppState>,
) -> Result<Vec<crate::storage::sync_accounts::SyncedItem>, String> {
    let conn = state.db.lock().unwrap();
    crate::storage::sync_accounts::list_cached_items(&conn, Some("task"), None)
}

#[tauri::command]
pub fn get_domain_permissions(
    state: State<'_, AppState>,
) -> crate::storage::config::DomainPermissionsMatrix {
    state.runtime.lock().unwrap().config.domain_permissions.clone()
}

#[tauri::command]
pub fn save_domain_permissions(
    state: State<'_, AppState>,
    matrix: crate::storage::config::DomainPermissionsMatrix,
) -> Result<crate::storage::config::DomainPermissionsMatrix, String> {
    let saved = crate::storage::config::save_domain_permissions(matrix)?;
    state.runtime.lock().unwrap().config.domain_permissions = saved.clone();
    Ok(saved)
}

#[tauri::command]
pub fn set_mcp_server_crud_rules(
    app: AppHandle,
    server: String,
    category: crate::storage::config::CrudAction,
    rule: crate::engine::connectors::Rule,
) -> Result<usize, String> {
    let changed = crate::engine::connectors::set_server_crud_rules(&app, &server, category, rule)?;
    let _ = app.emit("glimpse://mcp-changed", ());
    Ok(changed)
}

// ---------------------------------------------------------------------------
// 3.14.0 Global Mouse Selection Toolbar (Translate / Explain)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_selection_menu_config(
    state: State<'_, AppState>,
) -> crate::storage::config::SelectionMenuConfig {
    state.runtime.lock().unwrap().config.selection_menu.clone()
}

#[tauri::command]
pub fn save_selection_menu_config(
    state: State<'_, AppState>,
    config: crate::storage::config::SelectionMenuConfig,
) -> Result<crate::storage::config::SelectionMenuConfig, String> {
    let mut rt = state.runtime.lock().unwrap();
    rt.config.selection_menu = config.clone();
    save_config_to_disk(&rt.config)?;
    Ok(config)
}

#[tauri::command]
pub fn get_notify_config(state: State<'_, AppState>) -> crate::storage::config::NotifyConfig {
    state.runtime.lock().unwrap().config.notify.clone()
}

#[tauri::command]
pub fn save_notify_config(
    state: State<'_, AppState>,
    config: crate::storage::config::NotifyConfig,
) -> Result<crate::storage::config::NotifyConfig, String> {
    let mut rt = state.runtime.lock().unwrap();
    rt.config.notify = config.clone();
    save_config_to_disk(&rt.config)?;
    Ok(config)
}

#[tauri::command]
pub fn get_bots_talk(state: State<'_, AppState>) -> crate::storage::config::BotsTalkConfig {
    state.runtime.lock().unwrap().config.bots_talk.clone()
}

#[tauri::command]
pub fn save_bots_talk(
    state: State<'_, AppState>,
    mut config: crate::storage::config::BotsTalkConfig,
) -> Result<crate::storage::config::BotsTalkConfig, String> {
    config.every_minutes = config.every_minutes.clamp(15, 1440);
    config.per_day = config.per_day.clamp(1, 50);
    let mut rt = state.runtime.lock().unwrap();
    rt.config.bots_talk = config.clone();
    save_config_to_disk(&rt.config)?;
    Ok(config)
}

/// Why Windows would not show a notification of Glimpse, if it would not.
#[tauri::command]
pub async fn notifications_blocked() -> Option<String> {
    crate::win::toast::blocked()
}

#[tauri::command]
pub async fn try_notification(app: AppHandle) -> Result<(), String> {
    crate::engine::notify::try_out(&app)
}

#[tauri::command]
pub async fn open_notification_settings() -> Result<(), String> {
    crate::win::toast::open_settings()
}

#[tauri::command]
pub async fn test_selection_translate_engines(
) -> crate::engine::translate::TranslateEngineCheck {
    crate::engine::translate::test_translate_engines().await
}

#[tauri::command]
pub fn selection_latest_payload() -> Option<crate::win::selection_menu::SelectionPopupPayload> {
    crate::win::selection_menu::latest_payload()
}

#[tauri::command]
pub async fn selection_translate(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    target_lang: Option<String>,
    priority: Option<crate::storage::config::SelectionTranslatePriority>,
) -> Result<crate::engine::translate::TranslateResult, String> {
    let (def_lang, def_prio) = {
        let rt = state.runtime.lock().unwrap();
        (
            rt.config.selection_menu.default_target_lang.clone(),
            rt.config.selection_menu.engine_priority,
        )
    };
    let tl = target_lang.unwrap_or(def_lang);
    let prio = priority.unwrap_or(def_prio);
    let translated = crate::engine::translate::translate_text(&text, &tl, prio).await;
    match translated {
        Err(why) if prio == crate::storage::config::SelectionTranslatePriority::Stable && !text.trim().is_empty() => {
            crate::engine::translate::translate_light(&app, &text, &tl).await.map_err(|e| format!("{why}；轻量档模型也没译出来：{e}"))
        }
        other => other,
    }
}

#[tauri::command]
pub async fn selection_ai_stream(
    app: AppHandle,
    request_id: String,
    mode: String,
    text: String,
    target_lang: Option<String>,
) -> Result<(), String> {
    crate::engine::translate::run_selection_light_ai(&app, request_id, &mode, text, target_lang)
        .await
}

#[tauri::command]
pub fn selection_resize(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    crate::win::selection_menu::resize_popup(&app, width, height)
}

#[tauri::command]
pub fn selection_set_pinned(app: AppHandle, pinned: bool) {
    crate::win::selection_menu::set_pinned(&app, pinned);
}

#[tauri::command]
pub fn selection_hide(app: AppHandle, force: Option<bool>) {
    crate::win::selection_menu::hide_popup(&app, force.unwrap_or(true));
}

#[tauri::command]
pub fn selection_copy_text(text: String) -> Result<(), String> {
    crate::engine::approval::copy_text_to_clipboard(&text)
}

#[tauri::command]
pub fn selection_open_followup(
    app: AppHandle,
    state: State<'_, AppState>,
    selected_text: String,
    answer: String,
    target: Option<String>,
) -> Result<(), String> {
    let snippet: String = selected_text.trim().chars().take(1200).collect();
    let ans: String = answer.trim().chars().take(1800).collect();
    let composed = if ans.is_empty() {
        format!("针对这段选中内容继续帮我看看：\n\n> {snippet}\n\n")
    } else {
        format!(
            "基于下面的划词内容与初步解读继续追问：\n\n【选中文本】\n{snippet}\n\n【初步解读】\n{ans}\n\n我的补充问题："
        )
    };
    crate::win::selection_menu::hide_popup(&app, true);
    if target.as_deref() == Some("workspace") {
        crate::win::window_coordinator::open_workspace(&app)?;
        let _ = app.emit_to(
            crate::win::window_coordinator::LABEL,
            "glimpse://selection-followup",
            composed,
        );
    } else {
        {
            let mut rt = state.runtime.lock().unwrap();
            rt.dropped_payload = Some(DroppedPayload {
                text: composed,
                files: Vec::new(),
                images: Vec::new(),
            });
        }
        open_panel_window(&app, Some("chat"));
        crate::state::emit_state(&app);
    }
    Ok(())
}

#[cfg(test)]
mod voice_minutes_tests {
    use super::*;

    #[test]
    fn extracts_distinct_speakers_in_order() {
        let transcript = "[10:00:01] 我: 大家好，今天核对发布计划\n\
                          [10:00:08] 说话人 1: 后端接口已经自测完毕\n\
                          [10:00:15] 说话人 2：设计稿下午三点前发出来\n\
                          [10:00:22] 说话人 1: 收到，那晚上联调";
        let speakers = extract_transcript_speakers(transcript);
        assert_eq!(speakers, vec!["我", "说话人 1", "说话人 2"]);
    }

    #[test]
    fn extracts_todos_and_due_dates_from_minutes() {
        let md = "## 摘要\n讨论了发布安排。\n\
                  ## 发言要点\n- 说话人 1：后端完成\n\
                  ## 待办\n\
                  - [ ] 张三：提交接口文档（2026-04-25）\n\
                  - [ ] 李四：整理测试清单\n\
                  - [ ] 无\n\
                  ## 未决问题\n无";
        let todos = extract_minutes_todos(md);
        assert_eq!(todos.len(), 2);
        assert_eq!(todos[0].0, "张三：提交接口文档（2026-04-25）");
        assert_eq!(todos[0].1.as_deref(), Some("2026-04-25"));
        assert_eq!(todos[1].0, "李四：整理测试清单");
        assert_eq!(todos[1].1, None);
    }
}
