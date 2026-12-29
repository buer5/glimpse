use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Notify;

#[cfg(windows)]
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            SystemInformation::GetTickCount,
        },
        UI::{
            Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
            Input::{
                GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
                RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
            },
            Input::KeyboardAndMouse::{GetAsyncKeyState, GetDoubleClickTime, GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos,
                GetForegroundWindow, GetMessageW, RegisterClassW, TranslateMessage,
                EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND, HWND_MESSAGE, MSG,
                RI_MOUSE_HWHEEL, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
                RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP, RI_MOUSE_WHEEL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_INPUT,
                WNDCLASSW,
            },
        },
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSignal {
    Typing,
    Scroll,
    MouseMove,
    ForegroundChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionGesture {
    MouseUp { x: i32, y: i32 },
    MouseDownOutside { x: i32, y: i32 },
    WheelLarge { delta: i32 },
    EscapePressed,
    ForegroundChanged,
}

/// What the hands do, told while a recording is on (`recorder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Down { x: i32, y: i32, right: bool },
    Up { x: i32, y: i32, right: bool },
    /// In the units of Windows, 120 to a notch, down and right positive.
    Wheel { x: i32, y: i32, right: i32, down: i32 },
    /// `held`: Ctrl, Alt, Shift, Win.
    Key { vk: u16, down: bool, held: [bool; 4] },
}

static HANDS_WATCHED: AtomicBool = AtomicBool::new(false);
static HANDS_TX: std::sync::Mutex<Option<super::recorder::Hands>> = std::sync::Mutex::new(None);

/// Tells `tx` what the hands do, until it is `None` again.
pub fn watch_hands(tx: Option<super::recorder::Hands>) {
    HANDS_WATCHED.store(tx.is_some(), Ordering::Release);
    *HANDS_TX.lock().unwrap() = tx;
}

#[cfg(windows)]
fn tell_hand(hand: Hand) {
    if let Some(tx) = &*HANDS_TX.lock().unwrap() {
        let _ = tx.send((Instant::now(), hand));
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SelectionMouseTracker {
    down: Option<(i32, i32)>,
    last_up_ms: u64,
    last_up_pos: (i32, i32),
    click_streak: u32,
}

impl SelectionMouseTracker {
    pub(crate) fn on_left_down(&mut self, x: i32, y: i32) {
        self.down = Some((x, y));
    }

    /// Returns `true` if mouse-up completed either a text drag (`>= 6px`) or a double/triple-click
    /// selection within `dbl_click_ms`. Plain single clicks return `false`.
    pub(crate) fn on_left_up(&mut self, x: i32, y: i32, now_ms: u64, dbl_click_ms: u64) -> bool {
        let Some((dx0, dy0)) = self.down.take() else {
            return false;
        };
        let dist_sq = (x - dx0).pow(2) + (y - dy0).pow(2);
        if dist_sq >= 36 {
            self.click_streak = 0;
            self.last_up_ms = now_ms;
            self.last_up_pos = (x, y);
            return true;
        }
        let near_prev = (x - self.last_up_pos.0).abs() <= 14 && (y - self.last_up_pos.1).abs() <= 14;
        if self.last_up_ms > 0 && now_ms.saturating_sub(self.last_up_ms) <= dbl_click_ms && near_prev {
            self.click_streak += 1;
        } else {
            self.click_streak = 1;
        }
        self.last_up_ms = now_ms;
        self.last_up_pos = (x, y);
        self.click_streak >= 2
    }
}

#[cfg(windows)]
static SIGNAL_TX: OnceLock<UnboundedSender<InputSignal>> = OnceLock::new();
static SELECTION_TX: OnceLock<UnboundedSender<SelectionGesture>> = OnceLock::new();
#[cfg(windows)]
static SELECTION_TRACKER: OnceLock<std::sync::Mutex<SelectionMouseTracker>> = OnceLock::new();

pub fn set_selection_sender(tx: UnboundedSender<SelectionGesture>) {
    let _ = SELECTION_TX.set(tx);
}
#[cfg(windows)]
static LAST_MOUSE_EMIT: OnceLock<std::sync::Mutex<Instant>> = OnceLock::new();
#[cfg(windows)]
static LAST_NAME_EMIT: OnceLock<std::sync::Mutex<Instant>> = OnceLock::new();

static RAW_INPUT_READY: AtomicBool = AtomicBool::new(false);
static KILL_SWITCH_ARMED: AtomicBool = AtomicBool::new(false);
static KILL_SWITCH_TRIPPED: AtomicBool = AtomicBool::new(false);
/// When the user last used the mouse or the keyboard while the desktop is being worked, epoch ms.
static LAST_HAND_MS: AtomicU64 = AtomicU64::new(0);
static LAST_MOUSE_MS: AtomicU64 = AtomicU64::new(0);
/// When a button of the real mouse was used, or Enter or Space of the real keyboard, epoch ms.
static LAST_PRESS_MS: AtomicU64 = AtomicU64::new(0);
static LAST_ESC_DOWN_MS: AtomicU64 = AtomicU64::new(0);
static PHYSICAL_MOUSE_ACCUM: AtomicI32 = AtomicI32::new(0);
static SHAKE_STATE: OnceLock<std::sync::Mutex<MouseShakeDetector>> = OnceLock::new();
static CONTROL_INTERRUPT_NOTIFY: OnceLock<Arc<Notify>> = OnceLock::new();

#[derive(Debug, Default)]
pub(crate) struct MouseShakeDetector {
    last_sign_x: i32,
    flips: u32,
    travel_px: i32,
    window_start_ms: u64,
}

impl MouseShakeDetector {
    /// Detects rapid back-and-forth mouse shaking (`>= 4` reversals totaling `>= 360px` within `650ms`)
    /// as a local physical kill switch alongside double-`Esc`.
    pub(crate) fn feed(&mut self, dx: i32, dy: i32, now_ms: u64) -> bool {
        if now_ms.saturating_sub(self.window_start_ms) > 650 {
            self.window_start_ms = now_ms;
            self.flips = 0;
            self.travel_px = 0;
            self.last_sign_x = 0;
        }
        let mag = dx.abs() + dy.abs();
        self.travel_px += mag;
        let sign = if dx.abs() >= 12 { dx.signum() } else { 0 };
        if sign != 0 {
            if self.last_sign_x != 0 && sign != self.last_sign_x {
                self.flips += 1;
            }
            self.last_sign_x = sign;
        }
        self.flips >= 4 && self.travel_px >= 360
    }
}

pub fn control_interrupt_notify() -> Arc<Notify> {
    CONTROL_INTERRUPT_NOTIFY
        .get_or_init(|| Arc::new(Notify::new()))
        .clone()
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Arms the global `Esc+Esc` kill switch and starts noticing the user's own mouse and keyboard.
/// Refuses to enter live control mode when the underlying Raw Input listener is unavailable.
pub fn arm_control_kill_switch(require_raw_input: bool) -> Result<(), String> {
    if require_raw_input && !RAW_INPUT_READY.load(Ordering::Acquire) {
        return Err("全局 Esc+Esc 急停监听未就绪，已禁止进入桌面实操模式".to_string());
    }
    KILL_SWITCH_TRIPPED.store(false, Ordering::Release);
    LAST_ESC_DOWN_MS.store(0, Ordering::Release);
    forget_hand();
    KILL_SWITCH_ARMED.store(true, Ordering::Release);
    Ok(())
}

pub fn disarm_control_kill_switch() {
    KILL_SWITCH_ARMED.store(false, Ordering::Release);
    PHYSICAL_MOUSE_ACCUM.store(0, Ordering::Release);
}

pub fn is_kill_switch_tripped() -> bool {
    KILL_SWITCH_TRIPPED.load(Ordering::Acquire)
}

/// How long the user has kept off the mouse and the keyboard.
pub fn hand_idle_ms() -> u64 {
    now_epoch_ms().saturating_sub(LAST_HAND_MS.load(Ordering::Acquire))
}

/// How long ago the user pressed something by hand while the desktop is being worked.
pub fn pressed_ms_ago() -> u64 {
    now_epoch_ms().saturating_sub(LAST_PRESS_MS.load(Ordering::Acquire))
}

/// Leaves out what the user did up to now: they answered a question about the run, not taken the mouse from it.
pub fn forget_hand() {
    LAST_HAND_MS.store(0, Ordering::Release);
    PHYSICAL_MOUSE_ACCUM.store(0, Ordering::Release);
}

/// Counts a movement of the real mouse. A nudge of the desk is a few counts, and they do not add up over a long run.
fn mouse_moved(by: i32, now_ms: u64) -> bool {
    const STROKE_GAP_MS: u64 = 250;
    const STROKE: i32 = 60;
    if now_ms.saturating_sub(LAST_MOUSE_MS.swap(now_ms, Ordering::AcqRel)) > STROKE_GAP_MS {
        PHYSICAL_MOUSE_ACCUM.store(0, Ordering::Release);
    }
    PHYSICAL_MOUSE_ACCUM.fetch_add(by, Ordering::AcqRel) + by >= STROKE
}

pub fn raw_input_monitor_ready() -> bool {
    RAW_INPUT_READY.load(Ordering::Acquire)
}

/// Pure detector helper for 1-second `Esc+Esc` kill-switch timing.
pub(crate) fn record_escape_press(now_ms: u64) -> bool {
    let prev = LAST_ESC_DOWN_MS.swap(now_ms, Ordering::AcqRel);
    prev > 0 && now_ms.saturating_sub(prev) <= 1000
}

#[cfg(windows)]
pub fn get_system_idle_ms() -> u64 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii).as_bool() {
            let now = GetTickCount();
            now.wrapping_sub(lii.dwTime) as u64
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
pub fn get_system_idle_ms() -> u64 {
    0
}

#[cfg(windows)]
unsafe extern "system" fn input_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        let mut size = 0u32;
        let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        let hraw = HRAWINPUT(lparam.0 as *mut _);
        GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size);
        if size > 0 && size <= 1024 {
            let mut buf = vec![0u8; size as usize];
            let read = GetRawInputData(
                hraw,
                RID_INPUT,
                Some(buf.as_mut_ptr() as *mut _),
                &mut size,
                header_size,
            );
            if read != u32::MAX && (read as usize) >= std::mem::size_of::<RAWINPUTHEADER>() {
                let raw = &*(buf.as_ptr() as *const RAWINPUT);
                if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                    const RI_KEY_BREAK_FLAG: u16 = 0x0001;
                    const VK_ESC: u16 = 0x1B;
                    const VK_ENTER: u16 = 0x0D;
                    const VK_SPACEBAR: u16 = 0x20;
                    let kbd = raw.data.keyboard;
                    let is_keydown = (kbd.Flags & RI_KEY_BREAK_FLAG) == 0;
                    if HANDS_WATCHED.load(Ordering::Acquire) {
                        let held = |keys: &[i32]| keys.iter().any(|k| GetAsyncKeyState(*k) < 0);
                        let held = [held(&[0x11]), held(&[0x12]), held(&[0x10]), held(&[0x5B, 0x5C])];
                        tell_hand(Hand::Key { vk: kbd.VKey, down: is_keydown, held });
                    }
                    if is_keydown && kbd.VKey == VK_ESC {
                        if let Some(stx) = SELECTION_TX.get() {
                            let _ = stx.send(SelectionGesture::EscapePressed);
                        }
                    }
                    // Only inspect VK_ESCAPE / human keystrokes while computer-use control is armed;
                    // regular desktop watching never inspects keycodes.
                    if KILL_SWITCH_ARMED.load(Ordering::Acquire) {
                        // A key that was injected has no device.
                        let by_hand = is_keydown && !raw.header.hDevice.0.is_null();
                        if by_hand && matches!(kbd.VKey, VK_ENTER | VK_SPACEBAR) {
                            LAST_PRESS_MS.store(now_epoch_ms(), Ordering::Release);
                        }
                        if by_hand && kbd.VKey == VK_ESC {
                            if record_escape_press(now_epoch_ms()) {
                                KILL_SWITCH_TRIPPED.store(true, Ordering::Release);
                                super::computer_input::release_all_modifiers();
                                control_interrupt_notify().notify_waiters();
                            }
                        } else if by_hand {
                            LAST_HAND_MS.store(now_epoch_ms(), Ordering::Release);
                        }
                    }
                    if let Some(tx) = SIGNAL_TX.get() {
                        let _ = tx.send(InputSignal::Typing);
                    }
                } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                    let mouse = raw.data.mouse;
                    if KILL_SWITCH_ARMED.load(Ordering::Acquire)
                        && !raw.header.hDevice.0.is_null()
                    {
                        let flags = mouse.Anonymous.Anonymous.usButtonFlags;
                        if flags & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_LEFT_BUTTON_UP) as u16 != 0 {
                            LAST_PRESS_MS.store(now_epoch_ms(), Ordering::Release);
                        }
                        let physical_delta = mouse.lLastX.abs() + mouse.lLastY.abs();
                        let shook = SHAKE_STATE
                            .get_or_init(|| std::sync::Mutex::new(MouseShakeDetector::default()))
                            .lock()
                            .unwrap()
                            .feed(mouse.lLastX, mouse.lLastY, now_epoch_ms());
                        if shook {
                            KILL_SWITCH_TRIPPED.store(true, Ordering::Release);
                            super::computer_input::release_all_modifiers();
                            control_interrupt_notify().notify_waiters();
                        } else if flags != 0 || mouse_moved(physical_delta, now_epoch_ms()) {
                            LAST_HAND_MS.store(now_epoch_ms(), Ordering::Release);
                        }
                    }
                    let flags = mouse.Anonymous.Anonymous.usButtonFlags;
                    if flags != 0 && HANDS_WATCHED.load(Ordering::Acquire) {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let (x, y) = (pt.x, pt.y);
                        let turned = mouse.Anonymous.Anonymous.usButtonData as i16 as i32;
                        let told = [
                            (RI_MOUSE_LEFT_BUTTON_DOWN, Hand::Down { x, y, right: false }),
                            (RI_MOUSE_LEFT_BUTTON_UP, Hand::Up { x, y, right: false }),
                            (RI_MOUSE_RIGHT_BUTTON_DOWN, Hand::Down { x, y, right: true }),
                            (RI_MOUSE_RIGHT_BUTTON_UP, Hand::Up { x, y, right: true }),
                            (RI_MOUSE_WHEEL, Hand::Wheel { x, y, right: 0, down: -turned }),
                            (RI_MOUSE_HWHEEL, Hand::Wheel { x, y, right: turned, down: 0 }),
                        ];
                        told.into_iter().filter(|(flag, _)| flags & *flag as u16 != 0).for_each(|(_, hand)| tell_hand(hand));
                    }
                    if (flags & (RI_MOUSE_LEFT_BUTTON_DOWN as u16)) != 0 {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let lock = SELECTION_TRACKER.get_or_init(|| std::sync::Mutex::new(SelectionMouseTracker::default()));
                        lock.lock().unwrap().on_left_down(pt.x, pt.y);
                        if let Some(stx) = SELECTION_TX.get() {
                            let _ = stx.send(SelectionGesture::MouseDownOutside { x: pt.x, y: pt.y });
                        }
                    }
                    if (flags & (RI_MOUSE_LEFT_BUTTON_UP as u16)) != 0 {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let dbl = (GetDoubleClickTime() as u64).clamp(250, 800);
                        let lock = SELECTION_TRACKER.get_or_init(|| std::sync::Mutex::new(SelectionMouseTracker::default()));
                        let selected = lock.lock().unwrap().on_left_up(pt.x, pt.y, now_epoch_ms(), dbl);
                        if selected {
                            if let Some(stx) = SELECTION_TX.get() {
                                let _ = stx.send(SelectionGesture::MouseUp { x: pt.x, y: pt.y });
                            }
                        }
                    }
                    if (flags & (RI_MOUSE_WHEEL as u16 | RI_MOUSE_HWHEEL as u16)) != 0 {
                        let delta = (mouse.Anonymous.Anonymous.usButtonData as i16).abs() as i32;
                        if delta >= 240 {
                            if let Some(stx) = SELECTION_TX.get() {
                                let _ = stx.send(SelectionGesture::WheelLarge { delta });
                            }
                        }
                        if let Some(tx) = SIGNAL_TX.get() {
                            let _ = tx.send(InputSignal::Scroll);
                        }
                    } else if mouse.lLastX != 0 || mouse.lLastY != 0 {
                        let lock = LAST_MOUSE_EMIT
                            .get_or_init(|| std::sync::Mutex::new(Instant::now() - Duration::from_secs(1)));
                        let mut last = lock.lock().unwrap();
                        if last.elapsed() >= Duration::from_millis(150) {
                            *last = Instant::now();
                            if let Some(tx) = SIGNAL_TX.get() {
                                let _ = tx.send(InputSignal::MouseMove);
                            }
                        }
                    }
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        if let Some(tx) = SIGNAL_TX.get() {
            let _ = tx.send(InputSignal::ForegroundChanged);
        }
        if let Some(stx) = SELECTION_TX.get() {
            let _ = stx.send(SelectionGesture::ForegroundChanged);
        }
    } else if event == EVENT_OBJECT_NAMECHANGE && id_object == 0 {
        if hwnd == GetForegroundWindow() {
            let lock = LAST_NAME_EMIT
                .get_or_init(|| std::sync::Mutex::new(Instant::now() - Duration::from_secs(1)));
            let mut last = lock.lock().unwrap();
            if last.elapsed() >= Duration::from_millis(300) {
                *last = Instant::now();
                if let Some(tx) = SIGNAL_TX.get() {
                    let _ = tx.send(InputSignal::ForegroundChanged);
                }
            }
        }
    }
}

/// Spawns a single dedicated OS thread with a hidden `HWND_MESSAGE` window for
/// zero-polling Raw Input + `SetWinEventHook` foreground tracking.
pub fn spawn_input_and_window_monitor(tx: UnboundedSender<InputSignal>) {
    #[cfg(windows)]
    {
        let _ = SIGNAL_TX.set(tx);
        std::thread::Builder::new()
            .name("glimpse-input-monitor".to_string())
            .spawn(|| unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let class_name = w!("GlimpseRawInputMsgWnd");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(input_wndproc),
                    hInstance: hinst.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    Default::default(),
                    class_name,
                    w!("GlimpseInputSink"),
                    Default::default(),
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    None,
                    hinst,
                    None,
                )
                .unwrap_or(HWND::default());

                if !hwnd.0.is_null() {
                    let devices = [
                        RAWINPUTDEVICE {
                            usUsagePage: 0x01,
                            usUsage: 0x06, // Keyboard
                            dwFlags: RIDEV_INPUTSINK,
                            hwndTarget: hwnd,
                        },
                        RAWINPUTDEVICE {
                            usUsagePage: 0x01,
                            usUsage: 0x02, // Mouse
                            dwFlags: RIDEV_INPUTSINK,
                            hwndTarget: hwnd,
                        },
                    ];
                    if RegisterRawInputDevices(
                        &devices,
                        std::mem::size_of::<RAWINPUTDEVICE>() as u32,
                    )
                    .is_ok()
                    {
                        RAW_INPUT_READY.store(true, Ordering::Release);
                    }
                }

                let hook_fg = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let hook_name = SetWinEventHook(
                    EVENT_OBJECT_NAMECHANGE,
                    EVENT_OBJECT_NAMECHANGE,
                    None,
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if !hook_fg.is_invalid() {
                    let _ = UnhookWinEvent(hook_fg);
                }
                if !hook_name.is_invalid() {
                    let _ = UnhookWinEvent(hook_name);
                }
            })
            .ok();
    }
    #[cfg(not(windows))]
    let _ = tx;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_escape_within_1000ms_trips_kill_switch() {
        LAST_ESC_DOWN_MS.store(0, Ordering::Release);
        assert!(!record_escape_press(1000));
        assert!(!record_escape_press(2500));
        assert!(record_escape_press(3200));
    }

    #[test]
    fn live_control_refuses_when_raw_input_unavailable() {
        let prev = RAW_INPUT_READY.swap(false, Ordering::AcqRel);
        let res = arm_control_kill_switch(true);
        assert!(res.is_err());
        assert!(arm_control_kill_switch(false).is_ok());
        disarm_control_kill_switch();
        RAW_INPUT_READY.store(prev, Ordering::Release);
    }

    #[test]
    fn selection_tracker_ignores_single_click_and_catches_drag_or_double_click() {
        let mut t = SelectionMouseTracker::default();
        // Plain single click
        t.on_left_down(100, 100);
        assert!(!t.on_left_up(102, 101, 1000, 500));
        // Slow second click outside double-click window
        t.on_left_down(102, 101);
        assert!(!t.on_left_up(102, 101, 1800, 500));
        // Quick second click (double-click word selection)
        t.on_left_down(102, 101);
        assert!(t.on_left_up(103, 102, 2000, 500));
        // Quick third click (triple-click line selection)
        t.on_left_down(103, 102);
        assert!(t.on_left_up(103, 102, 2200, 500));
        // Drag > 10px
        t.on_left_down(300, 300);
        assert!(t.on_left_up(340, 305, 5000, 500));
    }

    #[test]
    fn small_nudges_far_apart_are_not_the_user_taking_over() {
        forget_hand();
        for i in 0..20 {
            assert!(!mouse_moved(8, 10_000 + i * 400));
        }
        assert!(!mouse_moved(30, 30_000));
        assert!(mouse_moved(40, 30_020));
        forget_hand();
        assert!(hand_idle_ms() > 60_000);
    }

    #[test]
    fn mouse_shake_trips_kill_switch() {
        let mut d = MouseShakeDetector::default();
        assert!(!d.feed(80, 0, 100));
        assert!(!d.feed(-90, 0, 180));
        assert!(!d.feed(95, 0, 260));
        assert!(!d.feed(-85, 0, 340));
        assert!(d.feed(90, 0, 420));
    }
}
