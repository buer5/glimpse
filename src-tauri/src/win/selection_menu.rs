//! Global mouse selection detection, non-intrusive UIA text extraction with clipboard-safe
//! `Ctrl+C` fallback, and `WS_EX_NOACTIVATE` floating selection popup window.

use crate::state::AppState;
use crate::storage::config::{SelectionModifier, SelectionTriggerMode};
use crate::win::input_monitor::{self, SelectionGesture};
use crate::win::{overlay, stealth, ui_text};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tokio::sync::mpsc::unbounded_channel;

pub const LABEL: &str = "selection";
const PILL_LOGICAL_W: f64 = 159.0;
const PILL_LOGICAL_H: f64 = 56.0;
/// Room around what is drawn for its shadow. The same as `EDGE` in src/selection/SelectionApp.tsx.
const EDGE: f64 = 10.0;

static PINNED: AtomicBool = AtomicBool::new(false);
static VISIBLE: AtomicBool = AtomicBool::new(false);
static WINDOW_RECT: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
static LAST_ANCHOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static LATEST_PAYLOAD: Mutex<Option<SelectionPopupPayload>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize)]
pub struct SelectionPopupPayload {
    pub id: u64,
    pub text: String,
    pub app_name: String,
    pub x: i32,
    pub y: i32,
    pub theme: String,
    pub default_target_lang: String,
    pub engine_priority: String,
}

static POPUP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn is_pinned() -> bool {
    PINNED.load(Ordering::Acquire)
}

pub fn set_pinned(app: &AppHandle, pinned: bool) {
    PINNED.store(pinned, Ordering::Release);
    let _ = app.emit_to(LABEL, "glimpse://selection-pinned", pinned);
}

pub fn latest_payload() -> Option<SelectionPopupPayload> {
    LATEST_PAYLOAD.lock().unwrap().clone()
}

pub fn point_in_rect(x: i32, y: i32, rect: (i32, i32, i32, i32)) -> bool {
    x >= rect.0 && x <= rect.2 && y >= rect.1 && y <= rect.3
}

/// Clamps floating popup coordinates into `work_area` (`left, top, right, bottom`), placing it
/// slightly below-right of the cursor by default and flipping above/left when near screen edges.
pub fn clamp_popup_to_work_area(
    cursor_x: i32,
    cursor_y: i32,
    width_px: i32,
    height_px: i32,
    work_area: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (wl, wt, wr, wb) = work_area;
    let margin = 10;
    let mut x = cursor_x + 12;
    let mut y = cursor_y + 18;

    if x + width_px + margin > wr {
        x = (cursor_x - width_px - 10).max(wl + margin);
    }
    if y + height_px + margin > wb {
        y = (cursor_y - height_px - 14).max(wt + margin);
    }
    x = x.clamp(wl + margin, (wr - width_px - margin).max(wl + margin));
    y = y.clamp(wt + margin, (wb - height_px - margin).max(wt + margin));
    (x, y)
}

/// Where a window of this size goes so that what is drawn in it lies by the cursor and on the screen.
fn place_by_cursor(cursor: (i32, i32), logical_w: f64, logical_h: f64) -> (i32, i32, i32, i32) {
    let (scale, work) = monitor_scale_and_work_area(cursor.0, cursor.1);
    let px = |v: f64| (v * scale).round() as i32;
    let (w, h, edge) = (px(logical_w), px(logical_h), px(EDGE));
    let (x, y) = clamp_popup_to_work_area(cursor.0, cursor.1, w - 2 * edge, h - 2 * edge, work);
    (x - edge, y - edge, w, h)
}

#[cfg(windows)]
fn monitor_scale_and_work_area(x: i32, y: i32) -> (f64, (i32, i32, i32, i32)) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
        } else {
            (0, 0, 1920, 1080)
        };
        let fg = GetForegroundWindow();
        let dpi = if !fg.0.is_null() {
            overlay::window_dpi(fg) as f64
        } else {
            96.0
        };
        ((dpi / 96.0).clamp(1.0, 3.0), work)
    }
}

#[cfg(not(windows))]
fn monitor_scale_and_work_area(_x: i32, _y: i32) -> (f64, (i32, i32, i32, i32)) {
    (1.0, (0, 0, 1920, 1080))
}

#[cfg(windows)]
fn configure_noactivate_style(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST,
    };
    let Ok(raw) = window.hwnd() else { return };
    let hwnd = HWND(raw.0 as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let desired_ex = ex
            | (WS_EX_NOACTIVATE.0 as isize)
            | (WS_EX_TOOLWINDOW.0 as isize)
            | (WS_EX_TOPMOST.0 as isize);
        if desired_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired_ex);
        }
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    overlay::strip_native_frame(window);
}

#[cfg(not(windows))]
fn configure_noactivate_style(_window: &WebviewWindow) {}

fn ensure_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("selection.html".into()))
        .title("Glimpse Selection")
        .inner_size(PILL_LOGICAL_W, PILL_LOGICAL_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .focusable(false)
        .build()
        .map_err(|e| format!("创建划词浮窗失败：{e}"))?;
    configure_noactivate_style(&w);
    let sel_app = app.clone();
    w.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            hide_popup(&sel_app, true);
        }
    });
    Ok(w)
}

#[cfg(windows)]
fn position_and_show_noactivate(window: &WebviewWindow, x: i32, y: i32, w_px: i32, h_px: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    };
    configure_noactivate_style(window);
    if let Ok(raw) = window.hwnd() {
        let hwnd = HWND(raw.0 as *mut _);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    overlay::apply_capture_affinity(window);
    *WINDOW_RECT.lock().unwrap() = Some((x, y, x + w_px, y + h_px));
    VISIBLE.store(true, Ordering::Release);
}

#[cfg(not(windows))]
fn position_and_show_noactivate(window: &WebviewWindow, x: i32, y: i32, w_px: i32, h_px: i32) {
    let _ = (window, x, y, w_px, h_px);
    VISIBLE.store(true, Ordering::Release);
}

pub fn hide_popup(app: &AppHandle, force: bool) {
    if !force && PINNED.load(Ordering::Acquire) {
        return;
    }
    PINNED.store(false, Ordering::Release);
    VISIBLE.store(false, Ordering::Release);
    *WINDOW_RECT.lock().unwrap() = None;
    if let Some(w) = app.get_webview_window(LABEL) {
        #[cfg(windows)]
        if let Ok(raw) = w.hwnd() {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            unsafe {
                let _ = ShowWindow(HWND(raw.0 as *mut _), SW_HIDE);
            }
        }
        let _ = w.hide();
    }
}

pub fn resize_popup(app: &AppHandle, logical_w: f64, logical_h: f64) -> Result<(), String> {
    if !VISIBLE.load(Ordering::Acquire) {
        return Ok(());
    }
    let Some(w) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let anchor = LAST_ANCHOR.lock().unwrap().unwrap_or((300, 300));
    let (x, y, w_px, h_px) = place_by_cursor(anchor, logical_w.clamp(140.0, 680.0), logical_h.clamp(36.0, 560.0));
    position_and_show_noactivate(&w, x, y, w_px, h_px);
    Ok(())
}

#[cfg(windows)]
fn is_modifier_pressed(modifier: SelectionModifier) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    let vk = match modifier {
        SelectionModifier::Ctrl => VK_CONTROL.0 as i32,
        SelectionModifier::Alt => VK_MENU.0 as i32,
        SelectionModifier::Shift => VK_SHIFT.0 as i32,
    };
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
fn is_modifier_pressed(_modifier: SelectionModifier) -> bool {
    true
}

#[cfg(windows)]
fn foreground_window_info() -> Option<(isize, u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let proc_name = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .and_then(|handle| {
                let mut buf = vec![0u16; 512];
                let mut size = buf.len() as u32;
                let ok = QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    windows::core::PWSTR(buf.as_mut_ptr()),
                    &mut size,
                );
                let _ = CloseHandle(handle);
                if ok.is_ok() && size > 0 {
                    let full = String::from_utf16_lossy(&buf[..size as usize]);
                    std::path::Path::new(&full)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        Some((fg.0 as isize, pid, proc_name))
    }
}

#[cfg(not(windows))]
fn foreground_window_info() -> Option<(isize, u32, String)> {
    None
}

#[cfg(windows)]
mod clip_guard {
    use std::ptr::copy_nonoverlapping;
    use std::thread::sleep;
    use std::time::Duration;
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
    };

    const CF_UNICODETEXT_U32: u32 = 13;

    fn is_restorable_memory_format(fmt: u32) -> bool {
        // Skip GDI kernel handle formats (CF_BITMAP=2, CF_METAFILEPICT=3, CF_PALETTE=9, CF_ENHMETAFILE=14)
        // while preserving CF_TEXT(1), CF_OEMTEXT(7), CF_UNICODETEXT(13), CF_HDROP(15), CF_LOCALE(16),
        // and custom formats (>= 0xC000 such as HTML Format / RTF).
        matches!(fmt, 1 | 7 | 8 | 13 | 15 | 16 | 17) || fmt >= 0xC000
    }

    fn open_clipboard_retry() -> bool {
        for _ in 0..4 {
            unsafe {
                if OpenClipboard(None).is_ok() {
                    return true;
                }
            }
            sleep(Duration::from_millis(8));
        }
        false
    }

    pub fn snapshot_clipboard() -> Vec<(u32, Vec<u8>)> {
        if !open_clipboard_retry() {
            return Vec::new();
        }
        let mut items = Vec::new();
        unsafe {
            let mut fmt = EnumClipboardFormats(0);
            while fmt != 0 {
                if is_restorable_memory_format(fmt) {
                    if let Ok(h) = GetClipboardData(fmt) {
                        let hg = HGLOBAL(h.0);
                        let size = GlobalSize(hg);
                        if size > 0 && size <= 8 * 1024 * 1024 {
                            let ptr = GlobalLock(hg) as *const u8;
                            if !ptr.is_null() {
                                let mut bytes = vec![0u8; size];
                                copy_nonoverlapping(ptr, bytes.as_mut_ptr(), size);
                                let _ = GlobalUnlock(hg);
                                items.push((fmt, bytes));
                            }
                        }
                    }
                }
                fmt = EnumClipboardFormats(fmt);
            }
            let _ = CloseClipboard();
        }
        items
    }

    pub fn restore_clipboard(items: &[(u32, Vec<u8>)]) {
        if !open_clipboard_retry() {
            return;
        }
        unsafe {
            if EmptyClipboard().is_ok() {
                for (fmt, bytes) in items {
                    if bytes.is_empty() {
                        continue;
                    }
                    if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) {
                        let ptr = GlobalLock(hmem) as *mut u8;
                        if !ptr.is_null() {
                            copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                            let _ = GlobalUnlock(hmem);
                            let _ = SetClipboardData(*fmt, HANDLE(hmem.0));
                        }
                    }
                }
            }
            let _ = CloseClipboard();
        }
    }

    fn read_unicode_clipboard() -> Option<String> {
        if !open_clipboard_retry() {
            return None;
        }
        let text = unsafe {
            let res = (|| {
                let h = GetClipboardData(CF_UNICODETEXT_U32).ok()?;
                let hg = HGLOBAL(h.0);
                let size = GlobalSize(hg);
                if size < 2 {
                    return None;
                }
                let ptr = GlobalLock(hg) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let words = std::slice::from_raw_parts(ptr, size / 2);
                let nul = words.iter().position(|&c| c == 0).unwrap_or(words.len());
                let out = String::from_utf16_lossy(&words[..nul]);
                let _ = GlobalUnlock(hg);
                Some(out)
            })();
            let _ = CloseClipboard();
            res
        };
        text.filter(|s| !s.trim().is_empty())
    }

    fn key_input(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    pub fn fallback_copy_and_restore() -> Option<String> {
        let backup = snapshot_clipboard();
        let before_seq = unsafe { GetClipboardSequenceNumber() };

        let send_ctrl_c = || unsafe {
            let alt_held = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            let shift_held = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let mut seq = Vec::new();
            if alt_held {
                seq.push(key_input(VK_MENU.0, true));
            }
            if shift_held {
                seq.push(key_input(VK_SHIFT.0, true));
            }
            seq.push(key_input(VK_CONTROL.0, false));
            seq.push(key_input(0x43, false)); // 'C'
            seq.push(key_input(0x43, true));
            seq.push(key_input(VK_CONTROL.0, true));
            let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        };
        send_ctrl_c();

        let mut changed = false;
        for attempt in 0..16 {
            sleep(Duration::from_millis(15));
            let cur_seq = unsafe { GetClipboardSequenceNumber() };
            if cur_seq != before_seq {
                changed = true;
                break;
            }
            if attempt == 5 {
                send_ctrl_c();
            }
        }
        let copied = if changed { read_unicode_clipboard() } else { None };
        restore_clipboard(&backup);
        copied
    }
}

#[cfg(not(windows))]
mod clip_guard {
    pub fn fallback_copy_and_restore() -> Option<String> {
        None
    }
}

fn try_extract_and_show(app: &AppHandle, cursor_x: i32, cursor_y: i32) {
    // Ignore drags inside the selection popup itself.
    if VISIBLE.load(Ordering::Acquire) {
        if let Some(rect) = *WINDOW_RECT.lock().unwrap() {
            if point_in_rect(cursor_x, cursor_y, rect) {
                return;
            }
        }
    }

    let sel_cfg = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        if !rt.config.selection_menu.enabled || rt.stealth_hidden {
            return;
        }
        (
            rt.config.selection_menu.clone(),
            rt.config.theme.clone(),
        )
    };
    let (cfg, theme) = sel_cfg;

    if cfg.trigger_mode == SelectionTriggerMode::Modifier && !is_modifier_pressed(cfg.modifier) {
        return;
    }

    let Some((fg_hwnd, fg_pid, proc_name)) = foreground_window_info() else {
        return;
    };
    if fg_pid == std::process::id() || cfg.is_process_blacklisted(&proc_name) {
        return;
    }

    if cfg.fullscreen_silent {
        match stealth::detect_environment_status() {
            stealth::EnvironmentStatus::FullscreenGame
            | stealth::EnvironmentStatus::FullscreenVideo
            | stealth::EnvironmentStatus::ScreenSharingOrRecording(_) => return,
            stealth::EnvironmentStatus::Normal => {}
        }
    }

    // 1) Non-intrusive UI Automation selected range. A drag is over only with the mouse-up, and some programs take
    //    a moment longer than that to say what was marked, so an empty answer is asked for again.
    // 2) Clipboard-snapshot preserving Ctrl+C fallback only when UIA returns None
    let read = |after_ms: u64| {
        std::thread::sleep(Duration::from_millis(after_ms));
        ui_text::read_selected_text(fg_hwnd, (cursor_x, cursor_y), Duration::from_millis(260))
    };
    let selected = read(0)
        .or_else(|| read(90))
        .or_else(clip_guard::fallback_copy_and_restore)
        .or_else(|| read(120));

    let Some(raw_text) = selected else {
        crate::storage::logs::append("selection", &format!("{proc_name}：松开鼠标后没有读到选中的文字"));
        return;
    };
    let text = raw_text.trim();
    if text.is_empty() || text.chars().count() > 6000 {
        return;
    }

    let (px, py, w_px, h_px) = place_by_cursor((cursor_x, cursor_y), PILL_LOGICAL_W, PILL_LOGICAL_H);
    *LAST_ANCHOR.lock().unwrap() = Some((cursor_x, cursor_y));

    let payload = SelectionPopupPayload {
        id: POPUP_SEQ.fetch_add(1, Ordering::Relaxed),
        text: text.to_string(),
        app_name: proc_name,
        x: px,
        y: py,
        theme,
        default_target_lang: cfg.default_target_lang,
        engine_priority: match cfg.engine_priority {
            crate::storage::config::SelectionTranslatePriority::Stable => "stable".into(),
            crate::storage::config::SelectionTranslatePriority::GoogleFirst => "google_first".into(),
            crate::storage::config::SelectionTranslatePriority::MicrosoftFirst => "microsoft_first".into(),
        },
    };
    *LATEST_PAYLOAD.lock().unwrap() = Some(payload.clone());
    PINNED.store(false, Ordering::Release);

    if let Ok(win) = ensure_window(app) {
        position_and_show_noactivate(&win, px, py, w_px, h_px);
        let _ = win.emit("glimpse://selection-popup", &payload);
    }
}

pub fn spawn(app: AppHandle) {
    let (tx, mut rx) = unbounded_channel::<SelectionGesture>();
    input_monitor::set_selection_sender(tx);

    tauri::async_runtime::spawn(async move {
        let mut last_popup_at = Instant::now() - Duration::from_secs(5);
        while let Some(gesture) = rx.recv().await {
            match gesture {
                SelectionGesture::MouseDownOutside { x, y } => {
                    if VISIBLE.load(Ordering::Acquire) && !PINNED.load(Ordering::Acquire) {
                        let inside = WINDOW_RECT
                            .lock()
                            .unwrap()
                            .is_some_and(|rect| point_in_rect(x, y, rect));
                        if !inside {
                            hide_popup(&app, false);
                        }
                    }
                }
                SelectionGesture::WheelLarge { .. }
                | SelectionGesture::EscapePressed
                | SelectionGesture::ForegroundChanged => {
                    if VISIBLE.load(Ordering::Acquire) {
                        hide_popup(&app, false);
                    }
                }
                SelectionGesture::MouseUp { x, y } => {
                    if last_popup_at.elapsed() < Duration::from_millis(120) {
                        continue;
                    }
                    // Allow browsers and Electron apps to commit the mouse-up selection range.
                    tokio::time::sleep(Duration::from_millis(55)).await;
                    let app_clone = app.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        try_extract_and_show(&app_clone, x, y);
                    })
                    .await;
                    last_popup_at = Instant::now();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_popup_inside_primary_and_negative_monitor_bounds() {
        let primary = (0, 0, 1920, 1040);
        let (x, y) = clamp_popup_to_work_area(1880, 1010, 320, 220, primary);
        assert!(x + 320 + 10 <= 1920);
        assert!(y + 220 + 10 <= 1040);

        let left_monitor = (-1920, 0, 0, 1080);
        let (lx, ly) = clamp_popup_to_work_area(-1918, 20, 200, 42, left_monitor);
        assert!(lx >= -1910);
        assert!(lx + 200 <= 0);
        assert!(ly >= 10);
    }
}
