//! File drops onto the corner orb and the panel.
//!
//! Both windows are created hidden, and WebView2 builds its inner child windows only once a
//! window is shown, after wry has already attached its drop handler. The innermost windows the
//! cursor actually hovers then answer drops with "not here". This module registers an OLE drop
//! target on every child window of those two webviews that lacks one, rechecking every couple of
//! seconds for windows WebView2 creates later, and forwards the drag to the page as
//! `glimpse://file-drag` events: `{ kind: "enter" | "leave" | "drop", paths }`.

use serde::Serialize;
use std::cell::RefCell;
use std::collections::HashSet;
use tauri::{AppHandle, Manager};

#[derive(Clone, Serialize)]
struct FileDragEvent {
    kind: &'static str,
    paths: Vec<String>,
}

#[cfg(windows)]
mod imp {
    use super::FileDragEvent;
    use std::cell::RefCell;
    use tauri::{AppHandle, Emitter};
    use windows::core::implement;
    use windows::Win32::Foundation::{HWND, POINTL};
    use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, ReleaseStgMedium, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE};
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    const CF_HDROP: u16 = 15;

    #[implement(IDropTarget)]
    pub struct FileDropTarget {
        app: AppHandle,
        window: String,
        paths: RefCell<Vec<String>>,
    }

    impl FileDropTarget {
        pub fn new(app: AppHandle, window: &str) -> IDropTarget {
            FileDropTarget { app, window: window.to_string(), paths: RefCell::new(Vec::new()) }.into()
        }

        fn send(&self, kind: &'static str, paths: Vec<String>) {
            let _ = self.app.emit_to(self.window.as_str(), "glimpse://file-drag", FileDragEvent { kind, paths });
        }
    }

    /// Paths carried by a drag, empty when it holds no files (text, links…).
    fn file_paths(data: Option<&IDataObject>) -> Vec<String> {
        let Some(data) = data else { return Vec::new() };
        let format = FORMATETC {
            cfFormat: CF_HDROP,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let mut out = Vec::new();
        unsafe {
            let Ok(mut medium) = data.GetData(&format) else { return out };
            let hdrop = HDROP(medium.u.hGlobal.0);
            for i in 0..DragQueryFileW(hdrop, u32::MAX, None) {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                out.push(String::from_utf16_lossy(&buf[..len]));
            }
            ReleaseStgMedium(&mut medium);
        }
        out
    }

    impl IDropTarget_Impl for FileDropTarget_Impl {
        fn DragEnter(
            &self,
            data: Option<&IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            let paths = file_paths(data);
            let accept = !paths.is_empty();
            unsafe { *effect = if accept { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
            if accept {
                self.send("enter", paths.clone());
            }
            *self.paths.borrow_mut() = paths;
            Ok(())
        }

        fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
            let accept = !self.paths.borrow().is_empty();
            unsafe { *effect = if accept { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
            Ok(())
        }

        fn DragLeave(&self) -> windows::core::Result<()> {
            if !self.paths.borrow().is_empty() {
                self.send("leave", Vec::new());
            }
            self.paths.borrow_mut().clear();
            Ok(())
        }

        fn Drop(
            &self,
            data: Option<&IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            _pt: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> windows::core::Result<()> {
            let paths = file_paths(data);
            unsafe { *effect = if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY } };
            if !paths.is_empty() {
                self.send("drop", paths);
            }
            self.paths.borrow_mut().clear();
            Ok(())
        }
    }

    /// Every descendant window of `root`.
    pub fn descendants(root: HWND) -> Vec<HWND> {
        use windows::Win32::Foundation::{BOOL, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;
        unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
            let list = &mut *(l.0 as *mut Vec<HWND>);
            list.push(h);
            true.into()
        }
        let mut list: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumChildWindows(root, Some(collect), LPARAM(&mut list as *mut _ as isize));
        }
        list
    }

    /// Registers `target` on each window in `hwnds` that has no drop target of its own yet.
    pub fn register_missing(hwnds: &[HWND], target: &IDropTarget, done: &mut std::collections::HashSet<isize>) {
        use windows::core::w;
        use windows::Win32::System::Ole::RegisterDragDrop;
        use windows::Win32::UI::WindowsAndMessaging::GetPropW;
        for &h in hwnds {
            let key = h.0 as isize;
            if done.contains(&key) {
                continue;
            }
            let has_target = unsafe { !GetPropW(h, w!("OleDropTargetInterface")).0.is_null() };
            if !has_target && unsafe { RegisterDragDrop(h, target) }.is_ok() {
                done.insert(key);
            }
        }
    }
}

thread_local! {
    /// Main-thread state: one drop target per window label and the HWNDs already covered.
    static TARGETS: RefCell<Vec<(String, windows::Win32::System::Ole::IDropTarget, HashSet<isize>)>> = const { RefCell::new(Vec::new()) };
}

/// Starts covering the capsule and the panel; safe to call once at startup.
pub fn spawn(app: AppHandle) {
    #[cfg(windows)]
    tauri::async_runtime::spawn(async move {
        loop {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || cover_windows(&handle));
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
}

#[cfg(windows)]
fn cover_windows(app: &AppHandle) {
    for label in ["capsule", "panel"] {
        let Some(window) = app.get_webview_window(label) else { continue };
        let Ok(hwnd) = window.hwnd() else { continue };
        let hwnd = windows::Win32::Foundation::HWND(hwnd.0 as _);
        let children = imp::descendants(hwnd);
        TARGETS.with(|targets| {
            let mut targets = targets.borrow_mut();
            if !targets.iter().any(|(l, _, _)| l == label) {
                targets.push((label.to_string(), imp::FileDropTarget::new(app.clone(), label), HashSet::new()));
            }
            let entry = targets.iter_mut().find(|(l, _, _)| l == label).expect("just inserted");
            imp::register_missing(&children, &entry.1, &mut entry.2);
        });
    }
}
