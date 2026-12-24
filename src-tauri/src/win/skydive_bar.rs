//! Top-center floating control bar window ("skydive", OpenAI Skydive inspired).
//! Excluded from background screen capture (`WDA_EXCLUDEFROMCAPTURE` + `"Glimpse Skydive"` title)
//! and anchored at top-center of the active monitor's work area.

use crate::win::overlay;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "skydive";
const BAR_W: f64 = 324.0;
const BAR_H: f64 = 60.0;
/// The size the page last asked for. It may ask before the window is up, and is not asked again after.
static WANTED: Mutex<(f64, f64)> = Mutex::new((BAR_W, BAR_H));

static BAR_VISIBLE: AtomicBool = AtomicBool::new(false);
/// The bar shows how a conversation works the desktop; Skydive itself is not open.
static HUD: AtomicBool = AtomicBool::new(false);

/// Whether Skydive is open: what is said goes to it.
pub fn is_visible() -> bool {
    BAR_VISIBLE.load(Ordering::Acquire)
}

#[cfg(windows)]
fn top_center_work_area() -> (f64, (i32, i32, i32, i32)) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)
        } else {
            (0, 0, 1920, 1040)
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
fn top_center_work_area() -> (f64, (i32, i32, i32, i32)) {
    (1.0, (0, 0, 1920, 1040))
}

#[cfg(windows)]
pub(super) fn apply_topmost_tool_style(window: &WebviewWindow, no_activate: bool) {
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
        let mut desired = ex | (WS_EX_TOOLWINDOW.0 as isize) | (WS_EX_TOPMOST.0 as isize);
        if no_activate {
            desired |= WS_EX_NOACTIVATE.0 as isize;
        }
        if desired != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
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
}

#[cfg(not(windows))]
pub(super) fn apply_topmost_tool_style(_window: &WebviewWindow, _no_activate: bool) {}

fn ensure_bar_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("skydive.html".into()))
        .title("Glimpse Skydive")
        .inner_size(BAR_W, BAR_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .build()
        .map_err(|e| format!("创建 Skydive 悬浮控制栏失败：{e}"))?;
    apply_topmost_tool_style(&w, false);
    overlay::strip_native_frame(&w);
    let bar_app = app.clone();
    w.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            hide_bar(&bar_app);
        }
    });
    Ok(w)
}

#[cfg(windows)]
pub(super) fn show_at(window: &WebviewWindow, x: i32, y: i32, w_px: i32, h_px: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    };
    if let Ok(raw) = window.hwnd() {
        unsafe {
            let _ = SetWindowPos(
                HWND(raw.0 as *mut _),
                HWND_TOPMOST,
                x,
                y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    overlay::strip_native_frame(window);
    overlay::apply_capture_affinity(window);
}

#[cfg(not(windows))]
pub(super) fn show_at(_window: &WebviewWindow, _x: i32, _y: i32, _w_px: i32, _h_px: i32) {}

pub fn show_bar(app: &AppHandle) -> Result<(), String> {
    open(app)?;
    BAR_VISIBLE.store(true, Ordering::Release);
    Ok(())
}

/// Shows how a task from a conversation is going, unless Skydive is open and shows it anyway.
pub fn show_hud(app: &AppHandle) {
    if is_visible() {
        return;
    }
    HUD.store(true, Ordering::Release);
    if let Err(e) = open(app) {
        crate::storage::logs::append("control", &format!("状态条没有打开：{e}"));
    }
}

/// Takes it away again, once the result could be read and no other task has come up.
pub fn end_hud(app: &AppHandle) {
    const READING: std::time::Duration = std::time::Duration::from_millis(3200);
    if !HUD.load(Ordering::Acquire) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(READING).await;
        if !crate::engine::computer_use::is_busy() && HUD.swap(false, Ordering::AcqRel) && !is_visible() {
            hide_window(&app, LABEL);
        }
    });
}

fn open(app: &AppHandle) -> Result<(), String> {
    super::apps::warm();
    let w = ensure_bar_window(app)?;
    let (scale, work) = top_center_work_area();
    let (w_px, h_px) = pixels(*WANTED.lock().unwrap(), scale, work);
    let x = work.0 + ((work.2 - work.0) - w_px).max(0) / 2;
    let y = work.1 + 10;
    show_at(&w, x, y, w_px, h_px);
    Ok(())
}

fn pixels((w, h): (f64, f64), scale: f64, work: (i32, i32, i32, i32)) -> (i32, i32) {
    let max_w = (work.2 - work.0 - 16).max(200);
    let max_h = (((work.3 - work.1) as f64) * 0.72).round() as i32;
    (((w.clamp(160.0, 560.0) * scale).round() as i32).min(max_w), ((h.clamp(48.0, 360.0) * scale).round() as i32).min(max_h.max(48)))
}

pub fn resize_bar(app: &AppHandle, logical_w: f64, logical_h: f64) -> Result<(), String> {
    *WANTED.lock().unwrap() = (logical_w, logical_h);
    if !is_visible() && !HUD.load(Ordering::Acquire) {
        return Ok(());
    }
    let Some(w) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let (scale, work) = top_center_work_area();
    let (w_px, h_px) = pixels((logical_w, logical_h), scale, work);
    // It grows and shrinks around its middle, where the user may have dragged it, and stays on the screen.
    let cur_pos = w.outer_position().ok();
    let x = cur_pos
        .zip(w.outer_size().ok())
        .map(|(p, old)| (p.x + (old.width as i32 - w_px) / 2).clamp(work.0 + 8, (work.2 - w_px - 8).max(work.0 + 8)))
        .unwrap_or_else(|| work.0 + ((work.2 - work.0) - w_px).max(0) / 2);
    let y = cur_pos
        .map(|p| p.y.clamp(work.1 + 4, (work.3 - h_px - 8).max(work.1 + 4)))
        .unwrap_or(work.1 + 10);
    show_at(&w, x, y, w_px, h_px);
    Ok(())
}

pub fn hide_bar(app: &AppHandle) {
    BAR_VISIBLE.store(false, Ordering::Release);
    HUD.store(false, Ordering::Release);
    hide_window(app, LABEL);
    super::annotate::let_go(app, false);
}

/// The middle of the cloud on the screen, where the pointer lives. The cloud stands at the top of the window.
pub(super) fn cloud(app: &AppHandle) -> Option<(i32, i32)> {
    const MIDDLE: f64 = 42.0;
    if !is_visible() && !HUD.load(Ordering::Acquire) {
        return None;
    }
    let w = app.get_webview_window(LABEL)?;
    let (at, size, scale) = (w.outer_position().ok()?, w.outer_size().ok()?, w.scale_factor().ok()?);
    Some((at.x + size.width as i32 / 2, at.y + (MIDDLE * scale).round() as i32))
}

pub(super) fn hide_window(app: &AppHandle, label: &str) {
    if let Some(w) = app.get_webview_window(label) {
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
