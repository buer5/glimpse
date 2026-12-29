//! Works the desktop for the user: look at the screen, ask the model what to do, do it, look again. One loop serves the
//! Skydive bar and the `ComputerUse` tool of chats, agents, bots and routines, and one task at a time has the mouse.
//!
//! `Esc` twice stops it at once. When the user takes the mouse or the keyboard it waits and goes on by itself once
//! they let go.

pub mod audit;
mod epoch;
pub mod lesson;
mod live;
mod planner;
pub mod protocol;
pub mod safety;
pub mod transport;

use crate::llm::quota;
use crate::state::AppState;
use crate::storage::config::{
    AppConfig, ControlSafetyTier, UseApiBackend, UseApiConfig, UseApiRoutingMode,
};
use crate::win::capture;
use crate::win::screen_feed::{Area, Feed, Shot};
use crate::win::ui_text::{read_ui_elements, UiElementNode};
use crate::win::{annotate, apps, computer_input, input_monitor, skydive_bar, spotlight};
use planner::{Planner, Question};
use protocol::{instant, ActionPrimitive, Drawing, Heard, Shape, Sight, Step};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};

/// What the model is told about the `ComputerUse` tool, wherever it is offered.
pub const TOOL_DESCRIPTION: &str = "看着屏幕、用鼠标和键盘直接操作用户电脑上的软件和窗口：打开应用、点按钮、填内容、翻页，做完回报结果。马上能用，直接交代要做的事，不用先测试或演练";
pub const GOAL_DESCRIPTION: &str = "要做的整件事：在哪个应用里、做什么、做到什么算完成。一次说全，不要拆成一步一次调用。用户录过的操作，写「运行 录制的名字」就照着做";

/// The user has let go once their hands were off this long.
const HANDS_OFF_MS: u64 = 1200;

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
    /// The user is talking: until when to wait for their words.
    hearing: Option<Instant>,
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
    hearing: None,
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

/// Switches between showing (Guide) and doing (Drive), also in the middle of a task: the next step is done the new way.
pub fn set_safety_tier_live(app: &AppHandle, tier: ControlSafetyTier) -> Result<(), String> {
    if is_busy() && tier != ControlSafetyTier::DryRun && !input_monitor::raw_input_monitor_ready() {
        return Err("急停监听没有就绪，不能直接动手".into());
    }
    let turned = update(app, |c| std::mem::replace(&mut c.snapshot.safety_tier, tier) != tier && c.busy);
    if turned {
        epoch::next();
    }
    Ok(())
}

pub fn pause_run(app: &AppHandle, reason: Option<&str>) {
    let busy = update(app, |c| {
        c.hearing = None;
        if c.busy {
            c.paused = true;
            c.snapshot.status = ControlRunStatus::PausedTakeover;
            c.snapshot.message = reason.unwrap_or("已暂停").to_string();
        }
        c.busy
    });
    if busy {
        epoch::next();
    }
}

/// The user starts to talk while Skydive works: what it had planned is dropped, and it waits for what they say.
pub fn barge_in(app: &AppHandle) {
    /// Longer than it takes to write down a sentence.
    const WORDS: Duration = Duration::from_secs(8);
    if !skydive_bar::is_visible() || !is_busy() {
        return;
    }
    // What is said while a yes is wanted may well be the answer.
    let first = update(app, |c| c.approval.is_none() && c.hearing.replace(Instant::now() + WORDS).is_none());
    if first {
        epoch::next();
    }
}

/// What the microphone hears while Skydive listens, 16 kHz.
pub fn hear(samples: &[f32]) {
    if skydive_bar::is_visible() {
        live::hear(samples);
    }
}

/// They are done, and nothing came of it.
pub fn heard_nothing(app: &AppHandle) {
    if COORDINATOR.lock().unwrap().hearing.is_some() {
        update(app, |c| c.hearing = None);
        wake();
    }
}

pub fn resume_run(app: &AppHandle) {
    input_monitor::forget_hand();
    update(app, |c| {
        (c.paused, c.hearing) = (false, None);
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

/// A yes to a risky action has to come from a hand on the mouse, the keyboard or the screen. `touched` tells that the
/// button was pressed with a finger or a pen, which are no mouse to Windows.
pub fn respond_approval(app: &AppHandle, approved: bool, touched: bool) -> Result<(), String> {
    const JUST_NOW_MS: u64 = 1500;
    let by_hand = touched || !input_monitor::raw_input_monitor_ready() || input_monitor::pressed_ms_ago() <= JUST_NOW_MS;
    if approved && !by_hand {
        return Err("这一步要你亲手点「允许」".into());
    }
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
    } else if let (true, Some(yes)) = (current_snapshot().pending_approval.is_some(), crate::engine::voice_text::parse_approval_voice(clean)) {
        respond_approval(app, yes, false)?;
    } else if !clean.is_empty() {
        start_task_with_tier(app.clone(), clean.to_string(), None)?;
    }
    heard_nothing(app);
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
#[derive(Clone)]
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

    /// Another goal on the way, under the same name.
    fn with(&self, goal: String, max_steps: u32) -> Self {
        Self { goal, max_steps, ..self.clone() }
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
        if lesson::is_recording() {
            return Err("正在录你的操作，停下录制再来".to_string());
        }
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
            c.hearing = None;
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
        epoch::next();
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
    shot: Arc<Shot>,
    window: isize,
    app: String,
    title: String,
}

/// The controls on the screen that can be told to the model, and after them the ones without a name; how many can be told,
/// and how many of those are in the window itself.
fn controls(window: isize, part: Area, patience: Duration) -> (Vec<UiElementNode>, usize, usize) {
    const MOST: usize = 160;
    const MOST_LISTED: usize = 80;
    // The taskbar is where the other windows are.
    let taskbar = std::thread::spawn(|| read_ui_elements(capture::taskbar_window(), 24, Duration::from_millis(300)));
    let (mut listed, mut nameless): (Vec<_>, Vec<_>) = read_ui_elements(window, MOST, patience)
        .into_iter()
        .filter(|e| on_area(e, part))
        // A box to type in is worth telling without a name; any other control without one says nothing.
        .partition(|e| !e.name.is_empty() || matches!(e.role.as_str(), "input" | "document"));
    listed.truncate(MOST_LISTED);
    let of_window = listed.len();
    listed.extend(taskbar.join().unwrap_or_default().into_iter().filter(|e| on_area(e, part) && !e.name.is_empty()));
    let count = listed.len();
    listed.append(&mut nameless);
    (listed, count, of_window)
}

fn on_area(el: &UiElementNode, (left, top, right, bottom): Area) -> bool {
    let [x, y, w, h] = el.bounding_box;
    x < right && y < bottom && x + w > left && y + h > top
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
        let (held, hearing) = {
            let c = COORDINATOR.lock().unwrap();
            (c.paused, c.hearing.is_some_and(|until| Instant::now() < until))
        };
        if !held && !hearing && input_monitor::hand_idle_ms() >= HANDS_OFF_MS {
            break;
        }
        if !waited && !held {
            update(app, |c| {
                c.snapshot.status = ControlRunStatus::PausedTakeover;
                c.snapshot.message = if hearing { "在听你说" } else { "你在用鼠标，停手就继续" }.into();
            });
        }
        waited = true;
        let _ = tokio::time::timeout(Duration::from_millis(150), input_monitor::control_interrupt_notify().notified()).await;
    }
    if waited {
        update(app, |c| {
            c.hearing = None;
            c.snapshot.status = ControlRunStatus::Running;
            c.snapshot.message = said;
        });
    }
    Ok(waited)
}

/// Why the screen is not to be looked at just now, and whether that passes by itself once the user is done there.
fn closed(job: &Job, process: &str, title: &str) -> Option<(String, bool)> {
    if capture::desk_is_taken() {
        return Some(("屏幕锁着，或者 Windows 在等你授权".into(), true));
    }
    let why = safety::private_window(process, title, &job.blocked_processes, &job.blocked_keywords)?;
    Some((why, safety::is_their_turn(process)))
}

/// Holds, with the screen dark, while the user enters a password or answers Windows.
async fn until_open(app: &AppHandle, job: &Job) -> Result<(), End> {
    const PATIENCE: Duration = Duration::from_secs(180);
    let started = Instant::now();
    loop {
        let (_, process, title, _) = capture::window_in_front();
        let Some((why, passes)) = closed(job, &process, &title) else { break };
        if !passes || started.elapsed() > PATIENCE {
            return Err(End::Private(why));
        }
        update(app, |c| {
            c.snapshot.status = ControlRunStatus::PausedTakeover;
            c.snapshot.message = "先停一下看屏，等你处理完密码或授权".into();
        });
        tokio::select! {
            end = stopped() => return Err(end),
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
    }
    input_monitor::forget_hand();
    update(app, |c| c.snapshot.status = ControlRunStatus::Running);
    Ok(())
}

/// Asks for a yes in the bar. Nobody there to give one counts as a no; `None` when the user said something else instead.
async fn consent(app: &AppHandle, turn: u64, action: &str, reason: &str, place: Option<(Area, [i32; 4])>) -> Result<Option<bool>, End> {
    const PATIENCE: Duration = Duration::from_secs(120);
    let (tx, rx) = oneshot::channel();
    update(app, |c| {
        c.approval = Some(tx);
        c.snapshot.status = ControlRunStatus::WaitingApproval;
        c.snapshot.pending_approval = Some(ControlApprovalPending { action: action.into(), reason: reason.into() });
    });
    if let Some((area, around)) = place {
        annotate::draw(app, area, &Drawing::at(Shape::Box, around, action));
    }
    let yes = tokio::select! {
        answer = tokio::time::timeout(PATIENCE, rx) => Some(matches!(answer, Ok(Ok(true)))),
        _ = epoch::over(turn) => None,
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
    if let Some(shown) = lesson::asked_for(app, &job.goal) {
        return lesson::replay(app, job, &shown).await;
    }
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
    let done = perform(&action, window, false).await.ok()?;
    note(app, job, 1, &Step { action, label: None }, "", "local_rule", (&process, &title), started, &done);
    Some(End::Done(String::new()))
}

async fn rounds(app: &AppHandle, job: &Job) -> Result<End, End> {
    /// With fewer the window is mostly a picture itself.
    const ENOUGH_CONTROLS: usize = 8;
    /// Numbers the pictures, across all tasks.
    static PICTURES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut planner = Planner::new(&job.channel, job.api_key.as_deref());
    let (processes, keywords) = (job.blocked_processes.clone(), job.blocked_keywords.clone());
    let feed = Feed::open(capture::window_in_front().3, move |process, title| {
        capture::desk_is_taken() || safety::private_window(process, title, &processes, &keywords).is_some()
    });
    let mut patience = Duration::from_millis(700);
    let mut done_so_far: Vec<String> = Vec::new();
    let mut added: Vec<String> = Vec::new();
    let mut closer: Option<Area> = None;
    let mut last_shown: Option<(u64, Arc<Shot>)> = None;
    let mut leapt = false;
    let mut must_see = false;
    let mut stuck = 0;
    let mut errors = 0;

    for round in 1..=job.max_steps {
        give_way(app).await?;
        // Everything from here on belongs to this turn. What the user says later ends it.
        let turn = epoch::now();
        let guide = current_snapshot().safety_tier == ControlSafetyTier::DryRun;
        if let Some(reason) = quota::check_computer_use_budget(0, 0, planner.against_limit, job.channel.max_cost_usd_per_task) {
            return Ok(End::Failed(reason));
        }
        let (mut window, mut process, mut title, mut area) = capture::window_in_front();
        // A window that is the user's own business is not even shown to the model.
        if let Some((reason, passes)) = closed(job, &process, &title) {
            if !passes || round == 1 {
                return Ok(End::Private(reason));
            }
            until_open(app, job).await?;
            (window, process, title, area) = capture::window_in_front();
        }
        if round == 1 {
            planner.warm_up(app, job.channel.routing_mode);
        }
        let started = Instant::now();
        // Also where a monitor was turned off, or shows another size than a moment ago.
        feed.follow(area);
        let part = closer.take().filter(|p| p.0 >= area.0 && p.1 >= area.1 && p.2 <= area.2 && p.3 <= area.3);
        let reading = tauri::async_runtime::spawn_blocking(move || {
            let started = Instant::now();
            (controls(window, part.unwrap_or(area), patience), started.elapsed() >= patience)
        });
        let Ok(shot) = feed.picture().await else {
            if feed.hidden() {
                until_open(app, job).await?;
                continue;
            }
            return Ok(End::Failed("读不到屏幕".into()));
        };
        let room = planner.room();
        let near = match part {
            Some(part) => Some(feed.close_up(part).await.map_err(End::Failed)?),
            None => None,
        };
        let jpeg = near.as_ref().unwrap_or(&shot.frame).jpeg(room).map_err(End::Failed)?;
        // A screen that stood still is not sent to a live session again.
        let picture = match &last_shown {
            Some((id, before)) if near.is_none() && Arc::ptr_eq(before, &shot) => *id,
            _ => PICTURES.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        };
        last_shown = near.is_none().then(|| (picture, shot.clone()));
        planner.show(&jpeg, picture);
        let ((elements, listed, of_window), slow) = reading.await.map_err(|e| End::Failed(format!("看屏幕时出错：{e}")))?;
        if slow {
            patience = Duration::from_millis(250);
        }
        let seen = Look { sight: Sight { area: part.unwrap_or(area), elements, listed }, shot, window, app: process, title };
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
            jpeg: &jpeg,
            picture,
            enlarged: part.is_some(),
            can_do_without: !guide && !must_see && stuck == 0 && part.is_none() && of_window >= ENOUGH_CONTROLS,
            drawn: &drawn,
            stuck,
            guide,
        };
        let asked = Instant::now();
        // The plan is carried out while the rest of it is still being written.
        let mut log = RoundLog { count: done_so_far.len(), leapt, ..RoundLog::default() };
        let (answer, over) = {
            let (tell, mut heard) = mpsc::unbounded_channel();
            let mut asking = Some(Box::pin(planner.ask(app, job.channel.routing_mode, &question, job.session_id.as_deref(), tell)));
            let mut acting = pin!(carry_out(app, job, &feed, turn, round, &seen, started, &mut heard, &mut log));
            let mut answer = None;
            let over = loop {
                tokio::select! {
                    end = stopped() => return Err(end),
                    // Nobody waits for a plan whose turn is over: the action under way is finished, the rest is dropped.
                    _ = epoch::over(turn), if asking.is_some() => asking = None,
                    a = async { asking.as_mut().expect("still asking").await }, if asking.is_some() => {
                        crate::storage::logs::append(
                            "control",
                            &format!("第 {round} 轮：看屏 {looked_ms}ms，{listed} 个控件，图 {}KB，模型 {}ms", jpeg.len() / 1024, asked.elapsed().as_millis()),
                        );
                        answer = Some(a);
                        asking = None;
                    }
                    over = &mut acting => break over?,
                }
            };
            if let (Some(asking), Some(_)) = (asking, &over) {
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
        leapt = log.stale;
        closer = log.closer;
        must_see = log.must_see;
        if let Some(why) = log.failed {
            errors += 1;
            if errors >= 5 {
                return Ok(End::Failed(format!("试了几次都没做成：{why}")));
            }
        }
        if guide {
            until_done_by_hand(app, &feed, turn, &seen).await?;
            continue;
        }
        let Some((first, last)) = log.acted else { continue };
        let at_most = Duration::from_millis(if log.opened { 2500 } else { 900 });
        let moved = feed.settled(first, last, at_most).await;
        stuck = if moved { 0 } else { stuck + 1 };
        if !moved {
            if let Some(last) = done_so_far.last_mut() {
                last.push_str("（画面没有变化）");
            }
            // It may have missed something small.
            closer = closer.or(log.missed);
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
    /// When the first and the last action that touched the screen were about to happen.
    acted: Option<(Instant, Instant)>,
    /// The model could not go on without a picture.
    must_see: bool,
    /// The part of the screen to look at more closely.
    closer: Option<Area>,
    /// Where a click went that hit nothing known.
    missed: Option<Area>,
    /// The round before was given up because the screen had changed. A screen that never rests is worked all the same.
    leapt: bool,
    stale: bool,
}

impl RoundLog {
    fn add(&mut self, line: &str) {
        self.did.push(format!("{}. {line}", self.count + self.did.len() + 1));
    }
}

/// Does what is heard of a plan, action by action. `Some` when that ends the task.
#[allow(clippy::too_many_arguments)]
async fn carry_out(
    app: &AppHandle,
    job: &Job,
    feed: &Feed,
    turn: u64,
    round: u32,
    seen: &Look,
    started: Instant,
    heard: &mut mpsc::UnboundedReceiver<Heard>,
    log: &mut RoundLog,
) -> Result<Option<End>, End> {
    let live_tier = current_snapshot().safety_tier;
    let guide = live_tier == ControlSafetyTier::DryRun;
    let (mut process, mut title) = (seen.app.clone(), seen.title.clone());
    let (mut tier, mut say) = ("", String::new());
    let mut first = true;
    while let Some(next) = heard.recv().await {
        if epoch::now() != turn {
            log.add("（用户插话了，后面的动作没有做）");
            return Ok(None);
        }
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
            ActionPrimitive::Look => {
                log.must_see = true;
                return Ok(None);
            }
            ActionPrimitive::Zoom { x, y } => {
                log.closer = Some(seen.sight.closer((*x, *y)));
                return Ok(None);
            }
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
                    if !annotate::draw(app, seen.shot.area, drawing) {
                        outcome = "没有这个 id 的批注，新画要写位置";
                    }
                }
                ActionPrimitive::Unmark => annotate::clear(app),
                // The user does it themselves: show them where.
                other => match other.spot() {
                    Some(spot) => {
                        annotate::draw(app, seen.shot.area, &Drawing::at(Shape::Circle, seen.sight.around(spot), &said));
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
        let waited = give_way(app).await?;
        // Another window may have come up since: through the action before, or while the model was thinking.
        let window;
        (window, process, title, _) = capture::window_in_front();
        if let Some((reason, passes)) = closed(job, &process, &title) {
            return Ok((!passes).then_some(End::Private(reason)));
        }
        let now = feed.latest();
        let is_new = |changed: fn(&Shot, &Shot) -> bool| now.as_ref().is_some_and(|now| changed(now, &seen.shot));
        // The user changed the screen while the model was thinking, or it changed by itself: the places it was told
        // about are not there any more.
        if waited && (!first || is_new(Shot::differs_from)) {
            log.add("（用户自己动了一下，画面变了）");
            return Ok(None);
        }
        let elsewhere = window != seen.window && (step.action.aims() || (first && step.action.types()));
        if elsewhere || (step.action.aims() && !log.leapt && is_new(Shot::leapt_from)) {
            log.stale = true;
            log.add("（画面突然变了，后面的动作没有做）");
            return Ok(None);
        }
        first = false;
        if (step.action.types() || step.action.spot().is_some()) && capture::out_of_reach(window, step.action.spot()) {
            return Ok(Some(End::Failed(as_administrator(&title))));
        }
        let wary = safety::needs_consent(&step.action, step.label.as_deref(), &process, &title, &job.workspace);
        let ask = wary.or_else(|| (live_tier == ControlSafetyTier::ConfirmEvery).then(|| "每一步都先问你".to_string()));
        if let Some(reason) = ask {
            let place = step.action.spot().map(|spot| (seen.shot.area, seen.sight.around(spot)));
            match consent(app, turn, &said, &reason, place).await? {
                Some(true) if capture::window_in_front().0 != window => {
                    log.add(&format!("{said} → 没有做，前面换了一个窗口"));
                    return Ok(None);
                }
                Some(true) => {}
                Some(false) => {
                    note(app, job, round, &step, &say, tier, (&process, &title), started, "没有得到同意");
                    return Ok(Some(End::Declined(format!("「{said}」没有得到同意，先停在这里"))));
                }
                None => {
                    log.add(&format!("{said} → 没有做，用户说了别的"));
                    return Ok(None);
                }
            }
        }
        // The pointer sets off first, to be there when it happens.
        annotate::act(app, seen.shot.area, &step.action);
        let spot = step.action.spot().filter(|_| step.action.aims());
        if let Some(spot) = spot {
            spotlight::show(seen.sight.around(spot));
            log.missed = step.label.is_none().then(|| seen.sight.closer(spot));
        }
        let at = Instant::now();
        log.acted = Some((log.acted.map_or(at, |(first, _)| first), at));
        let crowded = spot.is_some_and(|s| seen.sight.is_crowded(s));
        let outcome = perform(&step.action, window, crowded).await;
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
        // Keys are taken in order. A click may bring up what the next action is about.
        if !step.action.types() {
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }
    Ok(None)
}

/// Waits until the user has done the step they were shown: their hands moved, let go, and the screen is another one.
/// Something they say to it also ends the wait.
async fn until_done_by_hand(app: &AppHandle, feed: &Feed, turn: u64, seen: &Look) -> Result<(), End> {
    /// Hands that never moved count as off for ages.
    const LONG_AGO_MS: u64 = 3_600_000;
    input_monitor::forget_hand();
    let mut acted = !input_monitor::raw_input_monitor_ready();
    let before = feed.latest().unwrap_or_else(|| seen.shot.clone());
    while epoch::now() == turn {
        tokio::select! {
            end = stopped() => return Err(end),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
        let idle = input_monitor::hand_idle_ms();
        acted |= idle < LONG_AGO_MS;
        if !acted || idle < HANDS_OFF_MS {
            continue;
        }
        // Dark means that they are at something private; the next round waits for that to be over.
        if feed.hidden() || feed.latest().is_some_and(|now| now.differs_from(&before)) {
            annotate::next_step(app);
            break;
        }
    }
    Ok(())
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

/// Does one action. `window` is the one the user works in: the keys have to end up there, not in our own bar. After a
/// click between other controls the pointer steps aside, or their hints would lie over what is to be seen next.
async fn perform(action: &ActionPrimitive, window: isize, crowded: bool) -> Result<String, String> {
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
            ActionPrimitive::Click { x, y, button } => {
                computer_input::inject_click(*x, *y, button)?;
                if crowded && button != "right" {
                    computer_input::step_off(*x, *y);
                }
            }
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
            | ActionPrimitive::Zoom { .. }
            | ActionPrimitive::Look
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
    #[tokio::test]
    #[ignore = "needs a desktop"]
    async fn a_look_is_quick() {
        let (window, app, _, area) = capture::window_in_front();
        let feed = Feed::open(area, |_, _| false);
        for _ in 0..3 {
            let started = Instant::now();
            let shot = feed.picture().await.unwrap();
            let jpeg = shot.frame.jpeg(190 * 1024).unwrap();
            let pictured = started.elapsed();
            let (elements, listed, _) = controls(window, area, Duration::from_millis(700));
            println!("画面 {pictured:?} {}KB，连控件 {:?}，{listed} 个有名字、共 {} 个，窗口 {app}", jpeg.len() / 1024, started.elapsed(), elements.len());
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}
