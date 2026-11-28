//! Reads the visible text of a window through UI Automation (the accessibility tree), used as
//! a text-only stand-in for the screenshot when the configured model cannot take images.

use std::sync::mpsc;
use std::time::Duration;

/// Walks at most this many accessibility nodes; large browser pages stop here instead of
/// stalling the request.
const MAX_NODES: usize = 1500;
const MAX_DEPTH: usize = 40;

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
