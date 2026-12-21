//! Top-center floating control bar window ("skydive", OpenAI Skydive inspired).
//! Excluded from background screen capture (`WDA_EXCLUDEFROMCAPTURE` + `"Glimpse Skydive"` title)
//! and anchored at top-center of the active monitor's work area.

use crate::win::overlay;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "skydive";
const BAR_W: f64 = 324.0;
const BAR_H: f64 = 60.0;

static BAR_VISIBLE: AtomicBool = AtomicBool::new(false);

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
fn apply_topmost_tool_style(window: &WebviewWindow, no_activate: bool) {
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
fn apply_topmost_tool_style(_window: &WebviewWindow, _no_activate: bool) {}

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
fn show_at(window: &WebviewWindow, x: i32, y: i32, w_px: i32, h_px: i32) {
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
    BAR_VISIBLE.store(true, Ordering::Release);
}

#[cfg(not(windows))]
fn show_at(_window: &WebviewWindow, _x: i32, _y: i32, _w_px: i32, _h_px: i32) {
    BAR_VISIBLE.store(true, Ordering::Release);
}

pub fn show_bar(app: &AppHandle) -> Result<(), String> {
    let w = ensure_bar_window(app)?;
    let (scale, work) = top_center_work_area();
    let w_px = (BAR_W * scale).round() as i32;
    let h_px = (BAR_H * scale).round() as i32;
    let x = work.0 + ((work.2 - work.0) - w_px).max(0) / 2;
    let y = work.1 + 10;
    show_at(&w, x, y, w_px, h_px);
    Ok(())
}

pub fn resize_bar(app: &AppHandle, logical_w: f64, logical_h: f64) -> Result<(), String> {
    if !is_visible() {
        return Ok(());
    }
    let Some(w) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let (scale, work) = top_center_work_area();
    let max_w = (work.2 - work.0 - 16).max(200);
    let max_h = (((work.3 - work.1) as f64) * 0.72).round() as i32;
    let w_px = ((logical_w.clamp(160.0, 560.0) * scale).round() as i32).min(max_w);
    let h_px = ((logical_h.clamp(48.0, 360.0) * scale).round() as i32).min(max_h.max(48));
    // Keep existing X if already positioned on screen, clamping strictly within work area.
    let cur_pos = w.outer_position().ok();
    let x = cur_pos
        .map(|p| p.x.clamp(work.0 + 8, (work.2 - w_px - 8).max(work.0 + 8)))
        .unwrap_or_else(|| work.0 + ((work.2 - work.0) - w_px).max(0) / 2);
    let y = cur_pos
        .map(|p| p.y.clamp(work.1 + 4, (work.3 - h_px - 8).max(work.1 + 4)))
        .unwrap_or(work.1 + 10);
    show_at(&w, x, y, w_px, h_px);
    Ok(())
}

pub fn hide_bar(app: &AppHandle) {
    BAR_VISIBLE.store(false, Ordering::Release);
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
