use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};
use tauri::{AppHandle, Emitter, LogicalPosition, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Dwm::{
        DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    },
    Graphics::Gdi::{
        BeginPaint, CombineRgn, CreateFontW, CreatePen, CreateRectRgn, CreateSolidBrush,
        DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, GetStockObject,
        InvalidateRect, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor, SetWindowRgn,
        DT_CALCRECT, DT_LEFT, DT_SINGLELINE, DT_VCENTER, HRGN, MONITORINFO,
        MONITOR_DEFAULTTOPRIMARY, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, RGN_OR, TRANSPARENT,
    },
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    UI::HiDpi::GetDpiForWindow,
    UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MENU},
    UI::WindowsAndMessaging::{
        CallWindowProcW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos,
        GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, PostMessageW,
        SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, TranslateMessage, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, GW_HWNDPREV,
        HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, MA_NOACTIVATE, MINMAXINFO, MSG, SWP_FRAMECHANGED,
        SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
        SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_DISPLAYCHANGE,
        WM_GETMINMAXINFO, WM_MOUSEACTIVATE, WM_NCACTIVATE, WM_NCPAINT, WM_PAINT, WM_SETTINGCHANGE,
        WNDCLASSW, WNDPROC, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
        WS_THICKFRAME,
    },
};

pub const CAPSULE_IDLE_WIDTH: f64 = 84.0;
pub const CAPSULE_IDLE_HEIGHT: f64 = 88.0;
pub const PANEL_WIDTH: f64 = 420.0;
pub const PANEL_HEIGHT: f64 = 620.0;

static CURRENT_CAPSULE_SIZE: OnceLock<Mutex<(f64, f64)>> = OnceLock::new();
static ORB_ANCHOR: OnceLock<Mutex<String>> = OnceLock::new();
static ORB_EDGE_POS: OnceLock<Mutex<Option<f64>>> = OnceLock::new();

fn capsule_size_store() -> &'static Mutex<(f64, f64)> {
    CURRENT_CAPSULE_SIZE.get_or_init(|| Mutex::new((CAPSULE_IDLE_WIDTH, CAPSULE_IDLE_HEIGHT)))
}

fn orb_anchor_store() -> &'static Mutex<String> {
    ORB_ANCHOR.get_or_init(|| Mutex::new("bottom-left".to_string()))
}

fn orb_edge_pos_store() -> &'static Mutex<Option<f64>> {
    ORB_EDGE_POS.get_or_init(|| Mutex::new(None))
}

pub fn normalize_orb_anchor(anchor: &str) -> &'static str {
    match anchor.trim() {
        "left" => "left",
        "right" => "right",
        "top" => "top",
        "bottom" => "bottom",
        "bottom-right" => "bottom-right",
        "top-left" => "top-left",
        "top-right" => "top-right",
        "mid-left" => "mid-left",
        _ => "bottom-left",
    }
}

pub fn set_orb_anchor_mode(anchor: &str) {
    *orb_anchor_store().lock().unwrap() = normalize_orb_anchor(anchor).to_string();
}

pub fn set_orb_edge_pos(pos: Option<f64>) {
    *orb_edge_pos_store().lock().unwrap() = pos.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
}

pub fn get_orb_edge_pos() -> Option<f64> {
    *orb_edge_pos_store().lock().unwrap()
}

/// Snaps a physical screen point to whichever of the four work-area edges is closest,
/// returning `(edge, normalized_pos_along_edge)`.
pub fn edge_for_point(x: i32, y: i32, work_area: (i32, i32, i32, i32)) -> (&'static str, f64) {
    let (left, top, right, bottom) = work_area;
    let w = (right - left).max(1) as f64;
    let h = (bottom - top).max(1) as f64;
    let cx = x.clamp(left, right);
    let cy = y.clamp(top, bottom);
    let dl = (cx - left) as f64;
    let dr = (right - cx) as f64;
    let dt = (cy - top) as f64;
    let db = (bottom - cy) as f64;
    let min_d = dl.min(dr).min(dt).min(db);
    if min_d == dl {
        ("left", ((cy - top) as f64 / h).clamp(0.0, 1.0))
    } else if min_d == dr {
        ("right", ((cy - top) as f64 / h).clamp(0.0, 1.0))
    } else if min_d == dt {
        ("top", ((cx - left) as f64 / w).clamp(0.0, 1.0))
    } else {
        ("bottom", ((cx - left) as f64 / w).clamp(0.0, 1.0))
    }
}

/// Maps a physical screen point to the nearest of the four work-area corners.
pub fn corner_for_point(x: i32, y: i32, work_area: (i32, i32, i32, i32)) -> &'static str {
    let (left, top, right, bottom) = work_area;
    let is_right = x >= (left + right) / 2;
    let is_top = y < (top + bottom) / 2;
    match (is_top, is_right) {
        (true, false) => "top-left",
        (true, true) => "top-right",
        (false, true) => "bottom-right",
        (false, false) => "bottom-left",
    }
}

/// Picks the nearest screen edge and normalized position along that edge for a physical point.
pub fn nearest_edge_for_point(x: i32, y: i32) -> (&'static str, f64) {
    #[cfg(windows)]
    {
        return edge_for_point(x, y, primary_work_area());
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        ("left", 1.0)
    }
}

/// Returns the current physical OS cursor position when available.
pub fn current_cursor_pos() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt).is_ok() } {
            return Some((pt.x, pt.y));
        }
    }
    None
}

/// Moves the capsule window freely while the user drags it, clamped inside the primary work area.
/// Uses direct `SetWindowPos` to stay 1:1 responsive with the mouse pointer.
pub fn move_capsule_free_to(window: &WebviewWindow, x: i32, y: i32) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        let (left, top, right, bottom) = primary_work_area();
        let mut rect = RECT::default();
        let (w, h) = if unsafe { GetWindowRect(hwnd, &mut rect).is_ok() } {
            ((rect.right - rect.left).max(1), (rect.bottom - rect.top).max(1))
        } else {
            (84, 88)
        };
        let cx = x.clamp(left, (right - w).max(left));
        let cy = y.clamp(top, (bottom - h).max(top));
        unsafe {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, cx, cy, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
        return;
    }
    let _ = (window, x, y);
}

/// Moves the capsule directly to the live OS cursor minus the grab offset inside the window.
pub fn move_capsule_to_cursor(window: &WebviewWindow, grab_x: i32, grab_y: i32) {
    if let Some((cx, cy)) = current_cursor_pos() {
        move_capsule_free_to(window, cx - grab_x, cy - grab_y);
    }
}

/// Picks the nearest screen corner for the window's current center (or given physical point).
pub fn nearest_corner_for_point(x: i32, y: i32) -> &'static str {
    #[cfg(windows)]
    {
        return corner_for_point(x, y, primary_work_area());
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        "bottom-left"
    }
}

pub fn get_orb_anchor_mode() -> String {
    orb_anchor_store().lock().unwrap().clone()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicalRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[cfg(windows)]
static ORIG_CAPSULE_WNDPROC: OnceLock<isize> = OnceLock::new();
#[cfg(windows)]
static APP_HANDLE_FOR_WNDPROC: OnceLock<AppHandle> = OnceLock::new();

#[cfg(windows)]
pub fn hwnd_from_window(window: &WebviewWindow) -> Option<HWND> {
    window.hwnd().ok().map(|h| HWND(h.0 as *mut _))
}

#[cfg(windows)]
pub fn primary_work_area() -> (i32, i32, i32, i32) {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut mi).as_bool() {
            let r = mi.rcWork;
            (r.left, r.top, r.right, r.bottom)
        } else {
            (0, 0, 1920, 1040)
        }
    }
}

#[cfg(windows)]
pub fn work_area_for_hwnd(hwnd: HWND) -> (i32, i32, i32, i32) {
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcWork;
            (r.left, r.top, r.right, r.bottom)
        } else {
            primary_work_area()
        }
    }
}

/// Returns true when the current OS foreground window is a native modal dialog owned by `owner`
/// (e.g. confirm / file-picker dialogs), so blur-to-hide does not dismiss the panel behind it.
#[cfg(windows)]
pub fn is_owned_modal_foreground(owner: &WebviewWindow) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindow, GW_OWNER};
    let Some(owner_hwnd) = hwnd_from_window(owner) else {
        return false;
    };
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        fg == owner_hwnd || GetWindow(fg, GW_OWNER).ok() == Some(owner_hwnd)
    }
}

#[cfg(not(windows))]
pub fn is_owned_modal_foreground(_owner: &WebviewWindow) -> bool {
    false
}

#[cfg(windows)]
pub fn window_dpi(hwnd: HWND) -> u32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        96
    } else {
        dpi
    }
}

/// Strips native Win32 caption/frame bits (`WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | ...`)
/// so transparent frameless WebView2 windows never render a classic OS title bar.
pub fn strip_native_frame(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let frame_bits = (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0
                | WS_MAXIMIZEBOX.0) as isize;
            if style & frame_bits != 0 {
                SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame_bits);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Applies `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` and subclasses WndProc
/// so clicking the corner wisp never steals focus and small `64x64` / `14x64` sizes are never clamped.
pub fn configure_capsule_window(app: &AppHandle, window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        let _ = APP_HANDLE_FOR_WNDPROC.set(app.clone());
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let desired = ex_style
                | (WS_EX_NOACTIVATE.0 as isize)
                | (WS_EX_TOOLWINDOW.0 as isize)
                | (WS_EX_TOPMOST.0 as isize);
            if desired != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
            }

            // Once SetWindowRgn is applied DWM stops compositing the frame, and any leftover
            // caption styles make Windows paint a classic "Glimpse Capsule" title bar over the orb.
            strip_native_frame(window);

            if ORIG_CAPSULE_WNDPROC.get().is_none() {
                let prev = SetWindowLongPtrW(
                    hwnd,
                    GWLP_WNDPROC,
                    capsule_wndproc as *const () as usize as isize,
                );
                let _ = ORIG_CAPSULE_WNDPROC.set(prev);
            }
        }
        ensure_window_topmost(window);
    }
}

/// Explicitly places `window` into the `HWND_TOPMOST` Z-order band without activating it.
pub fn ensure_window_topmost(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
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
    let _ = window;
}

#[cfg(windows)]
fn is_window_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of_val(&cloaked) as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

#[cfg(windows)]
fn needs_topmost_restore(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        // Never interrupt an active pointer interaction or window move loop.
        if (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (ex & (WS_EX_TOPMOST.0 as isize)) == 0 {
            return true;
        }
        let mut my_rect = RECT::default();
        if GetWindowRect(hwnd, &mut my_rect).is_err() {
            return false;
        }
        let mut cur = hwnd;
        for _ in 0..32 {
            let Ok(prev) = GetWindow(cur, GW_HWNDPREV) else {
                break;
            };
            if prev.0.is_null() {
                break;
            }
            cur = prev;
            if !IsWindowVisible(prev).as_bool() || is_window_cloaked(prev) {
                continue;
            }
            let prev_ex = GetWindowLongPtrW(prev, GWL_EXSTYLE);
            if (prev_ex & (WS_EX_TOPMOST.0 as isize)) == 0 {
                let mut r = RECT::default();
                if GetWindowRect(prev, &mut r).is_ok()
                    && (r.right - r.left) > 2
                    && (r.bottom - r.top) > 2
                    && r.left < my_rect.right
                    && r.right > my_rect.left
                    && r.top < my_rect.bottom
                    && r.bottom > my_rect.top
                {
                    return true;
                }
            }
        }
        false
    }
}

/// Re-applies `HWND_TOPMOST` when a visible window lost its topmost bit or is covered by a
/// non-topmost window in the Z-order.
pub fn ensure_topmost_if_covered(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        if needs_topmost_restore(hwnd) {
            ensure_window_topmost(window);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
unsafe extern "system" fn capsule_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    // The capsule has no non-client area; skip default caption painting entirely.
    if msg == WM_NCACTIVATE {
        return LRESULT(1);
    }
    if msg == WM_NCPAINT {
        return LRESULT(0);
    }
    if msg == WM_GETMINMAXINFO && lparam.0 != 0 {
        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
        mmi.ptMinTrackSize = POINT { x: 1, y: 1 };
        return LRESULT(0);
    }
    if msg == WM_DISPLAYCHANGE || msg == WM_SETTINGCHANGE {
        if let Some(app) = APP_HANDLE_FOR_WNDPROC.get() {
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                let (docked, rects, dodging) = if let Some(st) = app_clone.try_state::<crate::state::AppState>() {
                    let docked = st.runtime.lock().unwrap().docked;
                    let rects = st.hit_rects.lock().unwrap().clone();
                    let dodging = st.alt_passthrough.load(Ordering::Relaxed);
                    (docked, rects, dodging)
                } else {
                    (false, Vec::new(), false)
                };
                if let Some(win) = app_clone.get_webview_window("capsule") {
                    position_capsule_bottom_left(&win, docked);
                    apply_capsule_region(&win, &rects, dodging);
                    if win.is_visible().unwrap_or(false) {
                        ensure_window_topmost(&win);
                    }
                }
            });
        }
    }
    if let Some(&prev_ptr) = ORIG_CAPSULE_WNDPROC.get() {
        let prev_proc: WNDPROC = std::mem::transmute(prev_ptr);
        return CallWindowProcW(prev_proc, hwnd, msg, wparam, lparam);
    }
    LRESULT(0)
}

/// Applies an OS-level `SetWindowRgn` clip mask to the capsule HWND.
/// This keeps DirectComposition/WebView2 rendering 100% visible (no `WS_EX_LAYERED` alpha zeroing)
/// while physically cutting away empty regions so clicks pass straight through to underlying apps.
pub fn apply_capsule_region(window: &WebviewWindow, rects: &[LogicalRect], hide_for_alt: bool) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
            if hide_for_alt {
                let empty = CreateRectRgn(0, 0, 0, 0);
                let _ = SetWindowRgn(hwnd, empty, true);
                return;
            }

            let scale = window_dpi(hwnd) as f64 / 96.0;
            let default_rects = [
                LogicalRect {
                    x: 0.0,
                    y: 66.0,
                    width: 84.0,
                    height: 22.0,
                },
                LogicalRect {
                    x: 0.0,
                    y: 0.0,
                    width: 22.0,
                    height: 88.0,
                },
            ];
            let active = if rects.is_empty() {
                &default_rects[..]
            } else {
                rects
            };

            let mut combined: Option<HRGN> = None;
            for r in active {
                let l = (r.x * scale).floor() as i32;
                let t = (r.y * scale).floor() as i32;
                let right = ((r.x + r.width) * scale).ceil() as i32;
                let bottom = ((r.y + r.height) * scale).ceil() as i32;
                let part = CreateRectRgn(l, t, right, bottom);
                if part.is_invalid() {
                    continue;
                }
                match combined {
                    None => combined = Some(part),
                    Some(acc) => {
                        let _ = CombineRgn(acc, acc, part, RGN_OR);
                        let _ = DeleteObject(part);
                    }
                }
            }

            if let Some(rgn) = combined {
                let _ = SetWindowRgn(hwnd, rgn, true);
            }
        }
    }
}

static EXCLUDE_FROM_CAPTURE: AtomicBool = AtomicBool::new(false);

/// Records whether windows should be hidden from screen-capture/recording tools and applies it
/// to `window` right away if it is visible.
pub fn set_exclude_from_capture(window: &WebviewWindow, exclude: bool) {
    EXCLUDE_FROM_CAPTURE.store(exclude, Ordering::Relaxed);
    apply_capture_affinity(window);
}

/// Applies the recorded capture preference. Calling `SetWindowDisplayAffinity` on a *hidden*
/// transparent window makes DWM keep painting a white ghost of it where it would be, so hidden
/// windows are skipped here and every show path calls this again after the window is visible.
pub fn apply_capture_affinity(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return;
            }
            let affinity = if EXCLUDE_FROM_CAPTURE.load(Ordering::Relaxed) {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            };
            let _ = SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Resizes and anchors the capsule window flush to the bottom-left corner of the primary work area
/// without activating or stealing focus.
pub fn resize_and_anchor_capsule(window: &WebviewWindow, logical_w: f64, logical_h: f64) {
    {
        let mut sz = capsule_size_store().lock().unwrap();
        *sz = (logical_w, logical_h);
    }

    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        let (left, top, right, bottom) = primary_work_area();
        let scale = window_dpi(hwnd) as f64 / 96.0;
        let w_px = (logical_w * scale).round().max(1.0) as u32;
        let h_px = (logical_h * scale).round().max(1.0) as u32;
        let anchor = get_orb_anchor_mode();
        let edge_pos = get_orb_edge_pos();
        let max_x = (right - w_px as i32).max(left);
        let max_y = (bottom - h_px as i32).max(top);
        let rest_w = (CAPSULE_IDLE_WIDTH * scale).round() as i32;
        let rest_h = (CAPSULE_IDLE_HEIGHT * scale).round() as i32;
        let work_w = (right - left).max(1) as f64;
        let work_h = (bottom - top).max(1) as f64;
        let (x, y) = match anchor.as_str() {
            "left" => {
                let p = edge_pos.unwrap_or(1.0);
                let cy = top + (work_h * p).round() as i32;
                let y = if p < 0.45 {
                    (cy - rest_h / 2).clamp(top, max_y)
                } else {
                    (cy + rest_h / 2 - h_px as i32).clamp(top, max_y)
                };
                (left, y)
            }
            "right" => {
                let p = edge_pos.unwrap_or(1.0);
                let cy = top + (work_h * p).round() as i32;
                let y = if p < 0.45 {
                    (cy - rest_h / 2).clamp(top, max_y)
                } else {
                    (cy + rest_h / 2 - h_px as i32).clamp(top, max_y)
                };
                (max_x, y)
            }
            "top" => {
                let p = edge_pos.unwrap_or(0.0);
                let cx = left + (work_w * p).round() as i32;
                let x = if p > 0.55 {
                    (cx + rest_w / 2 - w_px as i32).clamp(left, max_x)
                } else {
                    (cx - rest_w / 2).clamp(left, max_x)
                };
                (x, top)
            }
            "bottom" => {
                let p = edge_pos.unwrap_or(0.0);
                let cx = left + (work_w * p).round() as i32;
                let x = if p > 0.55 {
                    (cx + rest_w / 2 - w_px as i32).clamp(left, max_x)
                } else {
                    (cx - rest_w / 2).clamp(left, max_x)
                };
                (x, max_y)
            }
            "bottom-right" => (max_x, max_y),
            "top-left" => (left, top),
            "top-right" => (max_x, top),
            "mid-left" => (left, top + ((max_y - top) / 2).max(0)),
            _ => (left, max_y),
        };
        let _ = window.set_size(PhysicalSize::new(w_px, h_px));
        let _ = window.set_position(PhysicalPosition::new(x, y));
        ensure_window_topmost(window);
        return;
    }

    let _ = window.set_position(LogicalPosition::new(0.0, 980.0));
}

/// Positions the capsule canvas flush to the bottom-left corner of the primary monitor work area.
pub fn position_capsule_bottom_left(window: &WebviewWindow, docked: bool) {
    if docked {
        resize_and_anchor_capsule(window, 16.0, CAPSULE_IDLE_HEIGHT);
    } else {
        let (w, h) = *capsule_size_store().lock().unwrap();
        resize_and_anchor_capsule(window, w, h);
    }
}

#[cfg(windows)]
#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[cfg(windows)]
#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut std::ffi::c_void,
    cb_data: usize,
}

/// Applies Windows 11 rounded corners and real-time Acrylic frosted glass via `SetWindowCompositionAttribute`.
pub fn apply_panel_liquid_glass(window: &WebviewWindow, dark: bool) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
            let dark_val: i32 = if dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of_val(&dark_val) as u32,
            );

            if let Ok(user32) = GetModuleHandleW(windows::core::w!("user32.dll")) {
                if let Some(proc_addr) =
                    GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute"))
                {
                    type SetWcaFn =
                        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
                    let set_wca: SetWcaFn = std::mem::transmute(proc_addr);
                    // ACCENT_ENABLE_ACRYLICBLURBEHIND = 4, WCA_ACCENT_POLICY = 19, ABGR tint
                    let gradient_color = if dark {
                        (195u32 << 24) | (32u32 << 16) | (32u32 << 8) | 32u32
                    } else {
                        (210u32 << 24) | (243u32 << 16) | (243u32 << 8) | 243u32
                    };
                    let mut policy = AccentPolicy {
                        accent_state: 4,
                        accent_flags: 2,
                        gradient_color,
                        animation_id: 0,
                    };
                    let mut data = WindowCompositionAttribData {
                        attrib: 19,
                        pv_data: &mut policy as *mut _ as *mut std::ffi::c_void,
                        cb_data: std::mem::size_of::<AccentPolicy>(),
                    };
                    let _ = set_wca(hwnd, &mut data);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, dark);
    }
}

/// Keeps a user-dragged panel where it was left; only re-anchors when it is no longer fully
/// inside the primary work area (first open, display change, or dragged off-screen).
pub fn ensure_panel_on_screen(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        let (left, top, right, bottom) = work_area_for_hwnd(hwnd);
        let mut rect = RECT::default();
        let fits = unsafe { GetWindowRect(hwnd, &mut rect).is_ok() }
            && rect.left >= left
            && rect.top >= top
            && rect.right <= right
            && rect.bottom <= bottom
            && (rect.right - rect.left) <= (right - left)
            && (rect.bottom - rect.top) <= (bottom - top);
        if !fits {
            position_panel_above_capsule(window);
        }
        return;
    }
    position_panel_above_capsule(window);
}

/// Positions the main popover panel floating 12px off the anchored screen edge, clamped cleanly
/// within the target monitor's work area at any DPI scale.
pub fn position_panel_above_capsule(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        let (left, top, right, bottom) = work_area_for_hwnd(hwnd);
        let scale = window_dpi(hwnd) as f64 / 96.0;
        let margin = (12.0 * scale).round() as i32;
        let max_avail_w = (right - left - margin * 2).max(280);
        let max_avail_h = (bottom - top - margin * 2).max(320);
        let width_px = ((PANEL_WIDTH * scale).round() as i32).min(max_avail_w);
        let height_px = ((PANEL_HEIGHT * scale).round() as i32).min(max_avail_h);

        let anchor = get_orb_anchor_mode();
        let edge_pos = get_orb_edge_pos();
        let max_px_x = (right - width_px - margin).max(left + margin);
        let max_px_y = (bottom - height_px - margin).max(top + margin);
        let x = match anchor.as_str() {
            "right" | "bottom-right" | "top-right" => max_px_x,
            "top" | "bottom" => {
                let p = edge_pos.unwrap_or(0.0);
                (left + margin + ((max_px_x - (left + margin)) as f64 * p).round() as i32).clamp(left + margin, max_px_x)
            }
            _ => left + margin,
        };
        let y = match anchor.as_str() {
            "top" | "top-left" | "top-right" => top + margin,
            "left" | "right" => {
                let p = edge_pos.unwrap_or(1.0);
                (top + margin + ((max_px_y - (top + margin)) as f64 * p).round() as i32).clamp(top + margin, max_px_y)
            }
            _ => max_px_y,
        };
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(PhysicalSize::new(width_px as u32, height_px as u32));
        return;
    }

    let _ = window.set_position(LogicalPosition::new(12.0, 408.0));
}

/// Shows a window without activating or stealing foreground focus.
pub fn show_window_no_activate(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        apply_capture_affinity(window);
        ensure_window_topmost(window);
        return;
    }
    let _ = window.show();
}

/// Monitors `Alt` key near the corner wisp so holding `Alt` temporarily clears the `SetWindowRgn`
/// allowing clicks right through the corner light onto underlying bottom-right UI buttons.
pub fn spawn_hit_test_loop(
    app: AppHandle,
    hit_rects: Arc<Mutex<Vec<LogicalRect>>>,
    alt_passthrough: Arc<AtomicBool>,
) {
    #[cfg(windows)]
    tauri::async_runtime::spawn(async move {
        let mut last_alt_dodge = false;
        let mut last_topmost_check = std::time::Instant::now();

        loop {
            let mut inside_window_box = false;

            if let Some(capsule) = app.get_webview_window("capsule") {
                if capsule.is_visible().unwrap_or(false) {
                    if let Some(hwnd) = hwnd_from_window(&capsule) {
                        let mut pt = POINT::default();
                        let mut rect = RECT::default();
                        let got_pos = unsafe { GetCursorPos(&mut pt).is_ok() };
                        let got_rect = unsafe { GetWindowRect(hwnd, &mut rect).is_ok() };

                        if got_pos && got_rect {
                            inside_window_box = pt.x >= rect.left - 24
                                && pt.x <= rect.right + 24
                                && pt.y >= rect.top - 24
                                && pt.y <= rect.bottom + 24;

                            let alt_down = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                            let lbtn_down = unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 };

                            let dodge_now = inside_window_box && alt_down && !lbtn_down;
                            if dodge_now != last_alt_dodge {
                                last_alt_dodge = dodge_now;
                                alt_passthrough.store(dodge_now, Ordering::Relaxed);
                                let rects = hit_rects.lock().unwrap().clone();
                                apply_capsule_region(&capsule, &rects, dodge_now);
                                let _ = app.emit("glimpse://alt-passthrough", dodge_now);
                            }
                        }
                    }
                } else if last_alt_dodge {
                    last_alt_dodge = false;
                    alt_passthrough.store(false, Ordering::Relaxed);
                }
            }

            if last_topmost_check.elapsed() >= std::time::Duration::from_millis(1500) {
                last_topmost_check = std::time::Instant::now();
                if let Some(capsule) = app.get_webview_window("capsule") {
                    if let Some(hwnd) = hwnd_from_window(&capsule) {
                        if needs_topmost_restore(hwnd) {
                            ensure_window_topmost(&capsule);
                            let rects = hit_rects.lock().unwrap().clone();
                            apply_capsule_region(&capsule, &rects, last_alt_dodge);
                        }
                    }
                }
                if let Some(panel) = app.get_webview_window("panel") {
                    if let Some(hwnd) = hwnd_from_window(&panel) {
                        if needs_topmost_restore(hwnd) {
                            ensure_window_topmost(&panel);
                        }
                    }
                }
            }

            let delay_ms = if inside_window_box { 50 } else { 180 };
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        }
    });
}

#[cfg(windows)]
#[derive(Clone, Default)]
struct DryRunSpec {
    visible: bool,
    rect: [i32; 4],
    label: String,
}

#[cfg(windows)]
static DRY_RUN_SPEC: OnceLock<Mutex<DryRunSpec>> = OnceLock::new();
#[cfg(windows)]
static DRY_RUN_HWND: OnceLock<Mutex<Option<isize>>> = OnceLock::new();
#[cfg(windows)]
const WM_APP_DRYRUN_SYNC: u32 = WM_APP + 42;
#[cfg(windows)]
const DRYRUN_COLORKEY: u32 = 0x00010203; // #030201 BGR colorkey

#[cfg(windows)]
unsafe extern "system" fn dry_run_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_DRYRUN_SYNC => {
            let spec = DRY_RUN_SPEC.get_or_init(|| Mutex::new(DryRunSpec::default())).lock().unwrap().clone();
            if !spec.visible {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW);
            } else {
                let pad_top = 28i32;
                let pad = 6i32;
                let win_x = (spec.rect[0] - pad).max(0);
                let win_y = (spec.rect[1] - pad_top).max(0);
                let win_w = (spec.rect[2] + pad * 2).max(180);
                let win_h = (spec.rect[3] + pad_top + pad).max(64);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    win_x,
                    win_y,
                    win_w,
                    win_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = InvalidateRect(hwnd, None, true);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let spec = DRY_RUN_SPEC.get_or_init(|| Mutex::new(DryRunSpec::default())).lock().unwrap().clone();
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
            let clear_brush = CreateSolidBrush(COLORREF(DRYRUN_COLORKEY));
            let _ = FillRect(hdc, &client, clear_brush);
            let _ = DeleteObject(clear_brush);

            if spec.visible {
                let pad_top = 28i32;
                let pad = 6i32;
                let bx = pad;
                let by = pad_top;
                let bw = spec.rect[2].max(24);
                let bh = spec.rect[3].max(24);

                let pen = CreatePen(PS_SOLID, 2, COLORREF(0x00EB6325)); // #2563EB BGR
                let old_pen = SelectObject(hdc, pen);
                let null_brush = GetStockObject(NULL_BRUSH);
                let old_brush = SelectObject(hdc, null_brush);
                let _ = windows::Win32::Graphics::Gdi::Rectangle(hdc, bx, by, bx + bw, by + bh);
                let _ = SelectObject(hdc, old_brush);
                let _ = SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);

                let mut utf16: Vec<u16> = spec.label.encode_utf16().collect();
                let font = CreateFontW(
                    15,
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    0,
                    0,
                    windows::core::w!("Segoe UI"),
                );
                let old_font = SelectObject(hdc, font);
                let mut measure = RECT { left: bx, top: 2, right: bx + 360, bottom: 24 };
                let _ = DrawTextW(hdc, &mut utf16, &mut measure, DT_CALCRECT | DT_SINGLELINE);
                let pill_rect = RECT {
                    left: bx,
                    top: 2,
                    right: (measure.right + 14).min(client.right - 2),
                    bottom: 24,
                };
                let pill_bg = CreateSolidBrush(COLORREF(0x001B1818)); // #18181B
                let _ = FillRect(hdc, &pill_rect, pill_bg);
                let _ = DeleteObject(pill_bg);

                let _ = SetBkMode(hdc, TRANSPARENT);
                let _ = SetTextColor(hdc, COLORREF(0x00FFFFFF));
                let mut text_rect = RECT {
                    left: pill_rect.left + 7,
                    top: pill_rect.top,
                    right: pill_rect.right - 4,
                    bottom: pill_rect.bottom,
                };
                let _ = DrawTextW(hdc, &mut utf16, &mut text_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let _ = SelectObject(hdc, old_font);
                let _ = DeleteObject(font);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(windows)]
fn ensure_dry_run_hwnd() -> Option<HWND> {
    let store = DRY_RUN_HWND.get_or_init(|| Mutex::new(None));
    if let Some(raw) = *store.lock().unwrap() {
        return Some(HWND(raw as *mut _));
    }
    let (tx, rx) = std::sync::mpsc::channel::<Option<isize>>();
    std::thread::Builder::new()
        .name("glimpse-dry-run-overlay".to_string())
        .spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = windows::core::w!("GlimpseDryRunOverlay");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(dry_run_wndproc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&wc);
            let created = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                windows::core::w!("GlimpseDryRun"),
                WS_POPUP,
                0,
                0,
                200,
                64,
                None,
                None,
                hinst,
                None,
            )
            .ok();
            if let Some(hwnd) = created {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(DRYRUN_COLORKEY), 245, LWA_COLORKEY | LWA_ALPHA);
                let _ = tx.send(Some(hwnd.0 as isize));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                let _ = tx.send(None);
            }
        })
        .ok()?;
    let created = rx.recv().ok().flatten()?;
    *store.lock().unwrap() = Some(created);
    Some(HWND(created as *mut _))
}

/// Renders a click-through `#2563EB` bounding box + action badge above target screen coordinates.
pub fn show_dry_run_preview(rect: [i32; 4], label: &str) {
    #[cfg(windows)]
    {
        {
            let mut guard = DRY_RUN_SPEC.get_or_init(|| Mutex::new(DryRunSpec::default())).lock().unwrap();
            guard.visible = true;
            guard.rect = rect;
            guard.label = label.to_string();
        }
        if let Some(hwnd) = ensure_dry_run_hwnd() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_DRYRUN_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (rect, label);
}

/// Hides the Dry-Run bounding overlay without disturbing active window focus.
pub fn hide_dry_run_preview() {
    #[cfg(windows)]
    {
        {
            let mut guard = DRY_RUN_SPEC.get_or_init(|| Mutex::new(DryRunSpec::default())).lock().unwrap();
            guard.visible = false;
        }
        if let Some(raw) = DRY_RUN_HWND.get().and_then(|m| *m.lock().unwrap()) {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_APP_DRYRUN_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_for_point_snaps_to_all_four_quadrants() {
        let area = (0, 0, 1920, 1080);
        assert_eq!(corner_for_point(100, 100, area), "top-left");
        assert_eq!(corner_for_point(1800, 100, area), "top-right");
        assert_eq!(corner_for_point(100, 900, area), "bottom-left");
        assert_eq!(corner_for_point(1800, 900, area), "bottom-right");
        assert_eq!(normalize_orb_anchor("top-right"), "top-right");
        assert_eq!(normalize_orb_anchor("top-left"), "top-left");
        assert_eq!(normalize_orb_anchor("unknown"), "bottom-left");
    }
}
