//! Top-level windows across the user's virtual desktops (Task View), and the picture of one on
//! another desktop. Which desktop a window is on comes from the documented
//! IVirtualDesktopManager; the desktops' order and names come from Explorer's registry key.
//! Glimpse never switches desktops or moves windows: it only reads.

use crate::engine::desktop_watch::DesktopWindow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Set while a listing runs. A shell that stops answering leaves that thread waiting; later
/// polls skip instead of piling more threads up behind it.
static LISTING: AtomicBool = AtomicBool::new(false);

/// Lists the windows on a dedicated COM thread. `None` when the shell does not answer in time,
/// an earlier listing is still waiting on it, or there are no virtual desktops to ask about.
pub fn list_windows(timeout: Duration) -> Option<Vec<DesktopWindow>> {
    if LISTING.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let windows = list_blocking();
        LISTING.store(false, Ordering::Release);
        let _ = tx.send(windows);
    });
    rx.recv_timeout(timeout).ok().flatten()
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`, the form Explorer's registry keys use.
fn guid_key(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> String {
    format!(
        "{{{data1:08X}-{data2:04X}-{data3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        data4[0], data4[1], data4[2], data4[3], data4[4], data4[5], data4[6], data4[7]
    )
}

/// Desktop ids in Task View order, from Explorer's `VirtualDesktopIDs` value: 16-byte GUIDs
/// back to back, in their in-memory (little-endian) layout.
fn parse_desktop_ids(bytes: &[u8]) -> Vec<String> {
    bytes
        .chunks_exact(16)
        .map(|b| {
            let mut data4 = [0u8; 8];
            data4.copy_from_slice(&b[8..16]);
            guid_key(
                u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                u16::from_le_bytes([b[4], b[5]]),
                u16::from_le_bytes([b[6], b[7]]),
                data4,
            )
        })
        .collect()
}

/// Share of sampled pixels in the most common brightness band at which a frame counts as blank.
const BLANK_SHARE: f32 = 0.985;

/// A frame that is all but one flat colour carries nothing to look at: windows drawn by the GPU
/// (browsers, Electron apps, many terminals) often come back black or empty while they are
/// not on screen.
fn is_blank(bgra: &[u8]) -> bool {
    let pixels = bgra.len() / 4;
    if pixels == 0 {
        return true;
    }
    let mut bands = [0u32; 32];
    let mut samples = 0u32;
    for i in (0..pixels).step_by((pixels / 4096).max(1)) {
        let p = &bgra[i * 4..i * 4 + 4];
        let luma = (p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000;
        bands[(luma / 8) as usize] += 1;
        samples += 1;
    }
    let top = bands.iter().copied().max().unwrap_or(0);
    top as f32 >= samples as f32 * BLANK_SHARE
}

/// Columns `left..right` of rows `top..bottom` of a top-down BGRA buffer `width` pixels wide.
fn crop(bgra: &[u8], width: usize, (left, top, right, bottom): (usize, usize, usize, usize)) -> Vec<u8> {
    let mut out = Vec::with_capacity((right - left) * (bottom - top) * 4);
    for y in top..bottom {
        out.extend_from_slice(&bgra[(y * width + left) * 4..(y * width + right) * 4]);
    }
    out
}

#[cfg(not(windows))]
fn list_blocking() -> Option<Vec<DesktopWindow>> {
    None
}

#[cfg(not(windows))]
pub fn capture_window(_hwnd: isize) -> Result<Option<(String, u64)>, String> {
    Ok(None)
}

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT},
    System::Registry::{RegGetValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_SZ},
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};

#[cfg(windows)]
const EXPLORER_DESKTOPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

#[cfg(windows)]
fn read_registry(subkey: &str, value: &str, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    use windows::core::PCWSTR;
    let subkey: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let value: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut size = 0u32;
        let probe = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            None,
            Some(&mut size),
        );
        if probe.0 != 0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let read = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        );
        if read.0 != 0 {
            return None;
        }
        buf.truncate(size as usize);
        Some(buf)
    }
}

/// The name the user gave a desktop in Task View, if any.
#[cfg(windows)]
fn desktop_name(id: &str) -> Option<String> {
    let raw = read_registry(&format!(r"{EXPLORER_DESKTOPS}\Desktops\{id}"), "Name", RRF_RT_REG_SZ)?;
    let wide: Vec<u16> =
        raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let name = String::from_utf16_lossy(&wide).trim().to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(windows)]
unsafe extern "system" fn collect_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    list.push(hwnd);
    BOOL(1)
}

/// App name and title of a window the user works in: a normal titled window of another
/// process, not minimized and big enough to matter. Windows on other desktops stay visible;
/// the shell only cloaks them.
#[cfg(windows)]
unsafe fn app_window(hwnd: HWND, self_pid: u32) -> Option<(String, String)> {
    use crate::win::capture::{get_process_basename, get_window_title, is_system_shell_window};
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return None;
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == self_pid {
        return None;
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() || rect.right - rect.left < 200 || rect.bottom - rect.top < 100 {
        return None;
    }
    let app = get_process_basename(hwnd);
    let title = get_window_title(hwnd);
    (!is_system_shell_window(&app, &title)).then_some((app, title))
}

#[cfg(windows)]
fn list_blocking() -> Option<Vec<DesktopWindow>> {
    use crate::engine::desktop_watch::Elsewhere;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

    unsafe {
        let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = (|| {
            let manager: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok()?;
            let order = read_registry(EXPLORER_DESKTOPS, "VirtualDesktopIDs", RRF_RT_REG_BINARY)
                .map(|bytes| parse_desktop_ids(&bytes))
                .unwrap_or_default();
            let mut hwnds: Vec<HWND> = Vec::new();
            EnumWindows(Some(collect_proc), LPARAM(&mut hwnds as *mut Vec<HWND> as isize)).ok()?;
            let self_pid = GetCurrentProcessId();
            let mut names: std::collections::HashMap<String, Option<String>> = Default::default();
            let mut out = Vec::new();
            for hwnd in hwnds {
                let Some((app_name, title)) = app_window(hwnd, self_pid) else { continue };
                let Ok(on_current) = manager.IsWindowOnCurrentVirtualDesktop(hwnd) else { continue };
                let elsewhere = if on_current.as_bool() {
                    None
                } else {
                    let Ok(id) = manager.GetWindowDesktopId(hwnd) else { continue };
                    if id.to_u128() == 0 {
                        continue;
                    }
                    let key = guid_key(id.data1, id.data2, id.data3, id.data4);
                    let number = order.iter().position(|d| *d == key).map_or(0, |i| i + 1);
                    let name = names.entry(key.clone()).or_insert_with(|| desktop_name(&key)).clone();
                    Some(Elsewhere { number, name })
                };
                out.push(DesktopWindow { hwnd: hwnd.0 as isize, app_name, title, elsewhere });
            }
            Some(out)
        })();
        if inited {
            CoUninitialize();
        }
        result
    }
}

/// The window's picture, which it draws itself since a window on another desktop is not on
/// screen to copy: the JPEG and its dHash, or `None` when the picture comes back blank.
#[cfg(windows)]
pub fn capture_window(hwnd: isize) -> Result<Option<(String, u64)>, String> {
    use crate::win::capture::{encode_bgra, get_window_bounds};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    // Also draws windows composed by DirectComposition (browsers, modern apps).
    const PW_RENDERFULLCONTENT: u32 = 2;

    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).map_err(|e| format!("GetWindowRect failed: {e}"))?;
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        if width < 200 || height < 100 {
            return Ok(None);
        }
        let screen = GetDC(HWND::default());
        if screen.is_invalid() {
            return Err("GetDC failed".to_string());
        }
        let mem = CreateCompatibleDC(screen);
        if mem.is_invalid() {
            ReleaseDC(HWND::default(), screen);
            return Err("CreateCompatibleDC failed".to_string());
        }
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem);
            ReleaseDC(HWND::default(), screen);
            return Err("CreateCompatibleBitmap failed".to_string());
        }
        let old = SelectObject(mem, bitmap);
        let printed = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        let lines = if printed {
            GetDIBits(mem, bitmap, 0, height as u32, Some(bgra.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS)
        } else {
            0
        };
        SelectObject(mem, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem);
        ReleaseDC(HWND::default(), screen);
        if lines == 0 {
            return Ok(None);
        }

        // The window rect includes the invisible resize borders; keep the frame Windows draws.
        let (fl, ft, fr, fb) = get_window_bounds(hwnd);
        let left = (fl - rect.left).clamp(0, width) as usize;
        let top = (ft - rect.top).clamp(0, height) as usize;
        let right = (fr - rect.left).clamp(0, width) as usize;
        let bottom = (fb - rect.top).clamp(0, height) as usize;
        let (frame, w, h) = if right > left && bottom > top {
            (crop(&bgra, width as usize, (left, top, right, bottom)), right - left, bottom - top)
        } else {
            (bgra, width as usize, height as usize)
        };
        if is_blank(&frame) {
            return Ok(None);
        }
        let (jpeg, dhash, _, _) = encode_bgra(&frame, w as u32, h as u32)?;
        Ok(Some((jpeg, dhash)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_desktop_ids_in_registry_layout() {
        // {6E5E4C1F-2B7A-4C3D-9E8F-0A1B2C3D4E5F} as Windows stores it in memory.
        let mut bytes = vec![0x1F, 0x4C, 0x5E, 0x6E, 0x7A, 0x2B, 0x3D, 0x4C, 0x9E, 0x8F, 0x0A, 0x1B, 0x2C, 0x3D, 0x4E, 0x5F];
        bytes.extend_from_slice(&[0u8; 16]);
        // A trailing partial id is ignored.
        bytes.extend_from_slice(&[1, 2, 3]);
        let ids = parse_desktop_ids(&bytes);
        assert_eq!(ids, ["{6E5E4C1F-2B7A-4C3D-9E8F-0A1B2C3D4E5F}", "{00000000-0000-0000-0000-000000000000}"]);
        assert_eq!(guid_key(0x6E5E4C1F, 0x2B7A, 0x4C3D, [0x9E, 0x8F, 0x0A, 0x1B, 0x2C, 0x3D, 0x4E, 0x5F]), ids[0]);
    }

    #[test]
    fn flat_frames_are_blank_but_text_is_not() {
        let black = vec![0u8; 400 * 300 * 4];
        assert!(is_blank(&black));
        let mut white = vec![255u8; 400 * 300 * 4];
        assert!(is_blank(&white));
        // A page of dark text lines on white.
        for y in 0..300 {
            if y % 12 < 4 {
                for x in 20..380 {
                    let i = (y * 400 + x) * 4;
                    white[i..i + 3].copy_from_slice(&[30, 30, 30]);
                }
            }
        }
        assert!(!is_blank(&white));
        assert!(is_blank(&[]));
    }

    /// Needs a real desktop session, ideally with a window on another virtual desktop:
    /// `cargo test lists_and_captures_other_desktops -- --ignored --nocapture`. Prints counts
    /// and app names only, never titles or content.
    #[test]
    #[ignore]
    fn lists_and_captures_other_desktops() {
        let windows = list_windows(Duration::from_secs(5)).expect("the virtual desktop manager did not answer");
        let elsewhere: Vec<_> = windows.iter().filter(|w| w.elsewhere.is_some()).collect();
        println!("{} windows, {} on other desktops", windows.len(), elsewhere.len());
        for w in elsewhere {
            let picture = capture_window(w.hwnd).expect("capture failed");
            let text = crate::win::ui_text::read_window_text(w.hwnd, 2000, Duration::from_secs(4));
            println!(
                "{} · {} → picture: {} · text: {} chars",
                w.elsewhere.as_ref().map(|e| e.short()).unwrap_or_default(),
                w.app_name,
                picture.map_or("blank".to_string(), |(jpeg, _)| format!("{} KB", jpeg.len() / 1024)),
                text.map_or(0, |t| t.chars().count())
            );
        }
    }

    #[test]
    fn crops_rows_and_columns() {
        // 4x3 frame whose pixels hold their own index.
        let frame: Vec<u8> = (0..12u8).flat_map(|i| [i, i, i, 255]).collect();
        let inner = crop(&frame, 4, (1, 1, 3, 3));
        let firsts: Vec<u8> = inner.chunks_exact(4).map(|p| p[0]).collect();
        assert_eq!(firsts, [5, 6, 9, 10]);
    }
}
