//! Has the user show something once and does it again: every step goes to the control it was done to, found by its name
//! and kind without a model. Where the window looks different now, the model finds the way for that step.

use super::*;
use crate::storage::lessons::{self, Act, Lesson, LessonStep, Target};
use crate::win::recorder::Recording;

/// A recording under way, or its end, for the bar and the big window.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RecordingView {
    pub on: bool,
    pub steps: usize,
    /// The last step in words.
    pub last: String,
}

#[derive(Serialize)]
pub struct StepView {
    #[serde(flatten)]
    step: LessonStep,
    says: String,
}

#[derive(Serialize)]
pub struct LessonView {
    id: String,
    name: String,
    steps: Vec<StepView>,
    created_at: i64,
    ran_at: Option<i64>,
}

impl From<Lesson> for LessonView {
    fn from(l: Lesson) -> Self {
        let steps = l.steps.into_iter().map(|step| StepView { says: step.says(), step }).collect();
        Self { id: l.id, name: l.name, steps, created_at: l.created_at, ran_at: l.ran_at }
    }
}

static RECORDING: Mutex<Option<Recording>> = Mutex::new(None);
static VIEW: Mutex<RecordingView> = Mutex::new(RecordingView { on: false, steps: 0, last: String::new() });

pub fn is_recording() -> bool {
    VIEW.lock().unwrap().on
}

pub fn view() -> RecordingView {
    VIEW.lock().unwrap().clone()
}

fn show(app: &AppHandle, view: RecordingView) {
    *VIEW.lock().unwrap() = view.clone();
    let _ = app.emit("glimpse://recording", view);
}

pub fn start(app: &AppHandle) -> Result<(), String> {
    let mut recording = RECORDING.lock().unwrap();
    if recording.is_some() {
        return Ok(());
    }
    if is_busy() {
        return Err("等手上的操作做完再录".into());
    }
    if !input_monitor::raw_input_monitor_ready() {
        return Err("鼠标和键盘的监听没有就绪，录不了".into());
    }
    let (processes, keywords) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        (rt.config.blacklist_processes.clone(), rt.config.blacklist_keywords.clone())
    };
    skydive_bar::show_bar(app)?;
    clear_the_view(app);
    show(app, RecordingView { on: true, ..Default::default() });
    let told = app.clone();
    *recording = Some(Recording::start(
        move |process, title| safety::private_window(process, title, &processes, &keywords).is_some(),
        move |steps| {
            let last = steps.last().map(LessonStep::says).unwrap_or_default();
            show(&told, RecordingView { on: true, steps: steps.len(), last });
        },
    ));
    Ok(())
}

/// Ends the recording and keeps it under a name of its own, to be changed by the user.
pub fn stop(app: &AppHandle) -> Result<LessonView, String> {
    let recording = RECORDING.lock().unwrap().take().ok_or("现在没有在录")?;
    let steps = recording.finish();
    show(app, RecordingView::default());
    let first = steps.iter().find(|s| !s.shell).or(steps.first()).ok_or("没有录到操作")?;
    let name = format!("{} {}", stem(&first.app), chrono::Local::now().format("%m-%d %H:%M"));
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    lessons::add(&conn, &name, steps).map(LessonView::from)
}

fn stem(app: &str) -> &str {
    app.strip_suffix(".exe").or_else(|| app.strip_suffix(".EXE")).unwrap_or(app)
}

/// The recording a goal asks for by its name, on its own or as 「运行 …」.
pub(super) fn asked_for(app: &AppHandle, goal: &str) -> Option<Lesson> {
    let st = app.state::<AppState>();
    let all = lessons::list(&st.db.lock().unwrap());
    match all {
        Ok(all) => all.into_iter().find(|l| names(goal, &l.name)),
        Err(e) => {
            crate::storage::logs::append("control", &format!("录制读不出来：{e}"));
            None
        }
    }
}

fn names(goal: &str, name: &str) -> bool {
    let bare = |s: &str| s.trim().trim_matches(['「', '」', '“', '”', '"', '\'', '《', '》', '。', '.', '！', '!']).trim().to_lowercase();
    let (goal, name) = (bare(goal), bare(name));
    if goal == name {
        return true;
    }
    let before = ["运行", "执行", "照着", "回放", "跑一遍", "做一遍", "run ", "replay "];
    let after = ["再做一遍", "做一遍", "再跑一遍", "跑一遍"];
    let rest = before.iter().find_map(|w| goal.strip_prefix(w)).unwrap_or(&goal);
    let rest = after.iter().find_map(|w| rest.strip_suffix(w)).unwrap_or(rest);
    bare(rest) == name
}

impl LessonStep {
    /// What it does, in words for the user.
    pub fn says(&self) -> String {
        let here = (0, 0);
        let label = self.target.as_ref().map(|t| t.name.as_str());
        match &self.act {
            Act::Yours => "你自己来：密码或隐私内容".into(),
            Act::Type { text, replace: false } if text.is_empty() => "你自己来：填这里的内容".into(),
            Act::Type { text, replace: true } if text.is_empty() => "清空输入框".into(),
            act => self.actions(act, here, here).last().expect("an act is something to do").describe(label),
        }
    }

    /// The act at a place of the screen. Writing over what is there takes two.
    fn actions(&self, act: &Act, (x, y): (i32, i32), (to_x, to_y): (i32, i32)) -> Vec<ActionPrimitive> {
        match act.clone() {
            Act::Click { button } => vec![ActionPrimitive::Click { x, y, button }],
            Act::DoubleClick => vec![ActionPrimitive::DoubleClick { x, y }],
            Act::Drag { .. } => vec![ActionPrimitive::Drag { from_x: x, from_y: y, to_x, to_y }],
            Act::Scroll { right, down } => vec![ActionPrimitive::Scroll { x, y, right, down }],
            Act::Type { text, replace: false } => vec![ActionPrimitive::Type { text }],
            Act::Type { text, replace: true } => {
                let write = if text.is_empty() { ActionPrimitive::KeyCombo { keys: vec!["backspace".into()] } } else { ActionPrimitive::Type { text } };
                vec![ActionPrimitive::KeyCombo { keys: vec!["ctrl".into(), "a".into()] }, write]
            }
            Act::Keys { keys } => vec![ActionPrimitive::KeyCombo { keys }],
            Act::Yours => Vec::new(),
        }
    }

    /// What the user is to do here themselves, if anything.
    fn theirs(&self) -> Option<&'static str> {
        match &self.act {
            Act::Yours => Some("这里你自己填，按完回车或确定再停手，我接着做"),
            Act::Type { text, replace: false } if text.is_empty() => Some("把内容填在这里，停手就接着做"),
            _ => None,
        }
    }

    fn is_at(&self, process: &str) -> bool {
        process.eq_ignore_ascii_case(&self.app)
    }
}

fn point((left, top, right, bottom): Area, [x, y]: [f64; 2]) -> (i32, i32) {
    (left + ((right - left) as f64 * x).round() as i32, top + ((bottom - top) as f64 * y).round() as i32)
}

/// The control of a window that a step was done to. One without a name has to be where it was.
fn find<'a>(target: &Target, controls: &'a [UiElementNode], window: Area) -> Option<&'a UiElementNode> {
    const NEAR: f64 = 32.0;
    let (x, y) = point(window, target.at);
    let away = |e: &UiElementNode| {
        let [l, t, w, h] = e.bounding_box;
        let gap = |v: i32, from: i32, size: i32| (from - v).max(v - from - size).max(0) as f64;
        gap(x, l, w).hypot(gap(y, t, h))
    };
    let nearest = |same: &dyn Fn(&UiElementNode) -> bool| {
        controls.iter().filter(|e| e.role == target.role && same(e)).min_by(|a, b| away(a).total_cmp(&away(b)))
    };
    // 「收件箱 (3)」 is the same as 「收件箱 (12)」.
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
    if target.name.is_empty() {
        return nearest(&|e| e.name.is_empty()).filter(|e| away(e) <= NEAR);
    }
    let name = letters(&target.name);
    nearest(&|e| e.name == target.name).or_else(|| nearest(&|e| !name.is_empty() && letters(&e.name) == name))
}

/// Where a step is to be done now, and the box around it. `None` when it is not there, or not yet.
fn look_for(step: &LessonStep, front: isize) -> Option<(Vec<ActionPrimitive>, [i32; 4])> {
    const MOST_WINDOWS: usize = 5;
    const MOST_CONTROLS: usize = 600;
    let around = |(x, y): (i32, i32)| [x - 20, y - 20, 40, 40];
    let area = capture::bounds(front);
    let target = step.target.as_ref()?;
    let by_place = matches!(step.act, Act::Drag { .. } | Act::Scroll { .. }) || (target.role == "document" && !step.shell);
    if by_place {
        let (from, to) = (point(area, target.at), if let Act::Drag { to } = &step.act { point(area, *to) } else { (0, 0) });
        return Some((step.actions(&step.act, from, to), around(from)));
    }
    let windows = if step.shell {
        vec![capture::taskbar_window()]
    } else {
        let mut all = vec![front];
        all.extend(capture::windows_of(&step.app).into_iter().filter(|w| *w != front).take(MOST_WINDOWS));
        all
    };
    windows.into_iter().find_map(|w| {
        let controls = read_ui_elements(w, MOST_CONTROLS, Duration::from_millis(900));
        let [x, y, width, height] = find(target, &controls, capture::bounds(w))?.bounding_box;
        let middle = (x + width / 2, y + height / 2);
        Some((step.actions(&step.act, middle, middle), [x, y, width, height]))
    })
}

/// Brings the window of a step to the front, and starts its program where there is none.
fn reach(step: &LessonStep) {
    const BY_ITSELF: Duration = Duration::from_millis(1500);
    const STARTING: Duration = Duration::from_secs(10);
    let there = || step.is_at(&capture::window_in_front().1);
    let wait = |most: Duration| {
        let started = Instant::now();
        while !there() && started.elapsed() < most {
            std::thread::sleep(Duration::from_millis(100));
        }
        there()
    };
    if step.shell {
        return;
    }
    let open = capture::open_windows();
    let exact = open.iter().find(|(_, app, title)| step.is_at(app) && *title == step.title);
    if there() && (exact.is_none() || capture::window_in_front().2 == step.title) {
        return;
    }
    if let Some((window, ..)) = exact.or_else(|| open.iter().find(|(_, app, _)| step.is_at(app))) {
        computer_input::bring_to_front(*window);
        std::thread::sleep(Duration::from_millis(150));
        return;
    }
    // The Start menu and the like come up through the step before.
    if wait(BY_ITSELF) || capture::is_system_shell_window(&step.app, &step.title) {
        return;
    }
    let started = match apps::find(stem(&step.app)) {
        Some(found) => apps::start(&found),
        None => apps::start_file(&step.path),
    };
    match started {
        Ok(()) if wait(STARTING) => {}
        Ok(()) => bring_up(step),
        Err(e) => crate::storage::logs::append("control", &format!("回放：{e}")),
    }
}

/// Windows leaves what a program in the background starts behind the other windows.
fn bring_up(step: &LessonStep) {
    if let Some((window, ..)) = capture::open_windows().iter().find(|(_, app, _)| step.is_at(app)) {
        computer_input::bring_to_front(*window);
    }
}

pub(super) async fn replay(app: &AppHandle, job: &Job, lesson: &Lesson) -> End {
    let end = match steps(app, job, lesson).await {
        Ok(end) | Err(end) => end,
    };
    if matches!(end, End::Done(_)) {
        let _ = lessons::ran(&app.state::<AppState>().db.lock().unwrap(), &lesson.id);
    }
    end
}

async fn steps(app: &AppHandle, job: &Job, lesson: &Lesson) -> Result<End, End> {
    const PATIENCE: Duration = Duration::from_secs(6);
    /// Nothing can be seen to be ready for keys, so they keep some of the pace they had.
    const LONGEST_PAUSE_MS: u64 = 1500;
    for (i, step) in lesson.steps.iter().enumerate() {
        let round = i as u32 + 1;
        give_way(app).await?;
        // What the user adds on the way makes it another task.
        if !COORDINATOR.lock().unwrap().added.is_empty() {
            return rounds(app, &job.with(rest_of(lesson, i), job.max_steps)).await;
        }
        let turn = epoch::now();
        let started = Instant::now();
        let says = step.says();
        update(app, |c| {
            c.snapshot.step = round;
            c.snapshot.message = says.clone();
        });
        if let Some(words) = step.theirs() {
            by_hand(app, job, words).await?;
            continue;
        }
        if step.target.is_none() {
            pause(Duration::from_millis(step.after_ms.min(LONGEST_PAUSE_MS))).await?;
        }
        let place = step.clone();
        run_blocking(move || reach(&place)).await?;
        let (mut window, mut process, mut title, area) = capture::window_in_front();
        if let Some((reason, passes)) = closed(job, &process, &title) {
            if !passes {
                return Ok(End::Private(reason));
            }
            until_open(app, job).await?;
            (window, process, title, _) = capture::window_in_front();
        }
        let looking = Instant::now();
        let found = loop {
            if step.target.is_none() {
                // Keys go to the window in front: it has to be the right one.
                break step.is_at(&process).then(|| (step.actions(&step.act, (0, 0), (0, 0)), None));
            }
            let place = step.clone();
            if let Some((actions, around)) = run_blocking(move || look_for(&place, window)).await? {
                break Some((actions, Some(around)));
            }
            if looking.elapsed() >= PATIENCE {
                break None;
            }
            pause(Duration::from_millis(250)).await?;
            (window, process, title, _) = capture::window_in_front();
        };
        let Some((actions, around)) = found else {
            crate::storage::logs::append("control", &format!("回放第 {round} 步没找到，交给模型"));
            match rounds(app, &job.with(only(lesson, i), MOST_ROUNDS)).await? {
                End::Done(_) => continue,
                end => return Ok(end),
            }
        };
        let label = step.target.as_ref().map(|t| t.name.clone()).filter(|n| !n.is_empty());
        let tier = current_snapshot().safety_tier;
        if tier == ControlSafetyTier::DryRun {
            if let Some(around) = around {
                annotate::draw(app, area, &Drawing::at(Shape::Circle, around, &says));
            }
            by_hand(app, job, &says).await?;
            annotate::next_step(app);
            continue;
        }
        for action in actions {
            if (action.types() || action.spot().is_some()) && capture::out_of_reach(window, action.spot()) {
                return Ok(End::Failed(as_administrator(&title)));
            }
            let wary = safety::needs_consent(&action, label.as_deref(), &process, &title, &job.workspace);
            let ask = wary.or_else(|| (tier == ControlSafetyTier::ConfirmEvery).then(|| "每一步都先问你".to_string()));
            if let Some(reason) = ask {
                match consent(app, turn, &says, &reason, around.map(|a| (area, a))).await? {
                    Some(true) if capture::window_in_front().0 != window => {
                        return Ok(End::Failed(format!("「{says}」没有做，前面换了一个窗口")));
                    }
                    Some(true) => {}
                    Some(false) => return Ok(End::Declined(format!("「{says}」没有得到同意，先停在这里"))),
                    None => return rounds(app, &job.with(rest_of(lesson, i), job.max_steps)).await,
                }
            }
            annotate::act(app, area, &action);
            if let Some(around) = around {
                spotlight::show(around);
            }
            let outcome = perform(&action, window, false).await;
            let line = outcome.clone().unwrap_or_else(|e| format!("没做成：{e}"));
            note(app, job, round, &Step { action, label: label.clone() }, "", "local_rule", (&process, &title), started, &line);
            if outcome.is_err() {
                return Ok(End::Failed(line));
            }
            pause(Duration::from_millis(60)).await?;
        }
    }
    Ok(End::Done(String::new()))
}

/// Rounds the model gets to find one step.
const MOST_ROUNDS: u32 = 6;

fn only(lesson: &Lesson, i: usize) -> String {
    let step = &lesson.steps[i];
    let next = lesson.steps.get(i + 1).map_or("没有了".to_string(), LessonStep::says);
    format!(
        "正在照录好的操作「{}」一步步做，前面 {i} 步做完了。现在只做这一步：在「{}」（{}）里，{}。界面和录的时候不一样，按原来的名字找不到，请找到对应的地方去做。\
         做完这一步就结束，不要接着做下一步（下一步是：{next}）。找不到能对上的地方就问用户",
        lesson.name,
        step.title,
        step.app,
        step.says(),
    )
}

fn rest_of(lesson: &Lesson, i: usize) -> String {
    let rest: Vec<String> = lesson.steps[i..].iter().map(|s| format!("- 在「{}」里：{}", s.title, s.says())).collect();
    format!("录好的操作「{}」已经做了 {i} 步，剩下的是：\n{}\n按用户补充的话调整，把它做完", lesson.name, rest.join("\n"))
}

async fn run_blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, End> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| End::Failed(format!("回放时出错：{e}")))
}

async fn pause(length: Duration) -> Result<(), End> {
    tokio::select! {
        end = stopped() => Err(end),
        _ = tokio::time::sleep(length) => Ok(()),
    }
}

/// Leaves a step to the user, and goes on once they did something and their hands rest.
async fn by_hand(app: &AppHandle, job: &Job, words: &str) -> Result<(), End> {
    const PATIENCE: Duration = Duration::from_secs(300);
    const RESTED_MS: u64 = 2500;
    /// Hands that never moved count as off for ages.
    const LONG_AGO_MS: u64 = 3_600_000;
    update(app, |c| {
        c.snapshot.status = ControlRunStatus::PausedTakeover;
        c.snapshot.message = words.to_string();
    });
    input_monitor::forget_hand();
    let (started, mut acted) = (Instant::now(), false);
    loop {
        pause(Duration::from_millis(150)).await?;
        let idle = input_monitor::hand_idle_ms();
        acted |= idle < LONG_AGO_MS;
        let (_, process, title, _) = capture::window_in_front();
        if acted && idle >= RESTED_MS && closed(job, &process, &title).is_none() {
            break;
        }
        if started.elapsed() > PATIENCE {
            return Err(End::NeedsUser(format!("等了一会儿没有动静：{words}")));
        }
    }
    input_monitor::forget_hand();
    update(app, |c| c.snapshot.status = ControlRunStatus::Running);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str, bounding_box: [i32; 4]) -> UiElementNode {
        UiElementNode { role: role.into(), name: name.into(), bounding_box }
    }

    #[test]
    fn a_control_is_found_again_where_it_moved_to() {
        let window = (0, 0, 1000, 800);
        let screen = [
            el("button", "保存", [40, 700, 80, 30]),
            el("button", "保存", [900, 10, 80, 30]),
            el("link", "收件箱 (12)", [10, 100, 120, 30]),
            el("button", "", [500, 400, 24, 24]),
            el("input", "", [200, 300, 400, 30]),
        ];
        let at = |name: &str, role: &str, at: [f64; 2]| find(&Target { name: name.into(), role: role.into(), at }, &screen, window).map(|e| e.bounding_box);
        assert_eq!(at("保存", "button", [0.95, 0.02]), Some([900, 10, 80, 30]));
        assert_eq!(at("保存", "button", [0.05, 0.99]), Some([40, 700, 80, 30]));
        assert_eq!(at("收件箱 (3)", "link", [0.5, 0.5]), Some([10, 100, 120, 30]));
        assert_eq!(at("收件箱 (3)", "button", [0.05, 0.14]), None);
        assert_eq!(at("", "button", [0.51, 0.51]), Some([500, 400, 24, 24]));
        // Without a name it has to be where it was.
        assert_eq!(at("", "button", [0.1, 0.1]), None);
        assert_eq!(at("", "input", [0.4, 0.4]), Some([200, 300, 400, 30]));
        assert_eq!(at("12", "button", [0.5, 0.5]), None);
    }

    #[test]
    fn a_recording_answers_to_its_name() {
        for goal in ["周报导出", "运行周报导出", "运行「周报导出」。", "照着「周报导出」做一遍", "周报导出再跑一遍"] {
            assert!(names(goal, "周报导出"), "{goal}");
        }
        assert!(names("run Export", "export"));
        assert!(!names("运行周报导出，然后发给老板", "周报导出"));
    }

    #[test]
    fn steps_are_told_in_words() {
        let step = |act| LessonStep {
            app: "a.exe".into(),
            path: String::new(),
            title: "标题".into(),
            shell: false,
            target: Some(Target { name: "保存".into(), role: "button".into(), at: [0.0, 0.0] }),
            after_ms: 0,
            act,
        };
        assert_eq!(step(Act::Click { button: "left".into() }).says(), "点击「保存」");
        assert_eq!(step(Act::Type { text: "周报".into(), replace: true }).says(), "输入「周报」");
        assert!(step(Act::Type { text: String::new(), replace: false }).theirs().is_some());
        let empties = step(Act::Type { text: String::new(), replace: true });
        assert!(empties.theirs().is_none() && empties.actions(&empties.act, (0, 0), (0, 0)).len() == 2);
        assert!(step(Act::Yours).theirs().is_some() && step(Act::DoubleClick).theirs().is_none());
    }

    /// Points at the controls of the window in front, and finds each of them again. Touches nothing.
    #[test]
    #[ignore = "needs a desktop"]
    fn what_is_pointed_at_is_found_again() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        let (window, app, _, _) = capture::window_in_front();
        let rect = capture::bounds(window);
        let controls = read_ui_elements(window, 160, Duration::from_secs(3));
        let screen = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            crate::win::recorder::desk::Screen::new().unwrap()
        };
        let (mut asked, mut right) = (0, 0);
        for el in controls.iter().filter(|e| !e.name.is_empty() && e.role != "document") {
            let [x, y, w, h] = el.bounding_box;
            let (x, y) = (x + w / 2, y + h / 2);
            // Something else may lie over it.
            let Some(place) = capture::place_at(x, y).filter(|p| p.rect == rect) else { continue };
            let Some(target) = (unsafe { screen.target(x, y, &place) }) else { continue };
            if target.name != el.name || target.role != el.role {
                continue;
            }
            asked += 1;
            right += usize::from(find(&target, &controls, rect).is_some_and(|e| e.bounding_box == el.bounding_box));
        }
        println!("{app}：{} 个控件，指到 {asked} 个，找回 {right} 个", controls.len());
        assert_eq!(asked, right);
    }

    /// Records what is done in a small window of its own, and does it again there. Every click and key waits until that
    /// window is in front, so that nothing lands anywhere else.
    #[tokio::test]
    #[ignore = "takes the mouse for a few seconds"]
    async fn what_was_recorded_is_done_again() {
        const TITLE: &str = "Glimpse 录制测试";
        let out = std::env::temp_dir().join(format!("glimpse-lesson-{}.txt", std::process::id()));
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = '{TITLE}'; $f.TopMost = $true; \
             $f.StartPosition = 'Manual'; $f.Location = '200,200'; $f.Size = '420,260'; \
             $t = New-Object Windows.Forms.TextBox; $t.AccessibleName = '标题'; $t.Location = '20,20'; $t.Width = 300; \
             $p = New-Object Windows.Forms.TextBox; $p.UseSystemPasswordChar = $true; $p.AccessibleName = '口令'; $p.Location = '20,60'; $p.Width = 300; \
             $n = New-Object Windows.Forms.TextBox; $n.AccessibleName = '备注'; $n.Location = '20,160'; $n.Width = 300; \
             $m = New-Object Windows.Forms.Timer; $m.Interval = 300; $m.Add_Tick({{ $m.Stop(); $b.Left = 200 }}); \
             $b = New-Object Windows.Forms.Button; $b.Text = '记下来'; $b.Location = '20,110'; $b.Size = '120,36'; \
             $b.Add_Click({{ [IO.File]::AppendAllText('{}', $t.Text + $n.Text + '|'); $t.Text = '旧的'; $n.Text = ''; $m.Start() }}); \
             $f.Controls.AddRange(@($t, $p, $b, $n)); $f.Add_Shown({{ $f.Activate() }}); [void]$f.ShowDialog()",
            out.display()
        );
        let mut window = std::process::Command::new("powershell").args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &script]).spawn().unwrap();
        let done = std::panic::AssertUnwindSafe(async {
            let ours = || capture::window_in_front().2 == TITLE;
            let nap = |ms: u64| tokio::time::sleep(Duration::from_millis(ms));
            for _ in 0..100 {
                if let Some((w, ..)) = capture::open_windows().iter().find(|w| w.2 == TITLE) {
                    computer_input::bring_to_front(*w);
                }
                if ours() {
                    break;
                }
                nap(100).await;
            }
            let (tx, _signals) = mpsc::unbounded_channel();
            input_monitor::spawn_input_and_window_monitor(tx);
            nap(500).await;
            let front = capture::window_in_front().0;
            let spot = |name: &str| {
                let all = read_ui_elements(front, 60, Duration::from_secs(3));
                let [x, y, w, h] = all.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name}: {all:?}")).bounding_box;
                (x + w / 2, y + h / 2)
            };
            let (title, remark, note) = (spot("标题"), spot("备注"), spot("记下来"));
            let click = |(x, y): (i32, i32)| {
                assert!(ours());
                computer_input::inject_click(x, y, "left").unwrap();
            };

            let recording = Recording::start(|_, _| false, |_| {});
            nap(300).await;
            click(title);
            nap(400).await;
            let press = |keys: &str| {
                for key in keys.chars() {
                    assert!(ours());
                    computer_input::inject_key_combo(&[key.to_string()]).unwrap();
                }
            };
            press("2026");
            nap(400).await;
            click((title.0, title.1 + 40));
            nap(400).await;
            press("7531");
            nap(400).await;
            click(remark);
            nap(400).await;
            assert!(ours());
            // Text without keys, as dictation sends it.
            computer_input::inject_type("周报").unwrap();
            nap(400).await;
            click(note);
            nap(900).await;
            let steps = recording.finish();
            let told: Vec<String> = steps.iter().map(LessonStep::says).collect();
            println!("录到 {told:?}");
            assert!(!format!("{steps:?}").contains("7531"));
            assert_eq!(told, ["点击「标题」", "输入「2026」", "你自己来：密码或隐私内容", "点击「备注」", "输入「周报」", "点击「记下来」"]);

            // The button has moved meanwhile, and the box holds something else.
            for step in steps.iter().filter(|s| s.theirs().is_none()) {
                reach(step);
                assert!(ours());
                let front = capture::window_in_front().0;
                let actions = match &step.target {
                    Some(_) => look_for(step, front).unwrap_or_else(|| panic!("没找到 {step:?}")).0,
                    None => step.actions(&step.act, (0, 0), (0, 0)),
                };
                for action in actions {
                    assert!(ours());
                    perform(&action, front, false).await.unwrap();
                    nap(150).await;
                }
            }
            nap(400).await;
        });
        let result = futures_util::FutureExt::catch_unwind(done).await;
        let _ = window.kill();
        let written = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_file(&out);
        println!("窗口里按了两次按钮，记下的是 {written}");
        result.unwrap();
// The second time the title held 旧的 and the caret went into the middle of the box, behind it.
        assert_eq!(written, "2026周报|旧的2026周报|");
    }
}
