//! Low-level Windows desktop input injection and window focus helpers for `computer_use`.
//! All OS calls stay isolated in `win/` behind safety guardrails (`Esc+Esc` kill switch,
//! giving way to the user's own mouse, and approval/privacy checks).

#[cfg(windows)]
use windows::Win32::{
    Foundation::{HWND, POINT},
    System::Threading::{AttachThreadInput, GetCurrentThreadId},
    UI::Input::KeyboardAndMouse::{
        SendInput, VkKeyScanW, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
        MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_BACK, VK_CONTROL,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU,
        VK_LSHIFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT,
        VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    },
    UI::WindowsAndMessaging::{
        BringWindowToTop, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, ShowWindow, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, SW_RESTORE,
    },
};

#[cfg(windows)]
fn to_abs_virtual_coords(x: i32, y: i32) -> (i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let nx = (((x - vx) as f64) * 65535.0 / (vw - 1).max(1) as f64)
            .round()
            .clamp(0.0, 65535.0) as i32;
        let ny = (((y - vy) as f64) * 65535.0 / (vh - 1).max(1) as f64)
            .round()
            .clamp(0.0, 65535.0) as i32;
        (nx, ny)
    }
}

#[cfg(windows)]
fn make_mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(windows)]
fn make_key_input(vk: VIRTUAL_KEY, scan: u16, flags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Immediately releases all modifier keys and mouse buttons on kill-switch or abort.
pub fn release_all_modifiers() {
    #[cfg(windows)]
    {
        let keys = [
            VK_SHIFT,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ];
        let mut batch: Vec<INPUT> = keys
            .into_iter()
            .map(|vk| make_key_input(vk, 0, KEYEVENTF_KEYUP))
            .collect();
        batch.push(make_mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP));
        batch.push(make_mouse_input(0, 0, 0, MOUSEEVENTF_RIGHTUP));
        batch.push(make_mouse_input(0, 0, 0, MOUSEEVENTF_MIDDLEUP));
        unsafe {
            let _ = SendInput(&batch, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

/// Moves the pointer there in one short stroke, so that it can be followed by eye.
#[cfg(windows)]
fn glide_to(x: i32, y: i32) {
    let mut from = POINT::default();
    let _ = unsafe { GetCursorPos(&mut from) };
    let (dx, dy) = ((x - from.x) as f64, (y - from.y) as f64);
    let steps = (dx.hypot(dy) / 90.0).clamp(1.0, 12.0) as i32;
    for i in 1..=steps {
        let left = 1.0 - i as f64 / steps as f64;
        let done = 1.0 - left * left * left;
        let (ax, ay) = to_abs_virtual_coords(from.x + (dx * done).round() as i32, from.y + (dy * done).round() as i32);
        let step = [make_mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)];
        unsafe { SendInput(&step, std::mem::size_of::<INPUT>() as i32) };
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

pub fn inject_click(x: i32, y: i32, button: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let (ax, ay) = to_abs_virtual_coords(x, y);
        let (down, up) = match button {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        glide_to(x, y);
        // Some programs only take a press that lasts a moment.
        for press in [down, up] {
            let input = [make_mouse_input(ax, ay, 0, press | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)];
            if unsafe { SendInput(&input, std::mem::size_of::<INPUT>() as i32) } == 0 {
                return Err("系统没有接受这次点击".to_string());
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, button);
        Ok(())
    }
}

pub fn inject_double_click(x: i32, y: i32) -> Result<(), String> {
    inject_click(x, y, "left")?;
    std::thread::sleep(std::time::Duration::from_millis(45));
    inject_click(x, y, "left")
}

pub fn inject_drag(from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let (fx, fy) = to_abs_virtual_coords(from_x, from_y);
        let (tx, ty) = to_abs_virtual_coords(to_x, to_y);
        let start = [
            make_mouse_input(fx, fy, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK),
            make_mouse_input(fx, fy, 0, MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK),
        ];
        unsafe {
            let _ = SendInput(&start, std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(std::time::Duration::from_millis(35));
        let steps = 8;
        for i in 1..=steps {
            let mx = fx + ((tx - fx) * i) / steps;
            let my = fy + ((ty - fy) * i) / steps;
            let mv = [make_mouse_input(mx, my, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)];
            unsafe {
                let _ = SendInput(&mv, std::mem::size_of::<INPUT>() as i32);
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        let up = [make_mouse_input(tx, ty, 0, MOUSEEVENTF_LEFTUP | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)];
        unsafe {
            let _ = SendInput(&up, std::mem::size_of::<INPUT>() as i32);
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = (from_x, from_y, to_x, to_y);
        Ok(())
    }
}

/// Turns the wheel by notches: up and right are positive.
pub fn inject_scroll(x: i32, y: i32, delta_x: i32, delta_y: i32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let (ax, ay) = to_abs_virtual_coords(x, y);
        let mut inputs = vec![make_mouse_input(
            ax,
            ay,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )];
        if delta_y != 0 {
            inputs.push(make_mouse_input(ax, ay, (delta_y * 120) as u32, MOUSEEVENTF_WHEEL));
        }
        if delta_x != 0 {
            inputs.push(make_mouse_input(ax, ay, (delta_x * 120) as u32, MOUSEEVENTF_HWHEEL));
        }
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("SendInput 滚轮注入失败".to_string());
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, delta_x, delta_y);
        Ok(())
    }
}

pub fn inject_type(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut inputs = Vec::new();
        for ch in text.encode_utf16().filter(|c| *c != b'\r' as u16) {
            if ch == b'\n' as u16 {
                inputs.push(make_key_input(VK_RETURN, 0, Default::default()));
                inputs.push(make_key_input(VK_RETURN, 0, KEYEVENTF_KEYUP));
            } else {
                inputs.push(make_key_input(VIRTUAL_KEY(0), ch, KEYEVENTF_UNICODE));
                inputs.push(make_key_input(VIRTUAL_KEY(0), ch, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
        if inputs.is_empty() {
            return Ok(());
        }
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("SendInput 文本输入失败".to_string());
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Ok(())
    }
}

#[cfg(windows)]
fn parse_vk(name: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "ctrl" | "control" => Some((VK_CONTROL, false)),
        "alt" | "menu" => Some((VK_MENU, false)),
        "shift" => Some((VK_SHIFT, false)),
        "win" | "super" | "cmd" | "meta" => Some((VK_LWIN, true)),
        "enter" | "return" => Some((VK_RETURN, false)),
        "tab" => Some((VK_TAB, false)),
        "esc" | "escape" => Some((VK_ESCAPE, false)),
        "space" => Some((VK_SPACE, false)),
        "backspace" | "back" => Some((VK_BACK, false)),
        "delete" | "del" => Some((VK_DELETE, true)),
        "home" => Some((VK_HOME, true)),
        "end" => Some((VK_END, true)),
        "pageup" | "pgup" => Some((VK_PRIOR, true)),
        "pagedown" | "pgdn" => Some((VK_NEXT, true)),
        "up" | "arrowup" => Some((VK_UP, true)),
        "down" | "arrowdown" => Some((VK_DOWN, true)),
        "left" | "arrowleft" => Some((VK_LEFT, true)),
        "right" | "arrowright" => Some((VK_RIGHT, true)),
        s if s.starts_with('f') && s.len() <= 3 => {
            if let Ok(n) = s[1..].parse::<u16>() {
                if (1..=24).contains(&n) {
                    return Some((VIRTUAL_KEY(0x70 + n - 1), false));
                }
            }
            None
        }
        s if s.chars().count() == 1 => {
            let ch = s.chars().next()?;
            let code = unsafe { VkKeyScanW(ch as u16) };
            if code == -1 {
                None
            } else {
                Some((VIRTUAL_KEY((code & 0xff) as u16), false))
            }
        }
        _ => None,
    }
}

pub fn inject_key_combo(keys: &[String]) -> Result<(), String> {
    #[cfg(windows)]
    {
        if keys.is_empty() {
            return Err("组合键不能为空".to_string());
        }
        let mut parsed = Vec::with_capacity(keys.len());
        for k in keys {
            let Some(vk) = parse_vk(k) else {
                return Err(format!("不支持的按键名: {k}"));
            };
            parsed.push(vk);
        }
        let mut inputs = Vec::with_capacity(parsed.len() * 2);
        for &(vk, ext) in &parsed {
            let flags = if ext { KEYEVENTF_EXTENDEDKEY } else { Default::default() };
            inputs.push(make_key_input(vk, 0, flags));
        }
        for &(vk, ext) in parsed.iter().rev() {
            let flags = if ext {
                KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            } else {
                KEYEVENTF_KEYUP
            };
            inputs.push(make_key_input(vk, 0, flags));
        }
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("SendInput 组合键注入失败".to_string());
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = keys;
        Ok(())
    }
}

/// Brings a window to the front, for the keys that follow.
pub fn bring_to_front(hwnd: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        let hwnd = HWND(hwnd as *mut _);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        // Windows lets a program hand over the front only while it shares the input of the one that has it.
        let me = GetCurrentThreadId();
        let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let joined = front != 0 && front != me && AttachThreadInput(me, front, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if joined {
            let _ = AttachThreadInput(me, front, false);
        }
        GetForegroundWindow() == hwnd
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Whether one of our own windows has the keyboard.
pub fn we_are_in_front() -> bool {
    #[cfg(windows)]
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        pid == std::process::id()
    }
    #[cfg(not(windows))]
    false
}

/// Switches to the first window whose title or program has `query` in it.
pub fn focus_window_by_title(query: &str) -> Result<String, String> {
    let wanted = query.trim().to_lowercase();
    if wanted.is_empty() {
        return Err("没有说要切到哪个窗口".to_string());
    }
    let (hwnd, _, title) = super::capture::open_windows()
        .into_iter()
        .find(|(_, app, title)| title.to_lowercase().contains(&wanted) || app.to_lowercase().trim_end_matches(".exe") == wanted)
        .ok_or_else(|| format!("没有找到叫「{}」的窗口", query.trim()))?;
    bring_to_front(hwnd);
    Ok(title)
}
