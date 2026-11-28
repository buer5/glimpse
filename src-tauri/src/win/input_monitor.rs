use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

#[cfg(windows)]
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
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
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow,
                GetMessageW, RegisterClassW, TranslateMessage, EVENT_OBJECT_NAMECHANGE,
                EVENT_SYSTEM_FOREGROUND, HWND_MESSAGE, MSG, RI_MOUSE_HWHEEL, RI_MOUSE_WHEEL,
                WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_INPUT, WNDCLASSW,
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

#[cfg(windows)]
static SIGNAL_TX: OnceLock<UnboundedSender<InputSignal>> = OnceLock::new();
#[cfg(windows)]
static LAST_MOUSE_EMIT: OnceLock<std::sync::Mutex<Instant>> = OnceLock::new();
#[cfg(windows)]
static LAST_NAME_EMIT: OnceLock<std::sync::Mutex<Instant>> = OnceLock::new();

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
                    // Strictly never inspect keycode/scancode; only signal typing activity.
                    if let Some(tx) = SIGNAL_TX.get() {
                        let _ = tx.send(InputSignal::Typing);
                    }
                } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                    let mouse = raw.data.mouse;
                    let flags = mouse.Anonymous.Anonymous.usButtonFlags;
                    if (flags & (RI_MOUSE_WHEEL as u16 | RI_MOUSE_HWHEEL as u16)) != 0 {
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
                    let _ = RegisterRawInputDevices(
                        &devices,
                        std::mem::size_of::<RAWINPUTDEVICE>() as u32,
                    );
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
