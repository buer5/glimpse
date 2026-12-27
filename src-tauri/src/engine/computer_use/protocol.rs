//! What the model may do on the desktop, and how its answer is read.

use crate::win::ui_text::UiElementNode;
use serde_json::Value;

/// One thing done on the desktop. Places are pixels of the screen, wheel turns are notches, down and right positive.
#[derive(Debug, Clone, PartialEq)]
pub enum ActionPrimitive {
    Click { x: i32, y: i32, button: String },
    DoubleClick { x: i32, y: i32 },
    Drag { from_x: i32, from_y: i32, to_x: i32, to_y: i32 },
    Type { text: String },
    KeyCombo { keys: Vec<String> },
    Scroll { x: i32, y: i32, right: i32, down: i32 },
    FocusWindow { title: String },
    OpenApp { name: String },
    OpenUrl { url: String },
    Wait { ms: u64 },
    /// Looks at the surroundings of a place at full sharpness.
    Zoom { x: i32, y: i32 },
    /// Wants to see the screen, after a question that came without a picture.
    Look,
    /// Draws on the screen instead of touching it.
    Mark(Drawing),
    /// Wipes off what was drawn.
    Unmark,
    /// `summary` is what the user wanted to know, empty when there was nothing to tell.
    Done { summary: String },
    AskHuman { question: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Circle,
    Box,
    Underline,
    Arrow,
    Line,
    Text,
    /// Words beside the place, with a thin line to it.
    Note,
    /// Crosses out what is there, or words drawn before.
    Strike,
    /// Marks how far something reaches from left to right.
    Range,
    /// A name with a number that can go up.
    Score,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ink {
    White,
    Teal,
    Blue,
    Amber,
    Red,
}

impl Ink {
    fn read(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "white" => Self::White,
            "teal" | "green" => Self::Teal,
            "blue" => Self::Blue,
            "amber" | "yellow" | "orange" => Self::Amber,
            "red" => Self::Red,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub shape: Shape,
    /// Left, top, width, height on the screen. `None` when `name` tells what is meant.
    pub area: Option<[i32; 4]>,
    pub points: Vec<(i32, i32)>,
    pub text: String,
    pub ink: Option<Ink>,
    /// Drawing under a name again changes what is there. What has a name stays from step to step.
    pub name: Option<String>,
    pub count: Option<i64>,
}

impl Drawing {
    pub fn at(shape: Shape, area: [i32; 4], text: &str) -> Self {
        Self { shape, area: Some(area), points: Vec::new(), text: text.into(), ink: None, name: None, count: None }
    }
}

impl Shape {
    fn read(name: Option<String>) -> Self {
        match name.unwrap_or_default().to_lowercase().as_str() {
            "box" | "rect" | "rectangle" => Self::Box,
            "underline" => Self::Underline,
            "arrow" => Self::Arrow,
            "line" | "draw" | "path" => Self::Line,
            "text" => Self::Text,
            "note" | "leader" => Self::Note,
            "strike" | "strikethrough" | "cross_out" => Self::Strike,
            "range" => Self::Range,
            "score" | "counter" => Self::Score,
            _ => Self::Circle,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub action: ActionPrimitive,
    /// The control it lands on.
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub say: String,
    pub steps: Vec<Step>,
}

/// Places are told to and by the model in thousandths of the picture, whatever its size.
const WHOLE: f64 = 1000.0;

/// What the model was shown: a picture of the screen area `(left, top, right, bottom)` in real pixels, and the controls
/// in it. The first `listed` were told to it, counted from 1; the others have no name and only catch clicks near them.
pub struct Sight {
    pub area: (i32, i32, i32, i32),
    pub elements: Vec<UiElementNode>,
    pub listed: usize,
}

impl Sight {
    fn to_screen(&self, x: f64, y: f64) -> Result<(i32, i32), String> {
        if !(0.0..=WHOLE).contains(&x) || !(0.0..=WHOLE).contains(&y) {
            return Err(format!("坐标 {x},{y} 不在 0–1000 之间"));
        }
        let (left, top, right, bottom) = self.area;
        let sx = left + (x / WHOLE * (right - left) as f64).round() as i32;
        let sy = top + (y / WHOLE * (bottom - top) as f64).round() as i32;
        Ok((sx.min(right - 1), sy.min(bottom - 1)))
    }

    /// The middle of the part of a control that is in the picture, in thousandths of it.
    pub fn in_picture(&self, el: &UiElementNode) -> (i32, i32) {
        let (left, top, right, bottom) = self.area;
        let (x, y) = self.middle(el);
        let px = (x - left) as f64 / (right - left) as f64 * WHOLE;
        let py = (y - top) as f64 / (bottom - top) as f64 * WHOLE;
        (px.round() as i32, py.round() as i32)
    }

    /// The control a click at a place was meant for: the small one there, or the nearest one it only just missed.
    fn caught_by(&self, x: i32, y: i32) -> Option<&UiElementNode> {
        // About ten pixels on a small screen, twenty on a large one.
        let reach = ((self.area.2 - self.area.0) / 125).clamp(4, 24);
        let small = |e: &&UiElementNode| e.bounding_box[2] <= 420 && e.bounding_box[3] <= 90 && e.role != "slider";
        match self.control_at(x, y) {
            Some(el) if small(&el) => Some(el),
            // In a box full of text the place itself counts.
            Some(el) if matches!(el.role.as_str(), "input" | "slider") => None,
            _ => {
                let miss = |e: &UiElementNode| {
                    let [ex, ey, w, h] = e.bounding_box;
                    ((ex - x).max(x - ex - w).max(0)).max((ey - y).max(y - ey - h).max(0))
                };
                self.elements.iter().filter(small).map(|e| (miss(e), e)).filter(|(m, _)| *m <= reach).min_by_key(|(m, _)| *m).map(|(_, e)| e)
            }
        }
    }

    /// Whether a place has several controls around it, whose hints would pop up over each other.
    pub fn is_crowded(&self, (x, y): (i32, i32)) -> bool {
        const AROUND: i32 = 70;
        let near = |e: &&UiElementNode| {
            let (mx, my) = self.middle(e);
            (mx - x).abs() <= AROUND && (my - y).abs() <= AROUND
        };
        self.elements.iter().filter(near).count() >= 3
    }

    /// A ninth of the picture around a place, moved to be inside it.
    pub fn closer(&self, (x, y): (i32, i32)) -> (i32, i32, i32, i32) {
        let (left, top, right, bottom) = self.area;
        let (w, h) = ((right - left) / 3, (bottom - top) / 3);
        let (l, t) = ((x - w / 2).clamp(left, right - w), (y - h / 2).clamp(top, bottom - h));
        (l, t, l + w, t + h)
    }

    fn middle(&self, el: &UiElementNode) -> (i32, i32) {
        let (left, top, right, bottom) = self.area;
        let [x, y, w, h] = el.bounding_box;
        ((x.max(left) + (x + w).min(right)) / 2, (y.max(top) + (y + h).min(bottom)) / 2)
    }

    /// The smallest control under a place on the screen.
    pub fn control_at(&self, x: i32, y: i32) -> Option<&UiElementNode> {
        self.elements
            .iter()
            .filter(|e| {
                let [ex, ey, w, h] = e.bounding_box;
                (ex..=ex + w).contains(&x) && (ey..=ey + h).contains(&y)
            })
            .min_by_key(|e| e.bounding_box[2] as i64 * e.bounding_box[3] as i64)
    }

    /// What there is to draw around at a place: the control there, or a spot the size of a button.
    pub fn around(&self, (x, y): (i32, i32)) -> [i32; 4] {
        match self.control_at(x, y) {
            Some(el) if el.bounding_box[2] <= 420 && el.bounding_box[3] <= 120 => el.bounding_box,
            _ => [x - 20, y - 20, 40, 40],
        }
    }

    /// The part of the screen a drawing is about: a control, a rectangle or a place in the picture, or where it runs.
    fn drawn_at(&self, v: &Value, points: &[(i32, i32)]) -> Result<([i32; 4], Option<String>), String> {
        if let (Some((x, y)), Some(w), Some(h)) = (place(v), number(&v["w"]), number(&v["h"])) {
            let ((left, top), (right, bottom)) = (self.to_screen(x, y)?, self.to_screen((x + w).min(WHOLE), (y + h).min(WHOLE))?);
            return Ok(([left, top, right - left, bottom - top], None));
        }
        if let Some(((x, y), label)) = self.target(v)? {
            return Ok((self.around((x, y)), label));
        }
        let (xs, ys) = (points.iter().map(|p| p.0), points.iter().map(|p| p.1));
        match (xs.clone().min(), ys.clone().min(), xs.max(), ys.max()) {
            (Some(l), Some(t), Some(r), Some(b)) => Ok(([l, t, r - l, b - t], None)),
            _ => Err("批注缺少 el 或 x、y".into()),
        }
    }

    /// Where an action lands and on what: the control it names, or the place it gives. A place on or just beside a
    /// small control is moved to its middle.
    fn target(&self, v: &Value) -> Result<Option<((i32, i32), Option<String>)>, String> {
        if let Some(n) = number(&v["el"]) {
            let el = (n >= 1.0 && n as usize <= self.listed)
                .then(|| self.elements.get(n as usize - 1))
                .flatten()
                .ok_or_else(|| format!("没有编号 {n} 的控件"))?;
            return Ok(Some((self.middle(el), Some(el.name.clone()))));
        }
        let Some((x, y)) = place(v) else { return Ok(None) };
        let (sx, sy) = self.to_screen(x, y)?;
        let named = |el: &UiElementNode| Some(el.name.clone()).filter(|n| !n.is_empty());
        Ok(Some(match self.caught_by(sx, sy) {
            Some(el) => (self.middle(el), named(el)),
            None => ((sx, sy), self.control_at(sx, sy).and_then(named)),
        }))
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn pair(v: &Value) -> Option<(f64, f64)> {
    Some((number(v.get(0)?)?, number(v.get(1)?)?))
}

fn place(v: &Value) -> Option<(f64, f64)> {
    match (number(&v["x"]), number(&v["y"])) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => pair(&v["coordinate"]).or_else(|| pair(&v["position"])),
    }
}

fn text(v: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| v[*n].as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn keys(v: &Value) -> Vec<String> {
    let of = |s: &str| s.split('+').map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect::<Vec<_>>();
    match v {
        Value::String(s) => of(s),
        Value::Array(list) => list.iter().filter_map(Value::as_str).flat_map(of).collect(),
        _ => Vec::new(),
    }
}

impl ActionPrimitive {
    /// What it does, in words for the user.
    pub fn describe(&self, label: Option<&str>) -> String {
        let short = |s: &str, n: usize| {
            let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.chars().count() > n { format!("{}…", line.chars().take(n).collect::<String>()) } else { line }
        };
        let on = |verb: &str| match label.filter(|l| !l.is_empty()) {
            Some(l) => format!("{verb}「{}」", short(l, 18)),
            None => verb.to_string(),
        };
        match self {
            Self::Click { button, .. } if button == "right" => on("右键点"),
            Self::Click { .. } => on("点击"),
            Self::DoubleClick { .. } => on("双击"),
            Self::Drag { .. } => "拖动".into(),
            Self::Type { text } => format!("输入「{}」", short(text, 18)),
            Self::KeyCombo { keys } => format!("按 {}", combo(keys, "+")),
            Self::Scroll { down, right, .. } => {
                let way = match (*down, *right) {
                    (d, _) if d > 0 => "下",
                    (d, _) if d < 0 => "上",
                    (_, r) if r > 0 => "右",
                    _ => "左",
                };
                format!("向{way}滚动")
            }
            Self::FocusWindow { title } => format!("切到「{}」", short(title, 18)),
            Self::OpenApp { name } => format!("打开{}", short(name, 18)),
            Self::OpenUrl { url } => {
                let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url);
                format!("打开 {}", short(host.trim_start_matches("www."), 26))
            }
            Self::Wait { .. } => "等一下".into(),
            Self::Zoom { .. } => "看仔细一点".into(),
            Self::Look => "看一眼画面".into(),
            Self::Mark(d) if d.shape == Shape::Strike => on("划掉"),
            Self::Mark(d) if !d.text.is_empty() => format!("标注「{}」", short(&d.text, 18)),
            Self::Mark(_) => on("标出"),
            Self::Unmark => "擦掉批注".into(),
            Self::Done { .. } => "完成".into(),
            Self::AskHuman { .. } => "问你一件事".into(),
        }
    }

    /// The place it lands on, for the box drawn around it.
    pub fn spot(&self) -> Option<(i32, i32)> {
        match *self {
            Self::Click { x, y, .. } | Self::DoubleClick { x, y } | Self::Scroll { x, y, .. } => Some((x, y)),
            Self::Drag { from_x, from_y, .. } => Some((from_x, from_y)),
            _ => None,
        }
    }

    /// Has to hit something that is where it was seen.
    pub fn aims(&self) -> bool {
        matches!(self, Self::Click { .. } | Self::DoubleClick { .. } | Self::Drag { .. })
    }

    /// Only shows something; the desktop stays as it is.
    pub fn draws(&self) -> bool {
        matches!(self, Self::Mark(_) | Self::Unmark)
    }

    /// Goes to whichever window has the keyboard.
    pub fn types(&self) -> bool {
        matches!(self, Self::Type { .. } | Self::KeyCombo { .. })
    }
}

pub fn combo(keys: &[String], between: &str) -> String {
    keys.iter().map(|k| key_name(k)).collect::<Vec<_>>().join(between)
}

fn key_name(key: &str) -> String {
    match key {
        "ctrl" | "control" => "Ctrl".into(),
        "win" | "super" | "meta" | "cmd" => "Win".into(),
        "enter" | "return" => "回车".into(),
        "space" => "空格".into(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => {
            let mut chars = k.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    }
}

/// What the list of actions may be called.
const LISTS: [&str; 4] = ["do", "sequence", "actions", "steps"];
const MOST_AT_ONCE: usize = 16;

/// What is heard of a plan while it is still being written.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// The connection that answers now, as in the audit log.
    From(&'static str),
    Say(String),
    Do(Step),
}

/// Reads a plan as it comes in, so that its first action does not wait for the last one to be written. An answer in
/// another shape gives nothing here and is read by `parse_plan` once it is complete.
#[derive(Default)]
pub struct PlanReader {
    raw: String,
    at: usize,
    /// Where the JSON begins, and the action being written.
    root: usize,
    began: usize,
    open: Vec<u8>,
    quoted: bool,
    escaped: bool,
    /// Inside the list of actions.
    listing: bool,
    over: bool,
    steps: usize,
}

impl PlanReader {
    pub fn read(&mut self, more: &str, sight: &Sight) -> Vec<Heard> {
        let mut out = Vec::new();
        self.raw.push_str(more);
        while self.at < self.raw.len() && !self.over {
            let (i, byte) = (self.at, self.raw.as_bytes()[self.at]);
            self.at += 1;
            if self.quoted {
                match byte {
                    _ if self.escaped => self.escaped = false,
                    b'\\' => self.escaped = true,
                    b'"' => self.quoted = false,
                    _ => {}
                }
                continue;
            }
            match byte {
                b'"' if !self.open.is_empty() => self.quoted = true,
                b'{' | b'[' => {
                    if self.open.is_empty() {
                        self.root = i;
                    } else if byte == b'[' && self.open == [b'{'] {
                        let head = serde_json::from_str::<Value>(&format!("{}]}}", &self.raw[self.root..=i])).unwrap_or_default();
                        self.listing = LISTS.iter().any(|k| head[*k].is_array());
                        if let Some(say) = text(&head, &["say", "thought"]).filter(|_| self.listing) {
                            out.push(Heard::Say(say));
                        }
                    } else if self.open == [b'{', b'['] {
                        self.began = i;
                    }
                    self.open.push(byte);
                }
                b'}' | b']' => {
                    self.open.pop();
                    if byte == b'}' && self.listing && self.open == [b'{', b'['] {
                        self.take(self.began..i + 1, sight, &mut out);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// An action that cannot be read ends the reading: what follows may build on it.
    fn take(&mut self, at: std::ops::Range<usize>, sight: &Sight, out: &mut Vec<Heard>) {
        let mut steps = Vec::new();
        let read = serde_json::from_str::<Value>(&self.raw[at]).map_err(|e| e.to_string()).and_then(|v| read_action(&v, sight, &mut steps));
        self.steps += 1;
        self.over = read.is_err() || self.steps >= MOST_AT_ONCE || steps.last().is_some_and(Step::is_last);
        if read.is_ok() {
            out.extend(steps.into_iter().map(Heard::Do));
        }
    }
}

impl Step {
    fn is_last(&self) -> bool {
        matches!(self.action, ActionPrimitive::Done { .. } | ActionPrimitive::AskHuman { .. } | ActionPrimitive::Zoom { .. })
    }
}

/// Reads the model's answer: the first JSON value in it, holding a list of actions or a single one.
pub fn parse_plan(raw: &str, sight: &Sight) -> Result<Plan, String> {
    let start = raw.find(['{', '[']).ok_or("没有给出动作")?;
    let v: Value = serde_json::Deserializer::from_str(&raw[start..])
        .into_iter::<Value>()
        .next()
        .ok_or("没有给出动作")?
        .map_err(|e| format!("JSON 不完整：{e}"))?;
    let list: Vec<&Value> = match LISTS.iter().find_map(|k| v[*k].as_array()).or(v.as_array()) {
        Some(list) => list.iter().collect(),
        None => vec![["do", "primitive"].iter().map(|k| &v[*k]).find(|p| p.is_object()).unwrap_or(&v)],
    };
    let mut steps = Vec::new();
    for one in list.into_iter().take(MOST_AT_ONCE) {
        read_action(one, sight, &mut steps)?;
        if steps.last().is_some_and(Step::is_last) {
            break;
        }
    }
    if steps.is_empty() {
        return Err("没有给出动作".into());
    }
    Ok(Plan { say: text(&v, &["say", "thought"]).unwrap_or_default(), steps })
}

fn read_action(v: &Value, sight: &Sight, out: &mut Vec<Step>) -> Result<(), String> {
    if v["action"].is_object() {
        return read_action(&v["action"], sight, out);
    }
    let kind = text(v, &["action", "type"]).ok_or("动作缺少 action")?.to_lowercase();
    let mut push = |action, label| out.push(Step { action, label });
    let click = |(x, y): (i32, i32), button: &str| ActionPrimitive::Click { x, y, button: button.into() };
    match kind.as_str() {
        "click" | "left_click" | "right_click" | "double_click" | "tap" => {
            let (at, label) = sight.target(v)?.ok_or("点击缺少 el 或 x、y")?;
            let button = if kind == "right_click" { "right".into() } else { text(v, &["button"]).unwrap_or("left".into()) };
            if kind == "double_click" || v["double"] == true {
                push(ActionPrimitive::DoubleClick { x: at.0, y: at.1 }, label);
            } else {
                push(click(at, &button), label);
            }
        }
        "type" | "input" | "type_text" => {
            // The text is kept as written, line breaks included.
            let words = v["text"].as_str().or_else(|| v["content"].as_str()).ok_or("输入缺少 text")?;
            if let Some((at, label)) = sight.target(v)? {
                push(click(at, "left"), label);
            }
            if v["clear"] == true {
                push(ActionPrimitive::KeyCombo { keys: vec!["ctrl".into(), "a".into()] }, None);
            }
            if !words.is_empty() {
                push(ActionPrimitive::Type { text: words.to_string() }, None);
            }
            if v["enter"] == true {
                push(ActionPrimitive::KeyCombo { keys: vec!["enter".into()] }, None);
            }
        }
        "key" | "key_combo" | "keys" | "hotkey" | "press" => {
            let keys = ["keys", "key", "text"].iter().map(|k| keys(&v[*k])).find(|k| !k.is_empty()).ok_or("按键缺少 keys")?;
            push(ActionPrimitive::KeyCombo { keys }, None);
        }
        "scroll" => {
            let (left, top, right, bottom) = sight.area;
            let ((x, y), label) = sight.target(v)?.unwrap_or((((left + right) / 2, (top + bottom) / 2), None));
            let turns = number(&v["amount"]).map(f64::abs).unwrap_or(5.0).clamp(1.0, 30.0) as i32;
            // Given as a distance instead, it is in pixels, about a hundred to a notch.
            let notches = |name: &str| number(&v[name]).map(|d| if d.abs() > 30.0 { d / 100.0 } else { d } as i32).unwrap_or(0);
            let (right, down) = match text(v, &["direction"]).as_deref() {
                Some("up") => (0, -turns),
                Some("left") => (-turns, 0),
                Some("right") => (turns, 0),
                Some(_) => (0, turns),
                None => match (notches("delta_x"), notches("delta_y")) {
                    (0, 0) => (0, turns),
                    d => d,
                },
            };
            push(ActionPrimitive::Scroll { x, y, right, down }, label);
        }
        "drag" => {
            let ends = pair(&v["from"]).zip(pair(&v["to"])).or_else(|| {
                let at = |a: &str, b: &str| Some((number(&v[a])?, number(&v[b])?));
                at("from_x", "from_y").zip(at("to_x", "to_y"))
            });
            let (from, to) = ends.ok_or("拖动缺少 from、to")?;
            let ((from_x, from_y), (to_x, to_y)) = (sight.to_screen(from.0, from.1)?, sight.to_screen(to.0, to.1)?);
            push(ActionPrimitive::Drag { from_x, from_y, to_x, to_y }, None);
        }
        "open" | "open_app" | "launch" => {
            let name = text(v, &["name", "app", "text"]).ok_or("打开缺少 name")?;
            push(if is_web_address(&name) { ActionPrimitive::OpenUrl { url: with_scheme(&name) } } else { ActionPrimitive::OpenApp { name } }, None);
        }
        "url" | "open_url" | "goto" => {
            let url = with_scheme(&text(v, &["url", "name"]).ok_or("网址缺少 url")?);
            if !is_web_address(&url) {
                return Err(format!("不是网址：{url}"));
            }
            push(ActionPrimitive::OpenUrl { url }, None);
        }
        "focus" | "focus_window" | "switch" => {
            push(ActionPrimitive::FocusWindow { title: text(v, &["title", "title_query", "name"]).ok_or("切换窗口缺少 title")? }, None);
        }
        "wait" => {
            let ms = number(&v["ms"]).or_else(|| number(&v["duration_ms"])).unwrap_or(600.0);
            push(ActionPrimitive::Wait { ms: ms.clamp(50.0, 10_000.0) as u64 }, None);
        }
        "zoom" | "look_closer" => {
            let (x, y) = place(v).ok_or("放大缺少 x、y")?;
            let (x, y) = sight.to_screen(x, y)?;
            push(ActionPrimitive::Zoom { x, y }, None);
        }
        "look" => push(ActionPrimitive::Look, None),
        "mark" | "annotate" | "highlight" | "draw" => {
            let points: Vec<(i32, i32)> =
                v["points"].as_array().into_iter().flatten().filter_map(pair).map(|(x, y)| sight.to_screen(x, y)).collect::<Result<_, _>>()?;
            let name = text(v, &["id", "name"]).or_else(|| v["id"].as_i64().map(|n| n.to_string()));
            let (area, label) = match sight.drawn_at(v, &points) {
                Ok((area, label)) => (Some(area), label),
                Err(_) if name.is_some() => (None, None),
                Err(e) => return Err(e),
            };
            push(
                ActionPrimitive::Mark(Drawing {
                    shape: if points.len() > 1 { Shape::Line } else { Shape::read(text(v, &["shape", "kind"])) },
                    area,
                    points,
                    text: text(v, &["text", "label", "note"]).unwrap_or_default(),
                    ink: text(v, &["color", "ink"]).and_then(|c| Ink::read(&c)),
                    name,
                    count: number(&v["count"]).map(|n| n as i64),
                }),
                label,
            );
        }
        "unmark" | "clear" | "erase" => push(ActionPrimitive::Unmark, None),
        "done" | "finish" | "finished" => {
            push(ActionPrimitive::Done { summary: text(v, &["summary", "text", "message"]).unwrap_or_default() }, None);
        }
        "ask" | "ask_human" => {
            push(ActionPrimitive::AskHuman { question: text(v, &["question", "text"]).unwrap_or_else(|| "接下来要你来做".into()) }, None);
        }
        other => return Err(format!("没有「{other}」这个动作")),
    }
    Ok(())
}

fn with_scheme(address: &str) -> String {
    if address.contains("://") { address.to_string() } else { format!("https://{address}") }
}

/// An http(s) address, with or without the scheme. Anything else a link can start stays out of reach.
fn is_web_address(s: &str) -> bool {
    let rest = match s.split_once("://") {
        Some(("http" | "https", rest)) => rest,
        Some(_) => return false,
        None => s,
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())).map_or(host, |(h, _)| h);
    let named = host.rsplit_once('.').is_some_and(|(a, tld)| !a.is_empty() && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphanumeric()));
    !s.contains(char::is_whitespace) && !host.ends_with(".exe") && (named || (s.contains("://") && host == "localhost"))
}

/// A goal that is a single action by itself, done without asking a model.
pub fn instant(goal: &str) -> Option<ActionPrimitive> {
    let clean = goal.trim().trim_end_matches(['。', '.', '！', '!', '吧']).trim();
    let lower = clean.to_lowercase();
    let combo = |keys: &[&str]| Some(ActionPrimitive::KeyCombo { keys: keys.iter().map(|k| k.to_string()).collect() });
    match lower.as_str() {
        "复制" | "copy" => return combo(&["ctrl", "c"]),
        "粘贴" | "paste" => return combo(&["ctrl", "v"]),
        "全选" | "select all" => return combo(&["ctrl", "a"]),
        "保存" | "save" => return combo(&["ctrl", "s"]),
        "撤销" | "undo" => return combo(&["ctrl", "z"]),
        "回车" | "enter" => return combo(&["enter"]),
        "回到桌面" | "显示桌面" | "show desktop" => return combo(&["win", "d"]),
        _ => {}
    }
    let after = |prefixes: &[&str]| {
        let p = prefixes.iter().find(|p| lower.starts_with(**p))?;
        let rest = clean.get(p.len()..)?.trim().trim_matches(['"', '\'', '「', '」', '“', '”']).trim();
        // More than a name means there is more to do.
        let more = ["然后", "并", "再", "，", ",", "；", ";", "、", "里", "的", "和", " and ", " then "];
        (!rest.is_empty() && rest.chars().count() <= 24 && !more.iter().any(|m| rest.contains(m))).then(|| rest.to_string())
    };
    if let Some(title) = after(&["切换到", "切到", "激活窗口", "switch to ", "focus "]) {
        return Some(ActionPrimitive::FocusWindow { title });
    }
    let name = after(&["打开", "启动", "open ", "launch "])?;
    Some(if is_web_address(&name) { ActionPrimitive::OpenUrl { url: with_scheme(&name) } } else { ActionPrimitive::OpenApp { name } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str, bounding_box: [i32; 4]) -> UiElementNode {
        UiElementNode { role: role.into(), name: name.into(), bounding_box }
    }

    /// A 2560x1440 screen to the left of the main one.
    fn sight() -> Sight {
        Sight {
            area: (-2560, 0, 0, 1440),
            elements: vec![
                el("button", "保存", [-2000, 200, 80, 32]),
                el("document", "正文", [-2560, 100, 2560, 1300]),
                el("button", "", [-1000, 1000, 24, 24]),
            ],
            listed: 2,
        }
    }

    fn actions(raw: &str) -> Vec<ActionPrimitive> {
        parse_plan(raw, &sight()).unwrap().steps.into_iter().map(|s| s.action).collect()
    }

    #[test]
    fn a_control_is_clicked_by_its_number_and_a_place_by_the_picture() {
        let plan = parse_plan("```json\n{\"say\":\"存一下\",\"do\":[{\"action\":\"click\",\"el\":1}]}\n```", &sight()).unwrap();
        assert_eq!(plan.say, "存一下");
        assert_eq!(plan.steps[0].action, ActionPrimitive::Click { x: -1960, y: 216, button: "left".into() });
        assert_eq!(plan.steps[0].label.as_deref(), Some("保存"));
        // In the body of a page the place itself counts, in thousandths of the picture.
        assert_eq!(actions(r#"{"action":"click","x":500,"y":500}"#), [ActionPrimitive::Click { x: -1280, y: 720, button: "left".into() }]);
        assert_eq!(actions(r#"{"action":"click","x":1000,"y":1000}"#), [ActionPrimitive::Click { x: -1, y: 1439, button: "left".into() }]);
        for wrong in [r#"{"action":"click","el":9}"#, r#"{"action":"click","el":3}"#, r#"{"action":"click","x":1280,"y":300}"#] {
            assert!(parse_plan(wrong, &sight()).is_err());
        }
        assert_eq!(sight().in_picture(&sight().elements[0]), (234, 150));
    }

    #[test]
    fn a_click_that_only_just_misses_a_control_is_pulled_onto_it() {
        let lands = |x: f64, y: f64| match &parse_plan(&format!(r#"{{"action":"click","x":{x},"y":{y}}}"#), &sight()).unwrap().steps[0].action {
            ActionPrimitive::Click { x, y, .. } => (*x, *y),
            other => panic!("{other:?}"),
        };
        // On the button, and twelve pixels to the right of it.
        assert_eq!(lands(225.0, 145.0), (-1960, 216));
        assert_eq!(lands(254.7, 150.0), (-1960, 216));
        // An icon without a name is not told to the model, but found all the same.
        assert_eq!(lands(608.0, 690.0), (-988, 1012));
        // Too far away to have been meant.
        assert_eq!(lands(270.0, 150.0), (-1869, 216));
        // In a text the caret goes where it was put.
        let page = Sight { elements: vec![el("input", "", [0, 0, 900, 600]), el("button", "粘贴", [100, 100, 60, 30])], area: (0, 0, 1000, 1000), listed: 1 };
        assert_eq!(page.target(&serde_json::json!({ "x": 95, "y": 110 })).unwrap().unwrap().0, (95, 110));
    }

    #[test]
    fn a_closer_look_stays_on_the_screen() {
        assert_eq!(sight().closer((-2550, 10)), (-2560, 0, -1707, 480));
        assert_eq!(actions(r#"{"do":[{"action":"zoom","x":500,"y":500},{"action":"click","el":1}]}"#), [ActionPrimitive::Zoom { x: -1280, y: 720 }]);
        let row = |n: i32| Sight { area: (0, 0, 1000, 1000), elements: (0..n).map(|i| el("button", "图标", [i * 30, 0, 24, 24])).collect(), listed: 0 };
        assert!(row(4).is_crowded((42, 12)) && !row(2).is_crowded((12, 12)));
    }

    #[test]
    fn typing_into_a_box_is_one_action_for_the_model() {
        assert_eq!(
            actions(r#"{"do":[{"action":"type","el":1,"text":"你好","clear":true,"enter":true},{"action":"done"},{"action":"click","el":1}]}"#),
            [
                ActionPrimitive::Click { x: -1960, y: 216, button: "left".into() },
                ActionPrimitive::KeyCombo { keys: vec!["ctrl".into(), "a".into()] },
                ActionPrimitive::Type { text: "你好".into() },
                ActionPrimitive::KeyCombo { keys: vec!["enter".into()] },
                ActionPrimitive::Done { summary: String::new() },
            ]
        );
    }

    #[test]
    fn answers_shaped_a_little_differently_are_understood() {
        assert_eq!(actions(r#"{"thought":"x","sequence":[{"action":"key_combo","keys":"Ctrl+S"}]} 好了"#), [ActionPrimitive::KeyCombo { keys: vec!["ctrl".into(), "s".into()] }]);
        assert_eq!(actions(r#"{"action":"scroll","delta_y":500}"#), [ActionPrimitive::Scroll { x: -1280, y: 720, right: 0, down: 5 }]);
        assert_eq!(actions(r#"{"action":"scroll","direction":"up","amount":3,"el":2}"#), [ActionPrimitive::Scroll { x: -1280, y: 750, right: 0, down: -3 }]);
        assert_eq!(actions(r#"{"action":"open","name":"github.com/buer"}"#), [ActionPrimitive::OpenUrl { url: "https://github.com/buer".into() }]);
        assert!(parse_plan(r#"{"action":"url","url":"file:///c:/windows"}"#, &sight()).is_err());
        assert!(parse_plan("我看不到屏幕", &sight()).is_err());
        assert!(parse_plan(r#"{"do":[{"action":"click","el":"#, &sight()).is_err());
    }

    #[test]
    fn a_goal_that_is_one_action_needs_no_model() {
        assert_eq!(instant("打开记事本。"), Some(ActionPrimitive::OpenApp { name: "记事本".into() }));
        assert_eq!(instant("open github.com"), Some(ActionPrimitive::OpenUrl { url: "https://github.com".into() }));
        assert_eq!(instant("切换到微信"), Some(ActionPrimitive::FocusWindow { title: "微信".into() }));
        assert_eq!(instant("复制"), Some(ActionPrimitive::KeyCombo { keys: vec!["ctrl".into(), "c".into()] }));
        assert_eq!(instant("打开记事本，写一首诗"), None);
        assert_eq!(instant("打开微信里的文件传输助手"), None);
        assert_eq!(instant("帮我订票"), None);
    }

    #[test]
    fn a_drawing_with_a_name_can_be_changed_without_its_place() {
        let drawn = actions(
            r#"{"do":[{"action":"mark","shape":"score","x":100,"y":50,"id":"luke","text":"Luke","count":0,"color":"teal"},{"action":"mark","id":"luke","count":1}]}"#,
        );
        let [ActionPrimitive::Mark(first), ActionPrimitive::Mark(second)] = &drawn[..] else { panic!("{drawn:?}") };
        assert_eq!((first.shape, first.ink, first.count, first.area.is_some()), (Shape::Score, Some(Ink::Teal), Some(0), true));
        assert_eq!((second.name.as_deref(), second.count, second.area), (Some("luke"), Some(1), None));
        assert!(parse_plan(r#"{"action":"mark","shape":"circle"}"#, &sight()).is_err());
    }

    #[test]
    fn actions_read_as_words() {
        let at = ActionPrimitive::Click { x: 1, y: 1, button: "left".into() };
        assert_eq!(at.describe(Some("保存")), "点击「保存」");
        assert_eq!(at.describe(None), "点击");
        assert_eq!(ActionPrimitive::KeyCombo { keys: vec!["ctrl".into(), "s".into()] }.describe(None), "按 Ctrl+S");
        assert_eq!(ActionPrimitive::OpenUrl { url: "https://www.example.com/a/b".into() }.describe(None), "打开 example.com");
    }
}
