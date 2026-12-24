//! What Skydive draws on the screen: a clear window over the whole monitor, which lets every click through and is left
//! out of screenshots like the bar.

use super::{overlay, skydive_bar};
use crate::engine::computer_use::protocol::Shape;
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "annotate";
/// How long drawings stay to be read once the task is over.
const READING: Duration = Duration::from_secs(9);
const FADING: Duration = Duration::from_millis(400);

type Area = (i32, i32, i32, i32);

/// One drawing. Places are fractions of the monitor, whatever its scale.
#[derive(Clone, Serialize)]
pub struct Drawn {
    id: u32,
    shape: Shape,
    /// Left, top, width, height.
    at: [f64; 4],
    points: Vec<(f64, f64)>,
    text: String,
    /// Only shows where a click goes, and is gone by itself.
    passing: bool,
}

struct Board {
    drawn: Vec<Drawn>,
    area: Area,
    shown: bool,
    count: u32,
}

static BOARD: Mutex<Board> = Mutex::new(Board { drawn: Vec::new(), area: (0, 0, 0, 0), shown: false, count: 0 });

/// What there is to draw, for the page when it opens.
pub fn drawn() -> Vec<Drawn> {
    BOARD.lock().unwrap().drawn.clone()
}

/// Has the window ready before the first drawing. Building one takes a moment, and waits for the main thread.
pub fn prepare(app: &AppHandle) {
    BOARD.lock().unwrap().count += 1;
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("annotate.html".into()))
            .title("Glimpse 批注")
            .inner_size(200.0, 200.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(false)
            .visible(false)
            .build();
        match built {
            Ok(w) => {
                let _ = w.set_ignore_cursor_events(true);
                skydive_bar::apply_topmost_tool_style(&w, true);
                overlay::strip_native_frame(&w);
                publish(&app);
            }
            Err(e) => crate::storage::logs::append("control", &format!("批注窗口没有打开：{e}")),
        }
    });
}

/// Draws on the monitor `area`. `at` and `points` are places on the screen.
pub fn draw(app: &AppHandle, area: Area, shape: Shape, at: [i32; 4], points: &[(i32, i32)], text: &str) {
    add(app, area, shape, at, points, text, false);
}

/// Shows for a moment where an action lands.
pub fn flash(app: &AppHandle, area: Area, at: [i32; 4]) {
    add(app, area, Shape::Box, at, &[], "", true);
}

fn add(app: &AppHandle, area: Area, shape: Shape, at: [i32; 4], points: &[(i32, i32)], text: &str, passing: bool) {
    let (left, top) = (area.0 as f64, area.1 as f64);
    let (width, height) = ((area.2 - area.0).max(1) as f64, (area.3 - area.1).max(1) as f64);
    {
        let mut board = BOARD.lock().unwrap();
        board.count += 1;
        if board.area != area {
            (board.area, board.shown) = (area, false);
            board.drawn.clear();
        }
        board.drawn.retain(|d| !d.passing);
        let id = board.count;
        board.drawn.push(Drawn {
            id,
            shape,
            at: [(at[0] as f64 - left) / width, (at[1] as f64 - top) / height, at[2] as f64 / width, at[3] as f64 / height],
            points: points.iter().map(|&(x, y)| ((x as f64 - left) / width, (y as f64 - top) / height)).collect(),
            text: text.to_string(),
            passing,
        });
    }
    publish(app);
}

/// Wipes off everything.
pub fn clear(app: &AppHandle) {
    let had = {
        let mut board = BOARD.lock().unwrap();
        board.count += 1;
        !std::mem::take(&mut board.drawn).is_empty()
    };
    if had {
        publish(app);
    }
}

/// The task is over: what was drawn to be read stays for a while when `keep`, then the window goes.
pub fn let_go(app: &AppHandle, keep: bool) {
    if !keep {
        clear(app);
    }
    let (count, reading) = {
        let board = BOARD.lock().unwrap();
        (board.count, board.drawn.iter().any(|d| !d.passing))
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if reading {
            tokio::time::sleep(READING).await;
            if BOARD.lock().unwrap().count != count {
                return;
            }
            BOARD.lock().unwrap().drawn.clear();
            publish(&app);
        }
        tokio::time::sleep(FADING).await;
        let gone = {
            let mut board = BOARD.lock().unwrap();
            let gone = board.count == count;
            board.shown &= !gone;
            gone
        };
        if gone {
            skydive_bar::hide_window(&app, LABEL);
        }
    });
}

/// Brings the window up where it is needed and tells the page what to draw.
fn publish(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let (drawn, area, show) = {
        let mut board = BOARD.lock().unwrap();
        let show = !board.shown && !board.drawn.is_empty();
        board.shown |= show;
        (board.drawn.clone(), board.area, show)
    };
    if show {
        // A pixel short of the monitor: Windows takes a window as large as that for an app in full screen.
        skydive_bar::show_at(&window, area.0, area.1, area.2 - area.0, area.3 - area.1 - 1);
    }
    let _ = app.emit_to(LABEL, "glimpse://annotate", drawn);
}
