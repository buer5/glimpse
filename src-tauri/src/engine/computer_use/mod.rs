//! Works the desktop for the user: look at the screen, ask the model what to do, do it, look again. One loop serves the
//! Skydive bar and the `ComputerUse` tool of chats, agents, bots and routines, and one task at a time has the mouse.
//!
//! `Esc` twice stops it at once. When the user takes the mouse or the keyboard it waits and goes on by itself once
//! they let go.

pub mod audit;
mod planner;
pub mod protocol;
pub mod safety;
pub mod transport;

use crate::llm::quota;
use crate::state::AppState;
use crate::storage::config::{
    AppConfig, ControlSafetyTier, UseApiBackend, UseApiConfig, UseApiRoutingMode,
};
use crate::win::capture::{self, Frame};
use crate::win::ui_text::{read_ui_elements, UiElementNode};
use crate::win::{annotate, apps, computer_input, input_monitor, skydive_bar};
use planner::{Planner, Question};
use protocol::{instant, ActionPrimitive, Drawing, Heard, Shape, Sight, Step};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};

/// What the model is told about the `ComputerUse` tool, wherever it is offered.
pub const TOOL_DESCRIPTION: &str = "看着屏幕、用鼠标和键盘直接操作用户电脑上的软件和窗口：打开应用、点按钮、填内容、翻页，做完回报结果。马上能用，直接交代要做的事，不用先测试或演练";
pub const GOAL_DESCRIPTION: &str = "要做的整件事：在哪个应用里、做什么、做到什么算完成。一次说全，不要拆成一步一次调用";

/// The user has let go once their hands were off this long.
const HANDS_OFF_MS: u64 = 1200;
/// How wide the picture for the model is, and the small one that tells whether something moved.
const PICTURE_WIDTH: i32 = 1280;
const GLANCE_WIDTH: i32 = 400;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlRunStatus {
    Idle,
    Running,
    PausedTakeover,
    WaitingApproval,
    /// It asked the user something; what they send next answers it.
    Asking,
    AbortedKillSwitch,
    BlockedPrivacy,
    Stopped,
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
    /// `control_mode` for a task from the Skydive bar, `agent_tool` for one from a conversation.
    pub source: String,
    pub goal: String,
    pub status: ControlRunStatus,
    pub safety_tier: ControlSafetyTier,
    pub active_router_tier: String,
    pub voice_listening: bool,
    pub step: u32,
    pub cost_usd: f64,
    /// What the step it is at is for, or how it ended. Empty when it is done and there is nothing to tell.
    pub message: String,
    pub pending_approval: Option<ControlApprovalPending>,
    pub history: Vec<ControlStepView>,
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
}

struct Coordinator {
    snapshot: ControlRunSnapshot,
    /// A task has the mouse.
    busy: bool,
    paused: bool,
    aborted: bool,
    approval: Option<oneshot::Sender<bool>>,
    /// What the user added since the task last looked.
    added: Vec<String>,
}

static COORDINATOR: Mutex<Coordinator> = Mutex::new(Coordinator {
    snapshot: ControlRunSnapshot {
        run_id: String::new(),
        source: String::new(),
        goal: String::new(),
        status: ControlRunStatus::Idle,
        safety_tier: ControlSafetyTier::GuardedAuto,
        active_router_tier: String::new(),
        voice_listening: false,
        step: 0,
        cost_usd: 0.0,
        message: String::new(),
        pending_approval: None,
        history: Vec::new(),
    },
    busy: false,
    paused: false,
    aborted: false,
    approval: None,
    added: Vec::new(),
});

/// Changes the shared state and shows both windows the result.
fn update<T>(app: &AppHandle, change: impl FnOnce(&mut Coordinator) -> T) -> T {
    let (out, snap) = {
        let mut c = COORDINATOR.lock().unwrap();
        let out = change(&mut c);
        (out, c.snapshot.clone())
    };
    let _ = app.emit("glimpse://computer-use", snap);
    out
}

pub fn current_snapshot() -> ControlRunSnapshot {
    COORDINATOR.lock().unwrap().snapshot.clone()
}

pub fn is_busy() -> bool {
    COORDINATOR.lock().unwrap().busy
}

/// Wakes whatever part of the task is waiting.
fn wake() {
    input_monitor::control_interrupt_notify().notify_waiters();
}

pub fn set_voice_listening_flag(app: &AppHandle, active: bool) {
    update(app, |c| c.snapshot.voice_listening = active);
}

pub fn set_safety_tier_live(app: &AppHandle, tier: ControlSafetyTier) {
    update(app, |c| c.snapshot.safety_tier = tier);
}

pub fn pause_run(app: &AppHandle, reason: Option<&str>) {
    update(app, |c| {
        if c.busy {
            c.paused = true;
            c.snapshot.status = ControlRunStatus::PausedTakeover;
            c.snapshot.message = reason.unwrap_or("已暂停").to_string();
        }
    });
}

pub fn resume_run(app: &AppHandle) {
    input_monitor::forget_hand();
    update(app, |c| {
        c.paused = false;
        if c.busy && c.snapshot.status == ControlRunStatus::PausedTakeover {
            c.snapshot.status = ControlRunStatus::Running;
        }
    });
    wake();
}

/// Stops the task, if there is one, or drops the question it ended with. It lets go by itself as soon as it notices.
pub fn abort_run(app: &AppHandle) {
    if !is_busy() {
        if current_snapshot().status == ControlRunStatus::Asking {
            update(app, |c| {
                c.snapshot.status = ControlRunStatus::Stopped;
                c.snapshot.message.clear();
            });
        }
        return;
    }
    computer_input::release_all_modifiers();
    let approval = update(app, |c| {
        c.aborted = true;
        c.paused = false;
        c.snapshot.pending_approval = None;
        c.approval.take()
    });
    if let Some(tx) = approval {
        let _ = tx.send(false);
    }
    wake();
}

pub fn respond_approval(app: &AppHandle, approved: bool) -> Result<(), String> {
    let tx = update(app, |c| {
        c.snapshot.pending_approval = None;
        c.approval.take()
    });
    tx.ok_or("现在没有要确认的操作")?.send(approved).map_err(|_| "这一步已经不用确认了".to_string())
}

/// What the user says while Skydive is open: words that hold or stop the task, else a task or more about the running one.
pub fn steer_from_voice(app: &AppHandle, spoken: &str) -> Result<(), String> {
    let clean = spoken.trim().trim_end_matches(['。', '.', '！', '!']);
    let low = clean.to_lowercase();
    let is = |words: &[&str]| words.contains(&low.as_str());
    if is(&["停", "停止", "急停", "停下", "停下来", "别动", "取消", "算了", "stop", "abort", "cancel"]) {
        abort_run(app);
    } else if is(&["暂停", "等一下", "等等", "pause"]) {
        pause_run(app, None);
    } else if is(&["继续", "恢复", "resume", "continue"]) {
        resume_run(app);
    } else if !clean.is_empty() {
        start_task_with_tier(app.clone(), clean.to_string(), None)?;
    }
    Ok(())
}

/// The desktop is worked with the light model, for its speed, unless another one was picked.
fn quick_model(config: &AppConfig) -> &str {
    if config.light_model.trim().is_empty() { &config.deep_model } else { &config.light_model }
}

/// The model that works the desktop, and its key: the channel set up for it, with the main connection's address and key
/// where it has none of its own, or the light model while none was picked.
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
        let model = quick_model(config);
        if model.trim().is_empty() || config.base_url.trim().is_empty() {
            return Err("请先在「设置 → 模型与计费」里填好接口和模型".to_string());
        }
        channel.backend = UseApiBackend::Cloud;
        channel.routing_mode = UseApiRoutingMode::CloudOnly;
        channel.cloud_provider = config.provider;
        channel.cloud_base_url = config.base_url.clone();
        channel.cloud_model = model.to_string();
    }
    channel.enabled = true;
    Ok((channel, key))
}

/// Who asked for a task and what it may use.
struct Job {
    run_id: String,
    goal: String,
    /// The conversation it was asked for in; `None` for the Skydive bar.
    session_id: Option<String>,
    channel: UseApiConfig,
    api_key: Option<String>,
    max_steps: u32,
    blocked_processes: Vec<String>,
    blocked_keywords: Vec<String>,
    workspace: PathBuf,
}

impl Job {
    fn new(config: &AppConfig, goal: &str, session_id: Option<&str>, channel: (UseApiConfig, Option<String>), max_steps: u32) -> Self {
        Self {
            run_id: uuid::Uuid::new_v4().to_string(),
            goal: goal.to_string(),
            session_id: session_id.map(str::to_string),
            channel: channel.0,
            api_key: channel.1,
            max_steps,
            blocked_processes: config.blacklist_processes.clone(),
            blocked_keywords: config.blacklist_keywords.clone(),
            workspace: PathBuf::from(&config.agent_workspace),
        }
    }

    fn source(&self) -> &'static str {
        if self.session_id.is_some() { "agent_tool" } else { "control_mode" }
    }
}

/// How a task ended.
enum End {
    Done(String),
    /// Only the user can go on: a password, a payment, a question.
    NeedsUser(String),
    /// The user said no to an action. What they say next is about something else.
    Declined(String),
    Private(String),
    Stopped { kill_switch: bool },
    Failed(String),
}

/// Has the mouse until it is dropped, also when the conversation that wanted it is cancelled half way.
struct Turn {
    app: AppHandle,
    finished: bool,
}

impl Turn {
    fn take(app: &AppHandle, job: &Job, tier: ControlSafetyTier) -> Result<Self, String> {
        {
            let mut c = COORDINATOR.lock().unwrap();
            if c.busy {
                return Err("桌面正被另一个操控任务用着，等它做完再来".to_string());
            }
            c.busy = true;
        }
        let turn = Self { app: app.clone(), finished: false };
        input_monitor::arm_control_kill_switch(tier != ControlSafetyTier::DryRun)?;
        update(app, |c| {
            (c.paused, c.aborted, c.approval) = (false, false, None);
            c.added.clear();
            c.snapshot = ControlRunSnapshot {
                run_id: job.run_id.clone(),
                source: job.source().into(),
                goal: job.goal.clone(),
                status: ControlRunStatus::Running,
                safety_tier: tier,
                active_router_tier: String::new(),
                voice_listening: c.snapshot.voice_listening,
                step: 0,
                cost_usd: 0.0,
                message: job.goal.lines().next().unwrap_or_default().into(),
                pending_approval: None,
                history: Vec::new(),
            };
        });
        annotate::prepare(app);
        Ok(turn)
    }

    fn finish(mut self, end: &End) {
        self.finished = true;
        let (status, message) = match end {
            End::Done(m) => (ControlRunStatus::Completed, m.clone()),
            End::NeedsUser(m) => (ControlRunStatus::Asking, m.clone()),
            End::Declined(m) => (ControlRunStatus::Stopped, m.clone()),
            End::Private(m) => (ControlRunStatus::BlockedPrivacy, m.clone()),
            End::Stopped { kill_switch: true } => (ControlRunStatus::AbortedKillSwitch, "已停下".into()),
            End::Stopped { kill_switch: false } => (ControlRunStatus::Stopped, "已停下".into()),
            End::Failed(m) => (ControlRunStatus::Failed, m.clone()),
        };
        update(&self.app, |c| {
            c.snapshot.status = status;
            c.snapshot.message = message;
        });
        annotate::let_go(&self.app, matches!(end, End::Done(_) | End::NeedsUser(_)));
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        input_monitor::disarm_control_kill_switch();
        if !self.finished {
            annotate::let_go(&self.app, false);
        }
        update(&self.app, |c| {
            c.busy = false;
            c.approval = None;
            c.snapshot.pending_approval = None;
            if !self.finished {
                c.snapshot.status = ControlRunStatus::Stopped;
                c.snapshot.message = "已停下".into();
            }
        });
        skydive_bar::end_hud(&self.app);
    }
}

/// Starts a task from the Skydive bar, or adds to the one that is running.
pub fn start_task_with_tier(app: AppHandle, goal: String, tier: Option<ControlSafetyTier>) -> Result<ControlRunSnapshot, String> {
    let goal = goal.trim().to_string();
    if goal.is_empty() {
        return Err("说说要做什么".to_string());
    }
    if is_busy() {
        update(&app, |c| c.added.push(goal));
        resume_run(&app);
        return Ok(current_snapshot());
    }
    // An answer to what it asked needs the question to make sense.
    let asked = current_snapshot();
    let goal = if asked.status == ControlRunStatus::Asking && asked.source == "control_mode" {
        format!("{}\n（你问过：{}；用户回答：{goal}）", asked.goal, asked.message)
    } else {
        goal
    };
    let (job, tier) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let channel = model_channel(&rt.config)?;
        let (tier, max_steps) = (tier.unwrap_or(channel.0.safety_tier), channel.0.max_steps_per_task.max(1));
        (Job::new(&rt.config, &goal, None, channel, max_steps), tier)
    };
    let turn = Turn::take(&app, &job, tier)?;
    tauri::async_runtime::spawn(async move {
        let end = work(&app, &job).await;
        turn.finish(&end);
    });
    Ok(current_snapshot())
}

/// The `ComputerUse` tool: works on `goal` over the conversation's own connection and says how it went.
pub async fn run_for_session(app: &AppHandle, session_id: &str, goal: &str, max_steps: Option<u32>) -> Result<String, String> {
    let goal = goal.trim();
    if goal.is_empty() {
        return Err("ComputerUse 需要写明要在桌面上做什么（goal）".into());
    }
    let job = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let config = &rt.config;
        let model = quick_model(config);
        if model.trim().is_empty() || config.base_url.trim().is_empty() {
            return Err("还没有可用的模型，请在「设置 → 模型与计费」里填好接口和模型".into());
        }
        let key = config.api_key_encrypted.as_deref().filter(|s| !s.is_empty()).and_then(|s| crate::win::crypto::decrypt_secret(s).ok());
        let channel = UseApiConfig {
            enabled: true,
            backend: UseApiBackend::Cloud,
            routing_mode: UseApiRoutingMode::CloudOnly,
            cloud_provider: config.provider,
            cloud_base_url: config.base_url.clone(),
            cloud_model: model.to_string(),
            ..config.use_api.clone()
        };
        let max_steps = max_steps.unwrap_or(channel.max_steps_per_task).clamp(1, channel.max_steps_per_task.max(1));
        Job::new(config, goal, Some(session_id), (channel, key), max_steps)
    };
    let turn = Turn::take(app, &job, ControlSafetyTier::GuardedAuto)?;
    skydive_bar::show_hud(app);
    let end = work(app, &job).await;
    turn.finish(&end);
    let (did, cost) = {
        let snap = current_snapshot();
        let did: Vec<String> = snap.history.iter().map(|s| format!("- {} · {}", s.action, s.outcome)).collect();
        (did.join("\n"), snap.cost_usd)
    };
    let _ = app.emit(
        "glimpse://agent-computer-use",
        AgentComputerUseProgress {
            session_id: session_id.to_string(),
            run_id: job.run_id.clone(),
            step: current_snapshot().step,
            action: "结束".into(),
            router_tier: String::new(),
            outcome: match &end {
                End::Done(told) if told.is_empty() => "做完了".into(),
                _ => current_snapshot().message,
            },
            done: true,
            status: current_snapshot().status,
        },
    );
    match end {
        End::Done(summary) if summary.is_empty() => Ok(format!("做完了\n\n做过的操作（${cost:.4}）：\n{did}")),
        End::Done(summary) => Ok(format!("{summary}\n\n做过的操作（${cost:.4}）：\n{did}")),
        End::NeedsUser(question) => Ok(format!("要用户来接一下：{question}\n\n做过的操作：\n{did}")),
        End::Declined(why) => Err(format!("{why}。不要换个办法再做。停下前做过：\n{did}")),
        End::Private(reason) => Err(reason),
        End::Stopped { .. } => Err(format!("用户停下了操控，不要重试。停下前做过：\n{did}")),
        End::Failed(why) => Err(format!("{why}\n停下前做过：\n{did}")),
    }
}

/// One look at the screen.
struct Look {
    sight: Sight,
    frame: Frame,
    window: isize,
    app: String,
    title: String,
    /// The controls took as long as they were given.
    slow: bool,
}

fn look(patience: Duration) -> Result<Look, String> {
    const MOST_CONTROLS: usize = 80;
    let (window, app, title, area) = capture::window_in_front();
    // The controls are read while the picture is taken; the taskbar is where the other windows are.
    let taskbar = std::thread::spawn(|| read_ui_elements(capture::taskbar_window(), 24, Duration::from_millis(300)));
    let started = Instant::now();
    let controls = std::thread::spawn(move || {
        let found = read_ui_elements(window, MOST_CONTROLS, patience);
        (found, started.elapsed())
    });
    let frame = capture::grab_screen(area, PICTURE_WIDTH)?;
    let (mut elements, took) = controls.join().unwrap_or_default();
    elements.extend(taskbar.join().unwrap_or_default());
    elements.retain(|e| on_area(e, area));
    let slow = took >= patience;
    Ok(Look { sight: Sight { width: frame.width, height: frame.height, area, elements }, frame, window, app, title, slow })
}

fn on_area(el: &UiElementNode, (left, top, right, bottom): (i32, i32, i32, i32)) -> bool {
    let [x, y, w, h] = el.bounding_box;
    x < right && y < bottom && x + w > left && y + h > top
}

/// Waits until the screen has answered an action and come to rest, and says whether it moved at all.
async fn settle(area: (i32, i32, i32, i32), before: &Frame, at_most: Duration) -> bool {
    const BEAT: Duration = Duration::from_millis(50);
    /// Without an answer by now there will be none.
    const NOTHING: Duration = Duration::from_millis(320);
    let started = Instant::now();
    let mut last: Option<Frame> = None;
    let mut moved = false;
    loop {
        tokio::time::sleep(BEAT).await;
        let Ok(now) = capture::grab_screen(area, GLANCE_WIDTH) else { return true };
        moved |= now.differs_from(before);
        let still = last.as_ref().is_some_and(|l| !now.differs_from(l));
        if (moved && still) || started.elapsed() >= at_most || (!moved && started.elapsed() >= NOTHING) {
            return moved;
        }
        last = Some(now);
    }
}

fn stop_wanted() -> Option<End> {
    if input_monitor::is_kill_switch_tripped() {
        return Some(End::Stopped { kill_switch: true });
    }
    COORDINATOR.lock().unwrap().aborted.then_some(End::Stopped { kill_switch: false })
}

/// Comes back when the task is to stop.
async fn stopped() -> End {
    loop {
        if let Some(end) = stop_wanted() {
            return end;
        }
        let _ = tokio::time::timeout(Duration::from_millis(250), input_monitor::control_interrupt_notify().notified()).await;
    }
}

/// Lets the user finish what they do with their own hands, and holds while they want it held. `true` when it waited.
async fn give_way(app: &AppHandle) -> Result<bool, End> {
    let mut waited = false;
    let said = COORDINATOR.lock().unwrap().snapshot.message.clone();
    loop {
        if let Some(end) = stop_wanted() {
            return Err(end);
        }
        let held = COORDINATOR.lock().unwrap().paused;
        if !held && input_monitor::hand_idle_ms() >= HANDS_OFF_MS {
            break;
        }
        if !waited && !held {
            update(app, |c| {
                c.snapshot.status = ControlRunStatus::PausedTakeover;
                c.snapshot.message = "你在用鼠标，停手就继续".into();
            });
        }
        waited = true;
        let _ = tokio::time::timeout(Duration::from_millis(150), input_monitor::control_interrupt_notify().notified()).await;
    }
    if waited {
        update(app, |c| {
            c.snapshot.status = ControlRunStatus::Running;
            c.snapshot.message = said;
        });
    }
    Ok(waited)
}

/// Asks for a yes in the bar. Nobody there to give one counts as a no.
async fn consent(app: &AppHandle, action: &str, reason: &str, seen: &Look, spot: Option<(i32, i32)>) -> Result<bool, End> {
    const PATIENCE: Duration = Duration::from_secs(120);
    let (tx, rx) = oneshot::channel();
    update(app, |c| {
        c.approval = Some(tx);
        c.snapshot.status = ControlRunStatus::WaitingApproval;
        c.snapshot.pending_approval = Some(ControlApprovalPending { action: action.into(), reason: reason.into() });
    });
    if let Some(spot) = spot {
        annotate::draw(app, seen.sight.area, &Drawing::at(Shape::Box, seen.sight.around(spot), action));
    }
    let yes = tokio::select! {
        answer = tokio::time::timeout(PATIENCE, rx) => matches!(answer, Ok(Ok(true))),
        end = stopped() => return Err(end),
    };
    annotate::next_step(app);
    // The click on 允许 was theirs, not a hand on the wheel.
    input_monitor::forget_hand();
    update(app, |c| {
        c.approval = None;
        c.snapshot.pending_approval = None;
        c.snapshot.status = ControlRunStatus::Running;
    });
    Ok(yes)
}

/// Our own big windows would be in the picture and under the mouse.
fn clear_the_view(app: &AppHandle) {
    if app.get_webview_window("panel").is_some_and(|w| w.is_visible().unwrap_or(false)) {
        crate::state::close_panel_window(app);
    }
    if let Some(w) = app.get_window(crate::win::window_coordinator::LABEL) {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
            let _ = w.minimize();
        }
    }
}

async fn work(app: &AppHandle, job: &Job) -> End {
    clear_the_view(app);
    if let Some(end) = at_once(app, job).await {
        return end;
    }
    match rounds(app, job).await {
        Ok(end) | Err(end) => end,
    }
}

fn as_administrator(title: &str) -> String {
    format!("「{title}」是以管理员身份运行的，Windows 不让 Glimpse 操作它。用普通方式重新打开它，或者以管理员身份运行 Glimpse")
}

/// A goal that is one action: done without a model. `None` when that did not work out.
async fn at_once(app: &AppHandle, job: &Job) -> Option<End> {
    let action = instant(&job.goal)?;
    if COORDINATOR.lock().unwrap().snapshot.safety_tier != ControlSafetyTier::GuardedAuto {
        return None;
    }
    let started = Instant::now();
    let (window, process, title, _) = capture::window_in_front();
    if action.types() {
        let private = safety::private_window(&process, &title, &job.blocked_processes, &job.blocked_keywords);
        if private.is_none() && capture::out_of_reach(window, None) {
            return Some(End::Failed(as_administrator(&title)));
        }
        if private.is_some() || safety::needs_consent(&action, None, &process, &title, &job.workspace).is_some() {
            return None;
        }
    }
    update(app, |c| c.snapshot.message = action.describe(None));
    let done = perform(&action, window).await.ok()?;
    note(app, job, 1, &Step { action, label: None }, "", "local_rule", (&process, &title), started, &done);
    Some(End::Done(String::new()))
}

async fn rounds(app: &AppHandle, job: &Job) -> Result<End, End> {
    let mut planner = Planner::new(&job.channel, job.api_key.as_deref());
    let mut patience = Duration::from_millis(700);
    let mut done_so_far: Vec<String> = Vec::new();
    let mut added: Vec<String> = Vec::new();
    let mut stuck = 0;
    let mut errors = 0;

    for round in 1..=job.max_steps {
        let guide = current_snapshot().safety_tier == ControlSafetyTier::DryRun;
        give_way(app).await?;
        if let Some(reason) = quota::check_computer_use_budget(0, 0, (planner.cost_usd * 1_000_000.0) as u64, job.channel.max_cost_usd_per_task) {
            return Ok(End::Failed(reason));
        }
        let started = Instant::now();
        let seen = look_off_thread(patience).await?;
        if seen.slow {
            patience = Duration::from_millis(250);
        }
        // A window that is the user's own business is not even shown to the model.
        if let Some(reason) = safety::private_window(&seen.app, &seen.title, &job.blocked_processes, &job.blocked_keywords) {
            return Ok(End::Private(reason));
        }
        let jpeg = seen.frame.jpeg_base64().map_err(End::Failed)?;
        let mut new = std::mem::take(&mut COORDINATOR.lock().unwrap().added);
        added.append(&mut new);
        let windows: Vec<String> = capture::open_windows()
            .into_iter()
            .filter(|(_, p, t)| safety::private_window(p, t, &job.blocked_processes, &job.blocked_keywords).is_none())
            .map(|(_, _, t)| t.chars().take(50).collect())
            .take(12)
            .collect();
        let drawn = annotate::named();
        let looked_ms = started.elapsed().as_millis();
        let question = Question {
            goal: &job.goal,
            added: &added,
            done_so_far: &done_so_far[done_so_far.len().saturating_sub(14)..],
            app: &seen.app,
            title: &seen.title,
            windows: &windows,
            sight: &seen.sight,
            jpeg_base64: &jpeg,
            drawn: &drawn,
            stuck,
            guide,
        };
        let asked = Instant::now();
        // The plan is carried out while the rest of it is still being written.
        let mut log = RoundLog { count: done_so_far.len(), ..RoundLog::default() };
        let (answer, over) = {
            let (tell, mut heard) = mpsc::unbounded_channel();
            let mut asking = pin!(planner.ask(app, job.channel.routing_mode, &question, job.session_id.as_deref(), tell));
            let mut acting = pin!(carry_out(app, job, round, &seen, started, &mut heard, &mut log));
            let mut answer = None;
            let over = loop {
                tokio::select! {
                    end = stopped() => return Err(end),
                    a = &mut asking, if answer.is_none() => {
                        crate::storage::logs::append(
                            "control",
                            &format!("第 {round} 轮：看屏 {looked_ms}ms，{} 个控件，图 {}KB，模型 {}ms", seen.sight.elements.len(), jpeg.len() * 3 / 4096, asked.elapsed().as_millis()),
                        );
                        answer = Some(a);
                    }
                    over = &mut acting => break over?,
                }
            };
            if answer.is_none() {
                // It has what it needs; the last words only bring the bill.
                let _ = tokio::time::timeout(Duration::from_millis(800), asking).await;
            }
            (answer, over)
        };
        update(app, |c| {
            c.snapshot.step = round;
            c.snapshot.cost_usd = planner.cost_usd;
        });
        if let Some(end) = over {
            return Ok(end);
        }
        if let (Some(Err(e)), true) = (answer, log.did.is_empty()) {
            return Ok(End::Failed(e));
        }
        done_so_far.append(&mut log.did);
        if let Some(why) = log.failed {
            errors += 1;
            if errors >= 5 {
                return Ok(End::Failed(format!("试了几次都没做成：{why}")));
            }
        }
        if guide {
            until_done_by_hand(app, &seen).await?;
            continue;
        }
        let Some(before) = &log.before else { continue };
        let at_most = Duration::from_millis(if log.opened { 2500 } else { 1100 });
        let moved = settle(seen.sight.area, before, at_most).await;
        stuck = if moved { 0 } else { stuck + 1 };
        if !moved {
            if let Some(last) = done_so_far.last_mut() {
                last.push_str("（画面没有变化）");
            }
        }
    }
    Ok(End::Failed(format!("做了 {} 轮还没做完", job.max_steps)))
}

/// What came of a round.
#[derive(Default)]
struct RoundLog {
    /// Lines written in the rounds before.
    count: usize,
    did: Vec<String>,
    failed: Option<String>,
    /// An app or a page was opened, which takes longer to show.
    opened: bool,
    /// The screen before the first action that touched it.
    before: Option<Frame>,
}

impl RoundLog {
    fn add(&mut self, line: &str) {
        self.did.push(format!("{}. {line}", self.count + self.did.len() + 1));
    }
}

/// Does what is heard of a plan, action by action. `Some` when that ends the task.
async fn carry_out(
    app: &AppHandle,
    job: &Job,
    round: u32,
    seen: &Look,
    started: Instant,
    heard: &mut mpsc::UnboundedReceiver<Heard>,
    log: &mut RoundLog,
) -> Result<Option<End>, End> {
    let live_tier = current_snapshot().safety_tier;
    let guide = live_tier == ControlSafetyTier::DryRun;
    let (mut window, mut process, mut title) = (seen.window, seen.app.clone(), seen.title.clone());
    let (mut tier, mut say) = ("", String::new());
    let mut first = true;
    while let Some(next) = heard.recv().await {
        let step = match next {
            Heard::From(connection) => {
                tier = connection;
                update(app, |c| c.snapshot.active_router_tier = tier.into());
                continue;
            }
            Heard::Say(line) => {
                update(app, |c| c.snapshot.message = line.clone());
                say = line;
                continue;
            }
            Heard::Do(step) => step,
        };
        match &step.action {
            ActionPrimitive::Done { summary } => {
                note(app, job, round, &step, &say, tier, (&process, &title), started, summary);
                return Ok(Some(End::Done(summary.clone())));
            }
            ActionPrimitive::AskHuman { question } => return Ok(Some(End::NeedsUser(question.clone()))),
            _ => {}
        }
        if first {
            // What was drawn for the step before has been read.
            annotate::next_step(app);
        }
        let said = step.action.describe(step.label.as_deref());
        if guide || step.action.draws() {
            let mut outcome = "画出来了";
            match &step.action {
                ActionPrimitive::Mark(drawing) => {
                    if !annotate::draw(app, seen.sight.area, drawing) {
                        outcome = "没有这个 id 的批注，新画要写位置";
                    }
                }
                ActionPrimitive::Unmark => annotate::clear(app),
                // The user does it themselves: show them where.
                other => match other.spot() {
                    Some(spot) => {
                        annotate::draw(app, seen.sight.area, &Drawing::at(Shape::Circle, seen.sight.around(spot), &said));
                    }
                    None if say.is_empty() => update(app, |c| c.snapshot.message = said.clone()),
                    None => {}
                },
            }
            note(app, job, round, &step, &say, tier, (&process, &title), started, outcome);
            log.add(&if guide { format!("指给用户看：{said}") } else { format!("{said} → {outcome}") });
            // One drawing after the other, as a hand would.
            tokio::time::sleep(Duration::from_millis(450)).await;
            first = false;
            continue;
        }
        if first {
            // The user may have changed the screen while the model was thinking.
            if give_way(app).await? && capture::grab_screen(seen.sight.area, PICTURE_WIDTH).is_ok_and(|f| f.differs_from(&seen.frame)) {
                log.add("（用户自己动了一下，画面变了）");
                return Ok(None);
            }
            first = false;
        } else {
            // The first action may have brought up another window.
            let (now, app_name, now_title, _) = capture::window_in_front();
            (window, process, title) = (now, app_name, now_title);
            if let Some(reason) = safety::private_window(&process, &title, &job.blocked_processes, &job.blocked_keywords) {
                return Ok(Some(End::Private(reason)));
            }
            if give_way(app).await? {
                return Ok(None);
            }
        }
        if (step.action.types() || step.action.spot().is_some()) && capture::out_of_reach(window, step.action.spot()) {
            return Ok(Some(End::Failed(as_administrator(&title))));
        }
        let wary = safety::needs_consent(&step.action, step.label.as_deref(), &process, &title, &job.workspace);
        let ask = wary.or_else(|| (live_tier == ControlSafetyTier::ConfirmEvery).then(|| "每一步都先问你".to_string()));
        if let Some(reason) = ask {
            if !consent(app, &said, &reason, seen, step.action.spot()).await? {
                note(app, job, round, &step, &say, tier, (&process, &title), started, "没有得到同意");
                return Ok(Some(End::Declined(format!("「{said}」没有得到同意，先停在这里"))));
            }
        }
        // The pointer sets off first, to be there when it happens.
        annotate::act(app, seen.sight.area, &step.action);
        if log.before.is_none() {
            log.before = capture::grab_screen(seen.sight.area, GLANCE_WIDTH).ok();
        }
        let outcome = perform(&step.action, window).await;
        let line = match &outcome {
            Ok(out) => out.clone(),
            Err(e) => format!("没做成：{e}"),
        };
        note(app, job, round, &step, &say, tier, (&process, &title), started, &line);
        log.add(&format!("{said} → {line}"));
        log.opened |= matches!(step.action, ActionPrimitive::OpenApp { .. } | ActionPrimitive::OpenUrl { .. });
        if outcome.is_err() {
            log.failed = Some(line);
            return Ok(None);
        }
        // What comes next may be clicked on something that is only now appearing.
        let pause = if step.action.types() { 30 } else { 80 };
        tokio::time::sleep(Duration::from_millis(pause)).await;
    }
    Ok(None)
}

/// Waits until the user has done the step they were shown: their hands moved, let go, and the screen is another one.
/// Something they say to it also ends the wait.
async fn until_done_by_hand(app: &AppHandle, seen: &Look) -> Result<(), End> {
    /// Hands that never moved count as off for ages.
    const LONG_AGO_MS: u64 = 3_600_000;
    input_monitor::forget_hand();
    let mut acted = !input_monitor::raw_input_monitor_ready();
    let before = capture::grab_screen(seen.sight.area, GLANCE_WIDTH).ok();
    loop {
        tokio::select! {
            end = stopped() => return Err(end),
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
        if !COORDINATOR.lock().unwrap().added.is_empty() {
            return Ok(());
        }
        let idle = input_monitor::hand_idle_ms();
        acted |= idle < LONG_AGO_MS;
        if !acted || idle < HANDS_OFF_MS {
            continue;
        }
        let Some(before) = &before else { return Ok(()) };
        if capture::grab_screen(seen.sight.area, GLANCE_WIDTH).is_ok_and(|now| now.differs_from(before)) {
            annotate::next_step(app);
            return Ok(());
        }
    }
}

async fn look_off_thread(patience: Duration) -> Result<Look, End> {
    tauri::async_runtime::spawn_blocking(move || look(patience))
        .await
        .map_err(|e| End::Failed(format!("看屏幕时出错：{e}")))?
        .map_err(End::Failed)
}

/// Writes an action down: for the bar, for the conversation and for the audit log.
#[allow(clippy::too_many_arguments)]
fn note(app: &AppHandle, job: &Job, round: u32, step: &Step, say: &str, tier: &str, window: (&str, &str), started: Instant, outcome: &str) {
    let action = step.action.describe(step.label.as_deref());
    update(app, |c| {
        c.snapshot.history.push(ControlStepView {
            step: round,
            action: action.clone(),
            thought: say.to_string(),
            dry_run: false,
            router_tier: tier.to_string(),
            outcome: outcome.to_string(),
        });
    });
    if let Some(session_id) = &job.session_id {
        let _ = app.emit(
            "glimpse://agent-computer-use",
            AgentComputerUseProgress {
                session_id: session_id.clone(),
                run_id: job.run_id.clone(),
                step: round,
                action: action.clone(),
                router_tier: tier.to_string(),
                outcome: outcome.to_string(),
                done: false,
                status: ControlRunStatus::Running,
            },
        );
    }
    let typed = match &step.action {
        ActionPrimitive::Type { text } => Some(audit::redact_sensitive_input(text, window.0, window.1, false)),
        _ => None,
    };
    // The words typed are in a column of their own, with secrets taken out.
    let kind = if typed.is_some() { "输入文字".to_string() } else { action };
    let place = step.action.spot().map(|(x, y)| format!("{x},{y}"));
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    let _ = audit::record_entry(
        &conn,
        &job.run_id,
        job.source(),
        job.session_id.as_deref(),
        round,
        &job.goal,
        &kind,
        &format!("{} · {}", window.0, window.1),
        step.label.as_deref(),
        place.as_deref(),
        typed.as_deref(),
        tier,
        started.elapsed().as_millis() as u64,
        outcome,
    );
}

/// Does one action. `window` is the one the user works in: the keys have to end up there, not in our own bar.
async fn perform(action: &ActionPrimitive, window: isize) -> Result<String, String> {
    const DONE: &str = "好了";
    if let ActionPrimitive::Wait { ms } = action {
        tokio::time::sleep(Duration::from_millis(*ms)).await;
        return Ok(DONE.into());
    }
    let action = action.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if action.types() && window != 0 && computer_input::we_are_in_front() {
            computer_input::bring_to_front(window);
            std::thread::sleep(Duration::from_millis(60));
        }
        let _aside = action.spot().map(|(x, y)| capture::step_aside(x, y));
        match &action {
            ActionPrimitive::Click { x, y, button } => computer_input::inject_click(*x, *y, button)?,
            ActionPrimitive::DoubleClick { x, y } => computer_input::inject_double_click(*x, *y)?,
            ActionPrimitive::Drag { from_x, from_y, to_x, to_y } => computer_input::inject_drag(*from_x, *from_y, *to_x, *to_y)?,
            ActionPrimitive::Type { text } => computer_input::inject_type(text)?,
            ActionPrimitive::KeyCombo { keys } => computer_input::inject_key_combo(keys)?,
            // The wheel counts away from the user as up.
            ActionPrimitive::Scroll { x, y, right, down } => computer_input::inject_scroll(*x, *y, *right, -*down)?,
            ActionPrimitive::FocusWindow { title } => {
                return computer_input::focus_window_by_title(title).map(|t| format!("到了「{t}」"));
            }
            ActionPrimitive::OpenApp { name } => return open_app(name),
            ActionPrimitive::OpenUrl { url } => {
                let before = capture::open_windows();
                crate::engine::browser::open_external(url)?;
                bring_up_what_opened(&before);
            }
            ActionPrimitive::Wait { .. }
            | ActionPrimitive::Mark(_)
            | ActionPrimitive::Unmark
            | ActionPrimitive::Done { .. }
            | ActionPrimitive::AskHuman { .. } => {}
        }
        Ok(DONE.to_string())
    })
    .await
    .map_err(|e| format!("执行时出错：{e}"))?
}

fn open_app(name: &str) -> Result<String, String> {
    let before = capture::open_windows();
    let Some(found) = apps::find(name) else {
        // Not in the Start menu, but it may be running.
        return computer_input::focus_window_by_title(name)
            .map(|t| format!("到了「{t}」"))
            .map_err(|_| format!("开始菜单里没有「{name}」"));
    };
    apps::start(&found)?;
    bring_up_what_opened(&before);
    Ok(format!("{}打开了", found.name))
}

/// Windows leaves what a program in the background starts behind the other windows.
fn bring_up_what_opened(before: &[(isize, String, String)]) {
    const PATIENCE: Duration = Duration::from_millis(4000);
    let front = capture::window_in_front().0;
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(60));
        // It was already running and came to the front by itself.
        if capture::window_in_front().0 != front {
            return;
        }
        if let Some((new, ..)) = capture::open_windows().iter().find(|(h, ..)| !before.iter().any(|(b, ..)| b == h)) {
            computer_input::bring_to_front(*new);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_channel_borrows_what_it_lacks_from_the_main_connection() {
        let secret = |s: &str| Some(crate::win::crypto::encrypt_secret(s).unwrap());
        let main = AppConfig {
            base_url: "https://main.example/v1".into(),
            light_model: "main-model".into(),
            deep_model: "slow-model".into(),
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
    fn controls_on_another_screen_are_left_out() {
        let el = |bounding_box| UiElementNode { role: "button".into(), name: "x".into(), bounding_box };
        let area = (0, 0, 1920, 1080);
        assert!(on_area(&el([1900, 10, 60, 30]), area));
        assert!(!on_area(&el([1920, 10, 60, 30]), area));
        assert!(!on_area(&el([-80, 10, 60, 30]), area));
    }

    /// How long a look takes here and what it brings.
    #[test]
    #[ignore = "needs a desktop"]
    fn a_look_is_quick() {
        for _ in 0..3 {
            let started = Instant::now();
            let seen = look(Duration::from_millis(700)).unwrap();
            println!("{:?} 控件 {} 窗口 {} {}x{}", started.elapsed(), seen.sight.elements.len(), seen.app, seen.sight.width, seen.sight.height);
        }
    }
}
