//! The big window ("workspace", Glimpse Studio). It is built the first time it is asked for,
//! closing it only hides it, and after a while hidden it is destroyed to give its memory back.
//! Where it was on screen is remembered, and put back on a visible monitor if that one is gone.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Theme, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent};

pub const LABEL: &str = "workspace";
const WIDTH: f64 = 1240.0;
const HEIGHT: f64 = 800.0;
const MIN_WIDTH: f64 = 960.0;
const MIN_HEIGHT: f64 = 640.0;
/// A hidden big window is destroyed after this long.
const DORMANT_AFTER: Duration = Duration::from_secs(10 * 60);

/// Bumped whenever the window is shown or hidden, so only the latest hide's timer destroys it.
static HIDDEN_GEN: AtomicU64 = AtomicU64::new(0);
/// Serializes workspace window creation so simultaneous clicks never race to build two windows.
static BUILD_LOCK: Mutex<()> = Mutex::new(());
/// A conversation handed over from the small window, for a big window still loading.
static HANDOFF: Mutex<Option<String>> = Mutex::new(None);
/// A settings section requested from the small window, for a big window still loading.
static SETTINGS_HANDOFF: Mutex<Option<String>> = Mutex::new(None);

/// Where the window was, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Geometry {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

/// A monitor's rectangle: x, y, width, height in physical pixels.
type Rect = (i32, i32, u32, u32);

fn geometry_path() -> std::path::PathBuf {
    crate::storage::config::app_data_dir().join("workspace.json")
}

fn load_geometry() -> Option<Geometry> {
    serde_json::from_str(&std::fs::read_to_string(geometry_path()).ok()?).ok()
}

/// Whether enough of the window's title bar lies on one of the monitors to grab it.
fn reachable(g: &Geometry, monitors: &[Rect]) -> bool {
    const GRAB: i32 = 80;
    monitors.iter().any(|&(mx, my, mw, mh)| {
        let (right, bottom) = (mx + mw as i32, my + mh as i32);
        if g.maximized {
            let cx = g.x + (g.width as i32) / 2;
            let cy = g.y + 24;
            return cx >= mx && cx < right && cy >= my && cy < bottom;
        }
        let visible_x = (g.x + g.width as i32).min(right) - g.x.max(mx);
        visible_x >= GRAB && g.y + 8 >= my && g.y + 12 < bottom
    })
}

fn save_geometry(window: &Window) {
    let (Ok(pos), Ok(size), Ok(maximized)) = (window.outer_position(), window.inner_size(), window.is_maximized()) else {
        return;
    };
    // A minimized window reports a position far off screen; keep the last good one.
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let g = if maximized {
        // Preserve the last non-maximized bounds so unmaximizing restores a sane window size.
        let prev = load_geometry().filter(|p| !p.maximized && p.width >= 640 && p.height >= 480);
        Geometry {
            x: prev.map(|p| p.x).unwrap_or(100),
            y: prev.map(|p| p.y).unwrap_or(80),
            width: prev.map(|p| p.width).unwrap_or(WIDTH as u32),
            height: prev.map(|p| p.height).unwrap_or(HEIGHT as u32),
            maximized: true,
        }
    } else if size.width < 320 || size.height < 240 {
        return;
    } else {
        Geometry { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized: false }
    };
    if let Ok(text) = serde_json::to_string(&g) {
        let _ = std::fs::write(geometry_path(), text);
    }
}

fn monitor_rects(app: &AppHandle) -> Vec<Rect> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))
        .collect()
}

fn restore_geometry(app: &AppHandle, window: &Window) {
    let monitors = monitor_rects(app);
    let Some(g) = load_geometry() else {
        let _ = window.center();
        return;
    };
    if !reachable(&g, &monitors) {
        let _ = window.center();
        return;
    }
    let target_mon = monitors
        .iter()
        .copied()
        .find(|&(mx, my, mw, mh)| {
            let cx = g.x + (g.width as i32) / 2;
            let cy = g.y + 24;
            cx >= mx && cx < mx + mw as i32 && cy >= my && cy < my + mh as i32
        })
        .or_else(|| monitors.first().copied());
    let (clamped_w, clamped_h, clamped_x, clamped_y) = if let Some((mx, my, mw, mh)) = target_mon {
        let w = g.width.clamp(640, mw.max(640));
        let h = g.height.clamp(480, mh.max(480));
        let max_x = (mx + mw as i32 - 120).max(mx);
        let max_y = (my + mh as i32 - 80).max(my);
        (w, h, g.x.clamp(mx - 16, max_x), g.y.clamp(my, max_y))
    } else {
        (g.width.max(640), g.height.max(480), g.x, g.y)
    };
    // Position before sizing so Windows applies the target monitor's DPI before layout.
    let _ = window.set_position(PhysicalPosition::new(clamped_x, clamped_y));
    let _ = window.set_size(PhysicalSize::new(clamped_w, clamped_h));
    if g.maximized {
        let _ = window.maximize();
    }
}

fn hide(window: &Window) {
    save_geometry(window);
    crate::engine::browser::hide_all(window.app_handle());
    let _ = window.hide();
    let generation = HIDDEN_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(DORMANT_AFTER).await;
        if HIDDEN_GEN.load(Ordering::SeqCst) != generation {
            return;
        }
        if let Some(w) = app.get_window(LABEL) {
            if !w.is_visible().unwrap_or(true) {
                let _ = w.destroy();
                crate::engine::browser::forget_pages();
            }
        }
    });
}

/// The look chosen in Settings; `None` follows Windows.
fn chosen_theme(app: &AppHandle) -> Option<Theme> {
    match app.state::<crate::state::AppState>().runtime.lock().unwrap().config.theme.as_str() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

/// Gives the title bar and the pages of the built-in browser the look chosen in Settings.
pub fn follow_theme(app: &AppHandle) {
    if let Some(window) = app.get_window(LABEL) {
        let _ = window.set_theme(chosen_theme(app));
    }
}

/// The window, not its page: with the built-in browser it holds two webviews, and only `Window`
/// finds it then.
fn build(app: &AppHandle) -> Result<Window, String> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("workspace.html".into()))
        .title("Glimpse Studio")
        .inner_size(WIDTH, HEIGHT)
        .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
        .theme(chosen_theme(app))
        .resizable(true)
        .visible(false)
        .build()
        .map_err(|e| format!("打开大窗口失败：{e}"))?
        .as_ref()
        .window();
    restore_geometry(app, &window);
    let handle = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            // Closing only hides it: the orb, routines and running agents carry on.
            api.prevent_close();
            hide(&handle);
        }
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            crate::engine::browser::sync_bounds(handle.app_handle());
        }
        _ => {}
    });
    Ok(window)
}

/// Shows the big window on a conversation handed over from the small window. A window already
/// loaded hears of it at once; one being built takes it when its page is ready.
pub fn open_workspace_on(app: &AppHandle, session_id: Option<String>) -> Result<(), String> {
    if let Some(ref sid) = session_id {
        *HANDOFF.lock().unwrap() = Some(sid.clone());
    }
    open_workspace(app)?;
    if let Some(sid) = session_id {
        let _ = app.emit_to(LABEL, "glimpse://workspace-session", sid);
    }
    Ok(())
}

pub fn take_handoff() -> Option<String> {
    HANDOFF.lock().unwrap().take()
}

/// Shows the big window and opens Settings directly on `section` (defaults to `"model"`).
pub fn open_workspace_settings(app: &AppHandle, section: Option<String>) -> Result<(), String> {
    let sec = section
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("model")
        .to_string();
    *SETTINGS_HANDOFF.lock().unwrap() = Some(sec.clone());
    open_workspace(app)?;
    let _ = app.emit_to(LABEL, "glimpse://workspace-settings", sec);
    Ok(())
}

pub fn take_settings_handoff() -> Option<String> {
    SETTINGS_HANDOFF.lock().unwrap().take()
}

/// Shows the big window, building it if needed, and brings it to the front.
/// Must be called off the main UI thread (from an async command or spawned task) because
/// `WebviewWindowBuilder::build()` waits on the Windows event loop.
pub fn open_workspace(app: &AppHandle) -> Result<(), String> {
    let _guard = BUILD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut window = match app.get_window(LABEL) {
        Some(w) => w,
        None => build(app)?,
    };
    HIDDEN_GEN.fetch_add(1, Ordering::SeqCst);
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    if window.show().is_err() {
        // Recover cleanly if a previous dormant destroy left a stale window handle.
        let _ = window.destroy();
        window = build(app)?;
        window.show().map_err(|e| format!("打开大窗口失败：{e}"))?;
    }
    let _ = window.set_focus();
    // Closing the window hid the page of its built-in browser as well.
    crate::engine::browser::sync_bounds(app);
    Ok(())
}

/// Saves geometry and cleanly tears down all windows during app exit so hidden tool windows
/// never block shutdown.
pub fn shutdown_cleanup(app: &AppHandle) {
    HIDDEN_GEN.fetch_add(1, Ordering::SeqCst);
    crate::engine::browser::hide_all(app);
    if let Some(w) = app.get_window(LABEL) {
        save_geometry(&w);
        let _ = w.hide();
        let _ = w.destroy();
    }
    crate::win::skydive_bar::hide_bar(app);
    crate::win::selection_menu::hide_popup(app, true);
    for label in ["panel", "capsule", "skydive", "annotate", "selection"] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.hide();
            let _ = w.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> Geometry {
        Geometry { x, y, width: 1240, height: 800, maximized: false }
    }

    #[test]
    fn a_window_left_on_a_missing_monitor_is_not_reachable() {
        let one = [(0, 0, 1920, 1080)];
        let two = [(0, 0, 1920, 1080), (1920, 0, 2560, 1440)];
        assert!(reachable(&at(100, 100), &one));
        assert!(reachable(&at(2200, 200), &two));
        assert!(!reachable(&at(2200, 200), &one));
        // Title bar above the top edge, or only a sliver showing on the right.
        assert!(!reachable(&at(100, -40), &one));
        assert!(!reachable(&at(1880, 100), &one));
        assert!(!reachable(&at(100, 100), &[]));
    }
}
