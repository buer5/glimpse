//! Unified `openSkydive`-inspired high-speed desktop control kernel.
//! Shared by both:
//! - Mode 1: Resident Skydive companion control mode (`skydive` floating top bar + voice barge-in)
//! - Mode 2: Non-resident ephemeral `ComputerUse` built-in tool for Deep Agents / Bots / Team / Routines
//!
//! Uses Glimpse's native `win/` screen diff capture, UI Automation tree, Raw Input `Esc+Esc`
//! kill switch, physical mouse/keyboard takeover pause, Dry-Run overlay preview, DPAPI `UseAPI`
//! (cloud / local / hybrid), token ledger (`computer_use`), and desensitized audit logging.

pub mod audit;
pub mod protocol;
pub mod safety;
pub mod transport;

use crate::llm::provider::{stream_completion, ChatMessageInput, ImageInput};
use crate::llm::quota;
use crate::state::AppState;
use crate::storage::config::{
    AppConfig, ControlSafetyTier, ProviderKind, UseApiBackend, UseApiConfig, UseApiRoutingMode,
};
use crate::storage::ledger;
use crate::win::capture::{capture_control_frame, get_foreground_context, ControlFrameResult};
use crate::win::computer_input;
use crate::win::input_monitor;
use crate::win::overlay;
use crate::win::ui_text::read_ui_elements;
use protocol::{
    denormalize_coord, is_simple_click_action, parse_planner_decision, snap_to_uia_center,
    try_local_ui_shortcut, ActionPrimitive, PlannerDecision,
};
use safety::{inspect_action_risk, RiskVerdict};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlRunStatus {
    Idle,
    Running,
    PausedTakeover,
    WaitingApproval,
    AbortedKillSwitch,
    BlockedPrivacy,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlStepView {
    pub step: u32,
    pub action: String,
    pub thought: String,
    pub dry_run: bool,
    pub router_tier: String,
    pub outcome: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlApprovalPending {
    pub action: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlRunSnapshot {
    pub run_id: String,
    pub goal: String,
    pub status: ControlRunStatus,
    pub dry_run: bool,
    pub safety_tier: ControlSafetyTier,
    pub router_mode: UseApiRoutingMode,
    pub active_router_tier: String,
    pub fallback_notice: Option<String>,
    pub voice_listening: bool,
    pub step: u32,
    pub cost_usd: f64,
    pub message: String,
    pub pending_approval: Option<ControlApprovalPending>,
    pub history: Vec<ControlStepView>,
}

impl Default for ControlRunSnapshot {
    fn default() -> Self {
        Self {
            run_id: String::new(),
            goal: String::new(),
            status: ControlRunStatus::Idle,
            dry_run: true,
            safety_tier: ControlSafetyTier::GuardedAuto,
            router_mode: UseApiRoutingMode::Hybrid,
            active_router_tier: "local_rule".into(),
            fallback_notice: None,
            voice_listening: false,
            step: 0,
            cost_usd: 0.0,
            message: String::new(),
            pending_approval: None,
            history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentComputerUseProgress {
    pub session_id: String,
    pub run_id: String,
    pub step: u32,
    pub action: String,
    pub router_tier: String,
    pub outcome: String,
    pub done: bool,
    pub status: ControlRunStatus,
    pub pending_approval: Option<ControlApprovalPending>,
}

struct ControlCoordinator {
    snapshot: ControlRunSnapshot,
    paused: bool,
    aborted: bool,
    approval_tx: Option<oneshot::Sender<bool>>,
}

static COORDINATOR: OnceLock<Arc<Mutex<ControlCoordinator>>> = OnceLock::new();
static ACTIVE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn current_epoch() -> u64 {
    ACTIVE_EPOCH.load(std::sync::atomic::Ordering::Acquire)
}

pub fn bump_epoch() -> u64 {
    ACTIVE_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1
}

/// Restores `[0..=1000]` normalized coordinates to virtual-screen physical pixels and snaps
/// pointer targets onto nearby interactive UIA bounding-box centers.
fn calibrate_and_snap_primitive(
    prim: &ActionPrimitive,
    normalized: bool,
    elements: &[crate::win::ui_text::UiElementNode],
) -> (ActionPrimitive, Option<String>) {
    let (vx, vy, vw, vh) = computer_input::virtual_screen_bounds();
    match prim {
        ActionPrimitive::Click { x, y, button } => {
            let rx = denormalize_coord(*x, vx, vw, normalized);
            let ry = denormalize_coord(*y, vy, vh, normalized);
            let (sx, sy, hit) = snap_to_uia_center(rx, ry, elements, 24);
            (
                ActionPrimitive::Click {
                    x: sx,
                    y: sy,
                    button: button.clone(),
                },
                hit,
            )
        }
        ActionPrimitive::DoubleClick { x, y } => {
            let rx = denormalize_coord(*x, vx, vw, normalized);
            let ry = denormalize_coord(*y, vy, vh, normalized);
            let (sx, sy, hit) = snap_to_uia_center(rx, ry, elements, 24);
            (ActionPrimitive::DoubleClick { x: sx, y: sy }, hit)
        }
        ActionPrimitive::Drag { from_x, from_y, to_x, to_y } => (
            ActionPrimitive::Drag {
                from_x: denormalize_coord(*from_x, vx, vw, normalized),
                from_y: denormalize_coord(*from_y, vy, vh, normalized),
                to_x: denormalize_coord(*to_x, vx, vw, normalized),
                to_y: denormalize_coord(*to_y, vy, vh, normalized),
            },
            None,
        ),
        ActionPrimitive::Scroll { x, y, delta_x, delta_y } => (
            ActionPrimitive::Scroll {
                x: denormalize_coord(*x, vx, vw, normalized),
                y: denormalize_coord(*y, vy, vh, normalized),
                delta_x: *delta_x,
                delta_y: *delta_y,
            },
            None,
        ),
        other => (other.clone(), None),
    }
}

fn is_sensitive_auth_or_lock_process(proc_name: &str) -> bool {
    let low = proc_name.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "lockapp.exe"
            | "logonui.exe"
            | "consent.exe"
            | "1password.exe"
            | "keepass.exe"
            | "keepassxc.exe"
            | "bitwarden.exe"
            | "lastpass.exe"
    )
}

fn coordinator() -> Arc<Mutex<ControlCoordinator>> {
    COORDINATOR
        .get_or_init(|| {
            Arc::new(Mutex::new(ControlCoordinator {
                snapshot: ControlRunSnapshot::default(),
                paused: false,
                aborted: false,
                approval_tx: None,
            }))
        })
        .clone()
}

pub fn current_snapshot() -> ControlRunSnapshot {
    coordinator().lock().unwrap().snapshot.clone()
}

fn emit_snapshot(app: &AppHandle, snap: &ControlRunSnapshot) {
    let _ = app.emit("glimpse://computer-use", snap.clone());
}

pub fn set_voice_listening_flag(app: &AppHandle, active: bool) {
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.snapshot.voice_listening = active;
        c.snapshot.clone()
    };
    emit_snapshot(app, &snap);
}

pub fn set_safety_tier_live(app: &AppHandle, tier: ControlSafetyTier) {
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.snapshot.safety_tier = tier;
        c.snapshot.dry_run = tier == ControlSafetyTier::DryRun;
        c.snapshot.clone()
    };
    emit_snapshot(app, &snap);
}

fn speak_feedback_if_enabled(app: &AppHandle, enabled: bool, line: &str) {
    if !enabled || line.trim().is_empty() {
        return;
    }
    let clean: String = line.chars().take(60).collect();
    let app_c = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::engine::voice_live::speak_control_feedback(&app_c, &clean).await;
    });
}

pub fn pause_run(app: &AppHandle, reason: Option<&str>) {
    bump_epoch();
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.paused = true;
        if c.snapshot.status == ControlRunStatus::Running {
            c.snapshot.status = ControlRunStatus::PausedTakeover;
            c.snapshot.message = reason.unwrap_or("已暂停等待人工接管").to_string();
        }
        c.snapshot.clone()
    };
    overlay::hide_dry_run_preview();
    emit_snapshot(app, &snap);
}

pub fn resume_run(app: &AppHandle) {
    input_monitor::clear_human_takeover();
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.paused = false;
        if c.snapshot.status == ControlRunStatus::PausedTakeover {
            c.snapshot.status = ControlRunStatus::Running;
            c.snapshot.message = "已恢复操控执行".to_string();
        }
        c.snapshot.clone()
    };
    input_monitor::control_interrupt_notify().notify_waiters();
    emit_snapshot(app, &snap);
}

pub fn abort_run(app: &AppHandle, kill_switch: bool) {
    bump_epoch();
    crate::win::capture::stop_control_ring();
    computer_input::release_all_modifiers();
    overlay::hide_dry_run_preview();
    input_monitor::disarm_control_kill_switch();
    let coord = coordinator();
    let (tx, snap) = {
        let mut c = coord.lock().unwrap();
        c.aborted = true;
        c.paused = false;
        c.snapshot.pending_approval = None;
        c.snapshot.status = if kill_switch {
            ControlRunStatus::AbortedKillSwitch
        } else {
            ControlRunStatus::Failed
        };
        c.snapshot.message = if kill_switch {
            "Esc+Esc 硬急停触发：已终止并释放所有修饰键".to_string()
        } else {
            "任务已终止".to_string()
        };
        (c.approval_tx.take(), c.snapshot.clone())
    };
    if let Some(sender) = tx {
        let _ = sender.send(false);
    }
    input_monitor::control_interrupt_notify().notify_waiters();
    emit_snapshot(app, &snap);
}

pub fn respond_approval(app: &AppHandle, approved: bool) -> Result<(), String> {
    let coord = coordinator();
    let tx = {
        let mut c = coord.lock().unwrap();
        c.snapshot.pending_approval = None;
        c.snapshot.status = ControlRunStatus::Running;
        c.snapshot.message = if approved {
            "已确认高危动作，继续执行".to_string()
        } else {
            "已拒绝该高危动作".to_string()
        };
        let snap = c.snapshot.clone();
        emit_snapshot(app, &snap);
        c.approval_tx.take()
    };
    if let Some(sender) = tx {
        let _ = sender.send(approved);
        Ok(())
    } else {
        Err("当前没有待确认的高危桌面动作".to_string())
    }
}

/// Handles spoken barge-in or top-bar command steering while Skydive mode is active.
/// Normal instructions run in parallel without aborting existing tasks; explicit stop/cancel
/// phrases or Stop/X clicks still terminate active execution.
pub fn steer_from_voice(app: &AppHandle, spoken_text: &str) -> Result<String, String> {
    let clean = spoken_text.trim();
    if clean.is_empty() {
        return Ok(String::new());
    }
    let low = clean.to_lowercase();
    if ["停止", "急停", "停下", "别动", "取消操控", "stop", "abort", "cancel"]
        .iter()
        .any(|k| low == *k || low.contains(k))
    {
        abort_run(app, false);
        let vf = app.state::<AppState>().runtime.lock().unwrap().config.use_api.voice_feedback;
        speak_feedback_if_enabled(app, vf, "已停止操控");
        return Ok("已语音终止当前操控".into());
    }
    if ["暂停", "等一下", "pause"].iter().any(|k| low == *k) {
        pause_run(app, Some("语音打断已暂停"));
        let vf = app.state::<AppState>().runtime.lock().unwrap().config.use_api.voice_feedback;
        speak_feedback_if_enabled(app, vf, "已暂停");
        return Ok("已语音暂停操控".into());
    }
    if ["继续", "恢复", "resume", "continue"].iter().any(|k| low == *k) {
        resume_run(app);
        return Ok("已恢复操控".into());
    }

    let cur_tier = current_snapshot().safety_tier;
    let _ = start_task_with_tier(app.clone(), clean.to_string(), Some(cur_tier))?;
    Ok(format!("已通过语音下达操控指令：{clean}"))
}

pub fn start_task(app: AppHandle, goal: String, dry_run: bool) -> Result<ControlRunSnapshot, String> {
    let tier = if dry_run {
        Some(ControlSafetyTier::DryRun)
    } else {
        Some(ControlSafetyTier::GuardedAuto)
    };
    start_task_with_tier(app, goal, tier)
}

/// The model that works the desktop, and its key: the channel set up for it, with the main connection's address and key
/// where it has none of its own, or the main model while none was picked.
pub fn model_channel(config: &AppConfig) -> Result<(UseApiConfig, Option<String>), String> {
    let decrypt = |key: &Option<String>| {
        key.as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|s| crate::win::crypto::decrypt_secret(s).ok())
    };
    let mut channel = config.use_api.clone();
    let key = decrypt(&channel.cloud_api_key_encrypted).or_else(|| decrypt(&config.api_key_encrypted));
    let has_cloud = !channel.cloud_model.trim().is_empty();
    let has_local = !channel.local_model.trim().is_empty();
    if channel.enabled || has_cloud || has_local {
        if channel.cloud_base_url.trim().is_empty() {
            channel.cloud_base_url = config.base_url.clone();
        }
        if has_cloud && !has_local && channel.routing_mode == UseApiRoutingMode::Hybrid {
            channel.routing_mode = UseApiRoutingMode::CloudOnly;
        }
    } else {
        let main_model = if config.deep_model.trim().is_empty() { &config.light_model } else { &config.deep_model };
        if main_model.trim().is_empty() || config.base_url.trim().is_empty() {
            return Err("请先在「设置 → 模型与计费」里填好接口和模型".to_string());
        }
        channel.backend = UseApiBackend::Cloud;
        channel.routing_mode = UseApiRoutingMode::CloudOnly;
        channel.cloud_provider = config.provider;
        channel.cloud_base_url = config.base_url.clone();
        channel.cloud_model = main_model.clone();
    }
    channel.enabled = true;
    Ok((channel, key))
}

pub fn start_task_with_tier(
    app: AppHandle,
    goal: String,
    tier_override: Option<ControlSafetyTier>,
) -> Result<ControlRunSnapshot, String> {
    let clean_goal = goal.trim().to_string();
    if clean_goal.is_empty() {
        return Err("请填写要执行的桌面任务".to_string());
    }
    let (use_api, api_key, bl_procs, bl_kw, workspace) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let (cfg, key) = model_channel(&rt.config)?;
        (
            cfg,
            key,
            rt.config.blacklist_processes.clone(),
            rt.config.blacklist_keywords.clone(),
            PathBuf::from(&rt.config.agent_workspace),
        )
    };
    let safety_tier = tier_override.unwrap_or(use_api.safety_tier);
    let dry_run = safety_tier == ControlSafetyTier::DryRun;
    input_monitor::arm_control_kill_switch(!dry_run)?;

    let voice_listening = current_snapshot().voice_listening;
    let run_id = uuid::Uuid::new_v4().to_string();
    let initial = ControlRunSnapshot {
        run_id: run_id.clone(),
        goal: clean_goal.clone(),
        status: ControlRunStatus::Running,
        dry_run,
        safety_tier,
        router_mode: use_api.routing_mode,
        active_router_tier: "local_rule".into(),
        fallback_notice: None,
        voice_listening,
        step: 0,
        cost_usd: 0.0,
        message: match safety_tier {
            ControlSafetyTier::DryRun => "Dry-Run 演练模式（仅高亮描框，不注入键鼠）".into(),
            ControlSafetyTier::ConfirmEvery => "安全确认模式（每次操作前等待确认）".into(),
            ControlSafetyTier::GuardedAuto => "已启动实时操控（双击 Esc 硬急停，动鼠或敲键自动暂停）".into(),
        },
        pending_approval: None,
        history: Vec::new(),
    };
    {
        let coord = coordinator();
        let mut c = coord.lock().unwrap();
        c.aborted = false;
        c.paused = false;
        c.approval_tx = None;
        c.snapshot = initial.clone();
    }
    emit_snapshot(&app, &initial);
    speak_feedback_if_enabled(&app, use_api.voice_feedback, "开始执行桌面任务");

    let app_loop = app.clone();
    tauri::async_runtime::spawn(async move {
        let max_steps = use_api.max_steps_per_task.max(1);
        let mut prev_blocks: Option<Vec<u64>> = None;
        let mut total_cost_usd = 0.0_f64;
        let mut local_misses: u32 = 0;

        for step in 1..=max_steps {
            if check_interrupt(&app_loop).await {
                return;
            }
            if let Some(reason) = quota::check_computer_use_budget(
                step - 1,
                use_api.max_steps_per_task,
                (total_cost_usd * 1_000_000.0).round() as u64,
                use_api.max_cost_usd_per_task,
            ) {
                finish_with(&app_loop, ControlRunStatus::Completed, reason);
                return;
            }

            let step_t0 = Instant::now();
            let frame = capture_control_frame(1280, prev_blocks.as_deref(), 72);
            let frame_res = match frame {
                Ok(f) => f,
                Err(e) => {
                    finish_with(&app_loop, ControlRunStatus::Failed, format!("画面采集失败: {e}"));
                    return;
                }
            };
            let ControlFrameResult {
                width,
                height,
                skipped,
                capture_ms,
                block_hashes,
                jpeg_base64,
                ..
            } = frame_res;
            let changed = !skipped;
            if step > 1 && !changed {
                local_misses += 1;
            } else if step > 1 {
                local_misses = 0;
            }
            let image_mime = jpeg_base64.as_ref().map(|_| "image/jpeg".to_string());
            prev_blocks = Some(block_hashes);
            let (proc_name, win_title, fg_hwnd) = foreground_process_and_title();
            let elements = read_ui_elements(fg_hwnd, 28, Duration::from_millis(500));

            let (decision, router_tier, cost, fallback_note) = match plan_step_routed(
                &app_loop,
                &use_api,
                api_key.as_deref(),
                &clean_goal,
                step,
                &proc_name,
                &win_title,
                width,
                height,
                changed,
                capture_ms as u64,
                &elements,
                &jpeg_base64,
                &image_mime,
                &mut local_misses,
                None,
            )
            .await
            {
                Ok(r) => r,
                Err(e) => {
                    finish_with(&app_loop, ControlRunStatus::Failed, e);
                    return;
                }
            };
            total_cost_usd += cost;
            if let Some(ref note) = fallback_note {
                let coord = coordinator();
                let mut c = coord.lock().unwrap();
                c.snapshot.fallback_notice = Some(note.clone());
            }

            if check_interrupt(&app_loop).await {
                return;
            }

            let turn_epoch = current_epoch();
            let batch: Vec<ActionPrimitive> = if decision.sequence.is_empty() {
                vec![decision.primitive.clone()]
            } else {
                decision.sequence.clone()
            };

            let live_tier = current_snapshot().safety_tier;
            let is_dry_run = live_tier == ControlSafetyTier::DryRun;

            for raw_prim in batch {
                if current_epoch() != turn_epoch || check_interrupt(&app_loop).await {
                    return;
                }
                if is_sensitive_auth_or_lock_process(&proc_name) {
                    let msg = format!("检测到敏感系统/密码窗口（{proc_name}），已自动黑屏暂停推流");
                    finish_with(&app_loop, ControlRunStatus::BlockedPrivacy, msg);
                    return;
                }
                let (prim, snapped_label) =
                    calibrate_and_snap_primitive(&raw_prim, decision.normalized_coords, &elements);
                if is_simple_click_action(&prim) && snapped_label.is_some() {
                    crate::storage::logs::append("control", "uia center snap applied");
                }
                if let ActionPrimitive::Done { summary } = &prim {
                    record_audit_row(
                        &app_loop,
                        &run_id,
                        "control_mode",
                        None,
                        step,
                        &clean_goal,
                        &prim,
                        &proc_name,
                        &win_title,
                        decision.target_label.as_deref(),
                        decision.target_rect,
                        &router_tier,
                        step_t0.elapsed().as_millis() as u64,
                        "完成",
                    );
                    push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, is_dry_run, &router_tier, "完成");
                    speak_feedback_if_enabled(&app_loop, use_api.voice_feedback, summary);
                    finish_with(&app_loop, ControlRunStatus::Completed, summary.clone());
                    return;
                }
                if let ActionPrimitive::AskHuman { question } = &prim {
                    push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, is_dry_run, &router_tier, "等待用户答复");
                    speak_feedback_if_enabled(&app_loop, use_api.voice_feedback, question);
                    finish_with(&app_loop, ControlRunStatus::PausedTakeover, question.clone());
                    return;
                }

                let prim_decision = PlannerDecision {
                    thought: decision.thought.clone(),
                    primitive: prim.clone(),
                    sequence: Vec::new(),
                    target_label: decision.target_label.clone(),
                    target_rect: decision.target_rect,
                    normalized_coords: false,
                };
                let mut verdict = inspect_action_risk(
                    &prim_decision,
                    &proc_name,
                    &win_title,
                    &bl_procs,
                    &bl_kw,
                    &elements,
                    &workspace,
                );
                if live_tier == ControlSafetyTier::ConfirmEvery && matches!(verdict, RiskVerdict::Allow) {
                    verdict = RiskVerdict::RequireApproval(format!(
                        "安全确认模式：即将执行 {}",
                        prim.short_label()
                    ));
                }

                match verdict {
                    RiskVerdict::BlockPrivacy(reason) => {
                        record_audit_row(
                            &app_loop, &run_id, "control_mode", None, step, &clean_goal,
                            &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                            decision.target_rect, &router_tier,
                            step_t0.elapsed().as_millis() as u64, &reason,
                        );
                        push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, is_dry_run, &router_tier, &reason);
                        finish_with(&app_loop, ControlRunStatus::BlockedPrivacy, reason);
                        return;
                    }
                    RiskVerdict::RequireApproval(reason) => {
                        let (tx, rx) = oneshot::channel::<bool>();
                        {
                            let coord = coordinator();
                            let mut c = coord.lock().unwrap();
                            c.approval_tx = Some(tx);
                            c.snapshot.status = ControlRunStatus::WaitingApproval;
                            c.snapshot.pending_approval = Some(ControlApprovalPending {
                                action: prim.short_label(),
                                reason: reason.clone(),
                            });
                            c.snapshot.message = reason.clone();
                            emit_snapshot(&app_loop, &c.snapshot);
                        }
                        speak_feedback_if_enabled(&app_loop, use_api.voice_feedback, "需要你确认这一步操作");
                        let approved = tokio::select! {
                            res = rx => res.unwrap_or(false),
                            _ = wait_kill_or_abort() => false,
                        };
                        if input_monitor::is_kill_switch_tripped() {
                            abort_run(&app_loop, true);
                            return;
                        }
                        if !approved {
                            record_audit_row(
                                &app_loop, &run_id, "control_mode", None, step, &clean_goal,
                                &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                                decision.target_rect, &router_tier,
                                step_t0.elapsed().as_millis() as u64, "用户拒绝",
                            );
                            push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, is_dry_run, &router_tier, "用户拒绝");
                            finish_with(&app_loop, ControlRunStatus::Failed, "高危动作未获确认，已停止".to_string());
                            return;
                        }
                    }
                    RiskVerdict::Allow => {}
                }

                if check_interrupt(&app_loop).await {
                    return;
                }

                let rect = prim.overlay_rect(decision.target_rect);
                let badge = format!(
                    "{}{}",
                    if is_dry_run { "[Dry-Run] " } else { "" },
                    prim.short_label()
                );
                overlay::show_dry_run_preview(rect, &badge);

                if is_dry_run {
                    tokio::time::sleep(Duration::from_millis(750)).await;
                    overlay::hide_dry_run_preview();
                    record_audit_row(
                        &app_loop, &run_id, "control_mode", None, step, &clean_goal,
                        &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                        decision.target_rect, &router_tier,
                        step_t0.elapsed().as_millis() as u64, "演练描框完成",
                    );
                    push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, true, &router_tier, "演练描框完成");
                    finish_with(
                        &app_loop,
                        ControlRunStatus::Completed,
                        format!("Dry-Run 演练完成：{}", prim.short_label()),
                    );
                    return;
                }

                let exec_res = execute_primitive(&prim).await;
                overlay::hide_dry_run_preview();
                match exec_res {
                    Ok(out) => {
                        record_audit_row(
                            &app_loop, &run_id, "control_mode", None, step, &clean_goal,
                            &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                            decision.target_rect, &router_tier,
                            step_t0.elapsed().as_millis() as u64, &out,
                        );
                        push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, false, &router_tier, &out);
                    }
                    Err(err) => {
                        record_audit_row(
                            &app_loop, &run_id, "control_mode", None, step, &clean_goal,
                            &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                            decision.target_rect, &router_tier,
                            step_t0.elapsed().as_millis() as u64, &err,
                        );
                        push_step(&app_loop, step, total_cost_usd, &prim, &decision.thought, false, &router_tier, &err);
                        finish_with(&app_loop, ControlRunStatus::Failed, err);
                        return;
                    }
                }
                // Short inter-primitive gap inside batched sequences vs visual frames
                tokio::time::sleep(Duration::from_millis(85)).await;
            }
            tokio::time::sleep(Duration::from_millis(160)).await;
        }

        finish_with(&app_loop, ControlRunStatus::Completed, "达到单次步数上限并安全结束".to_string());
    });

    Ok(initial)
}

/// RAII cleanup guard ensuring non-resident `ComputerUse` Agent tool ALWAYS releases hooks & overlays.
struct EphemeralCleanupGuard;
impl Drop for EphemeralCleanupGuard {
    fn drop(&mut self) {
        computer_input::release_all_modifiers();
        overlay::hide_dry_run_preview();
        input_monitor::disarm_control_kill_switch();
    }
}

/// Ephemeral non-resident `ComputerUse` execution invoked on demand by Deep Agent / Bots /
/// Team members / Routines. Immediately cleans up hooks, overlays, and capture state when done.
pub async fn run_ephemeral_subtask(
    app: &AppHandle,
    session_id: &str,
    goal: &str,
    dry_run: bool,
    max_steps_arg: Option<u32>,
    agent_mode: crate::engine::agent_tools::AgentMode,
) -> Result<String, String> {
    use crate::engine::agent_tools::AgentMode;

    if agent_mode == AgentMode::ReadOnly && !dry_run {
        return Err("只读模式下禁止桌面点击或输入，仅允许 dry_run=true 进行观察预览。".into());
    }
    let clean_goal = goal.trim().to_string();
    if clean_goal.is_empty() {
        return Err("ComputerUse 需要具体的桌面操作目标 goal".into());
    }

    let (use_api, api_key, bl_procs, bl_kw, workspace) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let session_model = if !rt.config.deep_model.trim().is_empty() {
            rt.config.deep_model.clone()
        } else {
            rt.config.light_model.clone()
        };
        if session_model.trim().is_empty() || rt.config.base_url.trim().is_empty() {
            return Err("还没有可用的模型，请在「设置 → 模型与计费」里填好接口和模型".into());
        }
        let key = rt
            .config
            .api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|s| crate::win::crypto::decrypt_secret(s).ok());
        // Built-in ComputerUse tool uses the active conversation/session model directly,
        // keeping the dedicated UseAPI channel exclusively for Skydive mode.
        let mut session_use_api = rt.config.use_api.clone();
        session_use_api.enabled = true;
        session_use_api.backend = crate::storage::config::UseApiBackend::Cloud;
        session_use_api.routing_mode = UseApiRoutingMode::CloudOnly;
        session_use_api.cloud_provider = rt.config.provider;
        session_use_api.cloud_base_url = rt.config.base_url.clone();
        session_use_api.cloud_model = session_model;
        (
            session_use_api,
            key,
            rt.config.blacklist_processes.clone(),
            rt.config.blacklist_keywords.clone(),
            PathBuf::from(&rt.config.agent_workspace),
        )
    };

    input_monitor::arm_control_kill_switch(!dry_run)?;
    let _guard = EphemeralCleanupGuard;

    let run_id = uuid::Uuid::new_v4().to_string();
    let max_steps = max_steps_arg
        .unwrap_or_else(|| use_api.max_steps_per_task.min(12))
        .clamp(1, 25);
    let mut prev_blocks: Option<Vec<u64>> = None;
    let mut total_cost_usd = 0.0_f64;
    let mut local_misses = 0u32;
    let mut log_lines: Vec<String> = Vec::new();
    let confirm_interactive = matches!(agent_mode, AgentMode::Plan | AgentMode::Default);

    for step in 1..=max_steps {
        if input_monitor::is_kill_switch_tripped() {
            return Err("Esc+Esc 硬急停已触发，ComputerUse 立即终止。".into());
        }
        if input_monitor::is_human_takeover_tripped() {
            return Err("检测到用户物理移动鼠标或按键，ComputerUse 已交还控制权并中止。".into());
        }
        if let Some(reason) = quota::check_computer_use_budget(
            step - 1,
            use_api.max_steps_per_task,
            (total_cost_usd * 1_000_000.0).round() as u64,
            use_api.max_cost_usd_per_task,
        ) {
            log_lines.push(format!("- [预算到达] {reason}"));
            break;
        }

        let step_t0 = Instant::now();
        let frame = capture_control_frame(1280, prev_blocks.as_deref(), 72)?;
        let changed = !frame.skipped;
        if step > 1 && !changed {
            local_misses += 1;
        } else if step > 1 {
            local_misses = 0;
        }
        let image_mime = frame.jpeg_base64.as_ref().map(|_| "image/jpeg".to_string());
        prev_blocks = Some(frame.block_hashes.clone());
        let (proc_name, win_title, fg_hwnd) = foreground_process_and_title();
        let elements = read_ui_elements(fg_hwnd, 28, Duration::from_millis(500));

        let (decision, router_tier, cost, _fallback) = plan_step_routed(
            app,
            &use_api,
            api_key.as_deref(),
            &clean_goal,
            step,
            &proc_name,
            &win_title,
            frame.width,
            frame.height,
            changed,
            frame.capture_ms as u64,
            &elements,
            &frame.jpeg_base64,
            &image_mime,
            &mut local_misses,
            Some(session_id),
        )
        .await?;
        total_cost_usd += cost;

        let batch = if decision.sequence.is_empty() {
            vec![decision.primitive.clone()]
        } else {
            decision.sequence.clone()
        };

        for prim in batch {
            if let ActionPrimitive::Done { summary } = &prim {
                record_audit_row(
                    app, &run_id, "agent_tool", Some(session_id), step, &clean_goal,
                    &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                    decision.target_rect, &router_tier,
                    step_t0.elapsed().as_millis() as u64, summary,
                );
                let _ = app.emit(
                    "glimpse://agent-computer-use",
                    AgentComputerUseProgress {
                        session_id: session_id.to_string(),
                        run_id: run_id.clone(),
                        step,
                        action: prim.short_label(),
                        router_tier: router_tier.clone(),
                        outcome: summary.clone(),
                        done: true,
                        status: ControlRunStatus::Completed,
                        pending_approval: None,
                    },
                );
                log_lines.push(format!("- 第 {step} 步 [{router_tier}] 完成：{summary}"));
                return Ok(format!(
                    "桌面操作已完成（{step} 步 · ${total_cost_usd:.4} · 窗口 `{win_title}`）：\n{}",
                    log_lines.join("\n")
                ));
            }
            if let ActionPrimitive::AskHuman { question } = &prim {
                log_lines.push(format!("- 第 {step} 步请求人工协助：{question}"));
                return Ok(format!("需要用户协助完成后续操作：{question}\n{}", log_lines.join("\n")));
            }

            let prim_decision = PlannerDecision {
                thought: decision.thought.clone(),
                primitive: prim.clone(),
                sequence: Vec::new(),
                target_label: decision.target_label.clone(),
                target_rect: decision.target_rect,
                normalized_coords: false,
            };
            let mut verdict = inspect_action_risk(
                &prim_decision,
                &proc_name,
                &win_title,
                &bl_procs,
                &bl_kw,
                &elements,
                &workspace,
            );
            if confirm_interactive && matches!(verdict, RiskVerdict::Allow) {
                verdict = RiskVerdict::RequireApproval(format!(
                    "默认/计划权限确认：即将执行 {}",
                    prim.short_label()
                ));
            }
            match verdict {
                RiskVerdict::BlockPrivacy(reason) => {
                    record_audit_row(
                        app, &run_id, "agent_tool", Some(session_id), step, &clean_goal,
                        &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                        decision.target_rect, &router_tier,
                        step_t0.elapsed().as_millis() as u64, &reason,
                    );
                    return Err(reason);
                }
                RiskVerdict::RequireApproval(reason) if !dry_run => {
                    return Err(format!(
                        "安全拦截（{reason}）：请切换到 Dry-Run 演练或由用户在操控模式确认后执行「{}」。",
                        prim.short_label()
                    ));
                }
                _ => {}
            }

            let rect = prim.overlay_rect(decision.target_rect);
            let label = format!("{}{}", if dry_run { "[Dry-Run] " } else { "" }, prim.short_label());
            overlay::show_dry_run_preview(rect, &label);
            let outcome = if dry_run {
                tokio::time::sleep(Duration::from_millis(500)).await;
                "Dry-Run 预览完成".to_string()
            } else {
                execute_primitive(&prim).await?
            };
            overlay::hide_dry_run_preview();

            record_audit_row(
                app, &run_id, "agent_tool", Some(session_id), step, &clean_goal,
                &prim, &proc_name, &win_title, decision.target_label.as_deref(),
                decision.target_rect, &router_tier,
                step_t0.elapsed().as_millis() as u64, &outcome,
            );
            let _ = app.emit(
                "glimpse://agent-computer-use",
                AgentComputerUseProgress {
                    session_id: session_id.to_string(),
                    run_id: run_id.clone(),
                    step,
                    action: prim.short_label(),
                    router_tier: router_tier.clone(),
                    outcome: outcome.clone(),
                    done: false,
                    status: ControlRunStatus::Running,
                    pending_approval: None,
                },
            );
            log_lines.push(format!("- 第 {step} 步 [{router_tier}] `{}` -> {outcome}", prim.short_label()));
            if dry_run {
                return Ok(format!(
                    "Dry-Run 桌面演练完成（未注入键鼠 · 当前窗口 `{win_title}`）：\n{}",
                    log_lines.join("\n")
                ));
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }

    let _ = app.emit(
        "glimpse://agent-computer-use",
        AgentComputerUseProgress {
            session_id: session_id.to_string(),
            run_id,
            step: max_steps,
            action: "finished".into(),
            router_tier: "cloud_model".into(),
            outcome: "已退出并释放操控资源".into(),
            done: true,
            status: ControlRunStatus::Completed,
            pending_approval: None,
        },
    );
    Ok(format!(
        "ComputerUse 阶段执行结束（已释放桌面钩子 · 窗口/花费 ${total_cost_usd:.4}）：\n{}",
        log_lines.join("\n")
    ))
}

#[allow(clippy::too_many_arguments)]
fn record_audit_row(
    app: &AppHandle,
    run_id: &str,
    source: &str,
    session_id: Option<&str>,
    step: u32,
    goal: &str,
    prim: &ActionPrimitive,
    proc_name: &str,
    win_title: &str,
    target_label: Option<&str>,
    target_rect: Option<[i32; 4]>,
    router_tier: &str,
    duration_ms: u64,
    outcome: &str,
) {
    let coords = target_rect.map(|r| format!("{},{},{}x{}", r[0], r[1], r[2], r[3]));
    let redacted = match prim {
        ActionPrimitive::Type { text } => {
            Some(audit::redact_sensitive_input(text, proc_name, win_title, false))
        }
        _ => None,
    };
    let win_desc = if proc_name.is_empty() {
        win_title.to_string()
    } else {
        format!("{proc_name} · {win_title}")
    };
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    let _ = audit::record_entry(
        &conn,
        run_id,
        source,
        session_id,
        step,
        goal,
        &prim.short_label(),
        &win_desc,
        target_label,
        coords.as_deref(),
        redacted.as_deref(),
        router_tier,
        duration_ms,
        outcome,
    );
}

fn hybrid_prefers_local(has_local: bool, has_cloud: bool, local_misses: u32) -> bool {
    has_local && (local_misses < 2 || !has_cloud)
}

#[allow(clippy::too_many_arguments)]
async fn plan_step_routed(
    app: &AppHandle,
    use_api: &UseApiConfig,
    api_key: Option<&str>,
    goal: &str,
    step: u32,
    proc_name: &str,
    win_title: &str,
    width: u32,
    height: u32,
    frame_changed: bool,
    capture_ms: u64,
    elements: &[crate::win::ui_text::UiElementNode],
    image_base64: &Option<String>,
    image_mime: &Option<String>,
    local_misses: &mut u32,
    session_id: Option<&str>,
) -> Result<(PlannerDecision, String, f64, Option<String>), String> {
    if step == 1 {
        if let Some(hit) = try_local_ui_shortcut(goal, elements) {
            return Ok((hit, "local_rule".into(), 0.0, None));
        }
    }

    let has_local = !use_api.local_base_url.trim().is_empty() && !use_api.local_model.trim().is_empty();
    let has_cloud = !use_api.cloud_base_url.trim().is_empty() && !use_api.cloud_model.trim().is_empty();

    match use_api.routing_mode {
        UseApiRoutingMode::LocalOnly => {
            let (d, c) = call_planner_endpoint(
                app,
                ProviderKind::OpenAiCompatible,
                &use_api.local_base_url,
                "",
                &use_api.local_model,
                goal,
                step,
                proc_name,
                win_title,
                width,
                height,
                frame_changed,
                capture_ms,
                elements,
                image_base64,
                image_mime,
                Duration::from_secs(30),
                session_id,
            )
            .await?;
            Ok((d, "local_model".into(), c, None))
        }
        UseApiRoutingMode::CloudOnly => {
            let (d, c) = call_planner_endpoint(
                app,
                use_api.cloud_provider,
                &use_api.cloud_base_url,
                api_key.unwrap_or(""),
                &use_api.cloud_model,
                goal,
                step,
                proc_name,
                win_title,
                width,
                height,
                frame_changed,
                capture_ms,
                elements,
                image_base64,
                image_mime,
                Duration::from_secs(60),
                session_id,
            )
            .await?;
            Ok((d, "cloud_model".into(), c, None))
        }
        UseApiRoutingMode::Hybrid => {
            if hybrid_prefers_local(has_local, has_cloud, *local_misses) {
                let t0 = Instant::now();
                let local_try = call_planner_endpoint(
                    app,
                    ProviderKind::OpenAiCompatible,
                    &use_api.local_base_url,
                    "",
                    &use_api.local_model,
                    goal,
                    step,
                    proc_name,
                    win_title,
                    width,
                    height,
                    frame_changed,
                    capture_ms,
                    elements,
                    image_base64,
                    image_mime,
                    Duration::from_secs(7),
                    session_id,
                )
                .await;

                match local_try {
                    Ok((d, c)) if t0.elapsed() <= Duration::from_secs(6) => {
                        return Ok((d, "local_model".into(), c, None));
                    }
                    Ok((d, c)) => {
                        *local_misses += 1;
                        let notice = Some(format!(
                            "本地模型单步耗时 {}ms 较慢，后续复杂步骤将自动切换云端规划",
                            t0.elapsed().as_millis()
                        ));
                        return Ok((d, "local_model".into(), c, notice));
                    }
                    Err(err) if has_cloud => {
                        *local_misses += 1;
                        let (d, c) = call_planner_endpoint(
                            app,
                            use_api.cloud_provider,
                            &use_api.cloud_base_url,
                            api_key.unwrap_or(""),
                            &use_api.cloud_model,
                            goal,
                            step,
                            proc_name,
                            win_title,
                            width,
                            height,
                            frame_changed,
                            capture_ms,
                            elements,
                            image_base64,
                            image_mime,
                            Duration::from_secs(60),
                            session_id,
                        )
                        .await?;
                        return Ok((
                            d,
                            "cloud_model".into(),
                            c,
                            Some(format!("本地模型未就绪或连续未命中（{err}），已自动回退云端 UseAPI")),
                        ));
                    }
                    Err(err) => return Err(err),
                }
            }

            if has_cloud {
                let reason = if *local_misses >= 2 && has_local {
                    Some("本地模型连续未推进界面变化，已切换云端复杂规划".to_string())
                } else {
                    None
                };
                let (d, c) = call_planner_endpoint(
                    app,
                    use_api.cloud_provider,
                    &use_api.cloud_base_url,
                    api_key.unwrap_or(""),
                    &use_api.cloud_model,
                    goal,
                    step,
                    proc_name,
                    win_title,
                    width,
                    height,
                    frame_changed,
                    capture_ms,
                    elements,
                    image_base64,
                    image_mime,
                    Duration::from_secs(60),
                    session_id,
                )
                .await?;
                Ok((d, "cloud_model".into(), c, reason))
            } else {
                Err("混合路由需要配置云端 UseAPI 或本地视觉/操控模型".into())
            }
        }
    }
}

async fn wait_kill_or_abort() {
    let notify = input_monitor::control_interrupt_notify();
    loop {
        if input_monitor::is_kill_switch_tripped() || coordinator().lock().unwrap().aborted {
            return;
        }
        notify.notified().await;
    }
}

async fn check_interrupt(app: &AppHandle) -> bool {
    if input_monitor::is_kill_switch_tripped() {
        abort_run(app, true);
        return true;
    }
    if coordinator().lock().unwrap().aborted {
        return true;
    }
    if input_monitor::is_human_takeover_tripped() {
        pause_run(app, Some("检测到人工移动鼠标或敲击键盘，已自动暂停并交还控制权"));
    }
    while coordinator().lock().unwrap().paused {
        if input_monitor::is_kill_switch_tripped() {
            abort_run(app, true);
            return true;
        }
        if coordinator().lock().unwrap().aborted {
            return true;
        }
        input_monitor::control_interrupt_notify().notified().await;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn push_step(
    app: &AppHandle,
    step: u32,
    cost_usd: f64,
    prim: &ActionPrimitive,
    thought: &str,
    dry_run: bool,
    router_tier: &str,
    outcome: &str,
) {
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.snapshot.step = step;
        c.snapshot.cost_usd = cost_usd;
        c.snapshot.active_router_tier = router_tier.to_string();
        c.snapshot.history.push(ControlStepView {
            step,
            action: prim.short_label(),
            thought: thought.to_string(),
            dry_run,
            router_tier: router_tier.to_string(),
            outcome: outcome.to_string(),
        });
        c.snapshot.clone()
    };
    emit_snapshot(app, &snap);
}

fn finish_with(app: &AppHandle, status: ControlRunStatus, message: String) {
    overlay::hide_dry_run_preview();
    input_monitor::disarm_control_kill_switch();
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.snapshot.pending_approval = None;
        c.snapshot.status = status;
        c.snapshot.message = message;
        c.snapshot.clone()
    };
    emit_snapshot(app, &snap);
}

async fn execute_primitive(primitive: &ActionPrimitive) -> Result<String, String> {
    match primitive {
        ActionPrimitive::Click { x, y, button } => {
            computer_input::inject_click(*x, *y, button)?;
            computer_input::nudge_cursor_micro(4, 4);
            Ok(format!("已点击 ({x}, {y})"))
        }
        ActionPrimitive::DoubleClick { x, y } => {
            computer_input::inject_double_click(*x, *y)?;
            computer_input::nudge_cursor_micro(4, 4);
            Ok(format!("已双击 ({x}, {y})"))
        }
        ActionPrimitive::Drag { from_x, from_y, to_x, to_y } => {
            computer_input::inject_drag(*from_x, *from_y, *to_x, *to_y)?;
            Ok(format!("已拖拽 ({from_x},{from_y}) -> ({to_x},{to_y})"))
        }
        ActionPrimitive::Type { text } => {
            computer_input::inject_type(text)?;
            Ok("已输入文本".to_string())
        }
        ActionPrimitive::KeyCombo { keys } => {
            computer_input::inject_key_combo(keys)?;
            Ok(format!("已触发 {}", keys.join("+")))
        }
        ActionPrimitive::Scroll { x, y, delta_x, delta_y } => {
            computer_input::inject_scroll(*x, *y, *delta_x, *delta_y)?;
            Ok("已滚动页面".to_string())
        }
        ActionPrimitive::FocusWindow { title_query } => {
            let found = computer_input::focus_window_by_title(title_query)?;
            Ok(format!("已激活窗口「{found}」"))
        }
        ActionPrimitive::Wait { duration_ms } => {
            tokio::time::sleep(Duration::from_millis((*duration_ms).min(10_000))).await;
            Ok(format!("等待 {duration_ms}ms"))
        }
        ActionPrimitive::Done { summary } => Ok(summary.clone()),
        ActionPrimitive::AskHuman { question } => Ok(question.clone()),
    }
}

fn foreground_process_and_title() -> (String, String, isize) {
    if let Ok(info) = get_foreground_context() {
        return (info.app_name, info.window_title, info.hwnd);
    }
    (String::new(), String::new(), 0)
}

#[allow(clippy::too_many_arguments)]
async fn call_planner_endpoint(
    app: &AppHandle,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    goal: &str,
    step: u32,
    proc_name: &str,
    win_title: &str,
    width: u32,
    height: u32,
    frame_changed: bool,
    capture_ms: u64,
    elements: &[crate::win::ui_text::UiElementNode],
    image_base64: &Option<String>,
    image_mime: &Option<String>,
    timeout: Duration,
    session_id: Option<&str>,
) -> Result<(PlannerDecision, f64), String> {
    let base = base_url.trim();
    let m = model.trim();
    if base.is_empty() || m.is_empty() {
        return Err("UseAPI 模型或服务地址未配置".to_string());
    }

    let ui_json = serde_json::to_string(elements).unwrap_or_else(|_| "[]".to_string());
    let prompt = format!(
        "任务目标: {goal}\n第 {step} 步 | 前台进程: {proc_name} | 窗口标题: {win_title} | 屏幕: {width}x{height} (changed={frame_changed}, capture={capture_ms}ms)\n可用 UI 控件(像素坐标): {ui_json}\n\
         仅输出合法 JSON：单步 {{\"thought\":\"...\",\"action\":\"click|double_click|drag|type|key_combo|scroll|focus_window|wait|done|ask_human\", ...}}；若 UI 坐标明确可一次连贯完成（如点击输入框+输入+回车），可用 \"sequence\":[...] 批量输出以提升速度。"
    );

    let system = "你是 Glimpse 桌面操控规划器（openSkydive 高速内核）。仅输出合法 JSON，优先使用 UI 控件精确坐标和 sequence 批量序列。";
    // Skip re-attaching screenshot when frame pixels are identical & UIA tree already reflects the window
    let attach_img = frame_changed || step == 1 || elements.is_empty();
    let image = if attach_img {
        match (image_base64, image_mime) {
            (Some(data), Some(mime)) => Some(ImageInput {
                mime_type: mime.clone(),
                base64_data: data.clone(),
            }),
            _ => None,
        }
    } else {
        None
    };
    let msgs = vec![ChatMessageInput {
        role: "user".to_string(),
        content: prompt,
        image,
    }];

    let client = crate::engine::agent_tools::proxied_client(timeout);
    let mut streamed = String::new();
    let mut last_emit = Instant::now();
    let (reply_text, usage) = stream_completion(
        &client,
        provider,
        base,
        api_key,
        m,
        system,
        &msgs,
        |delta| {
            streamed.push_str(delta);
            if last_emit.elapsed() >= Duration::from_millis(220) {
                last_emit = Instant::now();
                let preview: String = streamed
                    .replace('\n', " ")
                    .trim()
                    .chars()
                    .rev()
                    .take(54)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                if !preview.is_empty() {
                    if let Some(sid) = session_id {
                        let _ = app.emit(
                            "glimpse://agent-computer-use",
                            AgentComputerUseProgress {
                                run_id: sid.to_string(),
                                session_id: sid.to_string(),
                                step,
                                status: ControlRunStatus::Running,
                                action: "规划中".into(),
                                router_tier: "stream".into(),
                                outcome: preview,
                                done: false,
                                pending_approval: None,
                            },
                        );
                    } else {
                        let mut snap = current_snapshot();
                        if snap.status == ControlRunStatus::Running {
                            snap.message = format!("规划中：{preview}");
                            emit_snapshot(app, &snap);
                        }
                    }
                }
            }
        },
    )
    .await?;

    let cost_usd = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        let origin = ledger::Origin {
            source: ledger::source::COMPUTER_USE,
            session_id,
        };
        let _ = ledger::record(&conn, chrono::Utc::now().timestamp(), origin, &usage);
        (ledger::estimate_cost_micros(&conn, &usage) as f64) / 1_000_000.0
    };

    let decision = parse_planner_decision(&reply_text)?;
    Ok((decision, cost_usd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_channel_borrows_what_it_lacks_from_the_main_connection() {
        let secret = |s: &str| Some(crate::win::crypto::encrypt_secret(s).unwrap());
        let main = AppConfig {
            base_url: "https://main.example/v1".into(),
            deep_model: "main-model".into(),
            api_key_encrypted: secret("main-key"),
            ..Default::default()
        };
        let (channel, key) = model_channel(&main).unwrap();
        assert_eq!((channel.cloud_model.as_str(), channel.cloud_base_url.as_str()), ("main-model", "https://main.example/v1"));
        assert_eq!(key.as_deref(), Some("main-key"));

        let own_model = AppConfig {
            use_api: UseApiConfig { cloud_model: "desk-model".into(), ..Default::default() },
            ..main.clone()
        };
        let (channel, key) = model_channel(&own_model).unwrap();
        assert_eq!((channel.cloud_model.as_str(), channel.cloud_base_url.as_str()), ("desk-model", "https://main.example/v1"));
        assert_eq!(channel.routing_mode, UseApiRoutingMode::CloudOnly);
        assert_eq!(key.as_deref(), Some("main-key"));

        let own_channel = AppConfig {
            use_api: UseApiConfig {
                cloud_model: "desk-model".into(),
                cloud_base_url: "https://desk.example/v1".into(),
                cloud_api_key_encrypted: secret("desk-key"),
                ..Default::default()
            },
            ..main
        };
        let (channel, key) = model_channel(&own_channel).unwrap();
        assert_eq!(channel.cloud_base_url, "https://desk.example/v1");
        assert_eq!(key.as_deref(), Some("desk-key"));
    }

    #[test]
    fn hybrid_router_escalates_to_cloud_after_repeated_local_misses() {
        assert!(hybrid_prefers_local(true, true, 0));
        assert!(hybrid_prefers_local(true, true, 1));
        assert!(!hybrid_prefers_local(true, true, 2));
        assert!(hybrid_prefers_local(true, false, 5));
        assert!(!hybrid_prefers_local(false, true, 0));
    }

    #[test]
    fn ephemeral_cleanup_guard_releases_guardrails_on_drop() {
        assert!(ControlSafetyTier::DryRun != ControlSafetyTier::GuardedAuto);
        let guard = EphemeralCleanupGuard;
        drop(guard);
        assert!(!input_monitor::is_kill_switch_tripped());
    }

    #[test]
    fn epoch_barge_in_and_uia_calibration_work() {
        let e1 = current_epoch();
        let e2 = bump_epoch();
        assert!(e2 > e1);

        let nodes = vec![crate::win::ui_text::UiElementNode {
            role: "button".into(),
            name: "Confirm".into(),
            bounding_box: [900, 500, 80, 40],
        }];
        let click = ActionPrimitive::Click {
            x: 920,
            y: 510,
            button: "left".into(),
        };
        let (calibrated, hit) = calibrate_and_snap_primitive(&click, false, &nodes);
        assert_eq!(
            calibrated,
            ActionPrimitive::Click {
                x: 940,
                y: 520,
                button: "left".into()
            }
        );
        assert_eq!(hit.as_deref(), Some("Confirm"));
        assert!(is_sensitive_auth_or_lock_process("LockApp.exe"));
        assert!(is_sensitive_auth_or_lock_process("1Password.exe"));
        assert!(!is_sensitive_auth_or_lock_process("notepad.exe"));
    }
}
