//! Low-level Windows desktop input injection and window focus helpers for `computer_use`.
//! All OS calls stay isolated in `win/` behind safety guardrails (`Esc+Esc` kill switch,
//! physical takeover detection, Dry-Run mode, and approval/privacy checks).

use super::input_monitor::set_synthetic_input_active;

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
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
        EnumWindows, GetSystemMetrics, GetWindowTextW, IsWindowVisible, SetForegroundWindow,
        ShowWindow, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        SW_RESTORE,
    },
};

struct SyntheticScope;

impl SyntheticScope {
    fn enter() -> Self {
        set_synthetic_input_active(true);
        Self
    }
}

impl Drop for SyntheticScope {
    fn drop(&mut self) {
        set_synthetic_input_active(false);
    }
}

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
        let _guard = SyntheticScope::enter();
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

pub fn inject_click(x: i32, y: i32, button: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _guard = SyntheticScope::enter();
        let (ax, ay) = to_abs_virtual_coords(x, y);
        let (down, up) = match button {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        let inputs = [
            make_mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK),
            make_mouse_input(ax, ay, 0, down | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK),
            make_mouse_input(ax, ay, 0, up | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK),
        ];
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("SendInput 点击注入失败".to_string());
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
        let _guard = SyntheticScope::enter();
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

pub fn inject_scroll(x: i32, y: i32, delta_x: i32, delta_y: i32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _guard = SyntheticScope::enter();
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
        let _guard = SyntheticScope::enter();
        let mut inputs = Vec::new();
        for ch in text.encode_utf16() {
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
        let _guard = SyntheticScope::enter();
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

/// Returns `(origin_x, origin_y, width, height)` of the Windows virtual desktop
/// (supports multi-monitor setups with negative coordinates).
pub fn virtual_screen_bounds() -> (i32, i32, i32, i32) {
    #[cfg(windows)]
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    }
    #[cfg(not(windows))]
    {
        (0, 0, 1920, 1080)
    }
}

/// Nudges the cursor slightly after clicking dense icon areas so hover tooltips do not
/// occlude the next observed frame.
pub fn nudge_cursor_micro(dx: i32, dy: i32) {
    #[cfg(windows)]
    {
        let _guard = SyntheticScope::enter();
        let inp = make_mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE);
        unsafe {
            let _ = SendInput(&[inp], std::mem::size_of::<INPUT>() as i32);
        }
    }
    #[cfg(not(windows))]
    let _ = (dx, dy);
}

pub fn focus_window_by_title(title_query: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        struct Search {
            needle: String,
            found: Option<(HWND, String)>,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                let ctx = &mut *(lparam.0 as *mut Search);
                if title.to_lowercase().contains(&ctx.needle) {
                    ctx.found = Some((hwnd, title));
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let needle = title_query.trim().to_lowercase();
        if needle.is_empty() {
            return Err("窗口标题关键字不能为空".to_string());
        }
        let mut search = Search { needle, found: None };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut search as *mut Search as isize));
            if let Some((hwnd, title)) = search.found {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
                return Ok(title);
            }
        }
        return Err(format!("未找到标题包含「{title_query}」的可见窗口"));
    }
    #[cfg(not(windows))]
    {
        let _ = title_query;
        Ok("ok".to_string())
    }
}
