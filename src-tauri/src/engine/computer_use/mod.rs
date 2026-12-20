//! SkyDive-inspired desktop automation loop using Glimpse's `win/` capture, UI Automation,
//! Raw Input kill-switch (`Esc+Esc`), physical human-takeover pause, Dry-Run overlay preview,
//! and `UseAPI` (cloud + local) layered planner routing.

pub mod protocol;
pub mod safety;

use crate::llm::provider::{stream_completion, ChatMessageInput, ImageInput};
use crate::llm::quota;
use crate::state::AppState;
use crate::storage::config::{ProviderKind, UseApiBackend, UseApiConfig};
use crate::storage::ledger;
use crate::win::capture::{capture_control_frame, get_foreground_context, ControlFrameResult};
use crate::win::computer_input;
use crate::win::input_monitor;
use crate::win::overlay;
use crate::win::ui_text::read_ui_elements;
use protocol::{parse_planner_decision, try_local_ui_shortcut, ActionPrimitive, PlannerDecision};
use safety::{inspect_action_risk, RiskVerdict};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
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
            step: 0,
            cost_usd: 0.0,
            message: String::new(),
            pending_approval: None,
            history: Vec::new(),
        }
    }
}

struct ControlCoordinator {
    snapshot: ControlRunSnapshot,
    paused: bool,
    aborted: bool,
    approval_tx: Option<oneshot::Sender<bool>>,
}

static COORDINATOR: OnceLock<Arc<Mutex<ControlCoordinator>>> = OnceLock::new();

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
    let coord = coordinator();
    let c = coord.lock().unwrap();
    c.snapshot.clone()
}

fn emit_snapshot(app: &AppHandle, snap: &ControlRunSnapshot) {
    let _ = app.emit("glimpse://computer-use", snap.clone());
}

pub fn pause_run(app: &AppHandle, reason: Option<&str>) {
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

pub fn start_task(app: AppHandle, goal: String, dry_run: bool) -> Result<ControlRunSnapshot, String> {
    let clean_goal = goal.trim().to_string();
    if clean_goal.is_empty() {
        return Err("请填写要执行的桌面任务".to_string());
    }
    // Enforce kill-switch registration strictly before entering live execution.
    input_monitor::arm_control_kill_switch(!dry_run)?;

    let (use_api, api_key, bl_procs, bl_kw, workspace) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let key = rt
            .config
            .use_api
            .cloud_api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|s| crate::win::crypto::decrypt_secret(s).ok());
        (
            rt.config.use_api.clone(),
            key,
            rt.config.blacklist_processes.clone(),
            rt.config.blacklist_keywords.clone(),
            PathBuf::from(&rt.config.agent_workspace),
        )
    };

    if !use_api.enabled {
        input_monitor::disarm_control_kill_switch();
        return Err("请先在「设置 → 模型 → 操控档模型 · 独立通道设置」中启用 UseAPI".to_string());
    }

    let run_id = uuid::Uuid::new_v4().to_string();
    let initial = ControlRunSnapshot {
        run_id: run_id.clone(),
        goal: clean_goal.clone(),
        status: ControlRunStatus::Running,
        dry_run,
        step: 0,
        cost_usd: 0.0,
        message: if dry_run {
            "已启动 Dry-Run 演练模式（仅绘制高亮框，不注入键鼠）".to_string()
        } else {
            "已启动实时操控（双击 Esc 硬急停，动鼠或敲键自动暂停）".to_string()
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

    let app_loop = app.clone();
    tauri::async_runtime::spawn(async move {
        let max_steps = use_api.max_steps_per_task.max(1);
        let mut prev_blocks: Option<Vec<u64>> = None;
        let mut total_cost_usd = 0.0_f64;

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

            // 1. Capture screen + UI Automation element tree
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
            let image_mime = jpeg_base64.as_ref().map(|_| "image/jpeg".to_string());
            prev_blocks = Some(block_hashes);
            let (proc_name, win_title, fg_hwnd) = foreground_process_and_title();
            let elements = read_ui_elements(fg_hwnd, 24, std::time::Duration::from_millis(600));

            // 2. Layered planner routing: try deterministic local UI matcher first on step 1
            let decision = if step == 1 {
                if let Some(fast_hit) = try_local_ui_shortcut(&clean_goal, &elements) {
                    fast_hit
                } else {
                    match call_use_api_planner(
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
                    )
                    .await
                    {
                        Ok((d, cost)) => {
                            total_cost_usd += cost;
                            d
                        }
                        Err(e) => {
                            finish_with(&app_loop, ControlRunStatus::Failed, e);
                            return;
                        }
                    }
                }
            } else {
                match call_use_api_planner(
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
                )
                .await
                {
                    Ok((d, cost)) => {
                        total_cost_usd += cost;
                        d
                    }
                    Err(e) => {
                        finish_with(&app_loop, ControlRunStatus::Failed, e);
                        return;
                    }
                }
            };

            if check_interrupt(&app_loop).await {
                return;
            }

            if let ActionPrimitive::Done { summary } = &decision.primitive {
                push_step(&app_loop, step, total_cost_usd, &decision, dry_run, "完成");
                finish_with(&app_loop, ControlRunStatus::Completed, summary.clone());
                return;
            }
            if let ActionPrimitive::AskHuman { question } = &decision.primitive {
                push_step(&app_loop, step, total_cost_usd, &decision, dry_run, "等待用户答复");
                finish_with(&app_loop, ControlRunStatus::PausedTakeover, question.clone());
                return;
            }

            // 3. Safety & privacy checks
            match inspect_action_risk(
                &decision,
                &proc_name,
                &win_title,
                &bl_procs,
                &bl_kw,
                &elements,
                &workspace,
            ) {
                RiskVerdict::BlockPrivacy(reason) => {
                    push_step(&app_loop, step, total_cost_usd, &decision, dry_run, &reason);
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
                            action: decision.primitive.short_label(),
                            reason: reason.clone(),
                        });
                        c.snapshot.message = reason.clone();
                        emit_snapshot(&app_loop, &c.snapshot);
                    }
                    let approved = tokio::select! {
                        res = rx => res.unwrap_or(false),
                        _ = wait_kill_or_abort() => false,
                    };
                    if input_monitor::is_kill_switch_tripped() {
                        abort_run(&app_loop, true);
                        return;
                    }
                    if !approved {
                        push_step(&app_loop, step, total_cost_usd, &decision, dry_run, "用户拒绝执行");
                        finish_with(&app_loop, ControlRunStatus::Failed, "高危动作未获确认，已停止".to_string());
                        return;
                    }
                }
                RiskVerdict::Allow => {}
            }

            if check_interrupt(&app_loop).await {
                return;
            }

            // 4. Dry-Run bounding overlay OR physical OS injection
            let rect = decision.primitive.overlay_rect(decision.target_rect);
            let badge = format!(
                "{}{}",
                if dry_run { "[Dry-Run] " } else { "" },
                decision.primitive.short_label()
            );
            overlay::show_dry_run_preview(rect, &badge);

            if dry_run {
                tokio::time::sleep(std::time::Duration::from_millis(850)).await;
                overlay::hide_dry_run_preview();
                push_step(&app_loop, step, total_cost_usd, &decision, true, "演练描框完成");
                finish_with(&app_loop, ControlRunStatus::Completed, format!("Dry-Run 演练完成：{}", decision.primitive.short_label()));
                return;
            }

            let exec_res = execute_primitive(&decision.primitive).await;
            overlay::hide_dry_run_preview();
            match exec_res {
                Ok(out) => {
                    push_step(&app_loop, step, total_cost_usd, &decision, false, &out);
                }
                Err(err) => {
                    push_step(&app_loop, step, total_cost_usd, &decision, false, &err);
                    finish_with(&app_loop, ControlRunStatus::Failed, err);
                    return;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(240)).await;
        }

        finish_with(&app_loop, ControlRunStatus::Completed, "达到单次步数上限并安全结束".to_string());
    });

    Ok(initial)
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

fn push_step(
    app: &AppHandle,
    step: u32,
    cost_usd: f64,
    decision: &PlannerDecision,
    dry_run: bool,
    outcome: &str,
) {
    let coord = coordinator();
    let snap = {
        let mut c = coord.lock().unwrap();
        c.snapshot.step = step;
        c.snapshot.cost_usd = cost_usd;
        c.snapshot.history.push(ControlStepView {
            step,
            action: decision.primitive.short_label(),
            thought: decision.thought.clone(),
            dry_run,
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
            Ok(format!("已点击 ({x}, {y})"))
        }
        ActionPrimitive::DoubleClick { x, y } => {
            computer_input::inject_double_click(*x, *y)?;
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
            tokio::time::sleep(std::time::Duration::from_millis((*duration_ms).min(10_000))).await;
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
async fn call_use_api_planner(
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
) -> Result<(PlannerDecision, f64), String> {
    let (provider, base_url, model, key) = match use_api.backend {
        UseApiBackend::Local => (
            ProviderKind::OpenAiCompatible,
            use_api.local_base_url.trim().to_string(),
            use_api.local_model.trim().to_string(),
            String::new(),
        ),
        UseApiBackend::Cloud => (
            use_api.cloud_provider.clone(),
            use_api.cloud_base_url.trim().to_string(),
            use_api.cloud_model.trim().to_string(),
            api_key.unwrap_or("").to_string(),
        ),
    };
    if base_url.is_empty() || model.is_empty() {
        return Err("UseAPI 模型或服务地址未配置".to_string());
    }

    let ui_json = serde_json::to_string(elements).unwrap_or_else(|_| "[]".to_string());
    let prompt = format!(
        "任务目标: {goal}\n第 {step} 步 | 前台进程: {proc_name} | 窗口标题: {win_title} | 截图: {width}x{height} (changed={frame_changed}, capture={capture_ms}ms)\n可用 UI 控件(像素坐标): {ui_json}\n\
         请只返回一个 JSON 对象，格式为：\n\
         {{\"thought\":\"简短理由\",\"action\":\"click|double_click|drag|type|key_combo|scroll|focus_window|wait|done|ask_human\", ...参数, \"target_label\":\"可选目标名\", \"target_rect\":[x,y,w,h]}}。"
    );

    let system = "你是 Glimpse 桌面操控规划器。仅输出合法 JSON，优先使用 UI 控件坐标精确落点，无法完成时返回 ask_human 或 done。";
    let image = match (image_base64, image_mime) {
        (Some(data), Some(mime)) => Some(ImageInput {
            mime_type: mime.clone(),
            base64_data: data.clone(),
        }),
        _ => None,
    };
    let msgs = vec![ChatMessageInput {
        role: "user".to_string(),
        content: prompt,
        image,
    }];

    let client = crate::engine::agent_tools::proxied_client(std::time::Duration::from_secs(90));
    let (reply_text, usage) = stream_completion(
        &client,
        provider,
        &base_url,
        &key,
        &model,
        system,
        &msgs,
        |_| {},
    )
    .await?;

    let cost_usd = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        let origin = ledger::Origin {
            source: ledger::source::COMPUTER_USE,
            session_id: None,
        };
        let _ = ledger::record(&conn, chrono::Utc::now().timestamp(), origin, &usage);
        (ledger::estimate_cost_micros(&conn, &usage) as f64) / 1_000_000.0
    };

    let decision = parse_planner_decision(&reply_text)?;
    Ok((decision, cost_usd))
}
