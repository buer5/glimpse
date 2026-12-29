//! Takes down what the user does with the mouse and the keyboard while a recording is on, as steps that can be done again.
//! What was typed is read from the box it went into, never put together from the keys: that way it is right with an input
//! method too. Nothing is taken down in password boxes and private windows.

use super::capture::{self, Place};
use super::input_monitor::{self, Hand};
use crate::storage::lessons::{Act, LessonStep, Target};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MOST_STEPS: usize = 200;
/// The hands rest this long before the box is read again.
const REST: Duration = Duration::from_millis(90);
/// Longer waits were the user thinking.
const LONGEST_WAIT_MS: u64 = 3000;

pub struct Recording {
    steps: Arc<Mutex<Vec<LessonStep>>>,
    done: Receiver<()>,
}

impl Recording {
    /// `private` tells which windows are none of our business, `told` hears of every new step.
    pub fn start(private: impl Fn(&str, &str) -> bool + Send + 'static, told: impl Fn(&[LessonStep]) + Send + 'static) -> Self {
        let (tx, hands) = mpsc::channel();
        let (over, done) = mpsc::channel();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let kept = steps.clone();
        input_monitor::watch_hands(Some(tx));
        std::thread::spawn(move || {
            watch(hands, kept, private, told);
            let _ = over.send(());
        });
        Self { steps, done }
    }

    pub fn finish(self) -> Vec<LessonStep> {
        input_monitor::watch_hands(None);
        // A program that hangs while it is read does not hold up the end.
        let _ = self.done.recv_timeout(Duration::from_secs(3));
        let steps = std::mem::take(&mut *self.steps.lock().unwrap());
        steps
    }
}

pub type Hands = Sender<(Instant, Hand)>;

/// What was typed, told from the box before and after; and whether it replaced what was there. `None` when nothing changed.
fn typed(before: &str, after: &str) -> Option<(String, bool)> {
    /// A longer text is a document, not to be written anew for a small change.
    const SHORT: usize = 300;
    let clean = |s: &str| s.trim_end_matches(['\r', '\n']).chars().collect::<Vec<char>>();
    let (before, after) = (clean(before), clean(after));
    if before == after {
        return None;
    }
    let same = |a: &mut dyn Iterator<Item = (&char, &char)>| a.take_while(|(x, y)| x == y).count();
    let head = same(&mut before.iter().zip(&after));
    let tail = same(&mut before[head..].iter().rev().zip(after[head..].iter().rev()));
    let new: String = after[head..after.len() - tail].iter().collect();
    let removed = before.len() - head - tail;
    if removed == 0 {
        Some((new, false))
    } else if before.len() <= SHORT {
        Some((after.into_iter().collect(), true))
    } else {
        (!new.is_empty()).then_some((new, false))
    }
}

/// How the keys are called by `computer_input`. `None` for the ones that do nothing by themselves.
fn key_name(vk: u16) -> Option<String> {
    Some(match vk {
        0x08 => "backspace".into(),
        0x09 => "tab".into(),
        0x0D => "enter".into(),
        0x1B => "esc".into(),
        0x20 => "space".into(),
        0x21 => "pageup".into(),
        0x22 => "pagedown".into(),
        0x23 => "end".into(),
        0x24 => "home".into(),
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0x2E => "delete".into(),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_ascii_lowercase().to_string(),
        0x60..=0x69 => (vk - 0x60).to_string(),
        0x70..=0x87 => format!("f{}", vk - 0x6F),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => return None,
    })
}

const BACKSPACE: u16 = 0x08;
const TAB: u16 = 0x09;
const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;

fn writes(vk: u16) -> bool {
    matches!(vk, BACKSPACE | 0x20 | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2)
}

/// Moves the caret or takes away a letter: part of the typing while there is any.
fn edits(vk: u16) -> bool {
    matches!(vk, 0x23 | 0x24 | 0x25 | 0x27 | 0x2E)
}

/// The letters an input method holds that are no text yet. A key that chooses among its words is no step.
#[derive(Default)]
struct Composing(u32);

impl Composing {
    /// `true` when the key went to the input method.
    fn takes(&mut self, vk: u16, chinese: impl FnOnce() -> bool) -> bool {
        match vk {
            0x41..=0x5A if self.0 > 0 || chinese() => self.0 += 1,
            _ if self.0 == 0 => return false,
            BACKSPACE => self.0 -= 1,
            // Turning the pages of its list.
            0x21..=0x28 | TAB => {}
            0x20 | 0x31..=0x39 | ENTER | ESC => self.0 = 0,
            _ => return false,
        }
        true
    }
}

/// A place of a window in parts of its width and height.
fn part((left, top, right, bottom): (i32, i32, i32, i32), x: i32, y: i32) -> [f64; 2] {
    let of = |v: i32, from: i32, to: i32| ((v - from) as f64 / (to - from).max(1) as f64).clamp(0.0, 1.0);
    [of(x, left, right), of(y, top, bottom)]
}

#[cfg(not(windows))]
fn watch(_: Receiver<(Instant, Hand)>, _: Arc<Mutex<Vec<LessonStep>>>, _: impl Fn(&str, &str) -> bool, _: impl Fn(&[LessonStep])) {}

#[cfg(windows)]
fn watch(hands: Receiver<(Instant, Hand)>, steps: Arc<Mutex<Vec<LessonStep>>>, private: impl Fn(&str, &str) -> bool, told: impl Fn(&[LessonStep])) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    unsafe {
        let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        if let Ok(screen) = desk::Screen::new() {
            let mut r = desk::Recorder::new(screen, private);
            loop {
                match hands.recv_timeout(REST) {
                    Ok((at, hand)) => r.see(at, hand),
                    Err(RecvTimeoutError::Timeout) => r.rest(),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let mut kept = steps.lock().unwrap();
                if *kept != r.steps {
                    kept.clone_from(&r.steps);
                    drop(kept);
                    told(&r.steps);
                }
            }
            r.write_down();
            *steps.lock().unwrap() = std::mem::take(&mut r.steps);
        }
        if inited {
            CoUninitialize();
        }
    }
}

#[cfg(windows)]
pub(crate) mod desk {
    use super::*;
    use crate::win::ui_text::{one_line, role_of};
    use windows::core::Interface;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG};

    /// Longer texts are cut off here.
    const LONGEST_TEXT: i32 = 20_000;
    /// A box that is the user's own; never part of a step.
    const PASSWORD: &str = "password";

    /// The controls on the screen, through UI Automation.
    pub struct Screen(IUIAutomation);

    impl Screen {
        pub unsafe fn new() -> windows::core::Result<Self> {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(uia) = uia.cast::<IUIAutomation2>() {
                let _ = uia.SetConnectionTimeout(800);
                let _ = uia.SetTransactionTimeout(800);
            }
            Ok(Self(uia))
        }

        /// The control at a place: the nearest one around it that is of a kind we know, else what is there by its name.
        /// `None` for a button of the taskbar that only switches to a program: the next step tells which.
        pub unsafe fn target(&self, x: i32, y: i32, place: &Place) -> Option<Target> {
            const LEVELS: usize = 6;
            let at = part(place.rect, x, y);
            let nothing = Some(Target { at, ..Default::default() });
            let (Ok(up), Ok(mut el)) = (self.0.ControlViewWalker(), self.0.ElementFromPoint(POINT { x, y })) else { return nothing };
            let mut named = None;
            for _ in 0..LEVELS {
                if place.shell && el.CurrentAutomationId().is_ok_and(|id| id.to_string().starts_with("Appid:")) {
                    return None;
                }
                if is_password(&el) {
                    return Some(Target { role: PASSWORD.into(), ..Default::default() });
                }
                let name = el.CurrentName().map(|n| one_line(&n.to_string())).unwrap_or_default();
                match el.CurrentControlType().ok().and_then(role_of) {
                    // A page is too large to say where; what is written there tells more.
                    Some("document") if named.is_some() => break,
                    Some(role) => return Some(Target { name, role: role.into(), at }),
                    None if named.is_none() && !name.is_empty() => named = Some(name),
                    None => {}
                }
                match up.GetParentElement(&el) {
                    Ok(parent) => el = parent,
                    Err(_) => break,
                }
            }
            Some(Target { name: named.unwrap_or_default(), role: String::new(), at })
        }

        unsafe fn focused(&self) -> Option<IUIAutomationElement> {
            self.0.GetFocusedElement().ok()
        }

        unsafe fn same(&self, a: &IUIAutomationElement, b: &IUIAutomationElement) -> bool {
            self.0.CompareElements(a, b).is_ok_and(|same| same.as_bool())
        }
    }

    unsafe fn is_password(el: &IUIAutomationElement) -> bool {
        el.CurrentIsPassword().is_ok_and(|p| p.as_bool())
    }

    /// What is written in a box; `true` with it when it is a plain box, not a document.
    unsafe fn read(el: &IUIAutomationElement) -> Option<(String, bool)> {
        let text = || {
            let pattern = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
            Some((pattern.DocumentRange().ok()?.GetText(LONGEST_TEXT).ok()?.to_string(), false))
        };
        let value = || {
            let pattern = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?;
            Some((pattern.CurrentValue().ok()?.to_string(), true))
        };
        // The value of a page is its address.
        if el.CurrentControlType().ok()? == UIA_DocumentControlTypeId { text() } else { value().or_else(text) }
    }

    /// Whether letters go to a Chinese input method first.
    unsafe fn writes_chinese(window: isize) -> bool {
        const WM_IME_CONTROL: u32 = 0x0283;
        const IS_OPEN: usize = 0x0005;
        const MODE: usize = 0x0001;
        let ime = ImmGetDefaultIMEWnd(HWND(window as *mut _));
        let ask = |what: usize| {
            let mut answer = 0usize;
            SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(what), LPARAM(0), SMTO_ABORTIFHUNG, 60, Some(&mut answer));
            answer
        };
        !ime.0.is_null() && ask(IS_OPEN) != 0 && ask(MODE) & 1 != 0
    }

    struct Pressed {
        at: (i32, i32),
        right: bool,
        when: Instant,
        rect: (i32, i32, i32, i32),
        step: LessonStep,
    }

    struct Typing {
        el: IUIAutomationElement,
        before: Option<String>,
        latest: Option<String>,
        /// Letters typed less the ones taken back.
        letters: i32,
        /// Something was typed since the box was last read.
        fresh: bool,
        read_at: Instant,
        step: LessonStep,
    }

    /// The box that has the keyboard while nothing is typed.
    struct Waiting {
        el: IUIAutomationElement,
        /// What was in it to begin with.
        before: Option<String>,
        /// What came into it without a key, and where. Sending it off may empty the box before the click is looked at.
        unheard: Option<(String, Place, Instant)>,
        read_at: Instant,
    }

    pub struct Recorder<P> {
        screen: Screen,
        private: P,
        pub steps: Vec<LessonStep>,
        last: Option<Instant>,
        pressed: Option<Pressed>,
        clicked: Option<(Instant, (i32, i32))>,
        /// What the wheel turned since the last step, in the units of Windows.
        wheel: Option<(Instant, i32, i32)>,
        typing: Option<Typing>,
        composing: Composing,
        /// `None` when it is to be read again.
        waiting: Option<Waiting>,
        win_alone: bool,
    }

    impl<P: Fn(&str, &str) -> bool> Recorder<P> {
        pub fn new(screen: Screen, private: P) -> Self {
            Self {
                screen,
                private,
                steps: Vec::new(),
                last: None,
                pressed: None,
                clicked: None,
                wheel: None,
                typing: None,
                composing: Composing::default(),
                waiting: None,
                win_alone: false,
            }
        }

        fn step(&self, place: &Place, target: Option<Target>, act: Act, at: Instant) -> LessonStep {
            let after = self.last.map_or(0, |last| at.saturating_duration_since(last).as_millis() as u64);
            LessonStep {
                app: place.app.clone(),
                path: place.path.clone(),
                title: place.title.clone(),
                shell: place.shell,
                target,
                after_ms: after.min(LONGEST_WAIT_MS),
                act,
            }
        }

        fn add(&mut self, step: LessonStep, at: Instant) {
            if self.steps.len() < MOST_STEPS {
                self.steps.push(step);
            }
            self.last = Some(at);
        }

        fn yours(&mut self, place: &Place, at: Instant) {
            if self.steps.last().is_none_or(|s| s.act != Act::Yours) {
                let step = self.step(place, None, Act::Yours, at);
                self.add(step, at);
            }
        }

        /// The window to take something down in: not ours, and none of the private ones.
        fn open(&mut self, place: Option<Place>, at: Instant) -> Option<Place> {
            let place = place.filter(|p| !p.ours)?;
            if (self.private)(&place.app, &place.title) {
                self.yours(&place, at);
                return None;
            }
            Some(place)
        }

        pub unsafe fn see(&mut self, at: Instant, hand: Hand) {
            if !matches!(hand, Hand::Wheel { .. }) {
                self.wheel = None;
            }
            match hand {
                Hand::Down { x, y, right } => {
                    // First of all: a moment later the click may have changed what is there.
                    let place = capture::place_at(x, y);
                    let target = place.as_ref().filter(|p| !p.ours && !(self.private)(&p.app, &p.title)).and_then(|p| self.screen.target(x, y, p));
                    self.write_down();
                    self.pressed = None;
                    let Some(place) = self.open(place, at) else { return };
                    let Some(target) = target else { return };
                    if target.role == PASSWORD {
                        self.waiting = None;
                        return self.yours(&place, at);
                    }
                    let button = if right { "right" } else { "left" };
                    let step = self.step(&place, Some(target), Act::Click { button: button.into() }, at);
                    self.pressed = Some(Pressed { at: (x, y), right, when: at, rect: place.rect, step });
                }
                Hand::Up { x, y, right } => {
                    let Some(p) = self.pressed.take().filter(|p| p.right == right) else { return };
                    self.released(p, x, y);
                }
                Hand::Wheel { x, y, right, down } => self.turned(at, x, y, right, down),
                Hand::Key { vk, down, held } => self.key(at, vk, down, held),
            }
        }

        unsafe fn released(&mut self, mut p: Pressed, x: i32, y: i32) {
            const SHAKE: i32 = 8;
            let far = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs() > SHAKE || (a.1 - b.1).abs() > SHAKE;
            self.waiting = None;
            if far(p.at, (x, y)) && !p.right {
                p.step.act = Act::Drag { to: part(p.rect, x, y) };
                self.clicked = None;
                return self.add(p.step, p.when);
            }
            let twice = Duration::from_millis(GetDoubleClickTime() as u64);
            let again = self.clicked.is_some_and(|(when, at)| p.when.saturating_duration_since(when) <= twice && !far(at, p.at));
            if let (true, false, Some(last)) = (again, p.right, self.steps.last_mut()) {
                last.act = Act::DoubleClick;
                self.clicked = None;
                return;
            }
            self.clicked = (!p.right).then_some((p.when, p.at));
            self.add(p.step, p.when);
        }

        fn turned(&mut self, at: Instant, x: i32, y: i32, right: i32, down: i32) {
            const NOTCH: i32 = 120;
            const PAUSE: Duration = Duration::from_millis(1200);
            let notches = |units: i32| units.signum() * ((units.abs() + NOTCH - 1) / NOTCH);
            let on = self.wheel.filter(|(when, r, d)| at.saturating_duration_since(*when) < PAUSE && r * right >= 0 && d * down >= 0);
            if let (Some((_, r, d)), Some(LessonStep { act: act @ Act::Scroll { .. }, .. })) = (on, self.steps.last_mut()) {
                let (r, d) = (r + right, d + down);
                *act = Act::Scroll { right: notches(r), down: notches(d) };
                (self.wheel, self.last) = (Some((at, r, d)), Some(at));
                return;
            }
            unsafe { self.write_down() };
            let Some(place) = self.open(capture::place_at(x, y), at) else { return };
            let target = Target { at: part(place.rect, x, y), ..Default::default() };
            let step = self.step(&place, Some(target), Act::Scroll { right: notches(right), down: notches(down) }, at);
            self.add(step, at);
            self.wheel = Some((at, right, down));
        }

        unsafe fn key(&mut self, at: Instant, vk: u16, down: bool, held: [bool; 4]) {
            const WIN: [u16; 2] = [0x5B, 0x5C];
            const HELD: [u16; 9] = [0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
            if WIN.contains(&vk) {
                if !down && std::mem::take(&mut self.win_alone) {
                    self.press(at, vec!["win".into()]);
                } else if down {
                    self.win_alone = true;
                }
                return;
            }
            if !down || HELD.contains(&vk) {
                return;
            }
            self.win_alone = false;
            let [ctrl, alt, shift, win] = held;
            let Some(name) = key_name(vk) else {
                // Something is written with it, though it has no name to press it by.
                if writes(vk) && !(ctrl || alt || win) {
                    self.write(at, vk);
                }
                return;
            };
            if ctrl || alt || win {
                // Every step knows its window: going from one to the other is no step.
                if (alt || win) && vk == TAB {
                    return self.write_down();
                }
                let mut keys: Vec<String> = [(ctrl, "ctrl"), (alt, "alt"), (shift, "shift"), (win, "win")].iter().filter(|(on, _)| *on).map(|(_, k)| k.to_string()).collect();
                keys.push(name);
                self.composing = Composing::default();
                return self.press(at, keys);
            }
            let to_method = self.composing.takes(vk, || writes_chinese(capture::front_handle()));
            if to_method || writes(vk) || (self.typing.is_some() && edits(vk)) {
                return self.write(at, vk);
            }
            let after_theirs = self.steps.last().is_some_and(|s| s.act == Act::Yours);
            if vk == ENTER && self.typing.is_none() && after_theirs {
                // It sends off what they typed there, and belongs to it.
                return;
            }
            self.press(at, if shift { vec!["shift".into(), name] } else { vec![name] });
        }

        unsafe fn press(&mut self, at: Instant, keys: Vec<String>) {
            self.write_down();
            self.waiting = None;
            let Some(place) = self.open(capture::place_in_front(), at) else { return };
            let step = self.step(&place, None, Act::Keys { keys }, at);
            self.add(step, at);
        }

        unsafe fn write(&mut self, at: Instant, vk: u16) {
            const OFTEN: Duration = Duration::from_millis(200);
            let change = if vk == BACKSPACE { -1 } else { i32::from(writes(vk)) };
            if let Some(t) = &mut self.typing {
                (t.letters, t.fresh) = (t.letters + change, true);
                if t.read_at.elapsed() >= OFTEN {
                    t.look();
                }
                return;
            }
            let Some(place) = self.open(capture::place_in_front(), at) else { return };
            let Some(el) = self.screen.focused() else { return };
            if is_password(&el) {
                return self.yours(&place, at);
            }
            let before = match self.waiting.take() {
                Some(w) if self.screen.same(&w.el, &el) => w.before,
                _ => read(&el).map(|(text, _)| text),
            };
            let step = self.step(&place, None, Act::Type { text: String::new(), replace: false }, at);
            self.typing = Some(Typing { el, before, latest: None, letters: change, fresh: true, read_at: Instant::now(), step });
        }

        /// The hands rest: what the box holds now is what was typed so far, or what the next typing begins with.
        pub unsafe fn rest(&mut self) {
            const OFTEN: Duration = Duration::from_millis(200);
            if let Some(t) = &mut self.typing {
                if t.fresh {
                    t.look();
                }
                return;
            }
            if self.pressed.is_some() || self.waiting.as_ref().is_some_and(|w| w.read_at.elapsed() < OFTEN) {
                return;
            }
            let Some(place) = capture::place_in_front().filter(|p| !p.ours && !(self.private)(&p.app, &p.title)) else { return };
            let Some(el) = self.screen.focused() else { return };
            if self.waiting.as_ref().is_some_and(|w| !self.screen.same(&w.el, &el)) {
                self.write_down_unheard();
            }
            let now = if is_password(&el) { None } else { read(&el) };
            let read_at = Instant::now();
            match &mut self.waiting {
                Some(w) => {
                    w.read_at = read_at;
                    if let (Some(before), Some((text, true))) = (&w.before, now) {
                        w.unheard = (text != *before).then_some((text, place, read_at));
                    }
                }
                None => self.waiting = Some(Waiting { el, before: now.map(|(text, _)| text), unheard: None, read_at }),
            }
        }

        /// Ends the typing and makes a step of it.
        pub unsafe fn write_down(&mut self) {
            self.composing = Composing::default();
            let Some(t) = self.typing.take() else { return self.write_down_unheard() };
            let now = read(&t.el).filter(|(text, plain)| *plain && !text.is_empty()).map(|(text, _)| text);
            let after = now.or(t.latest);
            let change = match (&t.before, &after) {
                (Some(before), Some(after)) => typed(before, after),
                _ => None,
            };
            let Act::Type { .. } = t.step.act else { unreachable!("typing makes a step to type") };
            let (text, replace) = match change {
                Some(change) => change,
                // A page that draws its text itself shows no change.
                None if t.letters > 0 => (String::new(), false),
                None => return,
            };
            self.wrote(t.step, text, replace, t.read_at);
        }

        fn wrote(&mut self, mut step: LessonStep, text: String, replace: bool, at: Instant) {
            let secret = crate::engine::computer_use::audit::redact_sensitive_input(&text, &step.app, "", false).starts_with("[已脱敏");
            step.act = if secret { Act::Yours } else { Act::Type { text, replace } };
            self.add(step, at);
        }

        /// Dictation, the emoji panel and the touch keyboard put text into a box without any key.
        unsafe fn write_down_unheard(&mut self) {
            let Some(Waiting { el, before: Some(before), unheard, .. }) = self.waiting.take() else { return };
            let just_now = || {
                let (after, _) = read(&el).filter(|(_, plain)| *plain)?;
                let place = capture::place_in_front().filter(|p| !p.ours && !(self.private)(&p.app, &p.title))?;
                Some((after, place, Instant::now()))
            };
            let Some((after, place, at)) = unheard.or_else(just_now) else { return };
            let Some((text, replace)) = typed(&before, &after).filter(|(text, _)| !text.is_empty()) else { return };
            let step = self.step(&place, None, Act::Yours, at);
            self.wrote(step, text, replace, at);
        }
    }

    impl Typing {
        unsafe fn look(&mut self) {
            if let Some((text, _)) = read(&self.el) {
                self.latest = Some(text);
            }
            (self.fresh, self.read_at) = (false, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed_is_what_changed_in_the_box() {
        let t = |a: &str, b: &str| typed(a, b);
        assert_eq!(t("", "周报"), Some(("周报".into(), false)));
        assert_eq!(t("你好", "你好，世界\r\n"), Some(("，世界".into(), false)));
        assert_eq!(t("ab", "aXb"), Some(("X".into(), false)));
        assert_eq!(t("旧名字", "新名"), Some(("新名".into(), true)));
        assert_eq!(t("旧名字", ""), Some((String::new(), true)));
        assert_eq!(t("x\r\n", "x"), None);
        // A long document is not written anew for one word.
        let long = "字".repeat(400);
        assert_eq!(t(&format!("{long}旧"), &format!("{long}新")), Some(("新".into(), false)));
        assert_eq!(t(&format!("{long}旧"), &long), None);
    }

    #[test]
    fn keys_that_go_to_the_input_method_are_no_steps() {
        let (n, i, one) = (b'N' as u16, b'I' as u16, b'1' as u16);
        let mut c = Composing::default();
        // 「ni」 and then the first word of its list.
        assert!(c.takes(n, || true) && c.takes(i, || unreachable!("asked once")) && c.takes(one, || false));
        assert!(!c.takes(ENTER, || true));
        // Enter puts the letters themselves there.
        assert!(c.takes(n, || true) && c.takes(ENTER, || true) && !c.takes(ENTER, || true));
        // All taken back.
        assert!(c.takes(n, || true) && c.takes(BACKSPACE, || true) && !c.takes(BACKSPACE, || true));
        assert!(!c.takes(n, || false));
    }

    #[test]
    fn every_key_that_is_written_down_can_be_pressed_again() {
        for vk in 0..=0xFFu16 {
            if let Some(name) = key_name(vk) {
                assert!(crate::win::computer_input::knows_key(&name), "{name}");
            }
        }
        assert_eq!(part((100, 100, 300, 200), 200, 125), [0.5, 0.25]);
    }
}
