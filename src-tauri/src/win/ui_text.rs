//! Reads the visible text of a window through UI Automation (the accessibility tree), used as
//! a text-only stand-in for the screenshot when the configured model cannot take images.

use std::sync::mpsc;
use std::time::Duration;

/// Walks at most this many accessibility nodes; large browser pages stop here instead of
/// stalling the request.
const MAX_NODES: usize = 1500;
const MAX_DEPTH: usize = 40;

#[cfg(windows)]
use windows::Win32::UI::Accessibility::*;

/// The kinds of controls that can be clicked or typed into, and what they are called here.
#[cfg(windows)]
const ROLES: [(UIA_CONTROLTYPE_ID, &str); 13] = [
    (UIA_ButtonControlTypeId, "button"),
    (UIA_EditControlTypeId, "input"),
    (UIA_HyperlinkControlTypeId, "link"),
    (UIA_ComboBoxControlTypeId, "select"),
    (UIA_CheckBoxControlTypeId, "checkbox"),
    (UIA_RadioButtonControlTypeId, "radio"),
    (UIA_TabItemControlTypeId, "tab"),
    (UIA_MenuItemControlTypeId, "menuitem"),
    (UIA_ListItemControlTypeId, "listitem"),
    (UIA_TreeItemControlTypeId, "treeitem"),
    (UIA_SplitButtonControlTypeId, "button"),
    (UIA_SliderControlTypeId, "slider"),
    (UIA_DocumentControlTypeId, "document"),
];

#[cfg(windows)]
pub fn role_of(kind: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    ROLES.iter().find(|(id, _)| *id == kind).map(|(_, role)| *role)
}

/// A control's name as it is listed: on one line and not endless.
pub fn one_line(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect()
}

/// Interactive UI element exported for coordinate-accurate control mode actions.
#[derive(Debug, Clone, serde::Serialize)]
pub struct UiElementNode {
    pub name: String,
    pub role: String,
    /// `[x, y, width, height]` in screen physical pixels.
    pub bounding_box: [i32; 4],
}

/// The controls of a window that can be clicked or typed into, with or without a name, and where they are on the screen,
/// on a COM thread of its own that gets `timeout`.
pub fn read_ui_elements(hwnd: isize, max_elements: usize, timeout: Duration) -> Vec<UiElementNode> {
    if hwnd == 0 || max_elements == 0 {
        return Vec::new();
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_elements_blocking(hwnd, max_elements));
    });
    rx.recv_timeout(timeout).unwrap_or_default()
}

#[cfg(not(windows))]
fn read_elements_blocking(_hwnd: isize, _max_elements: usize) -> Vec<UiElementNode> {
    Vec::new()
}

/// One query that brings every property along. Asking control by control crosses into the other process for each
/// answer, which takes seconds in a browser.
#[cfg(windows)]
fn read_elements_blocking(hwnd: isize, max_elements: usize) -> Vec<UiElementNode> {
    use windows::core::VARIANT;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

    unsafe fn read(hwnd: HWND, max_elements: usize) -> windows::core::Result<Vec<UiElementNode>> {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let cache = uia.CreateCacheRequest()?;
        for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_IsPasswordPropertyId] {
            cache.AddProperty(p)?;
        }
        let mut kinds = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(ROLES[0].0 .0 as i32))?;
        for (id, _) in &ROLES[1..] {
            let kind = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(id.0 as i32))?;
            kinds = uia.CreateOrCondition(&kinds, &kind)?;
        }
        let seen = uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let wanted = uia.CreateAndCondition(&seen, &kinds)?;
        let found = uia.ElementFromHandle(hwnd)?.FindAllBuildCache(TreeScope_Descendants, &wanted, &cache)?;
        let mut out: Vec<UiElementNode> = Vec::new();
        for i in 0..found.Length()? {
            if out.len() >= max_elements {
                break;
            }
            let el = found.GetElement(i)?;
            let kind = el.CachedControlType()?;
            let Some(role) = role_of(kind) else { continue };
            let r = el.CachedBoundingRectangle()?;
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let name = el.CachedName().map(|s| s.to_string()).unwrap_or_default();
            if w <= 4 || h <= 4 || el.CachedIsPassword()?.as_bool() {
                continue;
            }
            out.push(UiElementNode { name: one_line(&name), role: role.to_string(), bounding_box: [r.left, r.top, w, h] });
        }
        Ok(out)
    }
    unsafe {
        let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let out = read(HWND(hwnd as *mut _), max_elements).unwrap_or_default();
        if inited {
            CoUninitialize();
        }
        out
    }
}

/// Reads `hwnd`'s text on a dedicated COM thread. A target that does not answer within
/// `timeout` (hung app, huge tree) yields `None` rather than blocking the caller.
pub fn read_window_text(hwnd: isize, max_chars: usize, timeout: Duration) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_blocking(hwnd, max_chars));
    });
    rx.recv_timeout(timeout).ok().flatten().filter(|s| !s.trim().is_empty())
}

/// Reads currently selected text from the focused UI Automation element (`TextPattern::GetSelection`), or from the one
/// under the mouse at `at`, on a dedicated COM thread bounded by `timeout`. Returns `None` without touching the clipboard
/// when the target window does not expose UIA text selections or is a password field.
pub fn read_selected_text(hwnd: isize, at: (i32, i32), timeout: Duration) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_selected_blocking(hwnd, at));
    });
    rx.recv_timeout(timeout).ok().flatten().filter(|s| !s.trim().is_empty())
}

#[cfg(not(windows))]
fn read_selected_blocking(_hwnd: isize, _at: (i32, i32)) -> Option<String> {
    None
}

#[cfg(windows)]
fn read_selected_blocking(hwnd: isize, at: (i32, i32)) -> Option<String> {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
        UIA_TextPatternId,
    };

    unsafe fn extract_from_el(el: &IUIAutomationElement) -> Option<String> {
        if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            return None;
        }
        let pat = el
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .ok()?;
        let ranges = pat.GetSelection().ok()?;
        let len = ranges.Length().ok()?;
        if len <= 0 {
            return None;
        }
        let mut parts = Vec::new();
        for i in 0..len.min(8) {
            if let Ok(r) = ranges.GetElement(i) {
                if let Ok(txt) = r.GetText(8000) {
                    let s = txt.to_string();
                    if !s.trim().is_empty() {
                        parts.push(s);
                    }
                }
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n"))
        }
    }

    unsafe {
        let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = (|| {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            if let Ok(focused) = uia.GetFocusedElement() {
                if let Some(txt) = extract_from_el(&focused) {
                    return Some(txt);
                }
            }
            // Text that can be marked but not focused: what holds it is somewhere above the word under the mouse.
            const LEVELS: usize = 8;
            let up = uia.ControlViewWalker().ok()?;
            let mut el = uia.ElementFromPoint(POINT { x: at.0, y: at.1 }).ok();
            for _ in 0..LEVELS {
                let Some(here) = el else { break };
                if let Some(txt) = extract_from_el(&here) {
                    return Some(txt);
                }
                el = up.GetParentElement(&here).ok();
            }
            let root = uia.ElementFromHandle(HWND(hwnd as *mut _)).ok()?;
            extract_from_el(&root)
        })();
        if inited {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn read_blocking(_hwnd: isize, _max_chars: usize) -> Option<String> {
    None
}

#[cfg(windows)]
fn read_blocking(hwnd: isize, max_chars: usize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

    unsafe {
        let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = (|| {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let root = uia.ElementFromHandle(HWND(hwnd as *mut _)).ok()?;
            let walker = uia.ControlViewWalker().ok()?;
            let mut collector = Collector::new(max_chars);
            collector.visit(&walker, root, 0);
            Some(collector.lines.join("\n"))
        })();
        if inited {
            CoUninitialize();
        }
        result
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Needs a real desktop session: `cargo test reads_foreground_window -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_foreground_window() {
        let ctx = crate::win::capture::get_foreground_context().unwrap();
        let text = read_window_text(ctx.hwnd, 2000, Duration::from_secs(5));
        let text = text.expect("no text read from the foreground window");
        println!("{} · {} → {} chars", ctx.app_name, ctx.window_title, text.chars().count());
        assert!(!text.trim().is_empty());
    }
}

#[cfg(windows)]
struct Collector {
    lines: Vec<String>,
    seen: std::collections::HashSet<String>,
    chars: usize,
    nodes: usize,
    max_chars: usize,
}

#[cfg(windows)]
impl Collector {
    fn new(max_chars: usize) -> Self {
        Self {
            lines: Vec::new(),
            seen: std::collections::HashSet::new(),
            chars: 0,
            nodes: 0,
            max_chars,
        }
    }

    fn full(&self) -> bool {
        self.chars >= self.max_chars || self.nodes >= MAX_NODES
    }

    fn push(&mut self, prefix: &str, text: &str) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() || !self.seen.insert(text.clone()) {
            return;
        }
        let room = self.max_chars.saturating_sub(self.chars);
        let clipped: String = text.chars().take(room).collect();
        self.chars += clipped.chars().count();
        self.lines.push(format!("{prefix}{clipped}"));
    }

    unsafe fn visit(
        &mut self,
        walker: &windows::Win32::UI::Accessibility::IUIAutomationTreeWalker,
        el: windows::Win32::UI::Accessibility::IUIAutomationElement,
        depth: usize,
    ) {
        use windows::Win32::UI::Accessibility::{
            IUIAutomationTextPattern, IUIAutomationValuePattern, UIA_DocumentControlTypeId,
            UIA_EditControlTypeId, UIA_TextPatternId, UIA_ValuePatternId,
        };

        if self.full() || depth > MAX_DEPTH {
            return;
        }
        self.nodes += 1;

        // Password boxes never leave the machine, not even masked.
        if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            return;
        }

        let ctype = el.CurrentControlType().unwrap_or_default();
        let is_input = ctype == UIA_EditControlTypeId || ctype == UIA_DocumentControlTypeId;
        if is_input {
            let text = el
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .and_then(|p| p.DocumentRange())
                .and_then(|r| r.GetText((self.max_chars - self.chars) as i32))
                .map(|s| s.to_string())
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .and_then(|p| p.CurrentValue())
                        .map(|s| s.to_string())
                        .ok()
                });
            let label = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            if let Some(text) = text.filter(|s| !s.trim().is_empty()) {
                let prefix = if ctype == UIA_EditControlTypeId {
                    format!("[输入框{}] ", if label.trim().is_empty() { String::new() } else { format!("·{}", label.trim()) })
                } else {
                    "[文档] ".to_string()
                };
                self.push(&prefix, &text);
                // The document text already covers its children; walking them repeats it.
                return;
            }
        } else if let Ok(name) = el.CurrentName() {
            self.push("", &name.to_string());
        }

        let mut child = walker.GetFirstChildElement(&el).ok();
        while let Some(c) = child {
            if self.full() {
                break;
            }
            let next = walker.GetNextSiblingElement(&c).ok();
            self.visit(walker, c, depth + 1);
            child = next;
        }
    }
}
