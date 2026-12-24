//! What Skydive draws on the screen, and the pointer that leaves its cloud to do it: a clear window over the whole
//! monitor, which lets every click through and is left out of screenshots like the bar.

use super::{overlay, skydive_bar};
use crate::engine::computer_use::protocol::{combo, ActionPrimitive, Drawing, Ink, Shape};
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "annotate";
/// How long drawings stay to be read once the task is over.
const READING: Duration = Duration::from_secs(9);
/// What has gone fades, and the pointer flies back to its cloud.
const LEAVING: Duration = Duration::from_millis(560);

type Area = (i32, i32, i32, i32);
/// A place as fractions of the monitor, whatever its scale.
type Spot = (f64, f64);

#[derive(Clone, Serialize)]
pub struct Drawn {
    id: u32,
    shape: Shape,
    /// Left, top, width, height, as fractions of the monitor.
    at: [f64; 4],
    points: Vec<Spot>,
    text: String,
    ink: Option<Ink>,
    count: Option<i64>,
    struck: bool,
    #[serde(skip)]
    name: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Scene {
    drawn: Vec<Drawn>,
    /// The middle of the cloud.
    home: Spot,
}

/// Something done to the desktop, for the pointer to show.
#[derive(Clone, Serialize)]
struct Act {
    kind: &'static str,
    at: Option<Spot>,
    to: Option<Spot>,
    /// The keys pressed.
    keys: String,
    /// How many characters are typed.
    typed: usize,
    home: Spot,
}

struct Board {
    drawn: Vec<Drawn>,
    area: Area,
    shown: bool,
    /// Goes up with everything that happens here.
    count: u32,
}

static BOARD: Mutex<Board> = Mutex::new(Board { drawn: Vec::new(), area: (0, 0, 0, 0), shown: false, count: 0 });

impl Board {
    /// Turns to a monitor. What was drawn on another one does not belong here.
    fn turn_to(&mut self, area: Area) {
        if self.area != area {
            (self.area, self.shown) = (area, false);
            self.drawn.clear();
        }
    }
}

fn on(area: Area, x: i32, y: i32) -> Spot {
    let (width, height) = ((area.2 - area.0).max(1) as f64, (area.3 - area.1).max(1) as f64);
    ((x - area.0) as f64 / width, (y - area.1) as f64 / height)
}

fn frame(area: Area, [x, y, w, h]: [i32; 4]) -> [f64; 4] {
    let ((left, top), (right, bottom)) = (on(area, x, y), on(area, x + w, y + h));
    [left, top, right - left, bottom - top]
}

fn home(app: &AppHandle, area: Area) -> Spot {
    skydive_bar::cloud(app).map_or((0.5, 0.0), |(x, y)| on(area, x, y))
}

/// What there is to draw, for the page when it opens.
pub fn scene(app: &AppHandle) -> Scene {
    let (drawn, area) = {
        let board = BOARD.lock().unwrap();
        (board.drawn.clone(), board.area)
    };
    Scene { drawn, home: home(app, area) }
}

/// What has a name, in words for the model.
pub fn named() -> Vec<String> {
    let board = BOARD.lock().unwrap();
    let line = |d: &Drawn| {
        let count = d.count.map(|n| format!(" {n}")).unwrap_or_default();
        let struck = if d.struck { "（划掉了）" } else { "" };
        Some(format!("{}「{}{count}」{struck}", d.name.as_ref()?, d.text))
    };
    board.drawn.iter().filter_map(line).collect()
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

/// Draws on the monitor `area`, or changes what has that name already. `false` when there is nothing by that name and
/// no place to draw it either.
pub fn draw(app: &AppHandle, area: Area, d: &Drawing) -> bool {
    {
        let mut board = BOARD.lock().unwrap();
        board.count += 1;
        board.turn_to(area);
        let id = board.count;
        let old = d.name.as_ref().and_then(|name| board.drawn.iter_mut().find(|o| o.name.as_ref() == Some(name)));
        match (old, d.area) {
            (Some(old), _) if d.shape == Shape::Strike => old.struck = true,
            (Some(old), place) => {
                if let Some(place) = place {
                    old.shape = d.shape;
                    old.at = frame(area, place);
                    old.points = d.points.iter().map(|&(x, y)| on(area, x, y)).collect();
                }
                if !d.text.is_empty() && old.text != d.text {
                    old.text = d.text.clone();
                    old.struck = false;
                }
                old.count = d.count.or(old.count);
                old.ink = d.ink.or(old.ink);
            }
            (None, Some(place)) => board.drawn.push(Drawn {
                id,
                shape: d.shape,
                at: frame(area, place),
                points: d.points.iter().map(|&(x, y)| on(area, x, y)).collect(),
                text: d.text.clone(),
                ink: d.ink,
                count: d.count.or((d.shape == Shape::Score).then_some(0)),
                struck: false,
                name: d.name.clone(),
            }),
            (None, None) => return false,
        }
    }
    publish(app);
    true
}

/// Shows an action as it is done.
pub fn act(app: &AppHandle, area: Area, action: &ActionPrimitive) {
    let mut act = Act { kind: "", at: None, to: None, keys: String::new(), typed: 0, home: home(app, area) };
    act.at = action.spot().map(|(x, y)| on(area, x, y));
    act.kind = match action {
        ActionPrimitive::Click { .. } => "click",
        ActionPrimitive::DoubleClick { .. } => "double",
        ActionPrimitive::Scroll { .. } => "scroll",
        ActionPrimitive::Drag { to_x, to_y, .. } => {
            act.to = Some(on(area, *to_x, *to_y));
            "drag"
        }
        ActionPrimitive::KeyCombo { keys } => {
            act.keys = combo(keys, " + ");
            "key"
        }
        ActionPrimitive::Type { text } => {
            act.typed = text.chars().count();
            "type"
        }
        _ => return,
    };
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let (show, cleared) = {
        let mut board = BOARD.lock().unwrap();
        board.count += 1;
        let had = !board.drawn.is_empty();
        board.turn_to(area);
        (!std::mem::replace(&mut board.shown, true), had && board.drawn.is_empty())
    };
    if show {
        cover(&window, area);
    }
    if cleared {
        publish(app);
    }
    let _ = app.emit_to(LABEL, "glimpse://annotate-act", act);
}

fn wipe(app: &AppHandle, stays: impl Fn(&Drawn) -> bool) {
    let gone = {
        let mut board = BOARD.lock().unwrap();
        board.count += 1;
        let before = board.drawn.len();
        board.drawn.retain(stays);
        board.drawn.len() < before
    };
    if gone {
        publish(app);
    }
}

/// Wipes off everything.
pub fn clear(app: &AppHandle) {
    wipe(app, |_| false);
}

/// Wipes off what was only for the step before.
pub fn next_step(app: &AppHandle) {
    wipe(app, |d| d.name.is_some());
}

/// The task is over: what was drawn to be read stays for a while when `keep`, then the window goes. A score is kept as
/// long as Skydive is open.
pub fn let_go(app: &AppHandle, keep: bool) {
    let score = |d: &Drawn| d.shape == Shape::Score && skydive_bar::is_visible();
    if !keep {
        wipe(app, score);
    }
    let (count, reading, area) = {
        let board = BOARD.lock().unwrap();
        (board.count, board.drawn.iter().any(|d| !score(d)), board.area)
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let act = Act { kind: "home", at: None, to: None, keys: String::new(), typed: 0, home: home(&app, area) };
        let _ = app.emit_to(LABEL, "glimpse://annotate-act", act);
        let untouched = || BOARD.lock().unwrap().count == count;
        if reading {
            tokio::time::sleep(READING).await;
            if !untouched() {
                return;
            }
            BOARD.lock().unwrap().drawn.retain(score);
            publish(&app);
        }
        tokio::time::sleep(LEAVING).await;
        let gone = {
            let mut board = BOARD.lock().unwrap();
            let gone = board.count == count && board.drawn.is_empty();
            board.shown &= !gone;
            gone
        };
        if gone {
            skydive_bar::hide_window(&app, LABEL);
        }
    });
}

/// A pixel short of the monitor: Windows takes a window as large as that for an app in full screen.
fn cover(window: &tauri::WebviewWindow, area: Area) {
    skydive_bar::show_at(window, area.0, area.1, area.2 - area.0, area.3 - area.1 - 1);
}

/// Brings the window up where it is needed and tells the page what to draw.
fn publish(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let (area, show) = {
        let mut board = BOARD.lock().unwrap();
        let show = !board.shown && !board.drawn.is_empty();
        board.shown |= show;
        (board.area, show)
    };
    if show {
        cover(&window, area);
    }
    let _ = app.emit_to(LABEL, "glimpse://annotate", scene(app));
}
