//! Open-source SkyDive-style action primitives & deterministic UI-tree fast matcher.

use crate::win::ui_text::UiElementNode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ActionPrimitive {
    Click {
        x: i32,
        y: i32,
        #[serde(default = "default_left_button")]
        button: String,
    },
    DoubleClick {
        x: i32,
        y: i32,
    },
    Drag {
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
    },
    Type {
        text: String,
    },
    KeyCombo {
        keys: Vec<String>,
    },
    Scroll {
        x: i32,
        y: i32,
        #[serde(default)]
        delta_x: i32,
        #[serde(default)]
        delta_y: i32,
    },
    FocusWindow {
        title_query: String,
    },
    Wait {
        #[serde(default = "default_wait_ms")]
        duration_ms: u64,
    },
    Done {
        summary: String,
    },
    AskHuman {
        question: String,
    },
}

fn default_left_button() -> String {
    "left".to_string()
}

fn default_wait_ms() -> u64 {
    600
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannerDecision {
    pub thought: String,
    pub primitive: ActionPrimitive,
    /// Optional high-speed multi-step action batch (openSkydive fast path) executed sequentially
    /// before capturing the next full visual observation.
    #[serde(default)]
    pub sequence: Vec<ActionPrimitive>,
    #[serde(default)]
    pub target_label: Option<String>,
    #[serde(default)]
    pub target_rect: Option<[i32; 4]>,
    /// When true, `(x, y)` coordinates are normalized `[0..=1000]` and calibrated to the virtual screen.
    #[serde(default)]
    pub normalized_coords: bool,
}

/// Converts a `[0..=1000]` normalized coordinate into physical virtual-screen pixels,
/// supporting negative multi-monitor offsets.
pub fn denormalize_coord(val: i32, origin: i32, span: i32, normalized: bool) -> i32 {
    if !normalized {
        return val;
    }
    let clamped = val.clamp(0, 1000) as f64;
    origin + ((clamped / 1000.0) * (span.max(1) - 1) as f64).round() as i32
}

/// Returns `true` for simple pointer/scroll actions that do not require verbose reasoning tokens.
pub fn is_simple_click_action(prim: &ActionPrimitive) -> bool {
    matches!(
        prim,
        ActionPrimitive::Click { .. } | ActionPrimitive::DoubleClick { .. } | ActionPrimitive::Scroll { .. }
    )
}

/// Snaps `(x, y)` to the center of the nearest interactive UI Automation element bounding box
/// when inside the element or within `max_dist_px`, eliminating pointer drift on small buttons.
pub fn snap_to_uia_center(
    x: i32,
    y: i32,
    elements: &[UiElementNode],
    max_dist_px: i32,
) -> (i32, i32, Option<String>) {
    let mut best: Option<(i64, i32, i32, String)> = None;
    let max_d2 = (max_dist_px as i64) * (max_dist_px as i64);
    for el in elements {
        let [bx, by, bw, bh] = el.bounding_box;
        if bw <= 0 || bh <= 0 || bw > 900 || bh > 400 {
            continue;
        }
        let cx = bx + bw / 2;
        let cy = by + bh / 2;
        let inside = x >= bx && x <= bx + bw && y >= by && y <= by + bh;
        let dx = (x - cx) as i64;
        let dy = (y - cy) as i64;
        let d2 = dx * dx + dy * dy;
        if inside || d2 <= max_d2 {
            let score = if inside { d2 / 4 } else { d2 };
            if best.as_ref().is_none_or(|b| score < b.0) {
                best = Some((score, cx, cy, el.name.clone()));
            }
        }
    }
    if let Some((_, cx, cy, name)) = best {
        (cx, cy, Some(name))
    } else {
        (x, y, None)
    }
}

impl ActionPrimitive {
    pub fn short_label(&self) -> String {
        match self {
            Self::Click { x, y, button } => format!("{button} click ({x}, {y})"),
            Self::DoubleClick { x, y } => format!("double_click ({x}, {y})"),
            Self::Drag { from_x, from_y, to_x, to_y } => {
                format!("drag ({from_x},{from_y}) -> ({to_x},{to_y})")
            }
            Self::Type { text } => {
                let preview: String = text.chars().take(24).collect();
                format!("type \"{preview}\"")
            }
            Self::KeyCombo { keys } => format!("key_combo {}", keys.join("+")),
            Self::Scroll { delta_y, .. } => format!("scroll ({delta_y})"),
            Self::FocusWindow { title_query } => format!("focus_window \"{title_query}\""),
            Self::Wait { duration_ms } => format!("wait {duration_ms}ms"),
            Self::Done { summary } => format!("done: {summary}"),
            Self::AskHuman { question } => format!("ask: {question}"),
        }
    }

    pub fn overlay_rect(&self, target_rect: Option<[i32; 4]>) -> [i32; 4] {
        if let Some(r) = target_rect {
            if r[2] > 0 && r[3] > 0 {
                return r;
            }
        }
        match *self {
            Self::Click { x, y, .. } | Self::DoubleClick { x, y } | Self::Scroll { x, y, .. } => {
                [x - 22, y - 22, 44, 44]
            }
            Self::Drag { to_x, to_y, .. } => [to_x - 24, to_y - 24, 48, 48],
            _ => [40, 40, 260, 44],
        }
    }
}

/// Parses either raw JSON or a ```json fenced block returned by a vision/control model.
pub fn parse_planner_decision(raw: &str) -> Result<PlannerDecision, String> {
    let trimmed = raw.trim();
    let json_slice = if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            &trimmed[start..=end]
        } else {
            return Err("模型响应缺少闭合 JSON 大括号".to_string());
        }
    } else {
        return Err("模型响应未包含 JSON 指令".to_string());
    };
    let val: serde_json::Value =
        serde_json::from_str(json_slice).map_err(|e| format!("JSON 解析失败: {e}"))?;
    let thought = val
        .get("thought")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let target_label = val
        .get("target_label")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let target_rect = val.get("target_rect").and_then(|v| {
        let arr = v.as_array()?;
        if arr.len() != 4 {
            return None;
        }
        Some([
            arr[0].as_i64()? as i32,
            arr[1].as_i64()? as i32,
            arr[2].as_i64()? as i32,
            arr[3].as_i64()? as i32,
        ])
    });

    // Support both flat `{ "action": "click", "x": ... }`, nested `{ "primitive": { ... } }`,
    // and batched `{ "actions": [...] }` / `{ "sequence": [...] }`.
    let sequence: Vec<ActionPrimitive> = val
        .get("sequence")
        .or_else(|| val.get("actions"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let primitive: ActionPrimitive = if let Some(first) = sequence.first() {
        first.clone()
    } else {
        let action_val = val.get("primitive").unwrap_or(&val);
        serde_json::from_value(action_val.clone()).map_err(|e| format!("动作原语解析失败: {e}"))?
    };

    let normalized_coords = val
        .get("normalized_coords")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok(PlannerDecision {
        thought,
        primitive,
        sequence,
        target_label,
        target_rect,
        normalized_coords,
    })
}

/// Fast local rule matcher: for simple single-button click goals like "点击 保存",
/// resolves exact UI Automation coordinates immediately without calling a cloud planner.
pub fn try_local_ui_shortcut(goal: &str, elements: &[UiElementNode]) -> Option<PlannerDecision> {
    let clean = goal.trim();
    let lower = clean.to_lowercase();

    // Deterministic keyboard & window instant primitives without an LLM roundtrip
    let instant_combo: Option<(&str, Vec<&str>)> = match lower.as_str() {
        "复制" | "copy" => Some(("快捷复制", vec!["ctrl", "c"])),
        "粘贴" | "paste" => Some(("快捷粘贴", vec!["ctrl", "v"])),
        "全选" | "select all" => Some(("快捷全选", vec!["ctrl", "a"])),
        "保存" | "save" => Some(("快捷保存", vec!["ctrl", "s"])),
        "撤销" | "undo" => Some(("快捷撤销", vec!["ctrl", "z"])),
        "回车" | "确认" | "enter" => Some(("按下回车", vec!["enter"])),
        _ => None,
    };
    if let Some((desc, keys)) = instant_combo {
        return Some(PlannerDecision {
            thought: format!("本地即时指令：{desc}"),
            primitive: ActionPrimitive::KeyCombo {
                keys: keys.into_iter().map(str::to_string).collect(),
            },
            sequence: Vec::new(),
            target_label: Some(desc.to_string()),
            target_rect: None,
            normalized_coords: false,
        });
    }
    if matches!(lower.as_str(), "向下滚动" | "往下滑" | "scroll down") {
        return Some(PlannerDecision {
            thought: "本地即时指令：向下滚动页面".into(),
            primitive: ActionPrimitive::Scroll { x: 640, y: 400, delta_x: 0, delta_y: -360 },
            sequence: Vec::new(),
            target_label: Some("向下滚动".into()),
            target_rect: None,
            normalized_coords: false,
        });
    }
    if matches!(lower.as_str(), "向上滚动" | "往上滑" | "scroll up") {
        return Some(PlannerDecision {
            thought: "本地即时指令：向上滚动页面".into(),
            primitive: ActionPrimitive::Scroll { x: 640, y: 400, delta_x: 0, delta_y: 360 },
            sequence: Vec::new(),
            target_label: Some("向上滚动".into()),
            target_rect: None,
            normalized_coords: false,
        });
    }
    for prefix in ["切换到", "激活窗口", "focus "] {
        if lower.starts_with(prefix) {
            let win_q = clean[prefix.len()..].trim();
            if !win_q.is_empty() && win_q.chars().count() <= 30 {
                return Some(PlannerDecision {
                    thought: format!("本地窗口激活：{win_q}"),
                    primitive: ActionPrimitive::FocusWindow {
                        title_query: win_q.to_string(),
                    },
                    sequence: Vec::new(),
                    target_label: Some(win_q.to_string()),
                    target_rect: None,
                    normalized_coords: false,
                });
            }
        }
    }

    let prefixes = ["点击", "按下", "打开", "click ", "press "];
    let mut target = None;
    for p in prefixes {
        if lower.starts_with(p) {
            let offset = p.len();
            target = Some(clean[offset..].trim().trim_matches(&['"', '\'', '「', '」'][..]));
            break;
        }
    }
    let query = target?.trim();
    if query.is_empty() || query.contains(' ') && query.chars().count() > 20 {
        return None;
    }
    let ql = query.to_lowercase();
    let hit = elements.iter().find(|n| {
        let nl = n.name.trim().to_lowercase();
        !nl.is_empty() && (nl == ql || nl.contains(&ql))
    })?;
    let [x, y, w, h] = hit.bounding_box;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(PlannerDecision {
        thought: format!("本地 UI 控件快速匹配命中「{}」({}x{}@{},{})", hit.name, w, h, x, y),
        primitive: ActionPrimitive::Click {
            x: x + w / 2,
            y: y + h / 2,
            button: "left".to_string(),
        },
        sequence: Vec::new(),
        target_label: Some(hit.name.clone()),
        target_rect: Some(hit.bounding_box),
        normalized_coords: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_planner_decision() {
        let raw = "```json\n{\"thought\":\"click save\",\"action\":\"click\",\"x\":120,\"y\":240,\"button\":\"left\",\"target_label\":\"保存\"}\n```";
        let d = parse_planner_decision(raw).unwrap();
        assert_eq!(d.thought, "click save");
        assert_eq!(
            d.primitive,
            ActionPrimitive::Click {
                x: 120,
                y: 240,
                button: "left".to_string()
            }
        );
    }

    #[test]
    fn local_fast_matcher_hits_ui_button() {
        let nodes = vec![UiElementNode {
            role: "button".to_string(),
            name: "立即保存".to_string(),
            bounding_box: [100, 200, 80, 32],
        }];
        let d = try_local_ui_shortcut("点击立即保存", &nodes).unwrap();
        assert_eq!(
            d.primitive,
            ActionPrimitive::Click {
                x: 140,
                y: 216,
                button: "left".to_string()
            }
        );

        let batch = parse_planner_decision(
            r#"{"thought":"fill & submit","sequence":[{"action":"click","x":10,"y":20},{"action":"type","text":"hello"},{"action":"key_combo","keys":["enter"]}]}"#,
        )
        .unwrap();
        assert_eq!(batch.sequence.len(), 3);
        assert!(matches!(batch.primitive, ActionPrimitive::Click { x: 10, y: 20, .. }));
    }

    #[test]
    fn denormalizes_negative_monitor_and_snaps_to_uia_center() {
        assert_eq!(denormalize_coord(500, -1920, 3840, true), 0);
        assert_eq!(denormalize_coord(1000, 0, 1920, true), 1919);
        assert_eq!(denormalize_coord(320, 0, 1920, false), 320);

        let nodes = vec![UiElementNode {
            role: "button".into(),
            name: "Submit".into(),
            bounding_box: [400, 300, 100, 40],
        }];
        let (sx, sy, hit) = snap_to_uia_center(412, 315, &nodes, 24);
        assert_eq!((sx, sy), (450, 320));
        assert_eq!(hit.as_deref(), Some("Submit"));
    }
}
